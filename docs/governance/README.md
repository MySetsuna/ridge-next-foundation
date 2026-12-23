# Change governance

Use the repository's actual SpecTree workflow/tooling; this folder is a governance template, not a replacement for that tooling.

Lifecycle: inspect git status/tree/active lock -> propose change with exact paths and acceptance -> obtain lock -> implement only authorized scope -> run tests -> audit changed paths and traceability -> complete/recover lock.

Evidence labels:
- STATIC: source inspection.
- UNIT: unit tests.
- BUILD: compile/check.
- RUNTIME: executable launched and behavior observed.
- E2E: user workflow exercised.
- SOAK: sustained workload measured.
- RELEASE: signed/package/release artifact verified.

Never call BUILD runtime proof. No push/tag/release/deploy, destructive migration or credential changes without explicit authorization.
