#!/usr/bin/env python3
"""Security checks for the decide skill repository.

Run:  python3 tools/check_skill.py [repo_root]

Fails (exit 1) when:
  skill-files      anything under skills/ is not a .md file, or has an executable bit
  invisible-chars  any text file contains invisible or direction-changing characters
  frontmatter      skills/decide/SKILL.md has a missing or invalid header
  secrets          any text file contains something that looks like a credential
  no-urls          any file under skills/ contains a web link
  skill-size       SKILL.md is longer than 500 lines

Standard library only. This file is never part of the installed skill.
"""

from __future__ import annotations

import re
import stat
import sys
from pathlib import Path
from typing import Iterator, NamedTuple

SKILL_NAME = "decide"
SKILLS_ROOT = "skills"
MAX_SKILL_LINES = 500
MAX_NAME_LEN = 64
MAX_DESCRIPTION_LEN = 1024
NAME_RE = re.compile(r"^[a-z0-9]+(-[a-z0-9]+)*$")
URL_RE = re.compile(r"https?://", re.IGNORECASE)

# Directories that are never published (git metadata, local scratch, build output).
SKIP_DIRS = {".git", ".superpowers", "__pycache__", "node_modules", "dist"}

# Zero-width, direction-override and Unicode "tag" characters can hide
# instructions from a human reader while an AI agent still reads them.
INVISIBLE_RANGES = (
    (0x00AD, 0x00AD),  # soft hyphen
    (0x180E, 0x180E),  # Mongolian vowel separator
    (0x200B, 0x200F),  # zero-width space/joiners, LRM/RLM
    (0x202A, 0x202E),  # bidi embeddings and overrides
    (0x2060, 0x2064),  # word joiner, invisible operators
    (0x2066, 0x2069),  # bidi isolates
    (0xFEFF, 0xFEFF),  # zero-width no-break space / BOM
    (0xE0000, 0xE007F),  # tag characters
)

SECRET_PATTERNS = (
    ("AWS access key", re.compile(r"AKIA[0-9A-Z]{16}")),
    ("GitHub token", re.compile(r"gh[pousr]_[A-Za-z0-9]{36,}")),
    ("GitHub fine-grained token", re.compile(r"github_pat_[A-Za-z0-9_]{22,}")),
    ("Google API key", re.compile(r"AIza[0-9A-Za-z_\-]{35}")),
    ("Anthropic API key", re.compile(r"sk-ant-[A-Za-z0-9_\-]{20,}")),
    ("OpenAI-style API key", re.compile(r"sk-[A-Za-z0-9]{32,}")),
    ("Slack token", re.compile(r"xox[baprs]-[A-Za-z0-9-]{10,}")),
    ("private key", re.compile(r"-----BEGIN [A-Z ]*PRIVATE KEY-----")),
)


class Problem(NamedTuple):
    rule: str
    path: str
    line: int  # 0 when the problem is not tied to one line
    message: str


def _iter_files(root: Path) -> Iterator[Path]:
    for path in sorted(root.rglob("*")):
        rel_parts = path.relative_to(root).parts
        if any(part in SKIP_DIRS for part in rel_parts):
            continue
        if path.is_file():
            yield path


def _rel(root: Path, path: Path) -> str:
    return path.relative_to(root).as_posix()


def _read_text(path: Path) -> str | None:
    try:
        return path.read_text(encoding="utf-8")
    except (UnicodeDecodeError, OSError):
        return None


def _in_skills(root: Path, path: Path) -> bool:
    return path.relative_to(root).parts[:1] == (SKILLS_ROOT,)


def _is_invisible(ch: str) -> bool:
    code = ord(ch)
    return any(lo <= code <= hi for lo, hi in INVISIBLE_RANGES)


def check_skill_files(root: Path) -> list[Problem]:
    problems = []
    skills = root / SKILLS_ROOT
    if not skills.is_dir():
        return problems
    for path in _iter_files(skills):
        rel = _rel(root, path)
        if path.suffix.lower() != ".md":
            problems.append(Problem("skill-files", rel, 0, "only .md files are allowed in the skill"))
        if path.stat().st_mode & (stat.S_IXUSR | stat.S_IXGRP | stat.S_IXOTH):
            problems.append(Problem("skill-files", rel, 0, "file must not be executable"))
    return problems


def check_invisible_chars(root: Path) -> list[Problem]:
    problems = []
    for path in _iter_files(root):
        text = _read_text(path)
        if text is None:
            continue
        for number, line in enumerate(text.splitlines(), start=1):
            hidden = [ch for ch in line if _is_invisible(ch)]
            if hidden:
                problems.append(
                    Problem(
                        "invisible-chars",
                        _rel(root, path),
                        number,
                        "invisible character U+%04X" % ord(hidden[0]),
                    )
                )
    return problems


