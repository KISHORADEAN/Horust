"""Exercise metadata generation and rejection paths without publishing anything."""
import base64
import hashlib
import json
import os
import subprocess
import tempfile
import unittest
from pathlib import Path
from unittest.mock import patch
from zipfile import ZipFile

import release
import publish
import release_flow
import apt_repo


class ReleaseTests(unittest.TestCase):
    def setUp(self):
        tmp = tempfile.TemporaryDirectory()
        self.addCleanup(tmp.cleanup)
        self.root = Path(tmp.name)
        self.assets = self.root / "assets"
        self.assets.mkdir()
        self.meta = self.root / "metadata"
        self.tag = "v" + release.tomllib.loads((release.ROOT / "Cargo.toml").read_text())["package"]["version"]
        for name in release.ASSETS:
            path = self.assets / name
            if name == release.PORTABLE:
                with ZipFile(path, "w") as archive:
                    for exe in ("horust.exe", "horust-mcp.exe"):
                        archive.writestr(f"Horust-{self.tag[1:]}-windows-x64/{exe}", b"fixture")
            else:
                path.write_bytes(name.encode())
            (self.assets / (name + ".sha256")).write_text(f"{release.digest(path)}  {name}\n")

    def test_manifest_identity(self):
        with patch.object(release, "check"):
            release.generate(self.assets, self.meta, self.tag)
        release.validate(self.assets, self.meta, self.tag)
        scoop = self.meta / "scoop/bucket/horust.json"
        data = json.loads(scoop.read_text())
        data["version"] = "999.0.0"
        scoop.write_text(json.dumps(data))
        with self.assertRaises(ValueError):
            release.validate(self.assets, self.meta, self.tag)

    def test_missing_and_tampered_assets(self):
        with self.assertRaises(ValueError):
            release.generate(self.assets, self.meta, "v0.0.0")
        (self.assets / release.DMG).write_bytes(b"corrupt")
        with self.assertRaises(ValueError):
            release.generate(self.assets, self.meta, self.tag)
        (self.assets / release.SETUP).unlink()
        with self.assertRaises(ValueError):
            release.hashes(self.assets)

    def test_draft_or_mismatched_release_cannot_publish(self):
        response = {"tag_name": self.tag, "draft": True, "prerelease": False, "assets": []}
        with patch.object(publish, "api", return_value=response):
            with self.assertRaises(ValueError):
                publish.check_release(self.tag, self.assets)
            response["draft"] = False
            with self.assertRaises(ValueError):
                publish.check_release(self.tag, self.assets)
            names = list(release.ASSETS) + [n + ".sha256" for n in release.ASSETS] + ["SHA256SUMS.txt"]

            def asset(name):
                path = self.assets / name
                digest = release.digest(path) if path.is_file() else "0" * 64
                return {"name": name, "digest": "sha256:" + digest}

            response["assets"] = [asset(n) for n in names]
            publish.check_release(self.tag, self.assets)
            response["assets"].append(asset("trojan.exe"))
            with self.assertRaises(ValueError):
                publish.check_release(self.tag, self.assets)

    def test_single_non_forced_ref_update(self):
        with patch.object(release, "check"):
            release.generate(self.assets, self.meta, self.tag)
        responses = [{"object": {"sha": "old"}}, {"tree": {"sha": "base"}}, {"sha": "blob"},
                     {"sha": "updated"}, {"sha": "commit"}, {}, {"object": {"sha": "commit"}}]
        with patch.object(publish, "api", side_effect=responses) as api:
            publish.publish("tap", self.tag, self.meta / "tap")
            writes = [call for call in api.call_args_list if "PATCH" in call.args]
            self.assertEqual(len(writes), 1)
            self.assertEqual(writes[0].args[2], {"sha": "commit", "force": False})

    def test_publish_retries_rejected_patch_and_verifies_ref(self):
        calls = []

        class FakeApi:
            def __init__(self):
                self.ref = "old"
                self.patch_attempts = 0

            def __call__(self, path, method="GET", body=None):
                calls.append((method, path, body))
                if method == "GET" and path.endswith("/git/ref/heads/main"):
                    return {"object": {"sha": self.ref}}
                if method == "GET" and path.endswith("/git/commits/old"):
                    return {"tree": {"sha": "base"}}
                if method == "POST" and path.endswith("/git/blobs"):
                    return {"sha": "blob"}
                if method == "POST" and path.endswith("/git/trees"):
                    return {"sha": "updated"}
                if method == "POST" and path.endswith("/git/commits"):
                    return {"sha": "commit"}
                if method == "PATCH":
                    self.patch_attempts += 1
                    if self.patch_attempts == 1:
                        raise subprocess.CalledProcessError(
                            1, ["gh", "api"], stderr=b"HTTP 422")
                    self.ref = "commit"
                    return {}
                raise AssertionError((method, path))

        with tempfile.TemporaryDirectory() as tmp:
            folder = Path(tmp) / "tap"
            folder.mkdir()
            (folder / "Casks").mkdir()
            (folder / "Casks/horust.rb").write_text("cask\n")
            fake = FakeApi()
            with patch.object(publish, "api", side_effect=fake):
                publish.publish("tap", self.tag, folder)
        self.assertEqual(fake.patch_attempts, 2)
        self.assertEqual(fake.ref, "commit")
        self.assertEqual(sum(1 for call in calls if call[0] == "PATCH"), 2)

    def test_check_build_info(self):
        self.meta.mkdir(parents=True, exist_ok=True)
        info = self.meta / "build-info.json"
        info.write_text(json.dumps({"commit": "abc", "tag": self.tag}) + "\n")
        release.check_build_info(info, "abc", self.tag)
        with self.assertRaises(ValueError):
            release.check_build_info(info, "def", self.tag)
        with self.assertRaises(ValueError):
            release.check_build_info(info, "abc", "v0.3.0")

    def test_generate_prunes_stale_winget_versions(self):
        with patch.object(release, "check"):
            release.generate(self.assets, self.meta, self.tag)
        stale = self.meta / "winget/manifests/k/KISHORADEAN/Horust/0.3.0"
        stale.mkdir(parents=True)
        (stale / "old.yaml").write_text("old\n")
        with patch.object(release, "check"):
            release.generate(self.assets, self.meta, self.tag)
        self.assertFalse(stale.exists())
        release.validate(self.assets, self.meta, self.tag)

    def test_validate_rejects_stale_winget_versions(self):
        with patch.object(release, "check"):
            release.generate(self.assets, self.meta, self.tag)
        stale = self.meta / "winget/manifests/k/KISHORADEAN/Horust/0.3.0"
        stale.mkdir(parents=True)
        (stale / "old.yaml").write_text("old\n")
        with self.assertRaises(ValueError):
            release.validate(self.assets, self.meta, self.tag)

    def test_generate_prunes_extra_tap_and_scoop_metadata(self):
        stale_cask = self.meta / "tap/Casks/horust-0.3.0.rb"
        stale_scoop = self.meta / "scoop/bucket/extra.json"
        stale_cask.parent.mkdir(parents=True)
        stale_scoop.parent.mkdir(parents=True)
        stale_cask.write_text("stale\n")
        stale_scoop.write_text("{}\n")
        with patch.object(release, "check"):
            release.generate(self.assets, self.meta, self.tag)
        self.assertFalse(stale_cask.exists())
        self.assertFalse(stale_scoop.exists())
        release.validate(self.assets, self.meta, self.tag)

    def test_validate_rejects_extra_metadata(self):
        with patch.object(release, "check"):
            release.generate(self.assets, self.meta, self.tag)
        (self.meta / "tap/Casks/horust-0.3.0.rb").write_text("stale\n")
        (self.meta / "scoop/bucket/extra.json").write_text("{}\n")
        extra = self.meta / "winget/manifests/k/KISHORADEAN/Horust/0.3.1/extra.yaml"
        extra.write_text("extra\n")
        with self.assertRaises(ValueError):
            release.validate(self.assets, self.meta, self.tag)

    def test_validate_rejects_crlf_sha256sums(self):
        with patch.object(release, "check"):
            release.generate(self.assets, self.meta, self.tag)
        sums = self.assets / "SHA256SUMS.txt"
        sums.write_text(sums.read_text(encoding="ascii").replace("\n", "\r\n"), encoding="ascii", newline="")
        with self.assertRaises(ValueError):
            release.validate(self.assets, self.meta, self.tag)

    def test_verify_target_tap(self):
        with patch.object(release, "check"):
            release.generate(self.assets, self.meta, self.tag)
        cask = (self.meta / "tap/Casks/horust.rb").read_bytes()
        deb_digest = release.digest(self.assets / "horust-linux-x64.deb")
        version = self.tag[1:]
        packages = (
            f"Package: horust\nVersion: {version}\nArchitecture: amd64\n"
            f"Filename: pool/main/h/horust/horust_{version}_amd64.deb\n"
            f"SHA256: {deb_digest}\n\n"
        ).encode()
        trees = {
            "tap": {"tree": [{"path": "Casks/horust.rb", "mode": "100644",
                             "type": "blob", "sha": "cask"}]},
            "apt": {"tree": [
                {"path": "dists/stable/main/binary-amd64/Packages", "mode": "100644",
                 "type": "blob", "sha": "pkgs"},
                {"path": "dists/stable/InRelease", "mode": "100644",
                 "type": "blob", "sha": "inrel"},
                {"path": "dists/stable/Release", "mode": "100644",
                 "type": "blob", "sha": "rel"},
                {"path": f"pool/main/h/horust/horust_{version}_amd64.deb", "mode": "100644",
                 "type": "blob", "sha": "deb"},
            ]},
        }
        blobs = {"cask": cask, "pkgs": packages, "inrel": b"", "rel": b"", "deb": b""}
        repos = {"tap": "homebrew-tap", "apt": "horust-apt"}

        def fake_api(path, method="GET", body=None):
            if "/git/trees/" in path:
                for target, repo in repos.items():
                    if f"repos/KISHORADEAN/{repo}/git/trees/" in path:
                        return trees[target]
                raise AssertionError(path)
            if "/git/blobs/" in path:
                sha = path.rsplit("/", 1)[-1]
                return {"content": base64.b64encode(blobs[sha]).decode("ascii")}
            raise AssertionError(path)

        with patch.object(publish, "api", side_effect=fake_api):
            publish.verify_target("tap", self.tag, self.meta, self.assets)

    def test_verify_target_apt_manifest_and_signatures(self):
        with patch.object(release, "check"):
            release.generate(self.assets, self.meta, self.tag)
        version = self.tag[1:]
        deb = (self.assets / "horust-linux-x64.deb").read_bytes()
        deb_digest = release.digest(self.assets / "horust-linux-x64.deb")
        manifest = f"{deb_digest}  pool/main/h/horust/horust_{version}_amd64.deb\n"
        packages = (
            f"Package: horust\nVersion: {version}\nArchitecture: amd64\n"
            f"Filename: pool/main/h/horust/horust_{version}_amd64.deb\n"
            f"SHA256: {deb_digest}\n\n"
        ).encode()
        apt_dir = self.meta / "apt"
        (apt_dir / "dists/stable/main/binary-amd64").mkdir(parents=True)
        (apt_dir / "pool/main/h/horust").mkdir(parents=True)
        (apt_dir / "dists/stable/main/binary-amd64/Packages").write_bytes(packages)
        (apt_dir / "dists/stable/InRelease").write_bytes(b"inrelease")
        (apt_dir / "dists/stable/Release").write_bytes(b"release")
        (apt_dir / "dists/stable/Release.gpg").write_bytes(b"releasegpg")
        (apt_dir / f"pool/main/h/horust/horust_{version}_amd64.deb").write_bytes(deb)
        (apt_dir / "Horust.gpg").write_bytes(b"public-key")
        (apt_dir / apt_repo.MANIFEST).write_text(manifest)
        (apt_dir / apt_repo.MANIFEST_SIG).write_bytes(b"manifest-sig")
        (apt_dir / ".nojekyll").write_bytes(b"")
        (apt_dir / "index.html").write_bytes(b"<html></html>")
        trees = {
            "tap": {"tree": [{"path": "Casks/horust.rb", "mode": "100644",
                             "type": "blob", "sha": "cask"}]},
            "apt": {"tree": [
                {"path": "dists/stable/main/binary-amd64/Packages", "mode": "100644",
                 "type": "blob", "sha": "pkgs"},
                {"path": "dists/stable/InRelease", "mode": "100644",
                 "type": "blob", "sha": "inrel"},
                {"path": "dists/stable/Release", "mode": "100644",
                 "type": "blob", "sha": "rel"},
                {"path": "dists/stable/Release.gpg", "mode": "100644",
                 "type": "blob", "sha": "relgpg"},
                {"path": f"pool/main/h/horust/horust_{version}_amd64.deb", "mode": "100644",
                 "type": "blob", "sha": "deb"},
                {"path": "Horust.gpg", "mode": "100644", "type": "blob", "sha": "gpg"},
                {"path": apt_repo.MANIFEST, "mode": "100644", "type": "blob", "sha": "manifest"},
                {"path": apt_repo.MANIFEST_SIG, "mode": "100644", "type": "blob", "sha": "mansig"},
                {"path": ".nojekyll", "mode": "100644", "type": "blob", "sha": "nojekyll"},
                {"path": "index.html", "mode": "100644", "type": "blob", "sha": "index"},
            ]},
        }
        blobs = {
            "cask": (self.meta / "tap/Casks/horust.rb").read_bytes(),
            "pkgs": packages, "inrel": b"inrelease", "rel": b"release",
            "relgpg": b"releasegpg", "deb": deb, "gpg": b"public-key",
            "manifest": manifest.encode(), "mansig": b"manifest-sig",
            "nojekyll": b"", "index": b"<html></html>",
        }
        repos = {"tap": "homebrew-tap", "apt": "horust-apt"}

        def fake_api(path, method="GET", body=None):
            if "/git/trees/" in path:
                for target, repo in repos.items():
                    if f"repos/KISHORADEAN/{repo}/git/trees/" in path:
                        return trees[target]
                raise AssertionError(path)
            if "/git/blobs/" in path:
                sha = path.rsplit("/", 1)[-1]
                return {"content": base64.b64encode(blobs[sha]).decode("ascii")}
            raise AssertionError(path)

        bindir = Path(tempfile.mkdtemp()) / "bin"
        bindir.mkdir()
        (bindir / "gpg").write_text(
            "#!/usr/bin/env python3\n"
            "import sys\n"
            "args = sys.argv[1:]\n"
            "if '--dearmor' in args:\n"
            "    sys.stdout.buffer.write(b'fake-ring')\n"
            "elif '--show-keys' in args:\n"
            "    print('fpr:::::::::' + 'A' * 40 + ':')\n"
            "else:\n"
            "    raise SystemExit(0)\n"
        )
        (bindir / "gpgv").write_text("#!/bin/sh\nexit 0\n")
        for name in ("gpg", "gpgv"):
            (bindir / name).chmod(0o755)
        env = {"PATH": f"{bindir}:{os.environ['PATH']}", "APT_FINGERPRINT": "A" * 40}
        with patch.dict(os.environ, env, clear=False), patch.object(publish, "api", side_effect=fake_api):
            publish.verify_target("apt", self.tag, self.meta, self.assets)

    def test_verify_target_apt_missing_release_metadata(self):
        with patch.object(release, "check"):
            release.generate(self.assets, self.meta, self.tag)
        version = self.tag[1:]
        apt = self.meta / "apt"
        (apt / "dists/stable/main/binary-amd64").mkdir(parents=True)
        (apt / "pool/main/h/horust").mkdir(parents=True)
        (apt / "dists/stable/main/binary-amd64/Packages").write_text(
            f"Package: horust\nVersion: {version}\nArchitecture: amd64\n"
            f"Filename: pool/main/h/horust/horust_{version}_amd64.deb\n"
        )
        (apt / "dists/stable/Release").write_bytes(b"release")
        (apt / "dists/stable/Release.gpg").write_bytes(b"releasegpg")
        (apt / f"pool/main/h/horust/horust_{version}_amd64.deb").write_bytes(b"deb")
        (apt / "Horust.gpg").write_bytes(b"pub")
        (apt / apt_repo.MANIFEST).write_text("00  pool/x\n")
        (apt / apt_repo.MANIFEST_SIG).write_bytes(b"sig")
        (apt / ".nojekyll").write_bytes(b"")
        (apt / "index.html").write_bytes(b"<html></html>")
        trees = {"apt": {"tree": [
            {"path": "dists/stable/main/binary-amd64/Packages", "mode": "100644",
             "type": "blob", "sha": "pkgs"},
            {"path": "dists/stable/Release", "mode": "100644",
             "type": "blob", "sha": "rel"},
            {"path": "dists/stable/Release.gpg", "mode": "100644",
             "type": "blob", "sha": "relgpg"},
            {"path": f"pool/main/h/horust/horust_{version}_amd64.deb", "mode": "100644",
             "type": "blob", "sha": "deb"},
            {"path": "Horust.gpg", "mode": "100644", "type": "blob", "sha": "pub"},
            {"path": apt_repo.MANIFEST, "mode": "100644", "type": "blob", "sha": "manifest"},
            {"path": apt_repo.MANIFEST_SIG, "mode": "100644", "type": "blob", "sha": "mansig"},
            {"path": ".nojekyll", "mode": "100644", "type": "blob", "sha": "nojekyll"},
            {"path": "index.html", "mode": "100644", "type": "blob", "sha": "index"},
        ]}}
        blobs = {"pkgs": b"packages", "rel": b"release", "relgpg": b"releasegpg",
                 "deb": b"deb", "pub": b"pub", "manifest": b"manifest",
                 "mansig": b"sig", "nojekyll": b"", "index": b"<html></html>"}
        repos = {"apt": "horust-apt"}

        def fake_api(path, method="GET", body=None):
            if "/git/trees/" in path:
                for repo in repos.values():
                    if f"repos/KISHORADEAN/{repo}/git/trees/" in path:
                        return trees["apt"]
                raise AssertionError(path)
            raise AssertionError(path)

        with patch.object(publish, "api", side_effect=fake_api):
            with self.assertRaises(ValueError):
                publish.verify_target("apt", self.tag, self.meta, self.assets)

    def test_secret_files_rejected_from_publish(self):
        with patch.object(release, "check"):
            release.generate(self.assets, self.meta, self.tag)
        (self.meta / "tap/Casks/.env").write_text("SECRET=1\n")
        with self.assertRaises(ValueError):
            publish._assert_publish_allowed("tap", self.meta / "tap")
        apt = self.meta / "apt"
        apt.mkdir(parents=True, exist_ok=True)
        (apt / apt_repo.MANIFEST).write_text("")
        (apt / apt_repo.MANIFEST_SIG).write_bytes(b"sig")
        (apt / "id_rsa").write_text("secret\n")
        with self.assertRaises(ValueError):
            publish._assert_publish_allowed("apt", apt)

    def test_verify_apt_manifest_signature_error(self):
        deb = b"deb"
        manifest = f"{hashlib.sha256(deb).hexdigest()}  pool/main/h/horust/x.deb\n"
        entries = {
            "pool-manifest.sha256": {"type": "blob", "sha": "manifest"},
            "pool-manifest.sha256.asc": {"type": "blob", "sha": "sig"},
            "Horust.gpg": {"type": "blob", "sha": "pub"},
            "pool/main/h/horust/x.deb": {"type": "blob", "sha": "deb"},
        }
        blobs = {"manifest": manifest.encode(), "sig": b"sig", "pub": b"pub", "deb": deb}

        def api(path, method="GET", body=None):
            if "/git/blobs/" in path:
                sha = path.rsplit("/", 1)[-1]
                return {"content": base64.b64encode(blobs[sha]).decode("ascii")}
            raise AssertionError(path)

        def fake_run(args, **kwargs):
            if "gpgv" in args:
                raise subprocess.CalledProcessError(1, args)
            if "--dearmor" in args:
                return subprocess.CompletedProcess(args, 0, stdout=b"ring", stderr=b"")
            return subprocess.CompletedProcess(args, 0, stdout=b"", stderr=b"")

        with patch.object(publish, "api", side_effect=api), \
             patch.object(publish.subprocess, "run", side_effect=fake_run):
            with self.assertRaises(ValueError):
                publish._verify_apt_manifest(
                    "repos/KISHORADEAN/horust-apt", entries, "A" * 40, Path(tempfile.mkdtemp())
                )

    def test_publish_rejects_extra_metadata(self):
        with patch.object(release, "check"):
            release.generate(self.assets, self.meta, self.tag)
        (self.meta / "tap/Casks/evil.rb").write_text("evil")
        with self.assertRaises(ValueError):
            publish.publish("tap", self.tag, self.meta / "tap")

    def test_publish_rejects_apt_metadata_without_manifest(self):
        folder = self.meta / "apt"
        folder.mkdir(parents=True)
        (folder / "Horust.gpg").write_bytes(b"x")
        with self.assertRaises(ValueError):
            publish.publish("apt", self.tag, folder)

    def test_verify_tree_rejects_extra_local_files(self):
        with patch.object(release, "check"):
            release.generate(self.assets, self.meta, self.tag)
        (self.meta / "tap/Casks/evil.rb").write_text("evil")
        with self.assertRaises(ValueError):
            publish._assert_tree_matches(
                "tap", "repos/KISHORADEAN/homebrew-tap",
                {"Casks/horust.rb": {"type": "blob", "sha": "cask"}}, self.meta,
            )

    def test_verify_release_rejects_extra_assets(self):
        names = list(release.ASSETS) + [n + ".sha256" for n in release.ASSETS] + ["SHA256SUMS.txt"]

        def asset(name):
            path = self.assets / name
            digest = release.digest(path) if path.is_file() else "0" * 64
            return {"name": name, "digest": "sha256:" + digest}

        assets = [asset(n) for n in names]
        assets.append(asset("trojan.exe"))
        with patch.object(publish, "api", return_value={
            "tag_name": self.tag, "draft": False, "prerelease": False, "assets": assets
        }):
            with self.assertRaises(ValueError):
                publish.verify_release(self.tag, self.assets)

    def test_verify_rejects_draft_release(self):
        with patch.object(publish, "api", return_value={
            "tag_name": self.tag, "draft": True, "prerelease": False, "assets": []
        }):
            with self.assertRaises(ValueError):
                publish.verify_release(self.tag, self.assets)

    def test_verify_rejects_tap_metadata_mismatch(self):
        with patch.object(release, "check"):
            release.generate(self.assets, self.meta, self.tag)
        cask = b"wrong cask\n"
        trees = {"tap": {"tree": [{"path": "Casks/horust.rb", "mode": "100644",
                                 "type": "blob", "sha": "cask"}]}}

        def fake_api(path, method="GET", body=None):
            if "/git/trees/" in path:
                return trees["tap"]
            if "/git/blobs/" in path:
                return {"content": base64.b64encode(cask).decode("ascii")}
            raise AssertionError(path)

        with patch.object(publish, "api", side_effect=fake_api):
            with self.assertRaises(ValueError):
                publish.verify_target("tap", self.tag, self.meta, self.assets)


