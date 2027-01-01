"""Publish one verified metadata tree with a single fast-forward ref update."""
import argparse
import base64
import hashlib
import json
import os
import subprocess
import tempfile
import time
from pathlib import Path

import apt_repo
from release import version, digest, ASSETS

REPOS = {"tap": "homebrew-tap", "scoop": "scoop-bucket", "apt": "horust-apt"}


def api(path, method="GET", body=None):
    cmd = ["gh", "api", "--method", method, path]
    if body is not None:
        cmd.extend(["--input", "-"])
    result = subprocess.run(cmd, input=json.dumps(body).encode() if body is not None else None,
                            stdout=subprocess.PIPE, check=True)
    return json.loads(result.stdout)


def _expected_release_assets():
    return set(ASSETS) | {name + ".sha256" for name in ASSETS} | {"SHA256SUMS.txt"}


def _fetch_release(tag):
    return api(f"repos/KISHORADEAN/Horust/releases/tags/{tag}")


def _assert_release_matches(release, assets, tag):
    if release.get("tag_name") != tag or release.get("draft") or release.get("prerelease"):
        raise ValueError("Only the current published stable release can be distributed")
    remote = {item["name"]: item["digest"] for item in release["assets"]}
    expected = _expected_release_assets()
    missing = expected - set(remote)
    extra = set(remote) - expected
    if missing or extra:
        raise ValueError(
            f"Published asset set mismatch for {tag}: "
            f"missing={sorted(missing)} extra={sorted(extra)}"
        )
    for name in ASSETS:
        if remote.get(name) != "sha256:" + digest(assets / name):
            raise ValueError(f"Published asset digest mismatch: {name}")


def check_release(tag, assets):
    _assert_release_matches(_fetch_release(tag), assets, tag)


def verify_release(tag, assets):
    _assert_release_matches(_fetch_release(tag), assets, tag)
    print(f"OK release {tag}")


def _ref(repo, branch):
    return api(f"{repo}/git/ref/heads/{branch}")["object"]["sha"]


def _verify_ref(repo, branch, expected):
    current = _ref(repo, branch)
    if current != expected:
        raise ValueError(f"Ref update not verified for {branch}: expected {expected}, got {current}")


def _tree(repo, branch):
    tree = api(f"{repo}/git/trees/{branch}?recursive=1")
    if tree.get("truncated"):
        raise ValueError("Repository tree is too large to verify safely")
    return {item["path"]: item for item in tree["tree"] if item["type"] == "blob"}


def _blob(repo, sha):
    import base64
    return base64.b64decode(api(f"{repo}/git/blobs/{sha}")["content"])


def _local_tree(root):
    return {
        path.relative_to(root).as_posix(): path
        for path in Path(root).rglob("*")
        if path.is_file() and not path.is_symlink()
    }


def _apt_blob(repo, entries, path):
    if path not in entries:
        raise ValueError(f"APT repository is missing {path}")
    return _blob(repo, entries[path]["sha"])


def _assert_publish_allowed(target, folder):
    folder = Path(folder)
    if target == "apt":
        for name in (apt_repo.MANIFEST, apt_repo.MANIFEST_SIG):
            if not (folder / name).exists():
                raise ValueError(f"APT metadata requires the signed {name}")
        for path in folder.rglob("*"):
            if path.is_symlink():
                raise ValueError(f"Symlink in APT metadata: {path.relative_to(folder).as_posix()}")
            if not path.is_file():
                continue
            relative = path.relative_to(folder).as_posix()
            if relative.startswith(("dists/", "pool/")) or relative in apt_repo.ALLOWED_APT_ROOT:
                continue
            raise ValueError(f"Unexpected APT metadata entry: {relative}")
    else:
        expected = "Casks/horust.rb" if target == "tap" else "bucket/horust.json"
        for path in folder.rglob("*"):
            if path.is_symlink():
                raise ValueError(f"Symlink in {target} metadata: {path.relative_to(folder).as_posix()}")
            if not path.is_file():
                continue
            relative = path.relative_to(folder).as_posix()
            if relative != expected:
                raise ValueError(f"Unexpected {target} metadata entry: {relative}")


def _assert_tree_matches(target, repo, entries, metadata):
    local = _local_tree(metadata / target)
    remote = {path: item["sha"] for path, item in entries.items() if item["type"] == "blob"}
    if set(local) != set(remote):
        missing = sorted(set(local) - set(remote))
        extra = sorted(set(remote) - set(local))
        raise ValueError(f"{target} repository tree mismatch: missing={missing} extra={extra}")
    for relative, path in local.items():
        if _blob(repo, remote[relative]) != path.read_bytes():
            raise ValueError(f"{target} metadata mismatch: {relative}")


