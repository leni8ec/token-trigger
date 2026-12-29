# Live verification — 2026-12-28

This report records live checks of `🎰 token-trigger` 0.1.0 (debug build) on the development machine and offline verification on WSL Ubuntu and macOS. It is evidence for M1/M2/M3 acceptance in the [implementation archive](../archive/implementation/0001-foundation.md); normative behavior stays in the specifications.

## Environment

| Target       | Details                                                                                                                               |
| ------------ | ------------------------------------------------------------------------------------------------------------------------------------- |
| Windows host | Windows, `codex-cli` 0.180.0 (`.cmd` npm shim), Claude Code 2.1.358, OpenCode CLI 2.6.7, Rust 1.101.0 (`x86_64-pc-windows-gnu`) with Scoop MinGW 16.2.0 |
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

**Confirmation bug found and fixed.** The first report marked the result `unconfirmed` because the window was only ~12 seconds old and the anchored detector used a 60-second tolerance for the app-server `resetsAt` placeholder, so a freshly anchored window still looked idle. The HTTP usage endpoint and app-server both showed the reset time fixed at `06:30:59Z` (trigger + 5 hours) afterwards. The tolerance was reduced to 2 seconds, with unit tests `freshly_anchored_window_vs_idle_placeholder`; a subsequent `tt list codex-work` showed `anchored: true, resets_at: 2026-12-28T06:30:59Z`, and `tt t codex-work` returned `skipped / window_active` (exit 3).

**Token bloat incident (2026-12-29).** A normal `tt t codex-work` run (history `2026-12-29T10:55:22.916Z`) spent **36,914 input** (24,332 cached, 12,582 uncached) + **128 output** in 7.95 s instead of the expected ~12k input. Cause: Codex CLI 0.180.0 enables the `memories` feature by default (`codex features list` shows `memories stable true`); `--ignore-user-config` skips `config.toml` but does not stop saved memories under `CODEX_HOME/memories_v2` (107 KB on this profile, including user profile notes and rollout summaries) from being injected into the prompt. Fix: the Codex trigger now passes `--no-read-memories` when the CLI help lists it, with a unit test; the prompt remains isolated from saved memories. The 12,582 uncached tokens were close to the normal uncached baseline; the extra ~24k cached input was the injected memory context.

**Fix verified live (2026-12-29, guard bypassed for measurement only).** A temporary library probe (`codex::prepare_trigger` + `codex::execute_trigger`, no public CLI bypass flag, removed after use) ran the exact trigger with `--no-read-memories`: input **11,868** (cached **6,272**, uncached **5,596**), output **20**, total **11,888**, duration 5,131 ms, proof `turn.completed`, reply `"Похоже, сообщение отправилось случайно. Что вы хотели сделать?"`. That is back to the expected ~12k baseline versus 36,914 input before the fix; the extra ~24k cached tokens were saved memories. `--no-read-memories` is present in the generated args.

**Fresh confirmed trigger (closes M1 live re-check).** On 2026-12-28 at 23:34Z `tt list codex-work --json` showed the session idle (`anchored: false`, `used_percent: 0.0`). `tt t codex-work --json` (isolated live profile) then returned:

| Field | Observed |
| --- | --- |
| Result | `triggered`, `confirmed: true`, exit 0 |
| Model / effort | `gpt-6-luna` / `none` |
| Proof | `turn.completed` |
| Tokens | input **11,874** (cached **0**, uncached **11,874**), output **9**, total **11,883** |
| Duration | 3,600 ms |
| Reply | "Чем могу помочь?" |
| Window before → after | idle (`anchored: false`, `resets_at: null`) → anchored (`used_percent: 0.0`, `resets_at: 2026-12-29T04:34:51Z`) |

### Windows Task Scheduler end-to-end

- `tt s codex-work 1` created task `token-trigger-1` (one-shot ~1 minute ahead) and a timer in `schedules.json`.
- 75 seconds later the OS task fired by itself: `schedules.json` was empty again (the `once` timer was removed) and `history.jsonl` received a new `skipped / window_active` report at `01:34:42Z`.
- `tt s remove` and `tt purge --yes` also removed their OS tasks; `schtasks /Query /TN token-trigger-1` reported the task absent afterwards.

