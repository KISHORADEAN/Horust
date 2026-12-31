"""Check archive and installer contents and run the packaged MCP when the OS matches."""
import hashlib
import json
import os
from pathlib import Path
import platform
import shutil
import struct
import subprocess
import sys
import tarfile
import tempfile
import zipfile


def require(ok, message):
    if not ok:
        raise ValueError(message)


def verify_sha256(package):
    sha_path = Path(str(package) + ".sha256")
    require(sha_path.is_file(), f"Missing checksum file: {sha_path}")
    expected = sha_path.read_text(encoding="ascii").split()[0]
    require(hashlib.sha256(package.read_bytes()).hexdigest() == expected, "Checksum mismatch")


def check_architecture(target, data, arch):
    if target == "windows":
        start = int.from_bytes(data[60:64], "little")
        require(data[:2] == b"MZ" and data[start:start + 6] == b"PE\0\0\x64\x86", "Expected PE x64")
    elif target == "linux":
        require(data.startswith(b"\x7fELF\x02\x01") and data[18:20] == b"\x3e\0", "Expected ELF x64")
    elif arch == "arm64":
        require(struct.unpack_from("<II", data) == (0xFEEDFACF, 0x0100000C), "Expected arm64 Mach-O")
    else:
        magic, count = struct.unpack_from(">II", data)
        require(magic == 0xCAFEBABE and count == 2, "Expected universal Mach-O")
        cpus = {struct.unpack_from(">I", data, 8 + 20 * n)[0] for n in range(count)}
        require(cpus == {0x01000007, 0x0100000C}, "Expected Intel and Apple Silicon")


def check_mcp(binary, home):
    init = {"protocolVersion": "2025-11-25", "clientInfo": {"name": "package-test", "version": "1"}, "capabilities": {}}
    messages = [
        {"jsonrpc": "2.0", "id": 1, "method": "initialize", "params": init},
        {"jsonrpc": "2.0", "method": "notifications/initialized"},
        {"jsonrpc": "2.0", "id": 2, "method": "tools/list"},
        {"jsonrpc": "2.0", "id": 3, "method": "tools/call", "params": {"name": "list_library", "arguments": {}}},
    ]
    for args, count in [([], 30), (["--read-only"], 13)]:
        response = subprocess.run(
            [str(binary), *args], input="".join(json.dumps(m) + "\n" for m in messages),
            env={**os.environ, "HORUST_HOME": str(home)}, text=True,
            capture_output=True, timeout=15, check=True,
        )
        hello, catalog, library = map(json.loads, response.stdout.splitlines())
        require(hello["result"]["serverInfo"]["name"] == "horust-mcp", "Wrong server name")
        require(len(catalog["result"]["tools"]) == count, "Unexpected tool count")
        require(library["result"]["structuredContent"]["series"] == [], "Unexpected library contents")


def host_platform():
    return {"Darwin": "macos", "Windows": "windows", "Linux": "linux"}.get(platform.system())


def check_portable_archive(package, host):
    target = package.name.split("-")[2]
    arch = package.name.split("-")[3].split(".")[0]
    ext = ".exe" if target == "windows" else ""
    with tempfile.TemporaryDirectory() as temp:
        for name in ("horust", "horust-mcp"):
            filename = name + ext
            if target == "linux":
                with tarfile.open(package) as tar:
                    member, = [m for m in tar.getmembers() if Path(m.name).name == filename]
                    require(member.isfile() and member.mode & 0o111, "Missing executable bit")
                    payload = tar.extractfile(member).read()
            else:
                with zipfile.ZipFile(package) as archive:
                    member, = [m for m in archive.infolist() if Path(m.filename).name == filename]
                    if target == "macos":
                        require((member.external_attr >> 16) & 0o111, "Missing executable bit")
                    payload = archive.read(member)
            check_architecture(target, payload, arch)
            if host == target and name == "horust-mcp":
                exe = Path(temp) / filename
                exe.write_bytes(payload)
                exe.chmod(0o755)
                check_mcp(exe, Path(temp) / "library")
    print(package.name, "OK", "(includes MCP smoke test)" if target == host else "(static checks only)")


