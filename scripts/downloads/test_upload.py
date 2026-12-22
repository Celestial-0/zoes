import json
import subprocess
import unittest
from pathlib import Path
from unittest.mock import patch

import upload


def item(size, etag=""):
    return {"Size": size, "ETag": etag}


class Budget(unittest.TestCase):
    def setUp(self):
        self.objects = {
            "v0.1.100/Zoes.dmg": item(300),
            "v0.1.99/Zoes.dmg": item(200),
            "v0.1.99/Zoes.dmg.sha256": item(5),
            "latest/Zoes.dmg": item(300, "latest"),
            "other": item(upload.LIMIT - 805),
        }

    def test_equal_size_overwrite_at_limit_needs_no_cleanup(self):
        self.assertEqual(upload.plan(self.objects, {"latest/Zoes.dmg": 300}), [])

    def test_evicts_whole_versions_in_numeric_order_and_stops_at_limit(self):
        with patch("upload.protected_tags", return_value=set()), patch("upload.mirrored", return_value=True):
            self.assertEqual(
                upload.plan(self.objects, {"v0.1.101/file": 205}),
                ["v0.1.99/Zoes.dmg", "v0.1.99/Zoes.dmg.sha256"],
            )
            self.assertEqual(len(upload.plan(self.objects, {"v0.1.101/file": 206})), 3)

    def test_keeps_incoming_tag_and_unverified_releases(self):
        with (
            patch("upload.protected_tags", return_value=set()),
            patch("upload.mirrored", return_value=False),
            self.assertRaisesRegex(SystemExit, "budget"),
        ):
            upload.plan(self.objects, {"latest/Zoes.dmg": 301})
        with patch("upload.protected_tags", return_value={"v0.1.100"}), patch("upload.mirrored") as mirror:
            with self.assertRaisesRegex(SystemExit, "budget"):
                upload.plan(self.objects, {"v0.1.99/extra": 1})
            mirror.assert_not_called()

    def test_keeps_github_latest_and_each_platforms_live_version(self):
        self.objects["v0.1.100/Zoes.dmg"]["ETag"] = "latest"
        self.objects["latest/Zoes-linux-amd64.json"] = item(100)
        with (
            patch("upload.release", return_value={"tagName": "v0.1.101"}),
            patch("upload.aws", return_value=b'{"version":"0.1.99"}'),
        ):
            self.assertEqual(upload.protected_tags(self.objects), {"v0.1.99", "v0.1.100", "v0.1.101"})

    def test_requires_complete_matching_public_copy(self):
        asset = {"name": "Zoes.dmg", "state": "uploaded", "size": 300, "digest": "sha256:abc"}
        release = {"isDraft": False, "assets": [asset]}
        keys = ["v0.1.100/Zoes.dmg"]
        with patch("upload.release", return_value=release), patch("upload.digest", return_value="sha256:abc"):
            self.assertTrue(upload.mirrored("v0.1.100", keys, self.objects))
            for change in ({"isDraft": True}, {"assets": []}):
                release.update(change)
                self.assertFalse(upload.mirrored("v0.1.100", keys, self.objects))
                release.update(isDraft=False, assets=[asset])
            for change in ({"state": "open"}, {"size": 301}, {"digest": "sha256:def"}):
                release["assets"] = [{**asset, **change}]
                self.assertFalse(upload.mirrored("v0.1.100", keys, self.objects))

    def test_a_directory_is_rejected_before_taking_the_lock(self):
        with patch("upload.subprocess.check_output") as command, self.assertRaisesRegex(SystemExit, "file"):
            upload.main("latest", ".")
        command.assert_not_called()

    def test_incomplete_mirror_skips_the_tag_even_if_other_assets_match(self):
        with (
            patch("upload.protected_tags", return_value=set()),
            patch("upload.digest", return_value="sha256:abc"),
        ):

            def published(tag):
                return {
                    "isDraft": False,
                    "assets": [
                        {
                            "name": "Zoes.dmg",
                            "state": "uploaded",
                            "size": self.objects[tag + "/Zoes.dmg"]["Size"],
                            "digest": "sha256:abc",
                        }
                    ],
                }

            with patch("upload.release", side_effect=published):
                self.assertEqual(upload.plan(self.objects, {"v0.1.101/file": 1}), ["v0.1.100/Zoes.dmg"])

    def test_missing_github_release_is_kept_but_an_outage_stops_cleanup(self):
        error = subprocess.CalledProcessError(1, "gh", stderr=b"release not found\n")
        with patch("upload.subprocess.check_output", side_effect=error), patch("upload.sys.stderr"):
            self.assertFalse(upload.mirrored("v0.1.99", ["v0.1.99/Zoes.dmg"], self.objects))
            error.stderr = b"HTTP 503"
            with self.assertRaises(subprocess.CalledProcessError):
                upload.mirrored("v0.1.99", ["v0.1.99/Zoes.dmg"], self.objects)

    def test_numeric_prereleases_sort_before_the_stable_version(self):
        tags = ["v1.0.0-rc.9", "v1.0.0-rc.10", "v1.0.0"]
        self.assertEqual(sorted(tags[1:] + tags[:1], key=upload.version), tags)

    def test_cleanup_requires_redirect_and_unlocks_on_failure(self):
        with (
            patch("upload.aws", return_value=b'{"Contents":[]}') as aws,
            patch("upload.plan", return_value=["v0.1.99/Zoes.dmg"]),
            patch("upload.subprocess.check_output", return_value="404 "),
            self.assertRaisesRegex(SystemExit, "redirect"),
        ):
            upload.main("latest", __file__)
        deletes = [call.args[-1] for call in aws.call_args_list if "delete-object" in call.args]
        self.assertEqual(deletes, [".upload-lock"])

    def test_shrinks_before_growing_at_capacity(self):
        files = {"latest/a": Path(__file__), "latest/b": Path(__file__)}
        size = files["latest/a"].stat().st_size
        contents = [
            {"Key": "latest/a", "Size": size - 1},
            {"Key": "latest/b", "Size": size + 1},
            {"Key": "unrelated", "Size": upload.LIMIT - 2 * size},
        ]
        with patch("upload.aws", return_value=json.dumps({"Contents": contents})) as aws:
            upload.publish("latest", files)
        writes = [call.args[3] for call in aws.call_args_list if call.args[0] == "s3"]
        self.assertEqual(writes, ["s3://zoes-downloads/latest/b", "s3://zoes-downloads/latest/a"])
