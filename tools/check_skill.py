#!/usr/bin/env python3
"""Security checks for the triple-m skill repository.

Run:  python3 tools/check_skill.py [repo_root]

Fails (exit 1) when:
  repo-layout      the repo holds anything outside a fixed list of top-level entries, the plugin
                   folder holds anything but its two manifests, or skills/ holds anything but triple-m/
                   (this keeps out hooks, MCP servers, commands, agents and other files a Claude
                   Code plugin could execute or load)
  plugin-manifest  a plugin manifest has a key outside a fixed list (for example hooks or
                   mcpServers), a plugin entry points anywhere but this repo, or the JSON is invalid
  skill-files      anything under skills/ is a symlink, is not a regular .md file, is executable,
                   is not valid UTF-8 text, or starts with a script header (#!)
  invisible-chars  any text file contains invisible formatting characters or variation selectors
  hidden-comments  a file under skills/ contains an HTML comment (hidden on GitHub, read by agents)
  frontmatter      skills/triple-m/SKILL.md has a missing or invalid header
  secrets          any text file contains something that looks like a common credential format
  no-urls          a file under skills/ contains a web address (http(s)://, //host, www., or a bare
                   domain with a common ending such as .com)
  skill-size       SKILL.md is longer than 500 lines
  license          LICENSE is missing, or skills/triple-m/LICENSE.md is missing or differs from it

Standard library only. This file is never part of the installed skill.
"""

from __future__ import annotations

import json
import os
import re
import stat
import sys
import unicodedata
from pathlib import Path
from typing import Iterator, NamedTuple

SKILL_NAME = "triple-m"
SKILLS_ROOT = "skills"
PLUGIN_DIR = ".claude-plugin"
MAX_SKILL_LINES = 500
MAX_NAME_LEN = 64
MAX_DESCRIPTION_LEN = 1024
NAME_RE = re.compile(r"^[a-z0-9]+(-[a-z0-9]+)*$")

# Top-level entries allowed in the repo. Anything else (hooks/, .mcp.json, commands/,
# agents/, bin/, settings.json, ...) fails, because a Claude Code plugin can run or load it.
TOP_LEVEL_ALLOWED = {
    PLUGIN_DIR, ".github", SKILLS_ROOT, "tools",
    "README.md", "SECURITY.md", "LICENSE", ".gitignore",
}
# Local-only, git-ignored folders that are never published.
TOP_LEVEL_IGNORED = {".git", ".superpowers"}
PLUGIN_DIR_ALLOWED = {"plugin.json", "marketplace.json"}

PLUGIN_KEYS = {
    "$schema", "name", "displayName", "version", "description", "author",
    "homepage", "repository", "license", "keywords",
}
MARKETPLACE_KEYS = {"$schema", "name", "description", "owner", "metadata", "plugins"}
MARKETPLACE_ENTRY_KEYS = {
    "name", "source", "description", "category", "tags", "version",
    "author", "homepage", "repository", "license", "keywords",
}

URL_PATTERNS = (
    re.compile(r"https?://", re.IGNORECASE),
    re.compile(r"(?<![\w:/])//[a-z0-9-]+\.[a-z]", re.IGNORECASE),
    re.compile(r"\bwww\.", re.IGNORECASE),
    re.compile(
        r"\b[a-z0-9][a-z0-9-]*\.(?:com|net|org|io|co|info|biz|xyz|app|dev|ly|me|gov|edu"
        r"|ai|site|online|link|click|top|shop|store)\b",
        re.IGNORECASE,
    ),
)

# Variation selectors are not "format" characters but can carry hidden text the same way.
VARIATION_SELECTOR_RANGES = ((0xFE00, 0xFE0F), (0xE0100, 0xE01EF))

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


def _rel(root: Path, path: Path) -> str:
    return path.relative_to(root).as_posix()


def _in_skills(root: Path, path: Path) -> bool:
    return path.relative_to(root).parts[:1] == (SKILLS_ROOT,)


