"""Exercise metadata generation and rejection paths without publishing anything."""
import json
import tempfile
import unittest
from pathlib import Path
from unittest.mock import patch
from zipfile import ZipFile

import release
import publish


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
            response["assets"] = [{"name": n, "digest": "sha256:" + release.digest(self.assets / n)}
                                  for n in release.ASSETS]
            publish.check_release(self.tag, self.assets)

    def test_single_non_forced_ref_update(self):
        with patch.object(release, "check"):
            release.generate(self.assets, self.meta, self.tag)
        responses = [{"object": {"sha": "old"}}, {"tree": {"sha": "base"}}, {"sha": "blob"},
                     {"sha": "updated"}, {"sha": "commit"}, {}]
        with patch.object(publish, "api", side_effect=responses) as api:
            publish.publish("tap", self.tag, self.meta / "tap")
            writes = [call for call in api.call_args_list if "PATCH" in call.args]
            self.assertEqual(len(writes), 1)
            self.assertEqual(writes[0].args[2], {"sha": "commit", "force": False})


if __name__ == "__main__":
    unittest.main()
