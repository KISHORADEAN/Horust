"""Run only on disposable Windows CI. Exercise Inno install, reinstall and removal."""
import os
import subprocess
import tempfile
import time
import winreg
from pathlib import Path

from check_package import check_mcp, require, VERSION


def user_path():
    with winreg.OpenKey(winreg.HKEY_CURRENT_USER, "Environment") as key:
        try:
            return winreg.QueryValueEx(key, "Path")[0].split(";")
        except FileNotFoundError:
            return []


def added_path():
    try:
        key_path = chr(92).join(["Software", "Horust", "Installer"])
        with winreg.OpenKey(winreg.HKEY_CURRENT_USER, key_path) as key:
            return winreg.QueryValueEx(key, "AddedPath")[0]
    except OSError:
        return None



def main():
    local = Path(os.environ["LOCALAPPDATA"])
    profile = local / "Horust"
    install = local / "Programs/Horust"
    require(not profile.exists() and not install.exists(), "Only run this on a clean Windows runner")
    profile.mkdir()
    for name in ("settings.json", "library.db"):
        (profile / name).write_bytes(b"preserve")
    setup = Path("dist/Horust-windows-x64-setup.exe").resolve()
    flags = ["/VERYSILENT", "/SUPPRESSMSGBOXES", "/NORESTART"]
    # Exercise an upgrade from a lower version of the same installer.
    compiler = Path(os.environ["ProgramFiles(x86)"]) / "Inno Setup 6/ISCC.exe"
    with tempfile.TemporaryDirectory() as temp:
        import zipfile
        with zipfile.ZipFile("dist/Horust-windows-x64-portable.zip") as archive:
            archive.extractall(temp)
        source = Path(temp) / f"Horust-{VERSION}-windows-x64"
        subprocess.run([compiler, "/DAppVersion=0.0.0", f"/DSourceDir={source}", f"/O{temp}",
                        Path("packaging/windows/horust.iss").resolve()], check=True)
        older = Path(temp) / setup.name
        subprocess.run([older, *flags, "/TASKS=addtopath,desktopicon"], check=True, timeout=120)
    for _ in range(2):
        subprocess.run([setup, *flags, "/TASKS=addtopath,desktopicon"], check=True, timeout=120)
        require((install / "horust.exe").is_file(), "Missing desktop executable")
        require(user_path().count(str(install)) == 1, "Incorrect PATH after install or upgrade")
        with tempfile.TemporaryDirectory() as temp:
            check_mcp(install / "horust-mcp.exe", Path(temp) / "library")
        for name in ("settings.json", "library.db"):
            require((profile / name).read_bytes() == b"preserve", "Installer changed profile")
    shortcut = Path(os.environ["APPDATA"]) / "Microsoft/Windows/Start Menu/Programs/Horust/Horust.lnk"
    require(shortcut.is_file(), "Missing Start menu shortcut")
    print(f"AddedPath before uninstall: {added_path()!r}")
    print(f"User PATH before uninstall: {user_path()!r}")
    subprocess.run([install / "unins000.exe", *flags], check=True, timeout=120)
    for _ in range(60):
        if not (install / "unins000.exe").exists():
            break
        time.sleep(0.5)
    require(not (install / "horust.exe").exists() and not shortcut.exists(), "Uninstall incomplete")
    print(f"AddedPath after uninstall: {added_path()!r}")
    print(f"User PATH after uninstall: {user_path()!r}")
    require(str(install) not in user_path(), "Uninstall left a PATH entry")
    for name in ("settings.json", "library.db"):
        require((profile / name).read_bytes() == b"preserve", "Uninstaller changed profile")
    print(f"Windows {VERSION} installation, reinstall and removal passed")


if __name__ == "__main__":
    main()