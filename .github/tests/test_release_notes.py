import http.server
import json
import os
from pathlib import Path
import subprocess
import tempfile
import threading
import unittest


SCRIPT = Path(__file__).resolve().parents[2] / "script" / "release-notes"
MARKER = "<!-- lang:zh -->"


class ReleaseNotesTest(unittest.TestCase):
    def setUp(self):
        directory = tempfile.TemporaryDirectory()
        self.addCleanup(directory.cleanup)
        self.repo = Path(directory.name)
        self.prompts = []
        self.answers = []
        prompts, answers = self.prompts, self.answers

        class DeepSeek(http.server.BaseHTTPRequestHandler):
            def do_POST(self):
                request = json.loads(self.rfile.read(int(self.headers["Content-Length"])))
                prompts.append(request["messages"][0]["content"])
                code, body = answers.pop(0) if answers else (500, {})
                self.send_response(code)
                self.send_header("Content-Type", "application/json")
                self.end_headers()
                self.wfile.write(json.dumps(body).encode())

            def log_message(self, *_):
                pass

        server = http.server.HTTPServer(("127.0.0.1", 0), DeepSeek)
        self.addCleanup(server.server_close)
        thread = threading.Thread(target=server.serve_forever)
        thread.start()
        self.addCleanup(thread.join)
        self.addCleanup(server.shutdown)
        self.url = f"http://127.0.0.1:{server.server_port}/chat/completions"

        self.git("init", "-q")
        self.git("commit", "--allow-empty", "-qm", "Before previous release")
        self.git("tag", "v0.1.0")
        self.git("commit", "--allow-empty", "-qm", "Edit repeaters")
        self.git("tag", "v0.2.0")
        self.git("tag", "v0.2.1")
        self.git("commit", "--allow-empty", "-qm", "After the release tag")

    def git(self, *args):
        subprocess.run(
            ["git", "-c", "user.name=Test", "-c", "user.email=test@example.com", *args],
            cwd=self.repo,
            check=True,
        )

    def generate(self, key="test-key", tag="v0.2.0"):
        output = self.repo / "notes.md"
        result = subprocess.run(
            ["bash", str(SCRIPT), tag, str(output)],
            cwd=self.repo,
            env={**os.environ, "DEEPSEEK_URL": self.url, "DEEPSEEK_API_KEY": key},
            check=True,
            capture_output=True,
            text=True,
        )
        return output.read_text(), result.stdout

    def test_writes_english_then_chinese_for_the_tagged_commit_range(self):
        english, chinese = "### Added\n\n- Edit repeaters.", "### 新增\n\n- 编辑重复规则。"
        for content in (english, chinese):
            self.answers.append((200, {"choices": [{"finish_reason": "stop", "message": {"content": content}}]}))
        body, log = self.generate()
        self.assertEqual(body, f"{english}\n\n{MARKER}\n\n{chinese}\n")
        self.assertNotIn("::warning::", log)
        generate, translate = self.prompts
        self.assertIn("Edit repeaters", generate)
        self.assertNotIn("Before previous release", generate)
        self.assertNotIn("After the release tag", generate)
        self.assertIn(english, translate)

    def test_missing_key_warns_and_does_not_call_deepseek(self):
        body, log = self.generate(key="")
        self.assertEqual(body, "### Changes\n\n- Edit repeaters\n")
        self.assertIn("::warning::DEEPSEEK_API_KEY is not configured", log)
        self.assertEqual(self.prompts, [])

    def test_api_failure_or_blank_translation_falls_back_to_commit_subjects(self):
        for answers in (
            [(402, {"error": {"message": "Insufficient balance"}})],
            [(200, {"choices": [{"finish_reason": "stop", "message": {"content": note}}]}) for note in ("English", "  \n")],
        ):
            with self.subTest(answers=answers):
                self.answers[:] = answers
                body, log = self.generate()
                self.assertEqual(body, "### Changes\n\n- Edit repeaters\n")
                self.assertIn("::warning::DeepSeek did not return both languages", log)
                self.assertEqual(self.answers, [])

    def test_truncated_translation_falls_back_to_commit_subjects(self):
        self.answers[:] = [
            (200, {"choices": [{"finish_reason": "stop", "message": {"content": "English"}}]}),
            (200, {"choices": [{"finish_reason": "length", "message": {"content": "中文截断"}}]}),
        ]
        body, log = self.generate()
        self.assertEqual(body, "### Changes\n\n- Edit repeaters\n")
        self.assertIn("::warning::DeepSeek did not return both languages", log)
        self.assertEqual(self.answers, [])

    def test_tags_on_the_same_commit_do_not_call_deepseek(self):
        body, _ = self.generate(tag="v0.2.1")
        self.assertEqual(body, "### Changes\n\n- No new commits.\n")
        self.assertEqual(self.prompts, [])
