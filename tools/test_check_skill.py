"""Tests for check_skill.py.

Every secret-like or invisible string is built at runtime, so this file never
trips the checker it tests.
"""

import os
import stat
import sys
import tempfile
import unittest
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parent))

import check_skill  # noqa: E402

VALID_SKILL = """---
name: decide
description: Researches a question and gives one clear recommendation.
---
# Decide

Body line one.
"""


class CheckSkillTests(unittest.TestCase):
    def setUp(self):
        self._tmp = tempfile.TemporaryDirectory()
        self.root = Path(self._tmp.name)
        self.skill_dir = self.root / "skills" / "decide"
        self.skill_dir.mkdir(parents=True)
        self.skill_md = self.skill_dir / "SKILL.md"
        self.skill_md.write_text(VALID_SKILL, encoding="utf-8")
        (self.root / "README.md").write_text("# Readme\nline two\n", encoding="utf-8")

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

    # --- skill-files ---

    def test_script_in_skill_folder_fails(self):
        (self.skill_dir / "run.sh").write_text("echo hi\n", encoding="utf-8")
        self.assertIn("skill-files", self.rules())

    def test_executable_bit_fails(self):
        mode = self.skill_md.stat().st_mode
        os.chmod(self.skill_md, mode | stat.S_IXUSR | stat.S_IXGRP | stat.S_IXOTH)
        self.assertIn("skill-files", self.rules())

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

    # --- frontmatter ---

    def test_missing_frontmatter_fails(self):
        self.write_skill("# Decide\n\nNo header here.\n")
        self.assertIn("frontmatter", self.rules())

    def test_name_mismatch_fails(self):
        self.write_skill(VALID_SKILL.replace("name: decide", "name: decider"))
        self.assertIn("frontmatter", self.rules())

    def test_bad_name_chars_fails(self):
        self.write_skill(VALID_SKILL.replace("name: decide", "name: Decide_It"))
        self.assertIn("frontmatter", self.rules())

    def test_description_too_long_fails(self):
        long_desc = "x" * 1025
        self.write_skill(
            VALID_SKILL.replace(
                "description: Researches a question and gives one clear recommendation.",
                "description: " + long_desc,
            )
        )
        self.assertIn("frontmatter", self.rules())

    def test_missing_description_fails(self):
        self.write_skill(
            VALID_SKILL.replace(
                "description: Researches a question and gives one clear recommendation.\n",
                "",
            )
        )
        self.assertIn("frontmatter", self.rules())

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

    # --- no-urls ---

    def test_url_in_skill_fails(self):
        self.write_skill(VALID_SKILL + "See " + "https" + "://example.com for more.\n")
        self.assertIn("no-urls", self.rules())

    def test_url_in_readme_allowed(self):
        (self.root / "README.md").write_text(
            "# Readme\nSee " + "https" + "://example.com\n", encoding="utf-8"
        )
        self.assertNotIn("no-urls", self.rules())

    # --- skill-size ---

    def test_skill_md_too_long_fails(self):
        header = "---\nname: decide\ndescription: d\n---\n"
        body_lines = 501 - header.count("\n")
        self.write_skill(header + "line\n" * body_lines)
        self.assertIn("skill-size", self.rules())

    # --- main ---

    def test_main_exit_codes(self):
        self.assertEqual(check_skill.main([str(self.root)]), 0)
        (self.skill_dir / "run.sh").write_text("echo hi\n", encoding="utf-8")
        self.assertEqual(check_skill.main([str(self.root)]), 1)


if __name__ == "__main__":
    unittest.main()
