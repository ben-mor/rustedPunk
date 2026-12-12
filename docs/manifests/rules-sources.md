# rules-sources

**Files:** `docs/rules/`, `docs/pdf/` (local, not committed), `tools/fandom.py`

## Purpose

Where the rules come from, how the repo keeps its copy, and how to push
corrections back to the wiki.

## Sources

The table's own wiki is the authority for house rules:

| Topic | Wiki page | Snapshot |
|---|---|---|
| House rules | `Hausregeln` | `docs/rules/hausregeln.wiki` |
| Core rules as played | `Regeln` | `docs/rules/Regeln.wiki` |
| Character creation | `Charaktererschaffung` | `docs/rules/charaktererschaffung.wiki` |
| Dis-/advantages (GURPS-style) | `VorUndNachteile` | `docs/rules/VorUndNachteile.wiki` |
| Age points | `Alterspunkte` | `docs/rules/Alterspunkte.wiki` |
| Technology, barter values, weapons | `Technlogien` (sic) | `docs/rules/Technlogien.wiki` |
| Point allocation alternatives | `Punktevergabe_Alternativen` | `docs/rules/Punktevergabe_Alternativen.wiki` |

All under `https://desaster.fandom.com/wiki/<Page>`. Snapshots were fetched
2026-07-09 and refreshed since; they are wikitext.

**CP2020 RAW books** live as PDFs in `docs/pdf/`. That folder is **git-ignored and
must never be committed.** Weapon stats come from `Cyberpunk 2020 - Reference Book 5.pdf`.

## Authority rules

- Where code and wiki disagreed, Ben decided which side wins; the decision is in
  the component manifest, tagged with its question number.
- Standing instruction: report contradictions between RB5 values and other
  sources (wiki, sheet, earlier rulings) instead of silently picking one.
- Open questions for Ben are GitHub issues with the label `question`, one issue per
  question. Ben answers in the issue; the answer is folded into the component manifest,
  tagged *(#N)*, and the issue is closed. Older answers carry *(Qn)* tags from the
  former `OPEN-QUESTIONS.md` file (Q1–Q37).

## Fetching the wiki

Fandom is behind Cloudflare, so plain page fetches fail. The MediaWiki API works
with a browser-like User-Agent:

```
https://desaster.fandom.com/api.php?action=parse&page=<Name>&prop=wikitext&format=json
```

## `tools/fandom.py`

Small stdlib-only Python helper to read and write wiki pages through that API.

```bash
tools/fandom.py get <PageName>
tools/fandom.py put <PageName> <file> "<edit summary>"
```

- `get` prints wikitext. `put` logs in with a bot account and edits the page.
- Credentials are read from `~/.config/rustedpunk-agent/fandom.password` (outside the repo).
- `put` **writes to the public wiki.** Do not run it without Ben's say-so.

## `docs/rules/wiki-update-drafts.md`

German wikitext snippets that brought the wiki in line with decided rules. Applied
2026-07-09. Kept as a template for future syncs. The decided rules it refers to
are in the component manifests.

## Known gaps

- No automated check that the snapshots match the live wiki.
