# Triple M

**Stop researching. Get one clear answer.**

**Triple M** (`triple-m`) is a free skill for AI agents: Claude Code, the Claude apps, Codex, Antigravity, Gemini CLI, Cursor and other agents that support Agent Skills. Ask it which option to choose, or what's true about something. It searches the web, keeps only what changes the decision, and gives you **one recommendation**, with confidence, what it's unsure about and sources. When it can't confirm something, **it tells you instead of guessing**.

It works on any topic, and it has built-in guidance (deciding factors, sources to trust first, red flags) for 16 industries:
1. Agriculture, Forestry, and Fishing
2. Mining, Quarrying, and Energy
3. Manufacturing
4. Construction and Real Estate
5. Utilities and Waste Management
6. Wholesale and Retail Trade
7. Transportation and Warehousing
8. Information, Media, and Telecommunications
9. Finance and Insurance
10. Professional, Scientific, and Technical Services
11. Administrative and Support Services
12. Education
13. Healthcare and Social Assistance
14. Hospitality, Arts, and Recreation
15. Government and Defense
16. Other Services

## Example answer

This is real output from a test run on 24 November 2026, trimmed. Prices and products will have changed since.

> *Which robot vacuum should I buy for a 2-bedroom apartment with a cat, budget about $400?*

---

**The answer:** Buy the Eufy Omni C28 while it's on Black Friday sale (about $380–$460). If it's back near full price when you check, get the Roborock Q7 M5+ (about $200–$280).

**Confidence:** Medium. Four reviewers, three of them in lab-style tests, agree the C28 handles pet hair well. But its price this week varies by retailer and changes from day to day.

**Why**
- **It picks up cat hair well.** Tom's Guide gave it 87% for pet hair, Expert Reviews measured 98% pickup, and Vacuum Wars found no long hair wrapped on the main brush.
- **The dock does the chores.** It empties itself and also washes and dries the mop.
- **It's in budget only on sale.** The list price is $799.99. Recent sale listings are $380–$460.

**What actually matters**

| Factor | Eufy Omni C28 | Roborock Q7 M5+ | Eufy Auto-Empty C10 |
|---|---|---|---|
| Pet hair on carpet | Strong (87–100%) | Mixed | Conflicting |
| Hair wrapping on the brush | None on main brush | Wrapped in GearLab's test | Not confirmed |
| Self-empty / mop | Both, with mop washing | Self-empty and basic mop | Self-empty, no mop |
| Recent price | $380–$460 on sale | $200–$280 | ~$250 on sale |

**Runners-up**
- **Roborock Q7 M5+:** good value, but two testers saw cat or dog hair wrap the roller.
- **Eufy Auto-Empty C10:** cheap, but RTINGS calls it a poor choice for pet owners.

**Choose differently if...**
- **The C28 is above about $460 when you check:** get the Roborock Q7 M5+.
- **Your floors are mostly hard floors with no rugs:** the Q7 M5+ is enough, and it saves you about $150.

**Not sure about**
- **The exact price today:** reports range from $379.99 to $459.99 and may already be out of date.
- **Avoiding hazards like cat vomit or toys:** I couldn't confirm how well the C28 detects obstacles.
- **Model names:** the Omni E28 is a different model, and RTINGS found it poor on pet hair. Make sure the listing says C28.

**Tell me this and the answer might change**
- **Mostly carpet or mostly hard floors:** with hard floors the cheaper Roborock is close enough. With carpet, the C28 is clearly better.

**Sources** (as of 24 November 2026)
- Tom's Guide: Eufy Omni C28 review (undated)
- Expert Reviews: Eufy Omni C28 review (undated)
- Vacuum Wars: Eufy Omni C28 review (undated)
- GearLab: Roborock Q7 M5+ review (December 2025)
- RTINGS: eufy Auto-Empty C10 review (May 2026)

