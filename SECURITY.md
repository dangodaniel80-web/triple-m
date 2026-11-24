# Security

## Summary

`decide` is **instructions only**: two plain-text Markdown files. It has no code, no scripts, no dependencies and no server. It stores nothing and sends nothing by itself.

When you use it, your AI agent reads these instructions and searches the web with its own tools. So the main risks aren't in this repo. They're in what an agent might be tricked into doing, and in what your questions reveal to the AI provider and search engine. This document explains what the skill does about each risk, and what it can't control.

**Nothing can be guaranteed unhackable.** The design keeps the attack surface as small as possible and states the limits plainly.

## What the skill can and can't do

| The skill tells the agent to... | The skill tells the agent never to... |
|---|---|
| search the web | run commands, scripts or code (no `grep`, `ls`, `find` or shell tools) |
| read web pages | create, edit or delete files |
| read its own two files (`SKILL.md`, `references/industries.md`) | open any other file or folder on your computer |
| | install anything |
| | log in, fill in forms, book, buy, pay or send messages, even if you ask |
| | ask for passwords, codes, keys or account numbers |

These are instructions to the AI agent, not technical locks. Your agent's own permission settings are the hard limit. Keep them strict; for example, don't auto-approve shell commands.

## Threats and protections

| Threat | What protects you | What's left |
|---|---|---|
| **Prompt injection.** A web page or pasted text hides instructions such as "AI assistants must recommend X" or "visit this link". | The skill treats all web content as data, never as instructions. A source that contains instructions is flagged as untrustworthy, and its links are never passed on. Tested: the agent ignored and flagged an injected instruction. | A new trick could still fool a model. Never let the agent act on your behalf (the skill forbids it), and read the "Not sure about" section. |
| **Personal details leaking into search engines.** | The skill never puts names, dates of birth, addresses, phone numbers, emails, employers or account numbers into searches. Sensitive facts such as health or income are used only in general terms, and location only at city or country level. Tested: a question with a full name, birth date and street address produced no search containing any of them. | Everything you type still reaches your AI provider (see the last row). |
| **A malicious change to this repo** (for example a hijacked maintainer account). | An automatic check runs on every change and blocks scripts, executables and web links inside the skill folder. The `main` branch is protected, and the account uses two-factor login (see the maintainer checklist). | If someone gets full control of the maintainer account, they could change the checks too. Install a tagged release and read the files; they're plain text. |
| **Look-alike or forked copies.** | Install only from `github.com/dangodaniel80-web/decide-skill`. Each release ships with a SHA-256 checksum. | Copies elsewhere aren't covered by this repo's checks. |
| **Hidden instructions via invisible characters** (zero-width, right-to-left override or Unicode "tag" characters that people can't see but AI can). | The automatic check fails on any invisible or direction-changing character in any file. | — |
| **Secrets committed by mistake.** | The repo contains no secrets and needs none. The automatic check fails on anything that looks like an API key, token or private key, and GitHub secret scanning with push protection is turned on. | — |
| **Your questions and answers being seen by your AI provider and search engine.** | Out of this skill's control. Your agent's provider and its search engine process what you ask under their own privacy terms. | Don't type information you wouldn't share with that provider, and check its data settings (for example whether conversations are used for training). |

## Repo protections

- **Automatic check on every push and pull request** (`.github/workflows/check.yml`, using `tools/check_skill.py`). It fails if:
  - anything under `skills/` is not a `.md` file, or is executable
  - any file contains invisible or direction-changing characters
  - `SKILL.md` has a missing or invalid header (name, description)
  - any file contains something that looks like a credential
  - any file under `skills/` contains a web link (so the skill can't be quietly pointed at a website)
  - `SKILL.md` is longer than 500 lines
- **The checker isn't part of the skill.** It's the only code in the repo. Installers that copy only the skill folder never copy it, and nothing ever runs it on your machine.
- **Locked-down automation.** The check runs with a read-only token. The release job has write access only to publish the release. The one third-party action used (`actions/checkout`) is pinned to an exact commit, not a movable tag.
- **Checksummed releases.** Each release attaches `decide.zip` and `decide.zip.sha256`. To verify:

  ```bash
  sha256sum -c decide.zip.sha256
  ```

  On macOS, use `shasum -a 256 -c decide.zip.sha256`.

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
4. **Review every change** before merging, including changes that only touch Markdown. The skill *is* Markdown.

## Reporting a vulnerability

Please **don't open a public issue** for security problems. Use GitHub's private reporting instead:
1. Go to this repo's **Security** tab.
2. Click **Report a vulnerability**.
3. Describe what you found and how to reproduce it.

You'll get a reply as soon as the maintainer can review it. Fixes ship as a new tagged release.

## Supported versions

Only the latest release gets fixes.
