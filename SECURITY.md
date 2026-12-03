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

The `agent` command runs a model in a loop. By default it is read-only: it can read the uncommitted change, the written rules and dependency files, and nothing else. With `--allow-changes` or `--autonomous` it can also read project files, write, replace text, delete, and run commands (which is how it installs). In `--allow-changes` mode you approve each change. In `--autonomous` mode you confirm once and it does not ask again. A snapshot is taken before the first change in both modes.

What is enforced in code: paths must be relative and inside the project, with no `..` and no symbolic links; `.git`, `.triple-m`, `.env` files and key files can be neither read nor changed; commands run with no shell, in the project folder, with a 2-minute limit and without environment variables whose names contain KEY, TOKEN, SECRET or PASSWORD; a list of dangerous programs is refused. Steps and model calls are capped. Credentials are removed from everything sent to the model.

What is not: this is not a sandbox. An approved command runs with your own permissions and may do things the program list does not name, or things a snapshot cannot undo. A model can be steered by text inside the files it reads (prompt injection). Use `--autonomous` only on work you can recover.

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