## OpenCode Go (M3)

Verified on Windows on 2026-12-28 with OpenCode CLI 2.6.7 and its data folder `C:\Environment\data\opencode` (SQLite `opencode.db`).

- **Discovery and models:** `tt scan --json` found the OpenCode data folder and added profile `opencode` (`C:\Environment\data\opencode`). `tt models` shows `opencode  opencode-go/hy4-flash  -  -  built-in  --model, --effort`; the CLI has no effort flag, so `-` is metadata and no effort is passed to the trigger.
- **Usage read:** `tt list opencode` showed SESSION `active, 2% used, resets in 4h 24m`, WEEKLY `5% used, resets in 6d 9h`, MONTHLY `86% used`. `--json` returned `windows.session` (kind `session`, 18,000 s, anchored), `windows.weekly` (604,800 s) and `windows.monthly` (2,592,000 s, 86%). `tt doctor opencode` reported CLI `opencode v2.6.7`, auth, usage and Windows Task Scheduler all OK.
- **Guard:** `tt t opencode --dry-run --json` returned `skipped` with `skip_reason: "window_active"` and exit 3; no billable request was sent.
- **Trigger path:** because the rolling window was already active (2%, resets `2026-12-28T19:06:57Z`) at check time, the guard skipped the normal `tt t opencode` run. The adapter trigger path (`prepare_trigger` + `execute_trigger`, same arguments and sanitized child environment) was exercised live directly through a temporary probe binary calling those same library functions: exit 0, JSONL `step_start` → `text` `"ok"` → `step_finish` (`reason: "stop"`), report reply `ok`, evidence `step_finish`, tokens input **12,336** (cached **8,192**, uncached **4,144**), output **26** (including reasoning), total **12,362**, duration ~9.5 s. An earlier direct `opencode run` probe with a Node script under the same reduced environment produced the same event shape (input 11,032, cached 1,280, uncached 9,752, output 3 + reasoning 68). A bare `.` prompt caused tool calls; the adapter default prompt `Reply with exactly: ok. Do not use any tools.` returned `ok` cleanly.
- **Scheduled idle check (2026-12-29T00:17:15Z):** the T3 Code scheduled task ran at `00:17:26Z`; `tt list opencode --json` (00:17:27Z and 00:18:01Z) returned the session `anchored: true`, `used_percent: 0.0`, `resets_at: 2026-12-29T05:17:26Z`. `tt t opencode --json` at 00:18:14Z correctly returned `skipped / window_active` (exit 3) and sent no billable request.
  - **T3 evidence (not unique attribution):** `orchestration_v2_projection_runs` row ordinal 21 for this thread has `userMessageId = scheduled-task-message:scheduled-task:947236b2-77d3-4a63-82df-3dd2a9746c78:1798503437374:scheduled`, `requested_at = 2026-12-29T00:17:17.388Z`, `startedAt = 2026-12-29T00:17:19.143Z`, `completed_at = 2026-12-29T00:18:41.269Z`, model `opencode-go/deepseek-v4.1-flash`; this thread's OpenCode session in `C:/Environment/data/opencode/opencode.db` (`ses_d47dd7729ffezj6eqOYksvrFik`) shows the scheduled prompt at `00:17:21.366Z`. T3 Code `OrchestratorMcpService.scheduleTask` inherits the scheduling thread's model, so a T3 scheduled turn in this thread uses OpenCode Go. The `05:17:26Z` reset is consistent with that request, but parallel agents using the same model were active around it; without a provider-side request ID/log, the anchor cannot be uniquely attributed to this turn.
  - **Idle placeholder bug found (2026-12-29T10:17Z log):** at `10:17:45.445Z` the OS-level check called `tt list`; the response at `10:17:45.906Z` reported `used_percent: 0.0` with `resets_at: 15:17:45.853Z`, and the immediately following read at `10:17:46.678Z` reported `resets_at: 15:17:46.617Z` — the reset time slid forward with the read instead of staying fixed. That is OpenCode Go's idle placeholder (`now + 5h`), not an anchored window; the adapter incorrectly treated any future `resetsAt` as anchored, so `tt t opencode` skipped with `window_active` even when the window was idle. The adapter now treats a zero-percent window whose reset is approximately the full window length (2-second tolerance) as idle; anchored means `percent > 0` or a zero-percent reset strictly shorter than the window. Parallel agents can still anchor the window at any moment, so the check retries around the next reset. For the `15:19:55Z` reset, Windows Task Scheduler one-shot tasks `token-trigger-idle-check-01..06` were registered at `15:19:56Z`, `15:20:00Z`, `15:20:05Z`, `15:20:15Z`, `15:20:25Z` and `15:20:55Z`; a cleanup task `token-trigger-idle-check-cleanup` at `15:21:25Z` unregisters all of them after the run.

