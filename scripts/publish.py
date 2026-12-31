"""Publish one verified metadata tree with a single fast-forward ref update."""
import argparse
import base64
import json
import subprocess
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


def check_release(tag, assets):
    release = api("repos/KISHORADEAN/Horust/releases/latest")
    if release["tag_name"] != tag or release["draft"] or release["prerelease"]:
        raise ValueError("Only the current published stable release can be distributed")
    remote = {item["name"]: item["digest"] for item in release["assets"]}
    for name in ASSETS:
        if remote.get(name) != "sha256:" + digest(assets / name):
            raise ValueError(f"Published asset digest mismatch: {name}")


def publish(target, tag, folder):
    repo = "repos/KISHORADEAN/" + REPOS[target]
    branch = "gh-pages" if target == "apt" else "main"
    head = api(f"{repo}/git/ref/heads/{branch}")["object"]["sha"]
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
    })
    api(f"{repo}/git/refs/heads/{branch}", "PATCH", {"sha": commit["sha"], "force": False})
    print(f"Published {target} metadata for {tag} at {commit['sha']}")


if __name__ == "__main__":
    parser = argparse.ArgumentParser()
    parser.add_argument("target", choices=[*REPOS, "check"])
    parser.add_argument("tag")
    parser.add_argument("--assets", type=Path, default=Path("release-assets"))
    parser.add_argument("--metadata", type=Path, default=Path("metadata"))
    args = parser.parse_args()
    version(args.tag)
    check_release(args.tag, args.assets)
    if args.target != "check":
        publish(args.target, args.tag, args.metadata / args.target)