def check_dmg(package, host):
    data = package.read_bytes()
    require(len(data) >= 512 and data[-512:-508] == b"koly", "Expected UDIF DMG trailer")
    arch = package.name.removesuffix(".dmg").split("-")[-1]
    if host != "macos":
        print(package.name, "OK (static checks only)")
        return
    with tempfile.TemporaryDirectory() as temp:
        mount = Path(temp) / "mnt"
        mount.mkdir()
        subprocess.run(
            ["hdiutil", "attach", "-nobrowse", "-readonly", "-mountpoint", str(mount), str(package)],
            check=True, capture_output=True, text=True,
        )
        try:
            apps_link = mount / "Applications"
            require(apps_link.is_symlink() and os.readlink(apps_link) == "/Applications",
                    "Missing /Applications symlink in DMG")
            app = mount / "Horust.app"
            require(app.is_dir(), "Missing Horust.app in DMG")
            subprocess.run(["codesign", "--verify", "--deep", "--strict", str(app)],
                           check=True, capture_output=True, text=True)
            for name in ("horust", "horust-mcp"):
                binary = app / "Contents/MacOS" / name
                require(binary.is_file() and os.access(binary, os.X_OK), f"Missing executable {name} in DMG")
                check_architecture("macos", binary.read_bytes(), arch)
            check_mcp(app / "Contents/MacOS/horust-mcp", Path(temp) / "library")
        finally:
            subprocess.run(["hdiutil", "detach", str(mount), "-force"],
                           check=False, capture_output=True, text=True)
    print(package.name, "OK (includes MCP smoke test)")


def check_windows_installer(package):
    with package.open("rb") as f:
        header = f.read(4096)
    require(len(header) >= 64 and header[:2] == b"MZ", "Expected MZ header on setup.exe")
    start = int.from_bytes(header[60:64], "little")
    require(start + 4 <= len(header) and header[start:start + 4] == b"PE\0\0", "Expected PE signature on setup.exe")
    print(package.name, "OK (static PE header checks only)")


def check_deb(package, host):
    with package.open("rb") as f:
        magic = f.read(64)
    require(magic.startswith(b"!<arch>\n"), "Expected ar archive header on .deb")
    dpkg_deb = shutil.which("dpkg-deb")
    if not dpkg_deb:
        print(package.name, "OK (static ar header check only)")
        return
    info = subprocess.check_output([dpkg_deb, "--info", str(package)], text=True)
    require("Package: horust" in info and "Depends:" in info, "Missing Package/Depends in .deb control")
    with tempfile.TemporaryDirectory() as temp:
        extracted = Path(temp) / "deb"
        subprocess.run([dpkg_deb, "-x", str(package), str(extracted)], check=True)
        for rel in ("usr/share/applications/horust.desktop", "usr/share/icons/hicolor/256x256/apps/horust.png"):
            require((extracted / rel).is_file(), f"Missing {rel} in .deb")
        for name in ("horust", "horust-mcp"):
            binary = extracted / "usr/bin" / name
            require(binary.is_file() and os.access(binary, os.X_OK), f"Missing executable {name} in .deb")
            check_architecture("linux", binary.read_bytes(), "x64")
        if host == "linux":
            check_mcp(extracted / "usr/bin/horust-mcp", Path(temp) / "library")
    print(package.name, "OK", "(includes MCP smoke test)" if host == "linux" else "(static checks only)")


def check_appimage(package, host):
    with package.open("rb") as f:
        header = f.read(64)
    check_architecture("linux", header, "x64")
    if host != "linux":
        print(package.name, "OK (static ELF header check only)")
        return
    require(os.access(package, os.X_OK), "AppImage missing executable bit")
    with tempfile.TemporaryDirectory() as temp:
        subprocess.run([str(package.resolve()), "--appimage-extract"], cwd=temp, check=True,
                       capture_output=True, text=True)
        appdir = Path(temp) / "squashfs-root"
        for rel in ("horust.desktop", "horust.png", "AppRun"):
            require((appdir / rel).is_file(), f"Missing {rel} in AppImage")
        require(os.access(appdir / "AppRun", os.X_OK), "AppRun missing executable bit in AppImage")
        for name in ("horust", "horust-mcp"):
            binary = appdir / "usr/bin" / name
            require(binary.is_file() and os.access(binary, os.X_OK), f"Missing executable {name} in AppImage")
            check_architecture("linux", binary.read_bytes(), "x64")
        check_mcp(appdir / "usr/bin/horust-mcp", Path(temp) / "library")
    print(package.name, "OK (includes MCP smoke test)")


def check(package):
    verify_sha256(package)
    host = host_platform()
    name = package.name
    if name.endswith(".dmg"):
        check_dmg(package, host)
    elif name.endswith("-setup.exe"):
        check_windows_installer(package)
    elif name.endswith(".deb"):
        check_deb(package, host)
    elif name.endswith(".AppImage"):
        check_appimage(package, host)
    else:
        check_portable_archive(package, host)


if __name__ == "__main__":
    if sys.argv[1:]:
        packages = [Path(p) for p in sys.argv[1:]]
    else:
        sha_files = sorted(set(Path("dist").glob("Horust-*.sha256")) | set(Path("dist").glob("horust_*.sha256")))
        packages = [Path(str(p).removesuffix(".sha256")) for p in sha_files]
    require(packages, "No packaged binaries found")
    for item in packages:
        check(item)