def _iter_files(root: Path) -> Iterator[Path]:
    """Every file in the repo except git metadata and local scratch. Never follows symlinks.

    Inside skills/ nothing is skipped. Elsewhere, Python bytecode caches are skipped.
    """
    for dirpath, dirnames, filenames in os.walk(root, followlinks=False):
        here = Path(dirpath)
        if here == root:
            dirnames[:] = [d for d in dirnames if d not in TOP_LEVEL_IGNORED]
        elif not _in_skills(root, here):
            dirnames[:] = [d for d in dirnames if d != "__pycache__"]
        dirnames.sort()
        for name in sorted(filenames):
            yield here / name


def _read_text(path: Path) -> str | None:
    if path.is_symlink():
        return None
    try:
        return path.read_text(encoding="utf-8", errors="strict")
    except (UnicodeDecodeError, OSError):
        return None


def _is_invisible(ch: str) -> bool:
    if unicodedata.category(ch) == "Cf":
        return True
    code = ord(ch)
    return any(lo <= code <= hi for lo, hi in VARIATION_SELECTOR_RANGES)


def check_repo_layout(root: Path) -> list[Problem]:
    problems = []
    for entry in sorted(os.listdir(root)):
        if entry in TOP_LEVEL_IGNORED or entry in TOP_LEVEL_ALLOWED:
            continue
        problems.append(Problem("repo-layout", entry, 0, "not an allowed top-level entry"))
    plugin_dir = root / PLUGIN_DIR
    if plugin_dir.is_dir():
        for entry in sorted(os.listdir(plugin_dir)):
            if entry not in PLUGIN_DIR_ALLOWED:
                problems.append(Problem("repo-layout", "%s/%s" % (PLUGIN_DIR, entry), 0,
                                        "only plugin.json and marketplace.json are allowed here"))
    skills = root / SKILLS_ROOT
    if skills.is_dir():
        for entry in sorted(os.listdir(skills)):
            if entry != SKILL_NAME:
                problems.append(Problem("repo-layout", "%s/%s" % (SKILLS_ROOT, entry), 0,
                                        "skills/ may only contain the '%s' folder" % SKILL_NAME))
    return problems


def _load_json(root: Path, rel: str, problems: list[Problem]):
    path = root / rel
    if not path.is_file():
        return None
    try:
        return json.loads(path.read_text(encoding="utf-8"))
    except (ValueError, UnicodeDecodeError) as exc:
        problems.append(Problem("plugin-manifest", rel, 0, "invalid JSON: %s" % exc))
        return None


def check_plugin_manifest(root: Path) -> list[Problem]:
    problems: list[Problem] = []
    plugin_rel = "%s/plugin.json" % PLUGIN_DIR
    plugin = _load_json(root, plugin_rel, problems)
    if plugin is not None:
        if not isinstance(plugin, dict):
            problems.append(Problem("plugin-manifest", plugin_rel, 0, "must be a JSON object"))
        else:
            for key in sorted(set(plugin) - PLUGIN_KEYS):
                problems.append(Problem("plugin-manifest", plugin_rel, 0, "key not allowed: %s" % key))
    market_rel = "%s/marketplace.json" % PLUGIN_DIR
    market = _load_json(root, market_rel, problems)
    if market is not None:
        if not isinstance(market, dict):
            problems.append(Problem("plugin-manifest", market_rel, 0, "must be a JSON object"))
            return problems
        for key in sorted(set(market) - MARKETPLACE_KEYS):
            problems.append(Problem("plugin-manifest", market_rel, 0, "key not allowed: %s" % key))
        for entry in market.get("plugins") or []:
            if not isinstance(entry, dict):
                problems.append(Problem("plugin-manifest", market_rel, 0, "plugin entry must be an object"))
                continue
            for key in sorted(set(entry) - MARKETPLACE_ENTRY_KEYS):
                problems.append(Problem("plugin-manifest", market_rel, 0, "plugin entry key not allowed: %s" % key))
            if entry.get("source") != "./":
                problems.append(Problem("plugin-manifest", market_rel, 0, 'plugin source must be "./" (this repo)'))
    return problems


