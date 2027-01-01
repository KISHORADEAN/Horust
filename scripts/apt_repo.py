"""Build an amd64 APT repository in a fresh folder. Signing keys stay in GNUPGHOME."""
import argparse
import gzip
import hashlib
import os
import re
import shutil
import subprocess
from pathlib import Path

from release import version, verify_sha256


def call(*args, cwd=None, data=None):
    return subprocess.run(args, input=data, cwd=cwd, stdout=subprocess.PIPE, check=True).stdout


def _copy_seed_pool(source, destination):
    """Copy a seed pool without following symlinks or publishing non-regular files."""
    source = Path(source)
    destination = Path(destination)
    if source.is_symlink():
        raise ValueError(f"APT seed pool is a symlink: {source}")
    destination.mkdir(parents=True, exist_ok=True)
    for root, dirs, files in os.walk(source, followlinks=False):
        root_path = Path(root)
        for name in list(dirs):
            candidate = root_path / name
            if candidate.is_symlink():
                raise ValueError(f"Symlink in APT seed pool: {candidate}")
        for name in files:
            candidate = root_path / name
            if candidate.is_symlink():
                raise ValueError(f"Symlink in APT seed pool: {candidate}")
            if not candidate.is_file():
                raise ValueError(f"Non-regular file in APT seed pool: {candidate}")
        target = destination / root_path.relative_to(source)
        target.mkdir(parents=True, exist_ok=True)
        for name in files:
            shutil.copy2(root_path / name, target / name)


def build(package, destination, tag, fingerprint, seed=None):
    v = version(tag)
    verify_sha256(package)
    if not re.fullmatch("[A-F0-9]{40}", fingerprint):
        raise ValueError("Use the full uppercase APT public key fingerprint")
    if not os.environ.get("GNUPGHOME"):
        raise ValueError("Use a dedicated GNUPGHOME")
    package = package.resolve()
    metadata = call("dpkg-deb", "-f", package, "Package", "Version", "Architecture").decode()
    if set(metadata.splitlines()) != {"Package: horust", f"Version: {v}", "Architecture: amd64"}:
        raise ValueError("Unexpected Debian package identity")
    if destination.exists():
        raise ValueError(f"Destination already exists: {destination}")
    destination = destination.resolve()
    destination.mkdir(parents=True)
    if seed is None:
        pool = destination / "pool/main/h/horust"
        pool.mkdir(parents=True)
        shutil.copyfile(package, pool / f"horust_{v}_amd64.deb")
    else:
        seed = seed.resolve()
        if not (seed / "pool").is_dir():
            raise ValueError(f"Seed APT repository has no pool: {seed}")
        # Rebuild the index from the full pool: old versions remain installable.
        _copy_seed_pool(seed / "pool", destination / "pool")
        pool = destination / "pool/main/h/horust"
        existing = pool / f"horust_{v}_amd64.deb"
        new_digest = hashlib.sha256(package.read_bytes()).hexdigest()
        if existing.exists() and hashlib.sha256(existing.read_bytes()).hexdigest() != new_digest:
            raise ValueError(f"{v} is already published with a different digest; refusing to overwrite")
        shutil.copyfile(package, existing)
    dist = destination / "dists/stable"
    index = dist / "main/binary-amd64"
    index.mkdir(parents=True)
    packages = call("apt-ftparchive", "packages", "pool", cwd=destination)
    if hashlib.sha256(package.read_bytes()).hexdigest().encode() not in packages:
        raise ValueError("Packages digest mismatch")
    (index / "Packages").write_bytes(packages)
    (index / "Packages.gz").write_bytes(gzip.compress(packages, mtime=0))
    fields = {"Origin": "Horust", "Label": "Horust", "Suite": "stable", "Codename": "stable",
              "Architectures": "amd64", "Components": "main", "Description": "Horust for Debian and Ubuntu"}
    options = [arg for key, value in fields.items() for arg in ("-o", f"APT::FTPArchive::Release::{key}={value}")]
    release = call("apt-ftparchive", *options, "release", ".", cwd=dist)
    (dist / "Release").write_bytes(release)
    gpg = ["gpg", "--batch", "--no-tty", "--local-user", fingerprint]
    public = call("gpg", "--batch", "--armor", "--export", fingerprint)
    if not public:
        raise ValueError("Signing key unavailable")
    (destination / "Horust.gpg").write_bytes(public)
    key = destination / "Horust.gpg"
    ring = Path(os.environ["GNUPGHOME"]) / "horust-public.gpg"
    ring.write_bytes(call("gpg", "--batch", "--dearmor", data=key.read_bytes()))
    for flag, filename in [("--clearsign", "InRelease"), ("--detach-sign", "Release.gpg")]:
        call(*gpg, "--output", dist / filename, flag, dist / "Release")
        signed = [dist / filename] if flag == "--clearsign" else [dist / filename, dist / "Release"]
        call("gpgv", "--keyring", ring, *signed)
    (destination / ".nojekyll").touch()
    (destination / "index.html").write_text(f"<!doctype html><title>Horust APT</title><p>Horust {v}, amd64</p>")
    print("Signed and verified stable/main amd64 metadata")


if __name__ == "__main__":
    parser = argparse.ArgumentParser()
    parser.add_argument("tag")
    parser.add_argument("package", type=Path)
    parser.add_argument("destination", type=Path)
    parser.add_argument("--fingerprint", required=True)
    parser.add_argument("--seed", type=Path, help="Existing APT repository whose pool should be preserved")
    args = parser.parse_args()
    build(args.package, args.destination, args.tag, args.fingerprint, args.seed)
