"""Package existing release builds. Run from the project root with Python 3.11+."""
import argparse
import hashlib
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
args = parser.parse_args()
version = tomllib.loads(Path("Cargo.toml").read_text(encoding="utf-8"))["package"]["version"]
mac = args.platform == "macos"
linux = args.platform == "linux"
suffix = ".exe" if args.platform == "windows" else ""
arch = "universal" if mac and args.intel else ("arm64" if mac else "x64")
name = f"MihonDesktop-{version}-{args.platform}-{arch}"
out = Path("dist")
out.mkdir(exist_ok=True)
package = out / (name + (".tar.gz" if linux else ".zip"))


def run(*cmd):
    subprocess.run(cmd, check=True)


def replace_signed_file(source, target):
    # Overwriting a signed executable in place can leave macOS using the previous
    # signature for that inode. Publish each file with a fresh identity.
    with tempfile.TemporaryDirectory(dir=Path(target).parent) as stage:
        staged = Path(stage) / Path(target).name
        shutil.copy2(source, staged)
        staged.replace(target)
    return target


with tempfile.TemporaryDirectory(dir=out) as temp:
    root = Path(temp) / name
    root.mkdir()
    for doc in ["LICENSE", "NOTICE", "README.md", "docs/MCP.md"]:
        (root / doc).parent.mkdir(exist_ok=True)
        shutil.copyfile(doc, root / doc)
    binaries = root
    if mac:
        app = root / "Mihon Desktop.app"
        contents = app / "Contents"
        binaries = contents / "MacOS"
        binaries.mkdir(parents=True)
        resources = contents / "Resources"
        resources.mkdir()
        shutil.copyfile("assets/Mihon.icns", resources / "Mihon.icns")
        info = dict(CFBundleIdentifier="community.mihon.desktop",
                    CFBundleName="Mihon Desktop", CFBundleDisplayName="Mihon Desktop",
                    CFBundleExecutable="mihon-desktop", CFBundleIconFile="Mihon",
                    CFBundlePackageType="APPL", CFBundleShortVersionString=version,
                    CFBundleVersion=version, NSHighResolutionCapable=True,
                    LSMinimumSystemVersion="11.0",
                    LSApplicationCategoryType="public.app-category.books")
        (contents / "Info.plist").write_bytes(plistlib.dumps(info))
    for program in ["mihon-desktop", "mihon-mcp"]:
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
        run("codesign", "--force", "--sign", "-", binaries / "mihon-mcp")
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

digest = hashlib.sha256(package.read_bytes()).hexdigest()
Path(str(package) + ".sha256").write_text(f"{digest}  {package.name}\n", encoding="ascii")
print(package, digest)
