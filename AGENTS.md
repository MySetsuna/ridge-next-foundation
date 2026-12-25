# Agent instructions — Ridge Next

Read README, architecture overview, governance and active roadmap before coding.

- Keep zgx types inside desktop/UI adapter crates.
- UI never owns PTY lifecycle, raw byte ordering, Remote connections, replay or runtime identity.
- Never silently drop terminal bytes.
- Separate terminal engine, renderer adapter and runtime host.
- Ridge is not an Agent Runtime; single ACP chat differs from explicit Communion.
- Generic zgx defects should be reproduced minimally and proposed upstream.
- Inspect git status, active SpecTree lock and authorized paths first. Do not edit outside scope.
- During M00, use the adjacent local zgx `main` checkout (`../zgx`, `D:\Coding\zgx`) as the zgx source; check its docs/source, do not invent APIs or mix release lines. Ridge compiles it through path dependencies together with the app; do not add a separate zgx pre-build step.
- Local development uses that path checkout; release/production dependencies must not rely on a moving branch. A Git dependency requires a full SHA and approved ADR.
- No old Ridge migration or deletion during M00.
- No push/tag/release/deploy/publish/credential changes without explicit authorization.
- Report exact commands; distinguish STATIC, UNIT, BUILD, RUNTIME, E2E, SOAK and RELEASE evidence.

## SpecTree authority
The repository is managed by SpecTree (`stc`). `specs/` and `changes/` are the only authoritative Markdown/YAML sources; `.spectree/` holds local state, approvals, locks, discussions and evidence; generated views and migration observations are not authority. Windows commands below use the repository-local `.\stc.cmd` launcher for pinned `@mysetsuna/spectree@0.4.0`; it does not depend on nvm's current default Node version or PowerShell's script execution policy.

1. Start every step with `.\stc.cmd next`; use `.\stc.cmd status` for graph and lock state instead of relying on memory.
2. Never hand-edit `specs/`. Agents propose changes in `.spectree/proposals/`; only `.\stc.cmd apply <CHG> --confirm` writes specs.
3. Code changes must stay within the active lock's `allowedPaths`; `.\stc.cmd verify` rejects unauthorized diffs.
4. Finish every round with `.\stc.cmd complete`; otherwise the next `.\stc.cmd lock` is blocked.
5. Removed modules, nodes and docs are archived, never deleted.
6. Commit `specs/`, `changes/`, `.spectree/config.json`, approvals and lock state; never commit tokens, cookies, keys or private keys.
7. Run `.\stc.cmd validate`, `.\stc.cmd audit`, and `.\stc.cmd verify <CHG> --run-tests` (workspace test command: `cargo test --workspace`) before claiming verification.
8. Compare `.\stc.cmd next` with the actual active lock. If `next` names another CHG while a lock is active, report the conflict and do not apply, approve, lock or complete that other change automatically; proceed only under the user's current explicit instruction and the correct lock.
9. Report tool startup errors, failed calls and missing evidence explicitly. A cached tool list, target design or historical completion note never proves an operation or test actually happened.
10. Manual lock recovery requires explicit current user authorization and an archived copy. Never represent a manually released lock or its implementation as completed.
