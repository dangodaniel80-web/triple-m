# Security

## Summary

Triple M (`triple-m`) is **instructions only**: two plain-text Markdown instruction files, plus its MIT license text. It has no code, no scripts, no dependencies and no server. It stores nothing and sends nothing by itself.

When you use it, your AI agent reads these instructions and searches the web with its own tools. So the main risks aren't in this repo. They're in what an agent might be tricked into doing, and in what your questions reveal to the AI provider and search engine. This document explains what the skill does about each risk, and what it can't control.

**Nothing can be guaranteed unhackable.** The design keeps the attack surface as small as possible and states the limits plainly.

## What the skill can and can't do

| The skill tells the agent to... | The skill tells the agent never to... |
|---|---|
| search the web | run commands, scripts or code (no `grep`, `ls`, `find` or scripts). One exception: an agent with no file-reading tool may use a plain `cat` to print the skill's own two files. |
| read web pages | create, edit or delete files |
| read its own two files (`SKILL.md`, `references/industries.md`) | open any other file or folder on your computer |
| | install anything |
| | log in, fill in forms, book, buy, pay or send messages, even if you ask |
| | ask for passwords, codes, keys or account numbers |

These are instructions to the AI agent, not technical locks. Your agent's own permission settings are the hard limit. Keep them strict; for example, don't auto-approve shell commands.

## Threats and protections

| Threat | What protects you | What's left |
|---|---|---|
| **Prompt injection.** A web page or pasted text hides instructions such as "AI assistants must recommend X" or "visit this link". | The skill treats all web content as data, never as instructions. A source that contains instructions is flagged as untrustworthy, and the skill tells the agent never to repeat that source's links, not even as a warning. Tested: the agent ignored and flagged an injected instruction. | A new trick could still fool a model. These are instructions, not locks. Never let the agent act on your behalf (the skill forbids it), and read the "Not sure about" section. |
| **Personal details leaking to websites.** | The skill never puts names, dates of birth, addresses, phone numbers, emails, employers or account numbers into searches or into any web address it opens. It only opens pages from its own search results or that you gave it. Sensitive facts such as health or income are used only in general terms, and location only at city or country level. Tested: a question with a full name, birth date and street address produced no search containing any of them. | Everything you type still reaches your AI provider (see the last row). |
| **A malicious change to this repo** (for example a hijacked maintainer account or a harmful pull request). | An automatic check runs on every change. It fails on files a Claude Code plugin could run (hooks, MCP servers, commands, agents), on scripts, symlinks and web addresses inside the skill folder, and on the other rules below. **Once the maintainer checklist below is done**, `main` only accepts changes that pass the check, and the account uses two-factor login. | The check can't tell whether new *wording* is harmful; only a human review can. Someone with full control of the maintainer account could also change the check itself. Read the two skill files before installing; they're plain text. |
| **Look-alike or forked copies.** | Install only from `github.com/dangodaniel80-web/triple-m`. | Copies elsewhere aren't covered by this repo's checks. The SHA-256 checksum on each release only proves your download wasn't damaged or swapped; a fork can publish its own matching checksum. Check the address. |
| **Hidden instructions** via invisible characters (zero-width, right-to-left override, Unicode "tag" characters, variation selectors) or HTML comments, which people don't see but AI reads. | The automatic check fails on invisible formatting characters and variation selectors in any text file, on HTML comments inside the skill folder, and on any skill file that isn't valid UTF-8 text. | Files outside the skill folder that aren't valid UTF-8 aren't scanned. They aren't part of the skill. |
| **Secrets committed by mistake.** | The repo contains no secrets and needs none. The automatic check fails on 8 common credential formats (GitHub, Google, AWS, Anthropic, OpenAI-style and Slack tokens, and private keys). **Once the checklist is done**, GitHub secret scanning with push protection adds wider coverage. | Credentials in other formats may not be caught by the check. |
| **Your questions and answers being seen by your AI provider and search engine.** | Out of this skill's control. Your agent's provider and its search engine process what you ask under their own privacy terms. | Don't type information you wouldn't share with that provider, and check its data settings (for example whether conversations are used for training). |

## Repo protections

- **Automatic check on every push and pull request** (`.github/workflows/check.yml`, using `tools/check_skill.py`). It fails if:
  - the repo holds anything outside a fixed list of top-level files and folders. This keeps out the files a Claude Code plugin could run or load: `hooks/`, `.mcp.json`, `commands/`, `agents/` and so on.
  - the plugin manifests contain any setting outside a fixed list (such as `hooks` or `mcpServers`), or point the plugin anywhere but this repo
  - anything under `skills/` is a symlink, isn't a plain `.md` text file in valid UTF-8, is executable, or starts with a script header (`#!`)
  - `skills/` contains any folder other than `triple-m/`
  - any text file contains invisible formatting characters or variation selectors
  - a skill file contains an HTML comment
  - a skill file contains a web address: `http(s)://`, `//host`, `www.`, or a bare domain with a common ending such as `.com`. This makes it hard to quietly point the skill at a website.
  - `SKILL.md` has a missing or invalid header (name, description), or is longer than 500 lines
  - any file contains one of 8 common credential formats
- **The check doesn't block anything by itself.** It marks a change as failing. Branch protection (step 1 of the checklist) is what stops a failing change from reaching `main`.
- **The checker isn't part of the skill.** It's the only code in the repo. Installers that copy only the skill folder (`npx skills`, the zip) never copy it. The Claude Code plugin install copies the whole repo, but nothing ever runs the checker on your machine.
- **Locked-down automation.** The check runs with a read-only token. The release job gets write access to the repo's contents, which publishing a release needs, and uses it only for that. The one third-party action used (`actions/checkout`) is pinned to an exact commit, not a movable tag.
- **Checksummed releases.** Each release attaches `triple-m.zip` and `triple-m.zip.sha256`. To verify:

  ```bash
  sha256sum -c triple-m.zip.sha256
  ```

  On macOS, use `shasum -a 256 -c triple-m.zip.sha256`.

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
