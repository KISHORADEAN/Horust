"""Build an amd64 APT repository in a fresh folder. Signing keys stay in GNUPGHOME."""
import argparse
import gzip
import hashlib
import os
import re
import shutil
import subprocess
import tempfile
from pathlib import Path

from release import version, verify_sha256


def call(*args, cwd=None, data=None):
    return subprocess.run(args, input=data, cwd=cwd, stdout=subprocess.PIPE, check=True).stdout


MANIFEST = "pool-manifest.sha256"
MANIFEST_SIG = MANIFEST + ".asc"
ALLOWED_APT_ROOT = {"Horust.gpg", MANIFEST, MANIFEST_SIG, ".nojekyll", "index.html"}


def _pool_entries(root):
    return {
        path.relative_to(root).as_posix(): hashlib.sha256(path.read_bytes()).hexdigest()
        for path in (root / "pool").rglob("*")
        if path.is_file() and not path.is_symlink()
    }


def _write_manifest(root):
    lines = [
        f"{digest}  {relative}\n"
        for relative, digest in sorted(_pool_entries(root).items())
    ]
    path = root / MANIFEST
    path.write_text("".join(lines), encoding="utf-8", newline="\n")
    return path


def _parse_manifest(path):
    entries = {}
    for lineno, line in enumerate(path.read_text(encoding="utf-8").splitlines(), 1):
        if not line.strip():
            continue
        parts = line.split("  ", 1)
        if len(parts) != 2 or not re.fullmatch("[0-9a-f]{64}", parts[0]):
            raise ValueError(f"Invalid APT manifest line {lineno}")
        entries[parts[1]] = parts[0]
    return entries


def _verify_manifest_entries(root, manifest_path):
    expected = _parse_manifest(manifest_path)
    actual = _pool_entries(root)
    if expected != actual:
        missing = sorted(set(expected) - set(actual))
        extra = sorted(set(actual) - set(expected))
        changed = sorted(path for path in set(expected) & set(actual) if expected[path] != actual[path])
        raise ValueError(
            "APT pool manifest mismatch: "
            f"missing={missing} extra={extra} changed={changed}"
        )


def _verify_manifest_signature(root, fingerprint):
    manifest = root / MANIFEST
    signature = root / MANIFEST_SIG
    public = root / "Horust.gpg"
    for path in (manifest, signature, public):
        if not path.exists():
            raise ValueError(
                f"APT seed is missing {path.name}; bootstrap the repository with a "
                "signed pool manifest before the first live publish"
            )
    ring = Path(tempfile.mkdtemp(prefix="horust-apt-")) / "pub.gpg"
    try:
        ring.write_bytes(call("gpg", "--batch", "--dearmor", data=public.read_bytes()))
        try:
            call("gpgv", "--keyring", str(ring), str(signature), str(manifest))
        except subprocess.CalledProcessError as exc:
            raise ValueError(f"APT manifest signature verification failed: {exc}") from exc
        keys = call("gpg", "--batch", "--with-colons", "--show-keys", str(ring)).decode()
        fingerprints = {line.split(":")[9] for line in keys.splitlines() if line.startswith("fpr:")}
        if fingerprint not in fingerprints:
            raise ValueError(f"APT manifest is not signed by the expected fingerprint {fingerprint}")
    finally:
        shutil.rmtree(ring.parent, ignore_errors=True)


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
        _verify_manifest_signature(seed, fingerprint)
        _verify_manifest_entries(seed, seed / MANIFEST)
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
    (destination / MANIFEST).write_text(
        "".join(f"{digest}  {relative}\n" for relative, digest in sorted(_pool_entries(destination).items())),
        encoding="utf-8",
        newline="\n",
    )
    call("gpg", "--batch", "--yes", "--armor", "--detach-sign",
         "--output", str(destination / MANIFEST_SIG), str(destination / MANIFEST))
    call("gpgv", "--keyring", ring, str(destination / MANIFEST_SIG), str(destination / MANIFEST))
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