## Claude Code

Claude Code support (usage read, auth wrapper, headless trigger, token accounting, `models` row) is implemented and covered by offline fixtures. By owner decision on 2026-12-28 it is accepted as working; live subscription verification is not a release gate.

**macOS Keychain implementation (2026-12-29):** Claude Code stores credentials in the login Keychain by default. `src/providers/claude.rs` now reads via `/usr/bin/security find-generic-password -s <service> -w` and writes back via `security add-generic-password -U -s <service> -a <acct> -w <json>`, using service `Claude Code-credentials` (or `Claude Code-credentials-<first 8 hex sha256(auth_dir)>` for a custom directory), preserving unknown JSON fields and the `acct` attribute, with `<config_dir>/.credentials.json` as fallback when Keychain access is unavailable. Unit tests cover service naming and account parsing. Verified live on `mac@MacBook-Air.local` (macOS 27.2.0 arm64) on 2026-12-29 with a synthetic temporary Keychain item: `tt doctor` read the credential through `/usr/bin/security` (`auth OK`), and a temporary ignored Rust probe ran a full load → persist → reload roundtrip, confirming updated access/refresh tokens, preserved `unknownField` and preserved `acct` (`test@example.com`); the temporary keychain/search-list/file changes were removed afterwards. No real Claude subscription login was present on that Mac, so real-account usage/refresh remains offline-fixture verified as before.

## Cross-platform offline verification

| Target            | Result                                                                                                                                                                                                                                                                                                                                                                  |
| ----------------- | ----------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| Windows           | `cargo test --locked`: **51 passed** on 2026-12-29 after the Codex saved-memories fix, OpenCode idle-placeholder anchoring fix and Claude macOS Keychain helper tests (46 passed at the v0.1.1 review; earlier `cargo test --locked` also passed in GitHub Actions on Windows). Local release build v0.1.1: `token-trigger.exe` 11,488,866 bytes, `tt.exe` 1,246,748 bytes; v0.1.0 was 11,390,021 bytes; pre-M3 (no bundled SQLite) 8,817,230 bytes. A real 1-minute timer fired via Task Scheduler by itself and removed itself. |
| WSL Ubuntu        | `cargo test`: **46 passed** after the v0.1.1 review fixes; local release v0.1.1: `token-trigger` 7,900,840 bytes, `tt` 482,288 bytes. Earlier M1/M2 checks: `cargo build`; `tt models`; `profile add`; `schedule add` registered a systemd user timer, `remove` unregistered it; a real 1-minute timer fired by itself through the systemd user timer and removed the timer; `purge --yes` cleaned config/state/accounts. |
| macOS arm64       | 2026-12-29 SSH run: `cargo +stable test --locked` passed **51 tests** on `MacBook-Air.local` (macOS 27.2.0 arm64); synthetic temporary-Keychain read/write roundtrip passed. M3 SSH re-run on 2026-12-28: 37 passed at that point (including bundled SQLite), host `aarch64-apple-darwin`, macOS 27.2.1. v0.1.1 review-fix suite: `cargo test --locked` passed on the GitHub `macos-15` arm64 runner (the v0.1.1 release artifact was built there). Earlier M1/M2 checks: `cargo build`; `models`; `profile add`; `scan` found `.claude`; `schedule add` registered a launchd LaunchAgent; a real 1-minute timer fired through launchd; `purge --yes` cleaned up. |

