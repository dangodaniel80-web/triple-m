#!/usr/bin/env python3
"""Security checks for the triple-m repository.

Run:  python3 tools/check_skill.py [repo_root]

Fails (exit 1) when:
  repo-layout      the repo holds anything outside a fixed list of top-level entries, or the plugin
                   folder holds anything but its two manifests
                   (this keeps out hooks, MCP servers, commands, agents and other files a Claude
                   Code plugin could execute or load)
  plugin-manifest  a plugin manifest has a key outside a fixed list (for example hooks or
                   mcpServers), a plugin entry points anywhere but this repo, or the JSON is invalid
  invisible-chars  any text file contains invisible formatting characters or variation selectors
  secrets          any text file contains something that looks like a common credential format
  license          the root LICENSE file is missing

Standard library only.
"""

from __future__ import annotations

import json
import os
import re
import sys
import unicodedata
from pathlib import Path
from typing import Iterator, NamedTuple

PLUGIN_DIR = ".claude-plugin"

# Top-level entries allowed in the repo. Anything else (hooks/, .mcp.json, commands/,
# agents/, bin/, settings.json, ...) fails, because a Claude Code plugin can run or load it.
TOP_LEVEL_ALLOWED = {
    PLUGIN_DIR, ".github", "skills", "tools", "crates", "docs",
    "README.md", "SECURITY.md", "LICENSE", ".gitignore",
    "Cargo.toml", "Cargo.lock", "problems.json", ".env.example",
}
# Local-only, git-ignored entries that are never published. Their names are not checked
# against the allowlist. Note: a file listed here is still scanned for secrets, and a
# folder listed here is not walked at all (build output in target/ is never scanned).
TOP_LEVEL_IGNORED = {".git", ".superpowers", "target", ".triple-m", ".env"}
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


def _iter_files(root: Path) -> Iterator[Path]:
    """Every file in the repo except git metadata and local scratch. Never follows symlinks.

    Python bytecode caches are skipped.
    """
    for dirpath, dirnames, filenames in os.walk(root, followlinks=False):
        here = Path(dirpath)
        if here == root:
            dirnames[:] = [d for d in dirnames if d not in TOP_LEVEL_IGNORED]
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


def check_license(root: Path) -> list[Problem]:
    """The MIT text must be at the repo root so GitHub and installers can show it."""
    root_license = root / "LICENSE"
    if not root_license.is_file() or _read_text(root_license) is None:
        return [Problem("license", "LICENSE", 0, "LICENSE is missing")]
    return []


def check_repo(root: Path) -> list[Problem]:
    root = Path(root)
    problems: list[Problem] = []
    for check in (
        check_license,
        check_repo_layout,
        check_plugin_manifest,
        check_invisible_chars,
        check_secrets,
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
