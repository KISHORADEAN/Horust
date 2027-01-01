"""Validate a complete tag build and generate package manager metadata from its bytes."""
import argparse
import hashlib
import json
import re
import shutil
import tomllib
from pathlib import Path
from zipfile import ZipFile

from check_package import check, verify_sha256

ROOT = Path(__file__).resolve().parents[1]
PROJECT = "https://github.com/KISHORADEAN/Horust"
ID = "KISHORADEAN.Horust"
DMG = "Horust-macos-universal.dmg"
SETUP = "Horust-windows-x64-setup.exe"
PORTABLE = "Horust-windows-x64-portable.zip"
ASSETS = (
    DMG, "Horust-macos-universal.zip", SETUP, PORTABLE,
    "horust-linux-x64.deb", "horust-linux-x64.AppImage", "horust-linux-x64.tar.gz",
    "horust-mcp-macos-arm64.zip", "horust-mcp-macos-x86_64.zip",
    "horust-mcp-windows-x64.zip", "horust-mcp-linux-x64.tar.gz",
)


def version(tag):
    value = tomllib.loads((ROOT / "Cargo.toml").read_text())["package"]["version"]
    if not re.fullmatch(r"v(0|[1-9]\d*)\.(0|[1-9]\d*)\.(0|[1-9]\d*)", tag) or tag != "v" + value:
        raise ValueError(f"Expected release tag v{value}, got {tag}")
    if any(int(part) > 65535 for part in value.split(".")):
        raise ValueError("Version component is too large for Windows")
    return value


def digest(path):
    with path.open("rb") as stream:
        return hashlib.file_digest(stream, "sha256").hexdigest()


def check_build_info(path, commit, tag):
    info = json.loads(Path(path).read_text(encoding="utf-8"))
    if info.get("commit") != commit or info.get("tag") != tag:
        raise ValueError("Verified-release build metadata does not match the tagged commit")


def hashes(folder):
    expected = set(ASSETS) | {a + ".sha256" for a in ASSETS}
    missing = expected - {p.name for p in folder.iterdir()}
    if missing:
        raise ValueError(f"Missing release files: {sorted(missing)}")
    unexpected = {p.name for p in folder.iterdir()} - expected - {"SHA256SUMS.txt"}
    if unexpected:
        raise ValueError(f"Unexpected files in release: {sorted(unexpected)}")
    for item in ASSETS:
        verify_sha256(folder / item)
    sums_path = folder / "SHA256SUMS.txt"
    if sums_path.exists() and b"\r" in sums_path.read_bytes():
        raise ValueError("SHA256SUMS.txt contains CR characters; packaging must write LF")
    return {item: digest(folder / item) for item in ASSETS}


def save(path, value):
    path.parent.mkdir(parents=True, exist_ok=True)
    path.write_text(value, encoding="utf-8", newline="\n")


def generate(folder, dest, tag):
    v = version(tag)
    sums = hashes(folder)
    # A rerun must not publish an older WinGet version left in the destination.
    for rel in ("tap/Casks", "scoop/bucket"):
        target = dest / rel
        if target.exists():
            shutil.rmtree(target)
    winget_root = dest / "winget/manifests/k/KISHORADEAN/Horust"
    if winget_root.exists():
        shutil.rmtree(winget_root)
    base = f"{PROJECT}/releases/download/{tag}"
    template = (ROOT / "packaging/homebrew/horust.rb").read_text()
    cask = template.replace("@VERSION@", v).replace("@DMG_SHA256@", sums[DMG])
    if "@" in cask or f'  sha256 "{sums[DMG]}"' not in cask or f'  version "{v}"' not in cask:
        raise ValueError("Invalid Homebrew cask")
    save(dest / "tap/Casks/horust.rb", cask)
    windows_metadata(folder, dest, tag)
    save(folder / "SHA256SUMS.txt", "".join(f"{sums[x]}  {x}\n" for x in sorted(sums)))
    print(f"Generated metadata for {tag} from {len(sums)} verified assets")


