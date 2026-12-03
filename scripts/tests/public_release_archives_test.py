"""Offline contract tests for the public signed-archive acceptance helper."""
import sys
from pathlib import Path
import unittest


ROOT = Path(__file__).resolve().parents[2]
sys.path.insert(0, str(ROOT / "scripts"))
sys.path.insert(0, str(ROOT / "scripts/tests"))

import release_producer as producer
import public_release_archives as public


class PublicArchiveContractTest(unittest.TestCase):
    def test_publishers_are_independent_consumers_of_the_same_signed_bundle(self):
        contract = producer.workflow_contract(ROOT / ".github/workflows/release.yml")
        self.assertEqual(contract["publishers"], ["publish-github", "publish-r2"])
        self.assertEqual(contract["needs"], {"publish-github": "sign", "publish-r2": "sign"})
        self.assertEqual(contract["artifact_output"], "needs.sign.outputs.artifact_id")
        self.assertEqual(contract["r2_environment"], "gleanit-official-release")
        self.assertTrue(contract["offline_gate"])

    def test_selects_the_original_successful_tag_run_and_release_bundle(self):
        tag = "v2.1.5"
        commit = "a" * 40
        runs = {
            "workflow_runs": [
                {
                    "id": 123,
                    "path": ".github/workflows/release.yml",
                    "head_branch": tag,
                    "head_sha": commit,
                    "event": "push",
                    "run_attempt": 1,
                    "status": "completed",
                    "conclusion": "success",
                }
            ]
        }
        artifacts = {
            "artifacts": [
                {"id": 456, "name": "release-bundle", "expired": False},
                {"id": 457, "name": "release-linux-x64", "expired": False},
            ]
        }
        self.assertEqual(public.select_handoff(tag, commit, runs, artifacts), ("123", "456"))
        artifacts["artifacts"][0]["expired"] = True
        with self.assertRaisesRegex(ValueError, "release-bundle"):
            public.select_handoff(tag, commit, runs, artifacts)

    def test_rejects_an_asset_url_outside_the_exact_public_release(self):
        tag = "v2.1.5"
        assets = []
        for name in sorted(public.expected_names(tag)):
            assets.append({"name": name, "state": "uploaded", "size": 1, "digest": "sha256:" + "0" * 64,
                           "browser_download_url": f"https://github.com/PlutoKeating/Project.GleanIt/releases/download/{tag}/{name}"})
        release = {"tag_name": tag, "draft": False, "assets": assets}
        self.assertEqual(len(public.release_assets(release, tag)), 15)
        assets[0]["browser_download_url"] = "https://example.invalid/not-the-release"
        with self.assertRaisesRegex(ValueError, "download URL"):
            public.release_assets(release, tag)


if __name__ == "__main__":
    unittest.main()