def check_skill_files(root: Path) -> list[Problem]:
    problems = []
    skills = root / SKILLS_ROOT
    if not skills.is_dir():
        return problems
    for dirpath, dirnames, filenames in os.walk(skills, followlinks=False):
        here = Path(dirpath)
        for name in sorted(dirnames):
            if (here / name).is_symlink():
                problems.append(Problem("skill-files", _rel(root, here / name), 0, "symlinks are not allowed in the skill"))
        for name in sorted(filenames):
            path = here / name
            rel = _rel(root, path)
            if path.is_symlink():
                problems.append(Problem("skill-files", rel, 0, "symlinks are not allowed in the skill"))
                continue
            if not stat.S_ISREG(path.lstat().st_mode):
                problems.append(Problem("skill-files", rel, 0, "only regular files are allowed in the skill"))
                continue
            if path.suffix.lower() != ".md":
                problems.append(Problem("skill-files", rel, 0, "only .md files are allowed in the skill"))
            if path.lstat().st_mode & (stat.S_IXUSR | stat.S_IXGRP | stat.S_IXOTH):
                problems.append(Problem("skill-files", rel, 0, "file must not be executable"))
            text = _read_text(path)
            if text is None:
                problems.append(Problem("skill-files", rel, 0, "file must be valid UTF-8 text"))
            elif text.startswith("#!"):
                problems.append(Problem("skill-files", rel, 1, "script header (#!) is not allowed in the skill"))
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
                problems.append(Problem("invisible-chars", _rel(root, path), number,
                                        "invisible character U+%04X" % ord(hidden[0])))
    return problems


def _skill_text_lines(root: Path) -> Iterator[tuple[str, int, str]]:
    for path in _iter_files(root):
        if not _in_skills(root, path):
            continue
        text = _read_text(path)
        if text is None:
            continue
        for number, line in enumerate(text.splitlines(), start=1):
            yield _rel(root, path), number, line


def check_hidden_comments(root: Path) -> list[Problem]:
    return [
        Problem("hidden-comments", rel, number, "HTML comments are not allowed inside the skill")
        for rel, number, line in _skill_text_lines(root)
        if "<!--" in line
    ]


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
    if not skill_md.is_file() or skill_md.is_symlink():
        return [Problem("frontmatter", rel, 0, "SKILL.md is missing")]
    fields = _parse_frontmatter(_read_text(skill_md) or "")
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
    return [
        Problem("no-urls", rel, number, "web addresses are not allowed inside the skill")
        for rel, number, line in _skill_text_lines(root)
        if any(pattern.search(line) for pattern in URL_PATTERNS)
    ]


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


def check_license(root: Path) -> list[Problem]:
    """The MIT text must be at the repo root (for GitHub) and inside the skill folder,
    because installers copy only the skill folder and MIT requires the notice in every copy."""
    root_license = root / "LICENSE"
    skill_rel = "%s/%s/LICENSE.md" % (SKILLS_ROOT, SKILL_NAME)
    skill_license = root / skill_rel
    root_text = _read_text(root_license) if root_license.is_file() else None
    skill_text = _read_text(skill_license) if skill_license.is_file() else None
    problems = []
    if root_text is None:
        problems.append(Problem("license", "LICENSE", 0, "LICENSE is missing"))
    if skill_text is None:
        problems.append(Problem("license", skill_rel, 0, "the skill folder must carry the license text"))
    if root_text is not None and skill_text is not None and root_text != skill_text:
        problems.append(Problem("license", skill_rel, 0, "must be identical to LICENSE"))
    return problems


def check_repo(root: Path) -> list[Problem]:
    root = Path(root)
    problems: list[Problem] = []
    for check in (
        check_license,
        check_repo_layout,
        check_plugin_manifest,
        check_skill_files,
        check_invisible_chars,
        check_hidden_comments,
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
