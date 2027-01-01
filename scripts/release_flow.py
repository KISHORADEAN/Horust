"""Prepare, publish, and clean up a draft GitHub release without guessing state.

The release job is idempotent: an existing matching draft is reused, a matching
published release is verified and left alone, and a draft created by a failed
run is cleaned up only when this run created it. A pre-existing draft that does
not validate is never modified; a published release is never overwritten.
"""
import argparse
import json
import subprocess
import sys
import tempfile
from pathlib import Path

import publish as publish_api
import release

MARKER = Path(".release-flow-created")


def _run(*args, check=True):
    return subprocess.run(args, check=check, stdout=subprocess.PIPE, stderr=subprocess.PIPE)


def api(path):
    result = _run("gh", "api", path)
    return json.loads(result.stdout)


def release_json(tag):
    try:
        return api(f"repos/KISHORADEAN/Horust/releases/tags/{tag}")
    except subprocess.CalledProcessError as exc:
        # `gh api` exits nonzero for a missing release; a real API error is
        # indistinguishable here, so treat a missing tag as "create".
        if b"Not Found" in exc.stderr or b"HTTP 404" in exc.stderr:
            return None
        raise


def _download(tag, directory):
    directory.mkdir(parents=True, exist_ok=True)
    _run("gh", "release", "download", tag, "--dir", str(directory))
    return directory


def _validate(tag, assets, metadata):
    release.validate(assets, metadata, tag)


def _check(tag, assets):
    publish_api.check_release(tag, assets)


def prepare(tag, assets=Path("release-assets"), metadata=Path("metadata")):
    """Return 'created', 'draft', or 'published' and leave a valid release ready."""
    current = release_json(tag)
    if current is None:
        _run("gh", "release", "create", tag, *[str(p) for p in Path(assets).glob("*")],
             "--verify-tag", "--draft", "--generate-notes")
        MARKER.write_text(tag + "\n", encoding="utf-8")
        tmp = Path(tempfile.mkdtemp(prefix="horust-draft-"))
        try:
            _download(tag, tmp)
            _validate(tag, tmp, metadata)
        except Exception:
            # Remove only the draft this run created. The marker is written
            # after a successful create, so a create failure must never
            # delete a pre-existing draft.
            existing = release_json(tag) if MARKER.exists() else None
            if existing is not None and existing.get("draft"):
                _run("gh", "release", "delete", tag, "--yes")
            MARKER.unlink(missing_ok=True)
            raise
        print(f"Created draft {tag} and validated its downloaded bytes")
        return "created"

    if current.get("draft"):
        tmp = Path(tempfile.mkdtemp(prefix="horust-draft-"))
        _download(tag, tmp)
        _validate(tag, tmp, metadata)
        print(f"Reused existing draft {tag}; downloaded bytes validate")
        return "draft"

    # Published: verify the public release and the local metadata against the
    # artifacts. Do not overwrite or "fix" a published release from a rerun.
    _validate(assets, metadata, tag)
    _check(tag, assets)
    print(f"Published release {tag} already matches the artifacts; no action")
    return "published"


def publish(tag, assets=Path("release-assets"), metadata=Path("metadata")):
    """Publish the draft (or verify a published release) and re-check public bytes."""
    current = release_json(tag)
    if current is None:
        raise ValueError(f"Release {tag} does not exist; run prepare first")
    if not current.get("draft"):
        _validate(assets, metadata, tag)
        _check(tag, assets)
        print(f"Published release {tag} verified; no action")
        return "published"

    _run("gh", "release", "edit", tag, "--draft=false", "--latest")
    current = release_json(tag)
    if current.get("draft"):
        raise ValueError(f"Release {tag} is still a draft after publish")
    # Re-download the public release and validate the bytes, not just the API
    # digests, so a partial/mutated public asset set cannot pass silently.
    tmp = Path(tempfile.mkdtemp(prefix="horust-public-"))
    _download(tag, tmp)
    _validate(tag, tmp, metadata)
    _check(tag, assets)
    print(f"Published {tag} and verified public release bytes")
    return "published"


def cleanup(tag):
    """Delete a draft only when this run created it; never delete a public release."""
    if not MARKER.exists():
        print("No draft-created marker; leaving the release untouched")
        return "no-marker"
    current = release_json(tag)
    if current is None:
        MARKER.unlink(missing_ok=True)
        print("Release is gone; marker cleared")
        return "gone"
    if current.get("draft"):
        _run("gh", "release", "delete", tag, "--yes")
        MARKER.unlink(missing_ok=True)
        print(f"Deleted draft {tag} created by this run")
        return "deleted"
    MARKER.unlink(missing_ok=True)
    print(f"Release {tag} is published; leaving it untouched")
    return "published"


def main(argv=None):
    parser = argparse.ArgumentParser()
    parser.add_argument("command", choices=("prepare", "publish", "cleanup"))
    parser.add_argument("tag")
    parser.add_argument("--assets", type=Path, default=Path("release-assets"))
    parser.add_argument("--metadata", type=Path, default=Path("metadata"))
    args = parser.parse_args(argv)
    if args.command == "prepare":
        result = prepare(args.tag, args.assets, args.metadata)
    elif args.command == "publish":
        result = publish(args.tag, args.assets, args.metadata)
    else:
        result = cleanup(args.tag)
    print(f"release-flow: {args.command} {args.tag} -> {result}")
    return 0


if __name__ == "__main__":
    sys.exit(main())