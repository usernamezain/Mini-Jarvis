# End Milestone / Session Stop Checklist

1. Verify CI (`gh run view --log`) and local/manual checks as required by the milestone.
2. Append ledger entries (`>>`) to `ROADMAP.md` section 10 for completed items; run `git diff ROADMAP.md` to confirm additions-only.
3. Update `.agents/memory/current-state.md` (< 40 lines), listing any unconfirmed `docs/MANUAL_CHECKS.md` items under `Waiting on user`.
4. Append one concise entry (< 8 lines) to `.agents/memory/session-log.md`.
5. Append any new mistakes/root causes (< 4 lines) to `.agents/memory/lessons.md`.
6. Commit memory updates and stop at the milestone gate until the user says `"next"`.
