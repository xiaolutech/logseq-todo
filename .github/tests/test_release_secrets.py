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
        jobs = config["jobs"]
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
            self.assertIn(f"needs.{job}.outputs.installer != ''", draft["if"])
            self.assertEqual(jobs[job]["outputs"]["installer"], "${{ steps.installer.outputs.artifact-id }}")
            self.assertEqual(self.upload_step(jobs[job])["id"], "installer")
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
        compare = source["steps"][0]["run"]
        self.assertIn('select(.name == "nightly")', compare)
        self.assertIn('previous_sha=$(gh api "repos/$GITHUB_REPOSITORY/commits/$previous" --jq .sha)', compare)
        self.assertIn('[[ "$previous_sha" != "$GITHUB_SHA" ]]', compare)
        for platform in ("macos", "windows"):
            self.assertEqual(jobs[f"package-{platform}"]["needs"], ["nightly-source", "version-guard"])
            self.assertIn("needs.nightly-source.outputs.changed == 'true'", jobs[f"package-{platform}"]["if"])
        notarize = next(step for step in jobs["package-macos"]["steps"] if step.get("run") == "script/bundle-mac notarize")
        self.assertIn("github.event_name == 'schedule'", notarize["if"])
        nightly = jobs["publish-nightly"]
        self.assertEqual(
            nightly["if"],
            "${{ !cancelled() && (github.event_name == 'schedule' || "
            "(github.event_name == 'workflow_dispatch' && github.ref == 'refs/heads/main' && inputs.nightly)) && "
            "needs.package-macos.result == 'success' && needs.package-windows.result == 'success' }}",
        )
        self.assertIn("nightly", triggers["workflow_dispatch"]["inputs"])
        self.assertEqual(nightly["permissions"], {"contents": "write"})
        self.assertEqual(nightly["needs"], ["package-macos", "package-windows"])
        run = nightly["steps"][-1]["run"]
        self.assertIn("notes='Automated nightly build of main. Not a stable release.'", run)
        self.assertIn("--prerelease --latest=false", run)
        self.assertIn('stamp=$(date -u +%Y%m%d-%H%M%S)', run)
        self.assertIn(
            'tag="v${BASH_REMATCH[1]}.${BASH_REMATCH[2]}.$((BASH_REMATCH[3] + 1))-nightly.$stamp"',
            run,
        )
        self.assertIn('gh api "repos/$GITHUB_REPOSITORY/git/tags" --method POST --input -', run)
        self.assertIn('gh api "repos/$GITHUB_REPOSITORY/git/refs" --method POST', run)
        self.assertIn('gh release create "$tag" "$zip" "$setup" --verify-tag', run)
        self.assertNotIn("gh release create nightly", run)

    def test_platform_checks_run_on_every_main_push_and_keep_other_triggers(self):
        workflows = Path(__file__).resolve().parents[1] / "workflows"
        ci = yaml.safe_load((workflows / "ci.yml").read_text())
        self.assertEqual(ci[True]["push"], {"branches": ["main"], "tags": ["v*"]})
        self.assertIsNone(ci[True]["pull_request"])
        check = ci["jobs"]["check"]
        self.assertEqual(check["runs-on"], "${{ inputs.runner || 'ubuntu-latest' }}")
        self.assertIn("just check", [step.get("run") for step in check["steps"]])
        self.assertNotIn("script/bundle-windows", [step.get("run") for step in check["steps"]])
        platform = yaml.safe_load((workflows / "platform-checks.yml").read_text())
        self.assertEqual(platform[True]["push"], {"branches": ["main"], "tags": ["v*"]})
        self.assertTrue(platform[True]["pull_request"]["paths"])
        self.assertIn("workflow_dispatch", platform[True])
        check = platform["jobs"]["check"]
        self.assertEqual(check["uses"], "./.github/workflows/ci.yml")
        self.assertEqual(check["strategy"]["matrix"]["os"], ["macos-latest", "windows-latest"])

    def test_only_superseded_pull_requests_are_cancelled(self):
        workflows = Path(__file__).resolve().parents[1] / "workflows"
        for name in ("ci", "platform-checks", "large-graph"):
            with self.subTest(workflow=name):
                config = yaml.safe_load((workflows / f"{name}.yml").read_text())
                concurrency = config["concurrency"]
                self.assertEqual(concurrency["cancel-in-progress"], "${{ github.event_name == 'pull_request' }}")
                self.assertTrue(concurrency["group"].startswith(name + "-"))
                self.assertIn("github.event.pull_request.number || github.run_id", concurrency["group"])
                if name == "ci":
                    self.assertIn("inputs.runner", concurrency["group"])
                    self.assertEqual(config["env"]["CARGO_PROFILE_DEV_DEBUG"], "0")

    def test_package_jobs_verify_native_wheels_before_pypi_upload(self):
        workflow = Path(__file__).resolve().parents[1] / "workflows/release.yml"
        jobs = yaml.safe_load(workflow.read_text())["jobs"]
        guard = jobs["version-guard"]
        self.assertIn("startsWith(inputs.release_tag, 'v')", guard["if"])
        publish = jobs["pypi-publish"]
        self.assertEqual(publish["needs"], ["version-guard", "package-macos", "package-windows"])
        self.assertEqual(publish["permissions"], {"id-token": "write"})
        self.assertEqual(publish["environment"]["name"], "pypi")
        for platform, target in (("macos", "aarch64-apple-darwin"), ("windows", "x86_64-pc-windows-msvc")):
            with self.subTest(platform=platform):
                steps = jobs[f"package-{platform}"]["steps"]
                build, verify, upload = steps[-3:]
                self.assertTrue(build["uses"].startswith("PyO3/maturin-action@"))
                self.assertNotIn("target", build["with"])
                self.assertIn(" -m pip install --no-index target/wheels/*.whl", verify["run"])
                self.assertIn(" --help", verify["run"])
                self.assertEqual(upload["with"]["name"], f"wheels-{target}")
                self.assertEqual(upload["with"]["if-no-files-found"], "error")
                for step in (build, verify, upload):
                    self.assertEqual(step["if"], "needs.version-guard.result == 'success'")

    @staticmethod
    def upload_step(job):
        return next(step for step in job["steps"] if step.get("uses", "").startswith("actions/upload-artifact@"))


if __name__ == "__main__":
    unittest.main()