def windows_metadata(folder, dest, tag):
    v = version(tag)
    base = f"{PROJECT}/releases/download/{tag}"
    sums = {}
    for name in [PORTABLE, SETUP]:
        verify_sha256(folder / name)
        check(folder / name)
        sums[name] = digest(folder / name)
    with ZipFile(folder / PORTABLE) as archive:
        root = f"Horust-{v}-windows-x64"
        if not all(f"{root}/{name}.exe" in archive.namelist() for name in ("horust", "horust-mcp")):
            raise ValueError("Scoop extract directory does not match the portable ZIP")
    scoop = {
        "version": v, "description": "Desktop manga reader and local MCP server",
        "homepage": PROJECT, "license": "Apache-2.0",
        "architecture": {"64bit": {"url": f"{base}/{PORTABLE}", "hash": sums[PORTABLE]}},
        "extract_dir": root, "bin": ["horust.exe", "horust-mcp.exe"],
        "shortcuts": [["horust.exe", "Horust"]],
    }
    save(dest / "scoop/bucket/horust.json", json.dumps(scoop, indent=4) + "\n")
    # The per-user data directory lives outside the Scoop package and persists across upgrades.
    manifests = dest / "winget/manifests/k/KISHORADEAN/Horust" / v
    header = f"PackageIdentifier: {ID}\nPackageVersion: {v}\n"
    def manifest(suffix, kind, body):
        save(manifests / f"{ID}{suffix}.yaml", header + body + f"ManifestType: {kind}\nManifestVersion: 1.6.0\n")
    manifest("", "version", "DefaultLocale: en-US\n")
    manifest(".locale.en-US", "defaultLocale", f"""PackageLocale: en-US
Publisher: Horust Contributors
PublisherUrl: {PROJECT}
PackageName: Horust
PackageUrl: {PROJECT}
License: Apache-2.0
LicenseUrl: {PROJECT}/blob/{tag}/LICENSE
ShortDescription: Desktop manga reader and local MCP server
Description: Read comics, import Mihon backups and manage a local library with Horust.
""")
    manifest(".installer", "installer", f"""InstallerType: inno
Scope: user
UpgradeBehavior: install
InstallerSwitches:
  Silent: /VERYSILENT /SUPPRESSMSGBOXES /NORESTART
  SilentWithProgress: /SILENT /SUPPRESSMSGBOXES /NORESTART
  Upgrade: /VERYSILENT /SUPPRESSMSGBOXES /NORESTART
Installers:
  - Architecture: x64
    InstallerUrl: {base}/{SETUP}
    InstallerSha256: {sums[SETUP].upper()}
    AppsAndFeaturesEntries:
      - DisplayName: Horust
        Publisher: Horust Contributors
        ProductCode: '{{8E9A7B2C-4F1D-4C6A-9E3B-1A5D7F8C2E40}}_is1'
""")


def validate(folder, dest, tag):
    v = version(tag)
    sums = hashes(folder)
    base = f"{PROJECT}/releases/download/{tag}"
    cask = (dest / "tap/Casks/horust.rb").read_text()
    scoop = json.loads((dest / "scoop/bucket/horust.json").read_text())
    installer = (dest / f"winget/manifests/k/KISHORADEAN/Horust/{v}/{ID}.installer.yaml").read_text()
    manifests = dest / f"winget/manifests/k/KISHORADEAN/Horust/{v}"
    versions = {p.name for p in manifests.parent.iterdir() if p.is_dir()}
    if versions != {v}:
        raise ValueError(f"Stale WinGet version directory: {sorted(versions - {v})}")
    for suffix, kind in [("", "version"), (".locale.en-US", "defaultLocale"), (".installer", "installer")]:
        body = (manifests / f"{ID}{suffix}.yaml").read_text().splitlines()
        required = [f"PackageIdentifier: {ID}", f"PackageVersion: {v}", f"ManifestType: {kind}", "ManifestVersion: 1.6.0"]
        if not all(body.count(field) == 1 for field in required):
            raise ValueError("WinGet manifest identity mismatch")
    expected_manifests = {f"{ID}{suffix}.yaml" for suffix in ("", ".locale.en-US", ".installer")}
    actual_manifests = {p.name for p in manifests.iterdir() if p.is_file()}
    if actual_manifests != expected_manifests:
        raise ValueError(f"Unexpected WinGet manifests: {sorted(actual_manifests - expected_manifests)}")
    tap_files = {p.relative_to(dest / "tap").as_posix() for p in (dest / "tap").rglob("*") if p.is_file()}
    if tap_files != {"Casks/horust.rb"}:
        raise ValueError(f"Unexpected Homebrew metadata: {sorted(tap_files)}")
    scoop_files = {p.relative_to(dest / "scoop").as_posix() for p in (dest / "scoop").rglob("*") if p.is_file()}
    if scoop_files != {"bucket/horust.json"}:
        raise ValueError(f"Unexpected Scoop metadata: {sorted(scoop_files)}")
    checks = [
        f'version "{v}"' in cask, f'sha256 "{sums[DMG]}"' in cask,
        f'{base}/{DMG}' in cask.replace("#{version}", v),
        scoop["version"] == v, scoop["extract_dir"] == f"Horust-{v}-windows-x64",
        scoop["architecture"] == {"64bit": {"url": f"{base}/{PORTABLE}", "hash": sums[PORTABLE]}},
        scoop["bin"] == ["horust.exe", "horust-mcp.exe"],
        f"InstallerUrl: {base}/{SETUP}" in installer,
        f"InstallerSha256: {sums[SETUP].upper()}" in installer,
        f"PackageVersion: {v}" in installer,
        (folder / "SHA256SUMS.txt").read_text() == "".join(f"{sums[x]}  {x}\n" for x in sorted(sums)),
    ]
    if not all(checks):
        raise ValueError("Release metadata does not match validated files")
    print("Version, URLs, archive paths and digests match")


if __name__ == "__main__":
    parser = argparse.ArgumentParser()
    parser.add_argument("command", choices=("version", "generate", "validate", "check", "windows"))
    parser.add_argument("tag")
    parser.add_argument("--assets", type=Path, default=Path("release-assets"))
    parser.add_argument("--metadata", type=Path, default=Path("metadata"))
    args = parser.parse_args()
    if args.command == "version":
        print(version(args.tag))
    elif args.command == "windows":
        windows_metadata(args.assets, args.metadata, args.tag)
    elif args.command == "check":
        version(args.tag)
        hashes(args.assets)
        for name in ASSETS:
            check(args.assets / name)
    else:
        (generate if args.command == "generate" else validate)(args.assets, args.metadata, args.tag)
