from pathlib import Path
import unittest

import yaml


class ReleaseSecretsTest(unittest.TestCase):
    def test_secrets_are_available_only_in_their_packaging_step(self):
        workflow = Path(__file__).resolve().parents[1] / "workflows/release-macos.yml"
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


if __name__ == "__main__":
    unittest.main()