def _parse_frontmatter(text: str) -> dict[str, str] | None:
    lines = text.splitlines()
    if not lines or lines[0].strip() != "---":
        return None
    try:
        end = next(i for i in range(1, len(lines)) if lines[i].strip() == "---")
    except StopIteration:
        return None
    fields: dict[str, str] = {}
    i = 1
    while i < end:
        line = lines[i]
        i += 1
        if not line.strip() or line[0].isspace() or ":" not in line:
            continue
        key, value = line.split(":", 1)
        value = value.strip()
        if value in (">", "|", ">-", "|-"):
            block = []
            while i < end and (not lines[i].strip() or lines[i][0].isspace()):
                block.append(lines[i].strip())
                i += 1
            value = " ".join(part for part in block if part)
        elif len(value) >= 2 and value[0] == value[-1] and value[0] in "\"'":
            value = value[1:-1]
        fields[key.strip()] = value
    return fields


def check_frontmatter(root: Path) -> list[Problem]:
    skill_md = root / SKILLS_ROOT / SKILL_NAME / "SKILL.md"
    rel = "%s/%s/SKILL.md" % (SKILLS_ROOT, SKILL_NAME)
    if not skill_md.is_file():
        return [Problem("frontmatter", rel, 0, "SKILL.md is missing")]
    text = _read_text(skill_md)
    fields = _parse_frontmatter(text or "")
    if fields is None:
        return [Problem("frontmatter", rel, 1, "missing --- header block")]
    problems = []
    name = fields.get("name", "")
    description = fields.get("description", "")
    if not name:
        problems.append(Problem("frontmatter", rel, 0, "name is required"))
    else:
        if not NAME_RE.match(name) or len(name) > MAX_NAME_LEN:
            problems.append(Problem("frontmatter", rel, 0, "name must be lowercase letters, digits and hyphens, at most 64 characters"))
        if name != SKILL_NAME:
            problems.append(Problem("frontmatter", rel, 0, "name must match the folder name '%s'" % SKILL_NAME))
    if not description:
        problems.append(Problem("frontmatter", rel, 0, "description is required"))
    elif len(description) > MAX_DESCRIPTION_LEN:
        problems.append(Problem("frontmatter", rel, 0, "description is longer than 1024 characters"))
    return problems


def check_secrets(root: Path) -> list[Problem]:
    problems = []
    for path in _iter_files(root):
        text = _read_text(path)
        if text is None:
            continue
        for number, line in enumerate(text.splitlines(), start=1):
            for label, pattern in SECRET_PATTERNS:
                if pattern.search(line):
                    problems.append(Problem("secrets", _rel(root, path), number, "looks like a %s" % label))
    return problems


def check_no_urls(root: Path) -> list[Problem]:
    problems = []
    for path in _iter_files(root):
        if not _in_skills(root, path):
            continue
        text = _read_text(path)
        if text is None:
            continue
        for number, line in enumerate(text.splitlines(), start=1):
            if URL_RE.search(line):
                problems.append(Problem("no-urls", _rel(root, path), number, "web links are not allowed inside the skill"))
    return problems


def check_skill_size(root: Path) -> list[Problem]:
    skill_md = root / SKILLS_ROOT / SKILL_NAME / "SKILL.md"
    text = _read_text(skill_md) if skill_md.is_file() else None
    if text is None:
        return []
    count = len(text.splitlines())
    if count > MAX_SKILL_LINES:
        rel = "%s/%s/SKILL.md" % (SKILLS_ROOT, SKILL_NAME)
        return [Problem("skill-size", rel, 0, "%d lines; the limit is %d" % (count, MAX_SKILL_LINES))]
    return []


def check_repo(root: Path) -> list[Problem]:
    root = Path(root)
    problems: list[Problem] = []
    for check in (
        check_skill_files,
        check_invisible_chars,
        check_frontmatter,
        check_secrets,
        check_no_urls,
        check_skill_size,
    ):
        problems.extend(check(root))
    return problems


def main(argv: list[str]) -> int:
    root = Path(argv[0]) if argv else Path(".")
    problems = check_repo(root)
    for p in problems:
        print("FAIL [%s] %s:%d: %s" % (p.rule, p.path, p.line, p.message))
    if problems:
        return 1
    print("OK: all checks passed")
    return 0


if __name__ == "__main__":
    sys.exit(main(sys.argv[1:]))
