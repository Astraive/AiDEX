# Chat

Transcript parts that take plain props and know nothing about the core: the scroll area, messages, tool traces, reasoning, approvals, questions, tasks, agents, waiting messages and usage. Exported as `@aidex/ui/chat`; `../../README.md` lists the props and the rules.

- `approval.ts` holds what an approval depends on: when a press was made and whether it counts, whether a request still says the same (`sameContent`), why approving is blocked, and which patches a diff view shows in full (`drawableChange`). Change it together with `approval.test.ts`.
- `ApprovalCard.tsx` uses `ApprovalText.tsx` for text, `ApprovalFiles.tsx` for changes, and loads `ApprovalDiff.tsx` with the diff library on demand.
- An approval card carries `builtInColors` (`../themes/README.md`), so no theme or accent changes its colors.
- `mountedRows.ts` decides which rows of a long transcript are on the page.
- `followEnd.ts` keeps the end in view and lets go at the reader's first step up.
