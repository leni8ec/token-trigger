# Live verification — 2026-12-28

This report records live checks of `🎰 token-trigger` 0.1.0 (debug build) on the development machine and offline verification on WSL Ubuntu and macOS. It is evidence for M1/M2 acceptance in the [foundation plan](../initiatives/0001-foundation/PLAN.md); normative behavior stays in the specifications.

## Environment

| Target       | Details                                                                                                                               |
| ------------ | ------------------------------------------------------------------------------------------------------------------------------------- |
| Windows host | Windows, `codex-cli` 0.180.0 (`.cmd` npm shim), Claude Code 2.1.358, Rust 1.101.0 (`x86_64-pc-windows-gnu`) with Scoop MinGW 16.2.0   |
| WSL          | Ubuntu 26.04, Rust 1.101.0, systemd user manager available                                                                            |
| macOS        | Remote `leni8ec@mac`, macOS 27.2.1 arm64, Rust stable 1.101.0 installed with rustup (pre-existing 1.86 was below the dependency MSRV) |

## Windows: real Codex profiles

Profiles discovered by `tt scan` (all skipped as already configured):

| Profile      | Provider | Auth folder                       | Plan                  |
| ------------ | -------- | --------------------------------- | --------------------- |
| `codex`      | codex    | `C:\Users\Leni8ec\.codex`         | plus                  |
| `codex-work` | codex    | `C:\Users\Leni8ec\.codex-t3\work` | team                  |
| `claude`     | claude   | `C:\Users\Leni8ec\.claude`        | — (credentials empty) |

- **`tt list`:** `codex` showed an active session at 100% (`limit_reached`) and weekly 56%; `codex-work` showed an active session at 21% and weekly 50%. After the `codex-work` window reset, it showed idle; `codex` later showed session 58% and weekly 9%.
- **`tt doctor codex codex-work`:** CLI `codex-cli 0.180.0` OK, auth OK, usage OK, Windows Task Scheduler OK for both profiles. This also verified Windows `.cmd` shim resolution in the process runner.
- **Guard live:** `tt t codex` returned `skipped / limit_reached` (exit 3); `tt t codex-work` while active returned `skipped / window_active` (exit 3). No billable request was sent.

### Live trigger on `codex-work`

Run at `2026-12-28T01:30:59Z` on the idle `codex-work` profile with default model/effort:

| Field          | Observed                                                                                                                                                                                                                               |
| -------------- | -------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| Model / effort | `gpt-6-luna` / `none`                                                                                                                                                                                                                  |
| Command        | `codex exec --ephemeral --json --skip-git-repo-check --ignore-user-config --ignore-rules --sandbox read-only --disable hooks -C <empty temp dir> -m gpt-6-luna --effort none -c model_instructions_file="<temp>/instructions.txt" "."` |
| Proof          | `turn.completed`                                                                                                                                                                                                                       |
| Tokens         | input **11,423** (cached **6,272**, uncached **5,151**), output **11**, total **11,434**                                                                                                                                               |
| Duration       | 3,210 ms                                                                                                                                                                                                                               |
| Reply          | "What would you like help with?"                                                                                                                                                                                                       |

This matches the order of magnitude of the initial measurement (about 11.8k input, ~6.27k cached, ~5.5k uncached, ~8 output) and is well below 0.1% of a 5-hour window.

**Confirmation bug found and fixed.** The first report marked the result `unconfirmed` because the window was only ~12 seconds old and the anchored detector used a 60-second tolerance for the app-server `resetsAt` placeholder, so a freshly anchored window still looked idle. The HTTP usage endpoint and app-server both showed the reset time fixed at `06:30:59Z` (trigger + 5 hours) afterwards. The tolerance was reduced to 2 seconds, with unit tests `freshly_anchored_window_vs_idle_placeholder`; a subsequent `tt list codex-work` showed `anchored: true, resets_at: 2026-12-28T06:30:59Z`, and `tt t codex-work` returned `skipped / window_active` (exit 3). A fresh `triggered` (confirmed in-process) report still needs one re-run on the next idle window (after `06:30:59Z`).

### Windows Task Scheduler end-to-end

- `tt s codex-work 1` created task `token-trigger-1` (one-shot ~1 minute ahead) and a timer in `schedules.json`.
- 75 seconds later the OS task fired by itself: `schedules.json` was empty again (the `once` timer was removed) and `history.jsonl` received a new `skipped / window_active` report at `01:34:42Z`.
- `tt s remove` and `tt purge --yes` also removed their OS tasks; `schtasks /Query /TN token-trigger-1` reported the task absent afterwards.

## Claude on the host

`~/.claude/.credentials.json` exists but `claudeAiOauth.accessToken` and `refreshToken` are empty strings, matching the note that the subscription is not working. `tt list claude` returns a classified `auth_error` with exit 1; `tt doctor claude` reports CLI `2.1.358 (Claude Code)` OK and auth/usage FAIL with the same message. `tt models` lists `claude  haiku  low`. Offline tests cover usage normalization (five-hour/weekly/scoped, missing five-hour for weekly-only plans, idle window) and `stream-json` result usage parsing (cached vs cache-write vs uncached). Live subscription usage and headless trigger anchoring remain unverified.

## Cross-platform offline verification

| Target            | Result                                                                                                                                                                                                                                                                                                                                                                  |
| ----------------- | ----------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| Windows           | `cargo test`: 32 passed. `cargo build` produced `token-trigger.exe` and `tt.exe` shim. A real 1-minute timer fired via Task Scheduler by itself and removed itself.                                                                                                                                                                                                     |
| WSL Ubuntu        | `cargo test`: 32 passed; `cargo build`; `tt models` shows codex and claude; `profile add`; `schedule add` registered a systemd user timer, `remove` unregistered it; a real 1-minute timer fired by itself through the systemd user timer, invoked `s fire <id>`, wrote a report to `history.jsonl` and removed the timer; `purge --yes` cleaned config/state/accounts. |
| macOS arm64 (ssh) | `cargo +stable test`: 32 passed; `cargo build`; `models`; `profile add`; `scan` found the user's `.claude` folder; `schedule add` registered a launchd LaunchAgent; a real 1-minute timer fired through launchd and wrote a report to `history.jsonl`; `purge --yes` cleaned up.                                                                                        |

## Still unverified

- A fresh `tt t` reporting `triggered` with `confirmed: true` in one process after the anchor-tolerance fix (waiting for the next idle window).
- Live Claude Code subscription usage and headless `claude -p` anchoring (host credentials are empty); interactive PTY fallback not implemented until headless is checked.
- Release packaging and CI execution on GitHub (the workflow and build instructions are prepared).
