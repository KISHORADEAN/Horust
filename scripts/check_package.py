"""Check archive contents and run the packaged MCP when the OS matches."""
import hashlib
import json
import os
from pathlib import Path
import platform
import struct
import subprocess
import sys
import tarfile
import tempfile
import zipfile


def require(ok, message):
    if not ok:
        raise ValueError(message)


def check_architecture(target, data):
    if target == "windows":
        start = int.from_bytes(data[60:64], "little")
        require(data[:2] == b"MZ" and data[start:start + 6] == b"PE\0\0\x64\x86", "Expected PE x64")
    elif target == "linux":
        require(data.startswith(b"\x7fELF\x02\x01") and data[18:20] == b"\x3e\0", "Expected ELF x64")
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
    for args, count in [([], 8), (["--read-only"], 3)]:
        response = subprocess.run(
            [str(binary), *args], input="".join(json.dumps(m) + "\n" for m in messages),
            env={**os.environ, "MIHON_DESKTOP_HOME": str(home)}, text=True,
            capture_output=True, timeout=15, check=True,
        )
        hello, catalog, library = map(json.loads, response.stdout.splitlines())
        require(hello["result"]["serverInfo"]["name"] == "mihon-mcp", "Wrong server name")
        require(len(catalog["result"]["tools"]) == count, "Unexpected tool count")
        require(library["result"]["structuredContent"]["series"] == [], "Unexpected library contents")


def check(package):
    expected = Path(str(package) + ".sha256").read_text().split()[0]
    require(hashlib.sha256(package.read_bytes()).hexdigest() == expected, "Checksum mismatch")
    target = package.name.split("-")[2]
    host = {"Darwin": "macos", "Windows": "windows", "Linux": "linux"}.get(platform.system())
    ext = ".exe" if target == "windows" else ""
    with tempfile.TemporaryDirectory() as temp:
        for name in ("mihon-desktop", "mihon-mcp"):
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
            check_architecture(target, payload)
            if host == target and name == "mihon-mcp":
                exe = Path(temp) / filename
                exe.write_bytes(payload)
                exe.chmod(0o755)
                check_mcp(exe, Path(temp) / "library")
    print(package.name, "OK", "(includes MCP smoke test)" if target == host else "(static checks only)")


if __name__ == "__main__":
    packages = [Path(p) for p in sys.argv[1:]] or sorted(
        Path(str(p).removesuffix(".sha256")) for p in Path("dist").glob("MihonDesktop-*.sha256")
    )
    require(packages, "No packaged binaries found")
    for item in packages:
        check(item)
