# Security

## Status

Triple M is being rebuilt from an instructions-only skill into a program that runs code, calls AI APIs and reads local files. A new threat model will be written before the first working release. Until then, this repository has no supported version.

## Repo protections

- **Automatic check on every push and pull request** (`.github/workflows/check.yml`, using `tools/check_skill.py`). It fails if:
  - the repo holds anything outside a fixed list of top-level files and folders. This keeps out files a Claude Code plugin could run or load, such as a `.claude-plugin/` folder, `hooks/`, `.mcp.json` and `commands/`. Triple M is a program, not a plugin.
  - any text file contains invisible formatting characters or variation selectors
  - any text file contains something that looks like one of 9 common credential formats, including Groq keys
  - the root `LICENSE` file is missing
- **The check doesn't block anything by itself.** It marks a change as failing. Branch protection (step 1 of the checklist) is what stops a failing change from reaching `main`.
- **Locked-down automation.** The check runs with a read-only token.

## What the agent can and cannot do

The `agent` command runs a model in a loop. Version 1 is read-only. It can read the uncommitted change, the written rules and dependency files. It cannot write files, delete files, run commands or install anything, and it has no tool for any of these. Its steps and model calls are capped in code. Credentials are removed from everything it sends.

## Maintainer checklist

These settings need the repo owner's GitHub account. Do them once.

1. **Protect `main`:**
   1. Go to Settings → Rules → Rulesets → New ruleset → New branch ruleset.
   2. Name it `protect-main`, set Enforcement to **Active**, and under Target branches add **Include default branch**.
   3. Tick **Restrict deletions** and **Block force pushes**.
   4. Tick **Require status checks to pass**, then add the check named `check`.
   5. Save.
2. **Turn on security features:** go to Settings → Security → Advanced Security (called "Code security" on some accounts) and enable:
   - **Private vulnerability reporting**
   - **Secret Protection**, also called Secret scanning
   - **Push protection**
   - **Dependabot alerts**
3. **Turn on two-factor login:** click your profile picture → Settings → Password and authentication → **Enable two-factor authentication**. Use an authenticator app or a security key, not SMS.
4. **Review every change** before merging.

## Reporting a vulnerability

Please **don't open a public issue** for security problems. Use GitHub's private reporting instead:
1. Go to this repo's **Security** tab.
2. Click **Report a vulnerability**.
3. Describe what you found and how to reproduce it.

## Supported versions

None yet. The rebuild has not shipped a release.