def _check_fingerprint(ring, fingerprint):
    keys = subprocess.run(
        ["gpg", "--batch", "--with-colons", "--show-keys", str(ring)],
        check=True, stdout=subprocess.PIPE,
    ).stdout.decode()
    fingerprints = {line.split(":")[9] for line in keys.splitlines() if line.startswith("fpr:")}
    if fingerprint not in fingerprints:
        raise ValueError(f"APT repository is not signed by the expected fingerprint {fingerprint}")


def _verify_apt_manifest(repo, entries, fingerprint, work):
    manifest = work / apt_repo.MANIFEST
    signature = work / apt_repo.MANIFEST_SIG
    public = work / "Horust.gpg"
    for name, destination in ((apt_repo.MANIFEST, manifest), (apt_repo.MANIFEST_SIG, signature), ("Horust.gpg", public)):
        if name not in entries:
            raise ValueError(f"APT repository is missing {name}")
        destination.write_bytes(_apt_blob(repo, entries, name))
    ring = work / "manifest-pub.gpg"
    ring.write_bytes(subprocess.run(
        ["gpg", "--batch", "--dearmor"], input=public.read_bytes(), check=True, stdout=subprocess.PIPE,
    ).stdout)
    try:
        subprocess.run(["gpgv", "--keyring", str(ring), str(signature), str(manifest)], check=True)
    except subprocess.CalledProcessError as exc:
        raise ValueError("APT manifest signature verification failed") from exc
    _check_fingerprint(ring, fingerprint)
    root = work / "root"
    (root / "pool").mkdir(parents=True, exist_ok=True)
    for relative, expected in apt_repo._parse_manifest(manifest).items():
        destination = root / relative
        destination.parent.mkdir(parents=True, exist_ok=True)
        destination.write_bytes(_apt_blob(repo, entries, relative))
        if hashlib.sha256(destination.read_bytes()).hexdigest() != expected:
            raise ValueError(f"APT pool file does not match the signed manifest: {relative}")
    apt_repo._verify_manifest_entries(root, manifest)


def _verify_apt_release_signature(repo, entries, fingerprint, work):
    public = work / "Horust.gpg"
    public.write_bytes(_apt_blob(repo, entries, "Horust.gpg"))
    ring = work / "release-pub.gpg"
    ring.write_bytes(subprocess.run(
        ["gpg", "--batch", "--dearmor"], input=public.read_bytes(), check=True, stdout=subprocess.PIPE,
    ).stdout)
    for signed, clear in (("dists/stable/InRelease", None), ("dists/stable/Release.gpg", "dists/stable/Release")):
        if signed not in entries or (clear is not None and clear not in entries):
            raise ValueError(f"APT repository is missing {signed}")
        signed_path = work / "signed.gpg"
        signed_path.write_bytes(_apt_blob(repo, entries, signed))
        if clear is None:
            try:
                subprocess.run(["gpgv", "--keyring", str(ring), str(signed_path)], check=True)
            except subprocess.CalledProcessError as exc:
                raise ValueError("APT InRelease signature verification failed") from exc
        else:
            clear_path = work / "clear"
            clear_path.write_bytes(_apt_blob(repo, entries, clear))
            try:
                subprocess.run(["gpgv", "--keyring", str(ring), str(signed_path), str(clear_path)], check=True)
            except subprocess.CalledProcessError as exc:
                raise ValueError("APT Release.gpg signature verification failed") from exc
    _check_fingerprint(ring, fingerprint)


