from pathlib import Path
import unittest

import yaml


class ReleaseSecretsTest(unittest.TestCase):
    def test_secrets_are_available_only_in_their_packaging_step(self):
        workflow = Path(__file__).resolve().parents[1] / "workflows/release.yml"
        config = yaml.safe_load(workflow.read_text())
        jobs = config["jobs"]
        signing = {
            "APPLE_SIGNING_IDENTITY": "APPLE_SIGNING_IDENTITY",
            "APPLE_CERTIFICATE": "APPLE_CERTIFICATE_P12",
            "APPLE_CERTIFICATE_PASSWORD": "APPLE_CERTIFICATE_PASSWORD",
        }
        notarization = {
            "APPLE_NOTARY_KEY_ID": "APPLE_NOTARY_KEY_ID",
            "APPLE_NOTARY_ISSUER_ID": "APPLE_NOTARY_ISSUER_ID",
            "APPLE_NOTARY_KEY_P8": "APPLE_NOTARY_KEY_P8",
        }
        # Remove the permitted bindings; every remaining secret reference is out of scope.
        self.assertNotIn("secrets.", str(config.get("env", {})))
        for job in jobs.values():
            self.assertNotIn("secrets.", str(job.get("env", {})))
        steps = jobs["package-macos"]["steps"]
        for phase, bindings in (("sign", signing), ("notarize", notarization)):
            (step,) = [step for step in steps if step.get("run") == f"script/bundle-mac {phase}"]
            expected = {
                name: "${{ secrets." + secret + " }}" for name, secret in bindings.items()
            }
            self.assertEqual(step.pop("env"), expected)
            if phase == "notarize":
                self.assertIn("if", step)
        self.assertNotIn("secrets.", str(config))

    def test_release_publishes_the_packaged_artifact_with_job_scoped_write_permission(self):
        workflow = Path(__file__).resolve().parents[1] / "workflows/release.yml"
        config = yaml.safe_load(workflow.read_text())
        package = config["jobs"]["package-macos"]
        windows = config["jobs"]["package-windows"]
        publish = config["jobs"]["publish-release"]
        self.assertEqual(config["permissions"], {"contents": "read"})
        self.assertNotIn("permissions", package)
        self.assertNotIn("permissions", windows)
        self.assertEqual(publish["permissions"], {"contents": "write"})
        self.assertEqual(publish["needs"], ["package-macos", "package-windows"])
        self.assertEqual(windows["if"], publish["if"])
        self.assertIn("startsWith(github.ref, 'refs/tags/v')", publish["if"])

        notarize = next(step for step in package["steps"] if step.get("run") == "script/bundle-mac notarize")
        upload = self.upload_step(package)
        download_mac, download_windows, create = publish["steps"]
        self.assertLess(package["steps"].index(notarize), package["steps"].index(upload))
        self.assertEqual(download_mac["with"]["name"], upload["with"]["name"])
        self.assertEqual(download_windows["with"]["name"], self.upload_step(windows)["with"]["name"])
        self.assertIn('gh release create "$RELEASE_TAG" "$zip" "$setup" --verify-tag', create["run"])

    @staticmethod
    def upload_step(job):
        return next(step for step in job["steps"] if step.get("uses", "").startswith("actions/upload-artifact@"))


if __name__ == "__main__":
    unittest.main()