## Stage 3 release and CI verification

- Repository: <https://github.com/leni8ec/token-trigger> (public), tag `v0.1.0`.
- CI/release workflow run <https://github.com/leni8ec/token-trigger/actions/runs/52332991635> succeeded on `v0.1.0`: `cargo test --locked` and `cargo build --release --locked` passed on `ubuntu-latest`, `windows-latest` and `macos-15`; the publish job created the release and uploaded assets. An earlier CI matrix run on the same code (`52327155660`, commit `73419a7`) was also green on Ubuntu, Windows and macOS.
- Release <https://github.com/leni8ec/token-trigger/releases/tag/v0.1.0> published 2026-12-28T16:13:57Z with:
  - `token-trigger-v0.1.0-x86_64-pc-windows-msvc.zip` — 2,823,428 bytes; SHA-256 `12ff8faa2f48d34610bf3ae7672fbd2f7991ca75a6ac3c75670690870b2b78e4`
  - `token-trigger-v0.1.0-x86_64-unknown-linux-gnu.tar.gz` — 3,513,672 bytes; SHA-256 `482d9275b394f0409deca07462b9c8c69b129e7572c2dbc939260c2827ff64b4`
  - `token-trigger-v0.1.0-aarch64-apple-darwin.tar.gz` — 3,118,415 bytes; SHA-256 `47d7d0ec668ddf6660852f5630cff758dcdacff482bbdbc86604b3273bac9178`
  - `SHA256SUMS` — 354 bytes.
- Downloaded all four assets and verified them with `sha256sum -c SHA256SUMS` in WSL: all three archives `OK`. Each archive contains `token-trigger` (or `.exe`), `tt` shim, `README.md` and `RELEASE_NOTES.md`.
- Release notes: [docs/releases/v0.1.0.md](../releases/v0.1.0.md); install/checksum steps are in the README; v1 migration policy is in ARCHITECTURE (no migration needed for the first release).
- `macos-latest` GitHub runner queue twice timed out after 15 minutes without assigning a runner; `macos-15` (arm64) completed the macOS build and tests.

### Post-release review fixes: v0.1.1

The pre-release implementation review findings were fixed and released as [v0.1.1](../releases/v0.1.1.md): per-auth-directory refresh locks with re-read and atomic fsync write-back, per-profile trigger locks, bounded history, schedule firing/removal fixes, config validation and tilde expansion, OpenCode profile isolation (no ambient env key, data folder named `opencode`), strict proof token counters and flag probing, private Unix permissions and stronger redaction, JSON rejection for interactive `auth login`, Ctrl-C/process-group cleanup, safer purge and the MIT LICENSE.

- Release <https://github.com/leni8ec/token-trigger/releases/tag/v0.1.1> published 2026-12-28 with (all verified with `sha256sum -c SHA256SUMS`):
  - `token-trigger-v0.1.1-x86_64-pc-windows-msvc.zip` - 2,852,405 bytes; SHA-256 `6c9cc035662fc71c0a40c1fdc300bae4afdbf5794c74746d5211bda63253d855`
  - `token-trigger-v0.1.1-x86_64-unknown-linux-gnu.tar.gz` - 3,555,065 bytes; SHA-256 `299beb99b0d35e4dcfdb2c2ecab4bca8958bf9d1307ba42cf4412722735c8bc3`
  - `token-trigger-v0.1.1-aarch64-apple-darwin.tar.gz` - 3,154,405 bytes; SHA-256 `adab229da9a50f4c9f80d7dabaced88d6669ab60523ad7cbddc7d57ddf5f78f9`
  - `SHA256SUMS` - 348 bytes.