def verify_target(target, tag, metadata, assets):
    v = version(tag)
    repo = "repos/KISHORADEAN/" + REPOS[target]
    branch = "gh-pages" if target == "apt" else "main"
    entries = _tree(repo, branch)
    if target == "apt":
        required = [
            "dists/stable/main/binary-amd64/Packages",
            "dists/stable/InRelease",
            "dists/stable/Release",
            f"pool/main/h/horust/horust_{v}_amd64.deb",
        ]
        for path in required:
            if path not in entries:
                raise ValueError(f"APT repository is missing {path}")
        packages = _blob(repo, entries["dists/stable/main/binary-amd64/Packages"]["sha"]).decode()
        expected = digest(assets / "horust-linux-x64.deb")
        found = False
        for stanza in packages.split("\n\n"):
            fields = {}
            for line in stanza.splitlines():
                if ": " in line:
                    key, value = line.split(": ", 1)
                    fields[key] = value
            if (fields.get("Package") == "horust" and fields.get("Version") == v
                    and fields.get("SHA256", "").lower() == expected):
                found = True
        if not found:
            raise ValueError("APT index does not contain the new package/digest")
        fingerprint = os.environ.get("APT_FINGERPRINT", "")
        if not fingerprint:
            raise ValueError("APT_FINGERPRINT is required for APT verification")
        deb_blob = _apt_blob(repo, entries, required[3])
        if hashlib.sha256(deb_blob).hexdigest() != expected:
            raise ValueError("APT pool .deb does not match the release asset")
        with tempfile.TemporaryDirectory(prefix="horust-verify-") as tmp:
            work = Path(tmp)
            _verify_apt_manifest(repo, entries, fingerprint, work)
            _verify_apt_release_signature(repo, entries, fingerprint, work)
    else:
        relative = "Casks/horust.rb" if target == "tap" else "bucket/horust.json"
        local = metadata / ("tap/Casks/horust.rb" if target == "tap" else "scoop/bucket/horust.json")
        if relative not in entries:
            raise ValueError(f"{target} repository is missing {relative}")
        if _blob(repo, entries[relative]["sha"]) != local.read_bytes():
            raise ValueError(f"{target} metadata does not match the generated metadata")
    _assert_tree_matches(target, repo, entries, metadata)
    print(f"OK {target} {tag}")


def verify_all(tag, metadata, assets):
    verify_release(tag, assets)
    for target in REPOS:
        verify_target(target, tag, metadata, assets)


def publish(target, tag, folder):
    repo = "repos/KISHORADEAN/" + REPOS[target]
    branch = "gh-pages" if target == "apt" else "main"
    _assert_publish_allowed(target, folder)
    last_error = None
    for attempt in range(3):
        head = _ref(repo, branch)
        base = api(f"{repo}/git/commits/{head}")["tree"]["sha"]
        tree = []
        files = [p for p in folder.rglob("*") if p.is_file()]
        if not files:
            raise ValueError("Empty publication")
        for p in sorted(files):
            if p.is_symlink() or p.name.endswith((".key", ".pem", ".asc")):
                raise ValueError("Unexpected metadata entry")
            blob = api(f"{repo}/git/blobs", "POST", {
                "content": base64.b64encode(p.read_bytes()).decode("ascii"), "encoding": "base64"
            })
            tree.append({"path": p.relative_to(folder).as_posix(), "mode": "100644",
                         "type": "blob", "sha": blob["sha"]})
        payload = {"tree": tree}
        if target != "apt":
            payload["base_tree"] = base
        else:
            # Keep earlier immutable packages available to clients with cached indexes.
            previous = api(f"{repo}/git/trees/{base}?recursive=1")
            if previous.get("truncated"):
                raise ValueError("APT tree is too large for safe publication")
            for item in previous["tree"]:
                if item["type"] == "blob" and item["path"].startswith("pool/") and not any(
                        entry["path"] == item["path"] for entry in tree):
                    tree.append({k: item[k] for k in ("path", "mode", "type", "sha")})
        new_tree = api(f"{repo}/git/trees", "POST", payload)["sha"]
        if new_tree == base:
            print(f"{target} already up to date")
            return
        commit = api(f"{repo}/git/commits", "POST", {
            "tree": new_tree, "parents": [head], "message": f"Publish Horust {tag}"
        })["sha"]
        try:
            api(f"{repo}/git/refs/heads/{branch}", "PATCH", {"sha": commit, "force": False})
            _verify_ref(repo, branch, commit)
            print(f"Published {target} metadata for {tag} at {commit}")
            return
        except subprocess.CalledProcessError as exc:
            last_error = exc
            # A rejected PATCH may be a concurrent move. If the ref already
            # contains our commit, treat it as success; otherwise retry the
            # whole fast-forward from the current head (max 3 attempts).
            if _ref(repo, branch) == commit:
                print(f"Published {target} metadata for {tag} at {commit}")
                return
            if attempt == 2:
                raise
            time.sleep(0.5 * (attempt + 1))
    raise last_error


if __name__ == "__main__":
    parser = argparse.ArgumentParser()
    parser.add_argument("target", choices=[*REPOS, "check", "verify"])
    parser.add_argument("tag")
    parser.add_argument("--assets", type=Path, default=Path("release-assets"))
    parser.add_argument("--metadata", type=Path, default=Path("metadata"))
    args = parser.parse_args()
    if args.target == "verify":
        verify_all(args.tag, args.metadata, args.assets)
    else:
        version(args.tag)
        check_release(args.tag, args.assets)
        if args.target != "check":
            publish(args.target, args.tag, args.metadata / args.target)
