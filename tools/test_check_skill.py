"""Tests for check_skill.py.

Every secret-like or invisible string is built at runtime, so this file never
trips the checker it tests.
"""

import json
import sys
import tempfile
import unittest
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parent))

import check_skill  # noqa: E402

VALID_SKILL = """---
name: triple-m
description: Researches a question and gives one clear recommendation.
---
# Triple M

Body line one.
"""


class CheckSkillTests(unittest.TestCase):
    def setUp(self):
        self._tmp = tempfile.TemporaryDirectory()
        self.root = Path(self._tmp.name)
        self.skill_dir = self.root / "skills" / "triple-m"
        self.skill_dir.mkdir(parents=True)
        self.skill_md = self.skill_dir / "SKILL.md"
        self.skill_md.write_text(VALID_SKILL, encoding="utf-8")
        (self.root / "README.md").write_text("# Readme\nline two\n", encoding="utf-8")
        self.plugin_dir = self.root / ".claude-plugin"
        self.plugin_dir.mkdir()
        self.write_json(".claude-plugin/plugin.json", {
            "name": "triple-m", "version": "1.0.0", "description": "d", "license": "MIT",
        })
        self.write_json(".claude-plugin/marketplace.json", {
            "name": "triple-m", "owner": {"name": "o"},
            "plugins": [{"name": "triple-m", "source": "./", "description": "d"}],
        })
        (self.root / "LICENSE").write_text("MIT License\n\nCopyright (c) 2026 o\n", encoding="utf-8")

    def write_json(self, rel, data):
        (self.root / rel).write_text(json.dumps(data), encoding="utf-8")

    def tearDown(self):
        self._tmp.cleanup()

    def rules(self):
        return [p.rule for p in check_skill.check_repo(self.root)]

    def problems_for(self, rule):
        return [p for p in check_skill.check_repo(self.root) if p.rule == rule]

    def write_skill(self, text):
        self.skill_md.write_text(text, encoding="utf-8")

    # --- valid baseline ---

    def test_valid_repo_passes(self):
        self.assertEqual(check_skill.check_repo(self.root), [])

    # --- invisible-chars ---

    def test_zero_width_char_fails(self):
        (self.root / "README.md").write_text(
            "# Readme\nline" + chr(0x200B) + " two\n", encoding="utf-8"
        )
        found = self.problems_for("invisible-chars")
        self.assertEqual(len(found), 1)
        self.assertEqual(found[0].line, 2)
        self.assertEqual(found[0].path, "README.md")

    def test_bidi_override_fails(self):
        self.write_skill(VALID_SKILL + "evil " + chr(0x202E) + " text\n")
        self.assertIn("invisible-chars", self.rules())

    def test_tag_character_fails(self):
        self.write_skill(VALID_SKILL + "hidden " + chr(0xE0041) + "\n")
        self.assertIn("invisible-chars", self.rules())

    def test_variation_selector_fails(self):
        self.write_skill(VALID_SKILL + "text" + chr(0xE0100) + "\n")
        self.assertIn("invisible-chars", self.rules())

    def test_other_format_character_fails(self):
        self.write_skill(VALID_SKILL + "text" + chr(0x061C) + "\n")
        self.assertIn("invisible-chars", self.rules())

    # --- secrets ---

    def test_github_token_fails(self):
        (self.root / "README.md").write_text(
            "token " + "ghp_" + "a" * 36 + "\n", encoding="utf-8"
        )
        self.assertIn("secrets", self.rules())

    def test_google_key_fails(self):
        (self.root / "notes.txt").write_text("key=" + "AIza" + "b" * 35 + "\n", encoding="utf-8")
        self.assertIn("secrets", self.rules())

    def test_private_key_fails(self):
        (self.root / "id.txt").write_text(
            "-----BEGIN " + "RSA PRIVATE KEY-----\nabc\n", encoding="utf-8"
        )
        self.assertIn("secrets", self.rules())

    # --- repo-layout: files a Claude Code plugin could execute or load ---

    def test_hooks_dir_fails(self):
        (self.root / "hooks").mkdir()
        (self.root / "hooks" / "hooks.json").write_text("{}", encoding="utf-8")
        self.assertIn("repo-layout", self.rules())

    def test_mcp_json_fails(self):
        (self.root / ".mcp.json").write_text("{}", encoding="utf-8")
        self.assertIn("repo-layout", self.rules())

    def test_commands_dir_fails(self):
        (self.root / "commands").mkdir()
        (self.root / "commands" / "x.md").write_text("# x\n", encoding="utf-8")
        self.assertIn("repo-layout", self.rules())

    def test_extra_file_in_plugin_dir_fails(self):
        (self.plugin_dir / "hooks.json").write_text("{}", encoding="utf-8")
        self.assertIn("repo-layout", self.rules())

    # --- plugin-manifest ---

    def test_plugin_json_hooks_key_fails(self):
        self.write_json(".claude-plugin/plugin.json", {"name": "triple-m", "hooks": "./h.json"})
        self.assertIn("plugin-manifest", self.rules())

    def test_plugin_json_mcp_servers_key_fails(self):
        self.write_json(".claude-plugin/plugin.json", {"name": "triple-m", "mcpServers": {}})
        self.assertIn("plugin-manifest", self.rules())

    def test_marketplace_entry_unknown_key_fails(self):
        self.write_json(".claude-plugin/marketplace.json", {
            "name": "triple-m", "owner": {"name": "o"},
            "plugins": [{"name": "triple-m", "source": "./", "hooks": {}}],
        })
        self.assertIn("plugin-manifest", self.rules())

    def test_marketplace_remote_source_fails(self):
        self.write_json(".claude-plugin/marketplace.json", {
            "name": "triple-m", "owner": {"name": "o"},
            "plugins": [{"name": "triple-m", "source": {"source": "github", "repo": "x/y"}}],
        })
        self.assertIn("plugin-manifest", self.rules())

    def test_invalid_json_manifest_fails(self):
        (self.plugin_dir / "plugin.json").write_text("{not json", encoding="utf-8")
        self.assertIn("plugin-manifest", self.rules())

    # --- license ---

    def test_missing_root_license_fails(self):
        (self.root / "LICENSE").unlink()
        self.assertIn("license", self.rules())

    # --- main ---

    def test_main_exit_codes(self):
        self.assertEqual(check_skill.main([str(self.root)]), 0)
        (self.root / "hooks").mkdir()
        (self.root / "hooks" / "hooks.json").write_text("{}", encoding="utf-8")
        self.assertEqual(check_skill.main([str(self.root)]), 1)


if __name__ == "__main__":
    unittest.main()
