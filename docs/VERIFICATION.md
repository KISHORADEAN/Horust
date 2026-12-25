# Verifikasi Mihon Desktop 0.1.0

Pengujian lokal pada 25 Desember 2026 memakai macOS Apple Silicon, rustc 1.100.0 dan Zig 0.14.1. Hasil di bawah mencakup source pada branch lokal `desktop`.

## Hasil

| Perintah | Hasil |
| --- | --- |
| `cargo test --locked --offline` | 27 lulus, 0 gagal. 10 tes OPDS, 9 tes navigasi dan antarmuka, 4 tes pustaka dan 4 tes proses MCP. Server fixture OPDS memakai loopback. |
| `cargo fmt --all -- --check` | Lulus. |
| `cargo clippy --locked --offline --all-targets -- -D warnings` | Lulus, tanpa peringatan. |
| `cargo build --release --locked --offline` | Kedua executable macOS arm64 berhasil dibuat. |
| `cargo build --release --locked --offline --target x86_64-apple-darwin` | Kedua executable macOS Intel berhasil dibuat. |
| `python3 scripts/package.py macos --intel target/x86_64-apple-darwin/release` | Paket universal dan bundel .app dibuat. |
| `ZIG=/private/tmp/mihon-cross-tools/ziglang/zig CARGO_NET_OFFLINE=true CARGO_BUILD_JOBS=6 ./scripts/cross.sh` | Build rilis Windows x64 dan GNU/Linux x64 berhasil. Lokasi Zig ini khusus lingkungan pengujian. |
| `python3 scripts/check_package.py` | Ketiga arsip lulus pemeriksaan checksum, format dan arsitektur. Server Mac dari arsip berhasil menjalankan initialize, tools/list dan list_library dalam dua mode. |
| `(cd dist && shasum -a 256 -c *.sha256)` | Ketiga checksum sesuai. |
| `codesign --verify --deep --strict --verbose=2 "dist/Mihon Desktop.app"` | Tanda tangan ad hoc valid. |
| `plutil -lint "dist/Mihon Desktop.app/Contents/Info.plist"` | OK. |
| `python3 /private/tmp/mihon-ui-check/release_smoke.py` | Pengujian sementara menjalankan .app dengan CBZ tiga halaman. MCP menyimpan progres halaman 2 saat jendela aktif. Riwayat dan data tersimpan sama. |

Pemeriksaan visual dengan jendela macOS juga menunjukkan halaman 2 dari 3 setelah aplikasi dibuka ulang. Fixture dan skrip di /private/tmp khusus pengujian lokal. Tes setara untuk logika pembaca serta pertukaran pesan ada di src/ui/tests.rs dan tests/mcp.rs.

## Batas bukti

Windows dan Linux diuji melalui kompilasi silang serta pemeriksaan arsip dan executable. Keduanya belum dijalankan di OS asli. Irisan Intel dalam paket Mac belum diuji langsung pada Mac Intel. CI native tiga OS tersedia di .github/workflows/desktop.yml dan belum dijalankan di GitHub. Katalog diuji dengan server lokal. Belum ada pengujian terhadap katalog HTTPS milik pengguna.

Temuan dari source Android tercatat di [desain](superpowers/specs/2026-12-24-desktop-design.md). Proyek ini memakai implementasi Rust independen. Versi 0.1.0 berfokus pada koleksi lokal, OPDS, pembaca dan MCP.
