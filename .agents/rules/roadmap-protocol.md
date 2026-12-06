# Roadmap & Memory Protocol

1. **`ROADMAP.md` is append-only.** Never edit, reorder, or delete any line in sections 1–9 (including checkboxes and tables). Only append below the marker comments in sections 10, 11, and 12 using `>>` (never rewrite the file). After every change, run `git diff ROADMAP.md` and confirm it shows added lines only; if any line was removed or changed, revert immediately and log a `lessons.md` entry.
2. **Ledger format (section 10):** `YYYY-MM-DD | ID | STATUS | evidence | next` (statuses: `STARTED`, `IN PROGRESS`, `BLOCKED`, `DONE`, `SUPERSEDED`, `NOTE`). Evidence must be a CI run link, real command output summary, or file path.
3. **Plan changes:** Append to section 11 (new item) or section 12 (correction) referencing the item ID. Latest entry for an ID wins.
4. **DONE gate:** Every acceptance item of a milestone must have a ledger entry with evidence or a user-confirmed manual check. List unconfirmed manual checks as pending in `current-state.md` and do not mark the milestone `DONE` until confirmed.
5. **Session start:** Read in order: `AGENTS.md`, `.agents/memory/current-state.md`, last 30 lines of `ROADMAP.md` Status Ledger, last 20 lines of `.agents/memory/lessons.md`. Read other files only as needed.
6. **Session end / milestone stop:** Rewrite `current-state.md`, append one entry to `session-log.md`, append any new lesson to `lessons.md`, and append ledger lines to `ROADMAP.md`.
7. **Milestone gates:** Stop at every milestone gate and wait for the user to say `"next"`. Log a `lessons.md` entry if violated.
8. **Secrets & privacy:** Never write API keys, tokens, passwords, personal data, screenshots, transcripts, or local file contents into `.agents/` or `ROADMAP.md`.
9. **Size limits:** `current-state.md` < 40 lines; `session-log.md` entries < 8 lines; `lessons.md` entries < 4 lines. If any file exceeds 300 lines, append a summary entry and notify the user instead of deleting history.
10. **User conflict:** If a user instruction conflicts with `ROADMAP.md`, follow the user and append the conflict + outcome to section 12.