*(In a real answer each source has its link. They're left out here.)*

---

## Install

Install only from this repo: `github.com/dangodaniel80-web/triple-m`.

| Agent | How to install |
|---|---|
| **Claude Code** | In Claude Code, run `/plugin marketplace add dangodaniel80-web/triple-m`, then `/plugin install triple-m@triple-m`. |
| **Claude apps** (web, desktop, mobile) | Download `triple-m.zip` from [Releases](https://github.com/dangodaniel80-web/triple-m/releases). In Claude, open **Customize → Skills**, click **+**, then **Create skill → Upload a skill**, and choose the zip. Custom skills need a paid plan (Pro, Max, Team or Enterprise) with code execution turned on. *Not tested by us; Claude's menus can change.* |
| **Codex** | `npx skills add dangodaniel80-web/triple-m -g -a codex` (installs to `~/.agents/skills/triple-m`) |
| **Antigravity** | `npx skills add dangodaniel80-web/triple-m -g -a antigravity` (installs to `~/.gemini/config/skills/triple-m`) |
| **Gemini CLI, Cursor and others** | `npx skills add dangodaniel80-web/triple-m -g`, then pick your agents from the list. |
| **Any agent, by hand** | Copy the `skills/triple-m` folder into your agent's skills folder. |

`-g` installs for your user, so the skill works in every folder. Without `-g`, it installs into the folder you're in, and only works there.

Every method above installs the newest version on `main`. If you want a fixed version that won't change, download `triple-m.zip` from a numbered release and install it by hand.

**What we tested (24 November 2026):**
- The `npx skills` installer places the skill correctly for Claude Code, Codex, Gemini CLI, Cursor and Antigravity.
- The Claude Code plugin install works.
- The skill's behavior was tested in Claude Code on 14 questions, including a hijack attempt, a privacy test, a medical emergency, a request to book something, and a question in Spanish.

**What we haven't tested:** whether Codex, Antigravity, Gemini CLI, Cursor and the Claude apps then load and follow it. They all support the same open skill format, so they should, but we haven't confirmed it.

## Verify before you install

The skill is two plain-text instruction files, [`skills/triple-m/SKILL.md`](skills/triple-m/SKILL.md) and [`skills/triple-m/references/industries.md`](skills/triple-m/references/industries.md), plus its MIT license (`LICENSE.md`). Reading the two instruction files takes about 5 minutes. A skill can steer what your agent does, so read it first.

If you downloaded `triple-m.zip`, check that it matches the release:

```bash
sha256sum -c triple-m.zip.sha256
```

On macOS, use `shasum -a 256 -c triple-m.zip.sha256`.

## How to use it

Just ask, for example:
- "Which laptop should I buy for video editing under $1,200?"
- "Is a master's degree in data science worth it in 2026?"
- "I'm a smallholder cocoa farmer in Ghana. Is Fairtrade certification worth it?"
- "Who won last night's game?"

You can also type `/triple-m` followed by your question. In Claude Code with the plugin install, the command is `/triple-m:triple-m`.

If a missing detail would change everything (your budget or country, for example), it asks at most 2 short questions first. Otherwise it answers straight away and tells you what extra detail could change the answer.

What it won't do:
- run commands (the one exception is in [SECURITY.md](SECURITY.md): reading its own two files on agents that have no other way to read them)
- touch your files
- log in, book, buy or send anything

Ask it to book a flight and it finds the best one, then tells you how to book it yourself.

## Update or remove

| Install method | Update | Remove |
|---|---|---|
| `npx skills` | `npx skills update triple-m` | `npx skills remove triple-m` |
| Claude Code plugin | `/plugin marketplace update triple-m`, then `/plugin update triple-m@triple-m` | `/plugin uninstall triple-m@triple-m` |
| By hand | Replace the folder | Delete the folder |

## Security

See [SECURITY.md](SECURITY.md): what the skill can and can't do, the threats it defends against, what it can't control, and how to report a vulnerability privately.

## License

Triple M is free and open source under the [MIT License](LICENSE). You can use, copy, change and share it, including commercially, as long as you keep the copyright and license notice. The same license text ships inside the skill folder (`skills/triple-m/LICENSE.md`), so every installed copy carries it.
