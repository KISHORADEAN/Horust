"""Publish one verified metadata tree with a single fast-forward ref update."""
import argparse
import base64
import json
import subprocess
import time
from pathlib import Path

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
    else:
        relative = "Casks/horust.rb" if target == "tap" else "bucket/horust.json"
        local = metadata / ("tap/Casks/horust.rb" if target == "tap" else "scoop/bucket/horust.json")
        if relative not in entries:
            raise ValueError(f"{target} repository is missing {relative}")
        if _blob(repo, entries[relative]["sha"]) != local.read_bytes():
            raise ValueError(f"{target} metadata does not match the generated metadata")
    print(f"OK {target} {tag}")


def verify_all(tag, metadata, assets):
    verify_release(tag, assets)
    for target in REPOS:
        verify_target(target, tag, metadata, assets)


def publish(target, tag, folder):
    repo = "repos/KISHORADEAN/" + REPOS[target]
    branch = "gh-pages" if target == "apt" else "main"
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
