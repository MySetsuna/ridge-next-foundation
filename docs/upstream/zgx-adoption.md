# zgx adoption and upstream policy

Checked 2026-12-23 against the public getting-started guide, crates.io and the adjacent local checkout:
- Upstream guide and crates.io document zgx / zgx-desktop 0.4.1 (published 2026-12-21).
- Local development checkout: `../zgx` (`D:\Coding\zgx` on this machine), branch `main`, observed commit `09144063fa556483ee681b65a718fa723e00abaa` (2026-12-21), version 0.4.1. It is fetched daily by the `ZgxDailyUpdate` scheduled task; verify the current HEAD before compatibility work.
- Ridge currently resolves `zgx` and `zgx-desktop` from that local `main` checkout through path dependencies in `apps/ridge-desktop/Cargo.toml`. Ridge builds local zgx together with the app; there is no separate zgx pre-build step.
- The 0.4.0/0.4.1 changelog documents migrations from 0.3.0; update all zgx crates together.
- Changelog documents breaking changes and migrations.
- Some dependency patches in zgx's own repository (including winit, wgpu-hal and AccessKit adapters) do not automatically flow into apps consuming crates.io packages or path dependencies from another workspace.
- Windows docs specify stable Rust, MSVC target and Visual Studio Build Tools.

Recheck before upgrades.

## Modes
A. Local adjacent main (current M00 development): path dependencies to `../zgx/crates/zgx` and `../zgx/crates/zgx-desktop`, compiled with Ridge. Convenient for finding issues and testing framework fixes, but a moving line and not release-reproducible.
B. Published crates (release default): exact same published release; reproducible, but may lack repo-only patches.
C. Git revision: only exact full SHA; never use moving `main` for production.
D. Maintained fork: only for a justified long-lived patch and controlled cadence.

Switching from local `main` to a release dependency requires changing `apps/ridge-desktop/Cargo.toml`/`Cargo.lock` and recording the chosen pin in an ADR/change.

## Upstream workflow
1. Reproduce with minimal standalone zgx example.
2. Classify generic framework defect vs Ridge product behavior.
3. Generic defect -> upstream issue/PR.
4. Isolate Ridge workaround in adapter, mark temporary.
5. Record issue/PR/commit.
6. Remove workaround only after pinned upstream fix and regression test.

Never upstream private protocol details, credentials or business logic.

## Compatibility ledger
| Crate | Pin | Local patch | Upstream issue | Review |
|---|---|---|---|---|
| zgx | local main @ `09144063fa55` (0.4.1) | none | TBD | 2027-01-15 |
| zgx-desktop | local main @ `09144063fa55` (0.4.1) | none | TBD | 2027-01-15 |
| zgx-terminal | local main @ `09144063fa55` (0.4.1) | none | [zeronsh/zgx#3633](https://github.com/zeronsh/zgx/issues/3633) — closed as Windows 10 ConPTY platform limitation (not a zgx defect) | 2027-01-15 |

Upgrade all zgx crates together; read changelog; build/test Windows, macOS, Linux; test IME/accessibility/terminal; compare performance.

## M00 matrix observed issues (2026-12-23, Windows 10 22H2, local main @ `09144063fa55`)
- **Mouse reporting — resolved by shipping Windows Terminal's conpty.dll.** Root cause: Windows 10's inbox ConPTY consumes the program's `ESC[?1000h`/`?1006h`, so zgx never learns reporting is wanted (the view and `keys::mouse` gating are correct; forcing sends is unsafe because conhost does not filter inbound reports by client mode). Diagnosis with byte-level evidence: [zeronsh/zgx#3633](https://github.com/zeronsh/zgx/issues/3633) (closed as platform limitation). Fix: put WT's `conpty.dll` + `OpenConsole.exe` (from the `Microsoft.Windows.Console.ConPTY` package) beside the executable or on `PATH` — zgx's loader in `tty/windows/conpty.rs` already prefers them and falls back to the OS API, so **Windows 11 needs nothing**. Verified A/B on this host; matrix Part B passes with `-ConptyDir` (`docs/development/terminal-spike.md`).
- Terminal keystrokes reach the program only while the window's input layout is not composing (US layout passes through both TSF and `ZGX_TSF=0`; Microsoft Pinyin holds keys in preedit). Terminal IME commit still needs a watched manual run.
- The M00.2 DPI-transition issue above remains unfiled pending a minimal standalone reproduction.

## M00.2 observed issues (2026-12-23, Windows 10 22H2, local main @ `09144063fa55`)
- Live display scale change (100% -> 150%) reports the new window DPI (144, per-monitor aware) but does not resize the existing window's physical client or update its logical viewport; reproduced with zgx's own `dpi_transition` example. Needs a minimal upstream reproduction before 125/150/200% can be marked PASS. See `docs/development/windows-zgx-compat.md`.
- Automated input requires exclusive foreground; another application taking focus makes TSF/SendInput probes stop rather than type elsewhere.