- v0.1.1 release workflow run `52345583924` passed tests/builds on Ubuntu and Windows; the `macos-15` runner queue timed out twice, so the macOS arm64 artifact was built by a separate `macos-15` workflow dispatch run (tests passed there) and all v0.1.1 assets were published to the release manually.
- Temporary probe/manual macOS workflow files were removed from main after publishing; the tag-driven release workflow remains for future versions.
- Post-v0.1.1 release automation (commits `08c7063`, `3c39dba`, `5797e0d` pushed to `main`): `.deb` build script, Scoop manifest auto-update, crates.io job with `CARGO_REGISTRY_TOKEN` or Trusted Publishing OIDC, removed personal Homebrew tap; `CARGO_REGISTRY_TOKEN` secret added in GitHub on 2026-12-29. CI run `52500199638` on `5797e0d`: Windows and Ubuntu jobs passed; `macos-latest` job was cancelled while queued. The new release pipeline steps have not yet run on a tagged release (still unverified end-to-end).

### Release v0.2.0 (2026-12-29)

- Tag `v0.2.0` at `b6e4986`; release workflow run `52515316376` completed with **all 5 jobs success**: `build (ubuntu-latest)`, `build (windows-latest)`, `build (macos-15)`, `publish`, `publish-crates`.
- Release <https://github.com/leni8ec/token-trigger/releases/tag/v0.2.0> published 2026-12-29T12:03:27Z with:
  - `token-trigger-v0.2.0-x86_64-pc-windows-msvc.zip` — 2,852,382 bytes; SHA-256 `5d2fc66ca621fa4f2dd207f6bf7f15151f4afd3a9082346a33390f1f0e09b8e1`
  - `token-trigger-v0.2.0-x86_64-unknown-linux-gnu.tar.gz` — 3,553,828 bytes; SHA-256 `2144440195079d7fe173f29cfb8dc8e28dd7a2ed9bdd0a450b01d01f122a7e9b`
  - `token-trigger-v0.2.0-aarch64-apple-darwin.tar.gz` — 3,160,987 bytes; SHA-256 `6d92f887f1186c3739c546fab2da367f5aba3c3e7a9c8a5a79c90f6f340fa01a`
  - `token-trigger_0.2.0-1_amd64.deb` — 2,851,384 bytes; SHA-256 `aac6a0e9b68b67179e54fe709dd931ea4331d19aad9b33d9e7f64889c20f6df1`; verified with `dpkg-deb -I/-c`: `/usr/bin/token-trigger`, `/usr/bin/tt`, README, copyright; `Depends: libc6`
  - `SHA256SUMS` — 454 bytes; downloaded `.deb` hash matched SHA256SUMS.
- Scoop manifest updated automatically by the workflow: commit `637ed03` (`chore(release): update Scoop manifest for v0.2.0 [skip ci]`), URL/hash/extract_dir match the release.
- crates.io package `token-trigger` version `0.2.0` published 2026-12-29T12:04:21Z via `CARGO_REGISTRY_TOKEN`; sparse index entry present.
- Follow-up resolved 2026-12-29: owner configured crates.io Trusted Publishing (`leni8ec` / `token-trigger` / workflow `release.yml`) and deleted the `CARGO_REGISTRY_TOKEN` GitHub secret; `gh secret list` reports no secrets. OIDC publication will be confirmed on the next approved tag. See the [Stage 4 closure report](2026-12-29-stage4-closure.md).

## Still unverified

- OpenCode Go: a clean idle rolling-window usage payload (the sliding full-length reset placeholder is now recognized as idle) and a full `tt t opencode` `triggered` + `confirmed: true` run. The retry OS tasks `token-trigger-idle-check-01..06` and cleanup are registered in Windows Task Scheduler (outside `schedules.json`, so not visible in `tt s`) for 18:19:56–18:20:55 local and cleanup 18:21:25 local on 2026-12-29; at 16:38 local they were Ready with last result 267011 (not yet run). Check `.cache/m3-live/idle-check-*.log` after 18:21 local. Parallel agents may anchor the window between attempts.
- Google Antigravity live verification is blocked until VPN + `agy login` on the host (CLI 1.6.5 installed, not signed in). The adapter is now implemented as Experimental, offline verified only; see the [Stage 4 closure report](2026-12-29-stage4-closure.md).
- Z.ai GLM Coding Plan live verification awaits a Z.ai API key in the Experimental profile's `api_key` file; ZCode is installed and registered, but its credentials are encrypted (`enc:v2`) and its CLI has no usage command. See the [Stage 4 closure report](2026-12-29-stage4-closure.md).
