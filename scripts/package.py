"""Package existing release builds. Run from the project root with Python 3.11+."""
import argparse
import hashlib
import os
import plistlib
import shutil
import subprocess
import tarfile
import tempfile
import tomllib
import zipfile
from pathlib import Path

parser = argparse.ArgumentParser()
parser.add_argument("platform", choices=("macos", "windows", "linux"))
parser.add_argument("--binaries", type=Path, default=Path("target/release"))
parser.add_argument("--intel", type=Path, help="Intel macOS release directory for a universal build")
parser.add_argument("--installer", action="store_true", help="Also build native installers in dist/")
args = parser.parse_args()
version = tomllib.loads(Path("Cargo.toml").read_text(encoding="utf-8"))["package"]["version"]
mac = args.platform == "macos"
linux = args.platform == "linux"
suffix = ".exe" if args.platform == "windows" else ""
arch = "universal" if mac and args.intel else ("arm64" if mac else "x64")
name = f"Horust-{version}-{args.platform}-{arch}"
out = Path("dist")
out.mkdir(exist_ok=True)
package = out / {"macos": f"Horust-macos-{arch}.zip", "windows": "Horust-windows-x64-portable.zip",
                 "linux": "horust-linux-x64.tar.gz"}[args.platform]
if args.installer and mac and not args.intel:
    parser.error("A release DMG requires both Apple Silicon and Intel builds")


def run(*cmd, env=None):
    subprocess.run(cmd, env=env, check=True)


def write_sha256(path):
    digest = hashlib.sha256(path.read_bytes()).hexdigest()
    # newline="\n" keeps sidecars LF even when packaging on Windows; CRLF
    # sidecars break sha256sum -c and the prepare job's CRLF guard.
    Path(str(path) + ".sha256").write_text(
        f"{digest}  {path.name}\n", encoding="ascii", newline="\n"
    )
    print(path, digest)
    return digest


def replace_signed_file(source, target):
    # Overwriting a signed executable in place can leave macOS using the previous
    # signature for that inode. Publish each file with a fresh identity.
    with tempfile.TemporaryDirectory(dir=Path(target).parent) as stage:
        staged = Path(stage) / Path(target).name
        shutil.copy2(source, staged)
        staged.replace(target)
    return target


def build_macos_dmg(app_dir, temp_dir):
    dmg = out / "Horust-macos-universal.dmg"
    dmg_stage = Path(temp_dir) / "dmg"
    dmg_stage.mkdir()
    shutil.copytree(app_dir, dmg_stage / app_dir.name, copy_function=replace_signed_file)
    (dmg_stage / "Applications").symlink_to("/Applications")
    run("hdiutil", "create", "-volname", "Horust", "-srcfolder", str(dmg_stage),
        "-ov", "-format", "UDZO", str(dmg))
    write_sha256(dmg)


def build_windows_installer(stage_root):
    iscc = shutil.which("iscc") or shutil.which("ISCC")
    if not iscc:
        candidate = Path(r"C:\Program Files (x86)\Inno Setup 6\ISCC.exe")
        if candidate.is_file():
            iscc = str(candidate)
    if not iscc:
        raise RuntimeError("Inno Setup compiler (iscc) not found on PATH")
    run(
        iscc,
        f"/DAppVersion={version}",
        f"/DSourceDir={stage_root.resolve()}",
        f"/O{out.resolve()}",
        str(Path("packaging/windows/horust.iss").resolve()),
    )
    installer = out / "Horust-windows-x64-setup.exe"
    write_sha256(installer)


def build_linux_installers(binaries_dir, temp_dir):
    deb_root = Path(temp_dir) / "deb"
    (deb_root / "usr/bin").mkdir(parents=True)
    (deb_root / "usr/share/applications").mkdir(parents=True)
    (deb_root / "usr/share/icons/hicolor/1024x1024/apps").mkdir(parents=True)
    (deb_root / "DEBIAN").mkdir(parents=True)
    docs = deb_root / "usr/share/doc/horust"
    docs.mkdir(parents=True)
    for doc in ("LICENSE", "NOTICE", "README.md", "docs/MCP.md", "docs/DISTRIBUTION.md"):
        shutil.copy2(doc, docs / Path(doc).name)
    for program in ("horust", "horust-mcp"):
        target = deb_root / "usr/bin" / program
        shutil.copy2(binaries_dir / program, target)
        target.chmod(0o755)
    desktop_dst = deb_root / "usr/share/applications/horust.desktop"
    shutil.copyfile("packaging/linux/horust.desktop", desktop_dst)
    desktop_dst.chmod(0o644)
    icon_dst = deb_root / "usr/share/icons/hicolor/1024x1024/apps/horust.png"
    shutil.copyfile("assets/Horust.png", icon_dst)
    icon_dst.chmod(0o644)
    control = (
        f"Package: horust\n"
        f"Version: {version}\n"
        f"Section: graphics\n"
        f"Priority: optional\n"
        f"Architecture: amd64\n"
        f"Maintainer: Horust Contributors <KISHORADEAN@users.noreply.github.com>\n"
        f"Depends: libgl1, libxkbcommon0, libx11-6, libwayland-client0, xdg-desktop-portal, libgcc-s1, libc6 (>= 2.39)\n"
        f"Description: Unofficial desktop manga reader and local MCP server\n"
    )
    control_path = deb_root / "DEBIAN/control"
    control_path.write_text(control, encoding="utf-8")
    control_path.chmod(0o644)
    deb_path = out / "horust-linux-x64.deb"
    run("dpkg-deb", "--build", "--root-owner-group", str(deb_root), str(deb_path))
    write_sha256(deb_path)

    appimagetool = os.environ.get("APPIMAGETOOL") or shutil.which("appimagetool")
    if not appimagetool:
        raise RuntimeError("appimagetool not found (set APPIMAGETOOL or add to PATH)")
    appdir = Path(temp_dir) / "AppDir"
    (appdir / "usr/bin").mkdir(parents=True)
    for program in ("horust", "horust-mcp"):
        target = appdir / "usr/bin" / program
        shutil.copy2(binaries_dir / program, target)
        target.chmod(0o755)
    for doc in ("LICENSE", "NOTICE"):
        shutil.copy2(binaries_dir / doc, appdir / doc)
    app_desktop = appdir / "horust.desktop"
    shutil.copyfile("packaging/linux/horust.desktop", app_desktop)
    app_desktop.chmod(0o644)
    app_icon = appdir / "horust.png"
    shutil.copyfile("assets/Horust.png", app_icon)
    app_icon.chmod(0o644)
    apprun = appdir / "AppRun"
    apprun.write_text(
        '#!/bin/sh\n'
        'HERE="$(dirname "$(readlink -f "$0")")"\n'
        'export PATH="$HERE/usr/bin:$PATH"\n'
        'exec "$HERE/usr/bin/horust" "$@"\n',
        encoding="utf-8",
    )
    apprun.chmod(0o755)
    appimage_path = out / "horust-linux-x64.AppImage"
    cmd = [appimagetool]
    if runtime := os.getenv("APPIMAGE_RUNTIME"):
        cmd.extend(["--runtime-file", runtime])
    run(*cmd, str(appdir), str(appimage_path), env={**os.environ, "ARCH": "x86_64"})
    appimage_path.chmod(0o755)
    write_sha256(appimage_path)


