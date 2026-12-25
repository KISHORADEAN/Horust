#!/usr/bin/env bash
# Optional cross-build on Apple Silicon. CI uses native runners instead.
set -euo pipefail
cd "$(dirname "$0")/.."
export ZIG="${ZIG:-$(command -v zig)}"
if [[ -z "$ZIG" || "$("$ZIG" version)" != 0.14.1 ]]; then
    echo "Set ZIG to the absolute path of Zig 0.14.1" >&2
    exit 1
fi
tools="$PWD/target/cross/tools"
mkdir -p "$tools"
export PATH="$tools:$PATH"
export ZIG_GLOBAL_CACHE_DIR="$tools/global"
export ZIG_LOCAL_CACHE_DIR="$tools/local"
export CARGO_TARGET_DIR="$PWD/target/cross"

cat > "$tools/x86_64-w64-mingw32-dlltool" <<'SH'
#!/bin/sh
exec "$ZIG" dlltool "$@"
SH
cat > "$tools/zig-ar" <<'SH'
#!/bin/sh
exec "$ZIG" ar "$@"
SH
cat > "$tools/zig-cc" <<'SH'
#!/usr/bin/env bash
set -eu
opts=()
link=yes
dirs=()
next_dir=no
for arg in "$@"; do
    if [[ $next_dir == yes ]]; then dirs+=("$arg"); next_dir=no; fi
    if [[ $arg == -L ]]; then next_dir=yes; fi
done
for arg in "$@"; do
    case "$arg" in -E|-c|-S) link=no;; --target=*|-fno-use-linker-plugin|-Wl,-O1) continue;; esac
    if [[ $0 == *windows-cc ]]; then
        # Zig supplies the CRT and unwinder. Rust names the GCC equivalents.
        case "$arg" in
            -lmsvcrt|-lmingwex|-lmingw32|-nodefaultlibs|-lsynchronization|-lgcc_eh|-lgcc|-l:libpthread.a|-Wl,--disable-auto-image-base|-Wl,--dynamicbase|-Wl,--high-entropy-va|-Wl,--nxcompat) continue;;
            -lwinapi_*|-lwindows.*)
                for dir in "${dirs[@]}"; do
                    if [[ -f "$dir/lib${arg#-l}.a" ]]; then
                        arg="$dir/lib${arg#-l}.a"
                        break
                    fi
                done;;
        esac
    fi
    opts+=("$arg")
done
if [[ $0 == *windows-cc ]]; then
    if [[ $link == yes ]]; then opts+=(-lc -lunwind "$CARGO_TARGET_DIR/tools/libsync.a"); fi
    exec "$ZIG" cc -target x86_64-windows-gnu "${opts[@]}"
fi
exec "$ZIG" cc -target x86_64-linux-gnu.2.31 "${opts[@]}"
SH
cp "$tools/zig-cc" "$tools/windows-cc"
cp "$tools/zig-cc" "$tools/linux-cc"
chmod +x "$tools"/{windows-cc,linux-cc,zig-ar,x86_64-w64-mingw32-dlltool}
libdir=$("$ZIG" env | sed -nE 's/.*"lib_dir": "([^"]+)".*/\1/p')
"$ZIG" dlltool -m i386:x86-64 -d "$libdir/libc/mingw/lib-common/api-ms-win-core-synch-l1-2-0.def" -l "$tools/libsync.a"
export CC_x86_64_unknown_linux_gnu="$tools/linux-cc"
export CC_x86_64_pc_windows_gnu="$tools/windows-cc"
export AR_x86_64_unknown_linux_gnu="$tools/zig-ar"
export AR_x86_64_pc_windows_gnu="$tools/zig-ar"
export CARGO_TARGET_X86_64_UNKNOWN_LINUX_GNU_LINKER="$tools/linux-cc"
export CARGO_TARGET_X86_64_PC_WINDOWS_GNU_LINKER="$tools/windows-cc"
cargo build --locked --release --target x86_64-unknown-linux-gnu --target x86_64-pc-windows-gnu
python3 scripts/package.py windows --binaries target/cross/x86_64-pc-windows-gnu/release
python3 scripts/package.py linux --binaries target/cross/x86_64-unknown-linux-gnu/release