class ReleaseFlowTests(unittest.TestCase):
    def setUp(self):
        tmp = tempfile.TemporaryDirectory()
        self.addCleanup(tmp.cleanup)
        self.root = Path(tmp.name)
        self.assets = self.root / "assets"
        self.assets.mkdir()
        self.meta = self.root / "metadata"
        self.meta.mkdir()
        self.marker = self.root / ".release-flow-created"
        marker_patch = patch.object(release_flow, "MARKER", self.marker)
        marker_patch.start()
        self.addCleanup(marker_patch.stop)
        self.downloads = []

        def fake_download(tag, directory):
            directory.mkdir(parents=True, exist_ok=True)
            self.downloads.append(tag)
            return directory

        download_patch = patch.object(release_flow, "_download", side_effect=fake_download)
        download_patch.start()
        self.addCleanup(download_patch.stop)
        self.validate_patcher = patch.object(release_flow, "_validate")
        self.validate_patch = self.validate_patcher.start()
        self.addCleanup(self.validate_patcher.stop)
        self.check_patcher = patch.object(release_flow, "_check")
        self.check_patch = self.check_patcher.start()
        self.addCleanup(self.check_patcher.stop)

    def test_prepare_creates_and_marks_draft(self):
        with patch.object(release_flow, "release_json", return_value=None), \
             patch.object(release_flow, "_run") as run:
            result = release_flow.prepare("v0.3.1", self.assets, self.meta)
        self.assertEqual(result, "created")
        self.assertTrue(self.marker.exists())
        self.assertEqual(self.marker.read_text().strip(), "v0.3.1")
        self.assertEqual(run.call_args.args[0], "gh")
        self.assertIn("create", run.call_args.args)

    def test_prepare_reuses_valid_draft(self):
        with patch.object(release_flow, "release_json", return_value={"draft": True}), \
             patch.object(release_flow, "_run") as run:
            result = release_flow.prepare("v0.3.1", self.assets, self.meta)
        self.assertEqual(result, "draft")
        self.assertFalse(self.marker.exists())
        run.assert_not_called()

    def test_prepare_verifies_published_release(self):
        with patch.object(release_flow, "release_json", return_value={"draft": False}):
            result = release_flow.prepare("v0.3.1", self.assets, self.meta)
        self.assertEqual(result, "published")
        self.validate_patch.assert_called_once()
        self.check_patch.assert_called_once()
        self.assertFalse(self.marker.exists())

    def test_prepare_invalid_draft_is_not_modified(self):
        with patch.object(release_flow, "release_json", return_value={"draft": True}), \
             patch.object(release_flow, "_validate", side_effect=ValueError("bad draft")), \
             patch.object(release_flow, "_run") as run:
            with self.assertRaises(ValueError):
                release_flow.prepare("v0.3.1", self.assets, self.meta)
        self.assertFalse(self.marker.exists())
        run.assert_not_called()

    def test_prepare_create_failure_does_not_delete_existing_draft(self):
        with patch.object(release_flow, "release_json", side_effect=[None, {"draft": True}]), \
             patch.object(release_flow, "_run", side_effect=subprocess.CalledProcessError(
                 1, ["gh", "release", "create"])) as run, \
             patch.object(release_flow, "_download"), \
             patch.object(release_flow, "_validate"):
            with self.assertRaises(subprocess.CalledProcessError):
                release_flow.prepare("v0.3.1", self.assets, self.meta)
        self.assertFalse(self.marker.exists())
        self.assertEqual(run.call_count, 1)

    def test_prepare_cleans_created_draft_if_validation_fails(self):
        with patch.object(release_flow, "release_json", side_effect=[None, {"draft": True}]), \
             patch.object(release_flow, "_run") as run, \
             patch.object(release_flow, "_download"), \
             patch.object(release_flow, "_validate", side_effect=ValueError("bad draft")):
            with self.assertRaises(ValueError):
                release_flow.prepare("v0.3.1", self.assets, self.meta)
        self.assertFalse(self.marker.exists())
        self.assertTrue(any("delete" in call.args for call in run.call_args_list))

    def test_publish_draft_downloads_and_verifies_public_bytes(self):
        with patch.object(release_flow, "release_json", side_effect=[{"draft": True}, {"draft": False}]), \
             patch.object(release_flow, "_run") as run:
            result = release_flow.publish("v0.3.1", self.assets, self.meta)
        self.assertEqual(result, "published")
        self.assertEqual(len(self.downloads), 1)
        self.validate_patch.assert_called_once()
        self.check_patch.assert_called_once()
        self.assertTrue(any("edit" in call.args for call in run.call_args_list))

    def test_publish_published_noop(self):
        with patch.object(release_flow, "release_json", return_value={"draft": False}):
            result = release_flow.publish("v0.3.1", self.assets, self.meta)
        self.assertEqual(result, "published")
        self.check_patch.assert_called_once()
        self.assertEqual(self.downloads, [])

    def test_release_json_finds_draft_via_releases_list(self):
        payload = [{"tag_name": "v0.3.1", "draft": True, "id": 42}]
        with patch.object(release_flow, "_run") as run:
            run.return_value.stdout = json.dumps(payload).encode()
            result = release_flow.release_json("v0.3.1")
        self.assertEqual(result["id"], 42)
        run.assert_called_once_with(
            "gh", "api", "repos/KISHORADEAN/Horust/releases?per_page=100&page=1"
        )

    def test_cleanup_deletes_only_created_draft(self):
        self.marker.write_text("v0.3.1\n")
        with patch.object(release_flow, "release_json", return_value={"draft": True}), \
             patch.object(release_flow, "_run") as run:
            result = release_flow.cleanup("v0.3.1")
        self.assertEqual(result, "deleted")
        self.assertFalse(self.marker.exists())
        run.assert_called()

    def test_cleanup_leaves_published_release(self):
        self.marker.write_text("v0.3.1\n")
        with patch.object(release_flow, "release_json", return_value={"draft": False}), \
             patch.object(release_flow, "_run") as run:
            result = release_flow.cleanup("v0.3.1")
        self.assertEqual(result, "published")
        self.assertFalse(self.marker.exists())
        run.assert_not_called()

    def test_cleanup_no_marker(self):
        with patch.object(release_flow, "_run") as run:
            result = release_flow.cleanup("v0.3.1")
        self.assertEqual(result, "no-marker")
        run.assert_not_called()


