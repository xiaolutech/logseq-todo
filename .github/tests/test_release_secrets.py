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
        (notes,) = [step for step in jobs["draft-release"]["steps"] if step.get("name") == "Generate release notes"]
        self.assertEqual(notes["env"].pop("DEEPSEEK_API_KEY"), "${{ secrets.DEEPSEEK_API_KEY }}")
        self.assertNotIn("secrets.", str(config))

    def test_release_stages_the_packaged_artifact_with_job_scoped_write_permission(self):
        workflow = Path(__file__).resolve().parents[1] / "workflows/release.yml"
        config = yaml.safe_load(workflow.read_text())
        package = config["jobs"]["package-macos"]
        windows = config["jobs"]["package-windows"]
        draft = config["jobs"]["draft-release"]
        self.assertEqual(config["permissions"], {"contents": "read"})
        self.assertNotIn("permissions", package)
        self.assertNotIn("permissions", windows)
        self.assertEqual(draft["permissions"], {"contents": "write"})
        self.assertEqual(draft["needs"], ["package-macos", "package-windows"])
        trigger = (
            "(github.event_name == 'push' && startsWith(github.ref, 'refs/tags/v')) || "
            "(github.event_name == 'workflow_dispatch' && github.ref == 'refs/heads/main' "
            "&& startsWith(inputs.release_tag, 'v'))"
        )
        self.assertIn(trigger, windows["if"])
        self.assertIn(trigger, draft["if"])
        self.assertIn("!cancelled()", draft["if"])
        for job in draft["needs"]:
            self.assertIn(f"needs.{job}.result == 'success'", draft["if"])
        self.assertIn("startsWith(github.ref, 'refs/tags/v')", draft["if"])

        notarize = next(step for step in package["steps"] if step.get("run") == "script/bundle-mac notarize")
        upload = self.upload_step(package)
        checkout, download_mac, download_windows, existing, notes, create = draft["steps"]
        self.assertTrue(checkout["uses"].startswith("actions/checkout@"))
        self.assertIs(checkout["with"]["persist-credentials"], False)
        self.assertEqual(checkout["with"]["fetch-depth"], 0)
        self.assertLess(package["steps"].index(notarize), package["steps"].index(upload))
        self.assertEqual(download_mac["with"]["name"], upload["with"]["name"])
        self.assertEqual(download_windows["with"]["name"], self.upload_step(windows)["with"]["name"])
        self.assertIn('gh release create "$RELEASE_TAG" "$zip" "$setup" --verify-tag --draft', create["run"])
        self.assertEqual(notes["if"], "steps.existing.outputs.draft == 'false'")
        self.assertEqual(notes["working-directory"], "release-source")
        self.assertIn('bash script/release-notes "$RELEASE_TAG"', notes["run"])
        self.assertIn('--notes-file "$RUNNER_TEMP/release-notes.md"', create["run"])
        self.assertIn('gh release upload "$RELEASE_TAG" "$zip" "$setup" --clobber', create["run"])
        self.assertIn('if [[ "$draft" != true ]]', existing["run"])
        self.assertLess(
            existing["run"].index('if [[ "$draft" != true ]]'),
            existing["run"].index("echo 'draft=true'"),
        )
        self.assertNotIn("gh release edit", create["run"])

    def test_nightly_only_packages_changed_commits_and_publishes_a_prerelease(self):
        workflow = Path(__file__).resolve().parents[1] / "workflows/release.yml"
        config = yaml.safe_load(workflow.read_text())
        triggers = config[True]
        self.assertEqual(triggers["push"], {"tags": ["v*"]})
        self.assertEqual(triggers["schedule"], [{"cron": "17 19 * * *"}])
        jobs = config["jobs"]
        source = jobs["nightly-source"]
        self.assertEqual(source["if"], "github.event_name == 'schedule'")
        self.assertIn('[[ "$previous" != "$GITHUB_SHA" ]]', source["steps"][0]["run"])
        for platform in ("macos", "windows"):
            self.assertEqual(jobs[f"package-{platform}"]["needs"], "nightly-source")
            self.assertIn("needs.nightly-source.outputs.changed == 'true'", jobs[f"package-{platform}"]["if"])
        notarize = next(step for step in jobs["package-macos"]["steps"] if step.get("run") == "script/bundle-mac notarize")
        self.assertIn("github.event_name == 'schedule'", notarize["if"])
        nightly = jobs["publish-nightly"]
        self.assertEqual(nightly["if"], "github.event_name == 'schedule'")
        self.assertEqual(nightly["permissions"], {"contents": "write"})
        self.assertEqual(nightly["needs"], ["package-macos", "package-windows"])
        run = nightly["steps"][-1]["run"]
        self.assertIn("notes='Automated nightly build of main. Not a stable release.'", run)
        self.assertIn("--prerelease --latest=false", run)
        self.assertIn(
            'if gh release view nightly >/dev/null 2>&1; then\n'
            '  gh release delete nightly --yes --cleanup-tag\n'
            'fi\n'
            'gh release create nightly "$zip" "$setup" --target "$GITHUB_SHA"',
            run,
        )

    def test_ubuntu_is_unconditional_and_platform_checks_filter_branches_not_tags(self):
        workflows = Path(__file__).resolve().parents[1] / "workflows"
        ci = yaml.safe_load((workflows / "ci.yml").read_text())
        self.assertEqual(ci[True]["push"], {"branches": ["main"], "tags": ["v*"]})
        self.assertIsNone(ci[True]["pull_request"])
        check = ci["jobs"]["check"]
        self.assertEqual(check["runs-on"], "${{ inputs.runner || 'ubuntu-latest' }}")
        self.assertIn("just check", [step.get("run") for step in check["steps"]])
        self.assertNotIn("script/bundle-windows", [step.get("run") for step in check["steps"]])
        platform = yaml.safe_load((workflows / "platform-checks.yml").read_text())
        self.assertEqual(platform[True]["push"]["tags"], ["v*"])
        self.assertEqual(platform[True]["push"]["branches"], ["main"])
        self.assertEqual(platform[True]["push"]["paths"], platform[True]["pull_request"]["paths"])
        check = platform["jobs"]["check"]
        self.assertEqual(check["uses"], "./.github/workflows/ci.yml")
        self.assertEqual(check["strategy"]["matrix"]["os"], ["macos-latest", "windows-latest"])

    @staticmethod
    def upload_step(job):
        return next(step for step in job["steps"] if step.get("uses", "").startswith("actions/upload-artifact@"))


if __name__ == "__main__":
    unittest.main()