with tempfile.TemporaryDirectory(dir=out) as temp:
    root = Path(temp) / name
    root.mkdir()
    for doc in ["LICENSE", "NOTICE", "README.md", "docs/MCP.md", "docs/DISTRIBUTION.md"]:
        (root / doc).parent.mkdir(exist_ok=True)
        shutil.copyfile(doc, root / doc)
    binaries = root
    if mac:
        app = root / "Horust.app"
        contents = app / "Contents"
        binaries = contents / "MacOS"
        binaries.mkdir(parents=True)
        resources = contents / "Resources"
        resources.mkdir()
        shutil.copyfile("assets/Horust.icns", resources / "Horust.icns")
        info = dict(CFBundleIdentifier="community.horust.desktop",
                    CFBundleName="Horust", CFBundleDisplayName="Horust",
                    CFBundleExecutable="horust", CFBundleIconFile="Horust",
                    CFBundlePackageType="APPL", CFBundleShortVersionString=version,
                    CFBundleVersion=version, NSHighResolutionCapable=True,
                    LSMinimumSystemVersion="11.0",
                    LSApplicationCategoryType="public.app-category.books")
        (contents / "Info.plist").write_bytes(plistlib.dumps(info))
    for program in ["horust", "horust-mcp"]:
        source = args.binaries / (program + suffix)
        target = binaries / source.name
        if mac and args.intel:
            run("lipo", "-create", source, args.intel / source.name, "-output", target)
            arches = subprocess.check_output(["lipo", "-archs", target], text=True).split()
            if set(arches) != {"arm64", "x86_64"}:
                raise RuntimeError(f"Missing slice in {target}: {arches}")
        else:
            shutil.copy2(source, target)
        target.chmod(0o755)
    if mac:
        run("codesign", "--force", "--sign", "-", binaries / "horust-mcp")
        run("codesign", "--force", "--sign", "-", app)
        run("codesign", "--verify", "--deep", "--strict", "--verbose=2", app)
        # Also keep a launchable copy outside the distributable archive.
        shutil.copytree(app, out / app.name, dirs_exist_ok=True, copy_function=replace_signed_file)
    if linux:
        with tarfile.open(package, "w:gz") as archive:
            archive.add(root, arcname=name)
    else:
        with zipfile.ZipFile(package, "w", zipfile.ZIP_DEFLATED) as archive:
            for f in sorted(root.rglob("*")):
                if f.is_file():
                    archive.write(f, f.relative_to(temp))
        with zipfile.ZipFile(package) as archive:
            if archive.testzip() is not None:
                raise RuntimeError("Package ZIP validation failed")

    write_sha256(package)
    # Standalone server archives use the same signed or cross-built executable.
    targets = [("arm64", "arm64"), ("x86_64", "x86_64")] if mac and args.intel else [(arch, arch)]
    for label, cpu in targets:
        cli = Path(temp) / f"horust-mcp-{args.platform}-{label}"
        cli.mkdir()
        binary = cli / ("horust-mcp" + suffix)
        if mac and args.intel:
            run("lipo", "-thin", cpu, binaries / "horust-mcp", "-output", binary)
            run("codesign", "--force", "--sign", "-", binary)
            run("codesign", "--verify", "--strict", binary)
        else:
            shutil.copy2(binaries / binary.name, binary)
        binary.chmod(0o755)
        for doc in ("LICENSE", "NOTICE", "docs/MCP.md"):
            shutil.copy2(doc, cli / Path(doc).name)
        archive = out / (cli.name + (".zip" if not linux else ".tar.gz"))
        if linux:
            with tarfile.open(archive, "w:gz") as tar:
                tar.add(cli, arcname=cli.name)
        else:
            with zipfile.ZipFile(archive, "w", zipfile.ZIP_DEFLATED) as zipped:
                for f in sorted(cli.iterdir()):
                    zipped.write(f, f.relative_to(temp))
        write_sha256(archive)

    if args.installer:
        if mac:
            build_macos_dmg(app, temp)
        elif linux:
            build_linux_installers(binaries, temp)
        else:
            build_windows_installer(root)