class AptSeedTests(unittest.TestCase):
    def test_copy_seed_pool_rejects_symlink(self):
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            seed = root / "pool/main/h/horust"
            seed.mkdir(parents=True)
            (seed / "old.deb").write_bytes(b"old")
            os.symlink("/proc/self/environ", seed / "evil")
            with self.assertRaises(ValueError):
                apt_repo._copy_seed_pool(seed, root / "out/pool")
            self.assertFalse((root / "out/pool/main/h/horust/evil").exists())

    def test_seed_preserves_old_pool_and_rebuilds_index(self):
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            bindir = root / "bin"
            bindir.mkdir()
            (bindir / "dpkg-deb").write_text(
                "#!/bin/sh\nif [ \"$1\" = \"-f\" ]; then\n"
                "  printf 'Package: horust\\nVersion: 0.3.1\\nArchitecture: amd64\\n'\n"
                "  exit 0\nfi\nexit 0\n"
            )
            (bindir / "apt-ftparchive").write_text(
                "#!/usr/bin/env python3\n"
                "import hashlib, pathlib, re, sys\n"
                "args = sys.argv[1:]\n"
                "if args and args[0] == 'packages':\n"
                "    pool = pathlib.Path('pool/main/h/horust')\n"
                "    for deb in sorted(pool.glob('*.deb')):\n"
                "        match = re.match(r'horust_(.+)_amd64\\.deb$', deb.name)\n"
                "        version = match.group(1) if match else 'unknown'\n"
                "        digest = hashlib.sha256(deb.read_bytes()).hexdigest()\n"
                "        print(f'Package: horust\\nVersion: {version}\\nArchitecture: amd64\\n'"
                "              f'Filename: {deb.name}\\nSHA256: {digest}\\n\\n')\n"
                "    raise SystemExit(0)\n"
                "if args and args[0] == 'release':\n"
                "    print('Origin: Horust\\nSuite: stable\\nCodename: stable\\n')\n"
                "    raise SystemExit(0)\n"
                "raise SystemExit(0)\n"
            )
            (bindir / "gpg").write_text(
                "#!/usr/bin/env python3\n"
                "import pathlib, sys\n"
                "args = sys.argv[1:]\n"
                "if '--dearmor' in args:\n"
                "    sys.stdout.buffer.write(b'fake-ring')\n"
                "    raise SystemExit(0)\n"
                "if '--armor' in args and '--export' in args:\n"
                "    sys.stdout.write('fake-public-key\\n')\n"
                "    raise SystemExit(0)\n"
                "if '--output' in args:\n"
                "    out = pathlib.Path(args[args.index('--output') + 1])\n"
                "    out.parent.mkdir(parents=True, exist_ok=True)\n"
                "    out.write_bytes(b'fake-signature')\n"
                "    raise SystemExit(0)\n"
                "if '--show-keys' in args:\n"
                "    print('fpr:::::::::' + 'A' * 40 + ':')\n"
                "    raise SystemExit(0)\n"
                "raise SystemExit(0)\n"
            )
            (bindir / "gpgv").write_text("#!/bin/sh\nexit 0\n")
            for name in ("dpkg-deb", "apt-ftparchive", "gpg", "gpgv"):
                (bindir / name).chmod(0o755)

            new_package = root / "horust_0.3.1_amd64.deb"
            new_package.write_bytes(b"new 0.3.1")
            (root / "horust_0.3.1_amd64.deb.sha256").write_text(
                f"{__import__('hashlib').sha256(new_package.read_bytes()).hexdigest()}  "
                f"{new_package.name}\n"
            )
            seed = root / "seed"
            old_pool = seed / "pool/main/h/horust"
            old_pool.mkdir(parents=True)
            (old_pool / "horust_0.3.0_amd64.deb").write_bytes(b"old 0.3.0")
            (seed / "Horust.gpg").write_bytes(b"fake-public-key")
            old_digest = hashlib.sha256((old_pool / "horust_0.3.0_amd64.deb").read_bytes()).hexdigest()
            (seed / apt_repo.MANIFEST).write_text(
                f"{old_digest}  pool/main/h/horust/horust_0.3.0_amd64.deb\n"
            )
            (seed / apt_repo.MANIFEST_SIG).write_bytes(b"manifest-signature")

            env = {"GNUPGHOME": str(root / "gnupg"), "PATH": f"{bindir}:{os.environ['PATH']}"}
            (root / "gnupg").mkdir()
            with patch.dict(os.environ, env, clear=False):
                apt_repo.build(
                    new_package, root / "out" / "apt", "v0.3.1", "A" * 40, seed=seed
                )
            pool = root / "out/apt/pool/main/h/horust"
            self.assertTrue((pool / "horust_0.3.0_amd64.deb").is_file())
            self.assertTrue((pool / "horust_0.3.1_amd64.deb").is_file())
            index = (root / "out/apt/dists/stable/main/binary-amd64/Packages").read_text()
            self.assertIn("horust_0.3.0_amd64.deb", index)
            self.assertIn("horust_0.3.1_amd64.deb", index)
            self.assertTrue((root / "out/apt/dists/stable/InRelease").is_file())
            out_manifest = root / "out/apt" / apt_repo.MANIFEST
            self.assertTrue(out_manifest.is_file())
            self.assertTrue((root / "out/apt" / apt_repo.MANIFEST_SIG).is_file())
            self.assertIn("horust_0.3.1_amd64.deb", out_manifest.read_text())

    def test_manifest_entries_reject_tamper(self):
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp) / "root"
            (root / "pool/main/h/horust").mkdir(parents=True)
            deb = root / "pool/main/h/horust/old.deb"
            deb.write_bytes(b"old")
            manifest = root / apt_repo.MANIFEST
            manifest.write_text(
                f"{hashlib.sha256(b'old').hexdigest()}  pool/main/h/horust/old.deb\n"
            )
            apt_repo._verify_manifest_entries(root, manifest)
            deb.write_bytes(b"tampered")
            with self.assertRaises(ValueError):
                apt_repo._verify_manifest_entries(root, manifest)
            deb.write_bytes(b"old")
            (root / "pool/main/h/horust/extra.deb").write_bytes(b"extra")
            with self.assertRaises(ValueError):
                apt_repo._verify_manifest_entries(root, manifest)
            (root / "pool/main/h/horust/extra.deb").unlink()
            (root / "pool/main/h/horust/old.deb").unlink()
            with self.assertRaises(ValueError):
                apt_repo._verify_manifest_entries(root, manifest)

    def test_manifest_signature_rejects_invalid_signature(self):
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp) / "seed"
            root.mkdir()
            (root / "Horust.gpg").write_bytes(b"key")
            (root / apt_repo.MANIFEST).write_text("00  pool/x\n")
            (root / apt_repo.MANIFEST_SIG).write_bytes(b"sig")
            bindir = Path(tmp) / "bin"
            bindir.mkdir()
            (bindir / "gpg").write_text(
                "#!/usr/bin/env python3\n"
                "import sys\n"
                "args = sys.argv[1:]\n"
                "if '--dearmor' in args:\n"
                "    sys.stdout.buffer.write(b'ring')\n"
                "elif '--show-keys' in args:\n"
                "    print('fpr:::::::::' + 'A' * 40 + ':')\n"
                "else:\n"
                "    raise SystemExit(0)\n"
            )
            (bindir / "gpgv").write_text("#!/bin/sh\nexit 1\n")
            for name in ("gpg", "gpgv"):
                (bindir / name).chmod(0o755)
            env = {"PATH": f"{bindir}:{os.environ['PATH']}"}
            with patch.dict(os.environ, env, clear=False):
                with self.assertRaises(ValueError):
                    apt_repo._verify_manifest_signature(root, "A" * 40)

    def test_manifest_signature_rejects_wrong_fingerprint(self):
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp) / "seed"
            root.mkdir()
            (root / "Horust.gpg").write_bytes(b"key")
            (root / apt_repo.MANIFEST).write_text("00  pool/x\n")
            (root / apt_repo.MANIFEST_SIG).write_bytes(b"sig")
            bindir = Path(tmp) / "bin"
            bindir.mkdir()
            (bindir / "gpg").write_text(
                "#!/usr/bin/env python3\n"
                "import sys\n"
                "args = sys.argv[1:]\n"
                "if '--dearmor' in args:\n"
                "    sys.stdout.buffer.write(b'ring')\n"
                "elif '--show-keys' in args:\n"
                "    print('fpr:::::::::' + 'B' * 40 + ':')\n"
                "else:\n"
                "    raise SystemExit(0)\n"
            )
            (bindir / "gpgv").write_text("#!/bin/sh\nexit 0\n")
            for name in ("gpg", "gpgv"):
                (bindir / name).chmod(0o755)
            env = {"PATH": f"{bindir}:{os.environ['PATH']}"}
            with patch.dict(os.environ, env, clear=False):
                with self.assertRaises(ValueError):
                    apt_repo._verify_manifest_signature(root, "A" * 40)

    def test_manifest_signature_missing_files(self):
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp) / "seed"
            root.mkdir()
            (root / "Horust.gpg").write_bytes(b"key")
            (root / apt_repo.MANIFEST_SIG).write_bytes(b"sig")
            with self.assertRaises(ValueError):
                apt_repo._verify_manifest_signature(root, "A" * 40)
            (root / apt_repo.MANIFEST_SIG).unlink()
            (root / apt_repo.MANIFEST).write_text("00  pool/x\n")
            with self.assertRaises(ValueError):
                apt_repo._verify_manifest_signature(root, "A" * 40)
            (root / "Horust.gpg").unlink()
            with self.assertRaises(ValueError):
                apt_repo._verify_manifest_signature(root, "A" * 40)


if __name__ == "__main__":
    unittest.main()
