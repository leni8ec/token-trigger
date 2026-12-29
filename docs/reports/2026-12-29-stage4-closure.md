# Stage 4 closure — 2026-12-29

This report closes Stage 4 (M3 additional providers) and records the follow-ups and blockers left after closure. Normative behavior stays in the [specifications](../specs/PROVIDERS.md).

## Trusted Publishing follow-up (resolved)

- Owner configured crates.io Trusted Publishing for `leni8ec` / `token-trigger` / workflow `release.yml` on 2026-12-29 and deleted the `CARGO_REGISTRY_TOKEN` GitHub secret.
- Verified on the pipeline side: `gh secret list --repo leni8ec/token-trigger` reports **no secrets found**; `.github/workflows/release.yml` keeps the `id-token: write` permission, requests a short-lived token with `rust-lang/crates-io-auth-action@v1` when `CARGO_REGISTRY_TOKEN` is absent, and skips publishing an already-published version.
- The remaining verification is inherent to the next approved tagged release: confirm the `publish-crates` job authenticates through OIDC and publishes the new version. No repository change is pending.
- Why the owner performed this manually: crates.io Trusted Publishing settings live in the crates.io account UI and require the account owner; GitHub secrets can be managed by a maintainer token only if one with `admin:repo`/secrets permission is available to the agent. The owner's manual configuration is the expected path for account-level trust settings.

## OpenCode Go retry timers (found and recorded)

Six Windows Task Scheduler one-shot tasks and one cleanup task already exist on the development host:

| Task | Next run (local, UTC+3) | Next run (UTC) | State | Last result |
| --- | --- | --- | --- | --- |
| `\token-trigger-idle-check-01` | 2026-12-29 18:19:56 | 15:19:56Z | Ready | 267011 (not yet run) |
| `\token-trigger-idle-check-02` | 2026-12-29 18:20:00 | 15:20:00Z | Ready | 267011 (not yet run) |
| `\token-trigger-idle-check-03` | 2026-12-29 18:20:05 | 15:20:05Z | Ready | 267011 (not yet run) |
| `\token-trigger-idle-check-04` | 2026-12-29 18:20:15 | 15:20:15Z | Ready | 267011 (not yet run) |
| `\token-trigger-idle-check-05` | 2026-12-29 18:20:25 | 15:20:25Z | Ready | 267011 (not yet run) |
| `\token-trigger-idle-check-06` | 2026-12-29 18:20:55 | 15:20:55Z | Ready | 267011 (not yet run) |
| `\token-trigger-idle-check-cleanup` | 2026-12-29 18:21:25 | 15:21:25Z | Ready | 267011 (not yet run) |

Why they were absent from the previous status:

- These are **ad-hoc verification tasks registered directly in Windows Task Scheduler**, not TokenTrigger timers. They are not stored in the live `.cache/m3-live/state/schedules.json` and therefore do not appear in `tt s` or in the profile/usage status summary. They call PowerShell scripts under the ignored `.cache/m3-live/` directory (`run-idle-check.ps1`, `cleanup-idle-checks.ps1`) with the live profile config/state/data; each run writes `list-before`, `trigger`, `list-after` JSON results to a timestamped `.cache/m3-live/idle-check-*.log` and the cleanup task unregisters all seven tasks.
- Their times target the next OpenCode Go rolling reset seen in the live status read at `2026-12-29T13:09Z`: the session was active (8% used) with `resetsAt = 15:19:55Z` (18:19:55 local). The retries fire at +1/+5/+10/+20/+30/+60 seconds after that reset; the earlier status wording ("retry timers at +1/+5/+10/+20/+30/+60s after the next reset are scheduled") omitted their concrete task names, state and run window.
- At 16:38 local (`13:38Z`) all seven tasks were still `Ready` with last result `267011` (`SCHED_S_TASK_HAS_NOT_RUN`, 0x41303). No result exists yet; the live `triggered` + `confirmed: true` report must be read after 18:21 local from the generated log and history file, then the status updated.

## Google Antigravity (Experimental, offline verified)

- Installed CLI: `agy` 1.6.5 on Windows (`%LOCALAPPDATA%\agy\bin\agy.exe`); `agy login --status` exits 1 with "not signed in". Live sign-in remains blocked until the owner switches VPN and runs `agy login`.
- Implemented as Experimental behind explicit per-profile opt-in (`tt profile add NAME --provider antigravity --experimental`): auth directory points at the single global `~/.gemini/antigravity-cli`; `tt auth login` runs `agy login`; `tt doctor` runs `agy --version`, `agy login --status` and `agy usage --json` without billing.
- Offline verification: `tt profile add agy --provider antigravity` without `--experimental` is rejected; with `--experimental` the profile is created with the global config folder; `tt profile list` shows it; `tt doctor agy` shows CLI OK (1.6.5), auth/usage FAIL with "not signed in", scheduler OK; `tt list agy --json` returns classified `auth_missing` without spawning a billable turn; dry-run also fails closed with `auth_missing`.
- Usage parser accepts both proto-JSON camelCase (`groups[].buckets[].remainingFraction/resetTime/bucketId/refreshWindowLabel`) and snake_case (`groups[].buckets[].remaining_fraction/reset_time`), prefers the Gemini group, maps 5-hour and weekly buckets, treats a zero-usage full-length reset as idle, and returns 5-hour/weekly windows with scoped windows for other model pools. Trigger plan uses `agy --print <prompt> --mode plan --model <model> --effort none --output-format json --print-timeout <timeout>s --disable-slash-commands` (default model `gemini-3.5-flash-lite`), and parser requires usage token counters from JSON output. Both are covered by offline fixture tests.
- Live follow-up (blocker): after VPN is available run `agy login`, `tt doctor agy`, `tt list agy --json`, `tt t agy --dry-run`, then `tt t agy --json`; compare real `agy usage --json` and print JSON shapes with the parsers and adjust if undocumented fields differ; then promote from Experimental to Supported if the checklist passes.

## Z.ai GLM Coding Plan (Experimental, offline verified)

- Investigation answer: Z.ai is not blocked by lack of account. The host has ZCode installed (`%LOCALAPPDATA%\Programs\ZCode`, bundled CLI `resources\glm\zcode.cjs` 0.18.4) and `.zcode\v2\credentials.json` contains `zcodejwttoken` and `oauth:zai:access_token`. The blocker was extraction/use of that login: ZCode stores all credential values encrypted (`enc:v2`, decrypted only by ZCode's OS-protected credential cipher), and the bundled CLI has no `usage`/quota command (only `login`, `doctor`, `app-server`, `-p/--prompt` with optional `--json`). The desktop app's quota UI reads `/api/monitor/usage/quota/limit` with the decrypted OAuth token and internal `/api/v1/zcode-plan/billing/*` endpoints, so using the ZCode login directly would require decrypting another app's credential store or scraping its private protocol.
- Implemented Experimental path instead: explicit opt-in `tt profile add NAME --provider zai --experimental` creates `accounts/<name>/api_key` (one plain-text Z.ai API key per profile folder; `tt auth login` reports that path and does not implement a login). Usage read calls `GET https://api.z.ai/api/monitor/usage/quota/limit` with `Authorization: Bearer <api_key>`; normalization maps `TOKENS_LIMIT`/`CREDIT_LIMIT` with `unit=3, number=5` to the 5-hour `session` window, `unit=6` to `weekly`, and `TIME_LIMIT` `unit=5, number=1` to the optional monthly/MCP window; `percentage` is percent used, `nextResetTime` is epoch milliseconds, and a zero-percent full-length reset is treated as idle. Trigger uses the official Claude Code CLI configured for Z.ai (`ANTHROPIC_BASE_URL=https://api.z.ai/api/anthropic`, `ANTHROPIC_AUTH_TOKEN=<key>`, isolated temporary `CLAUDE_CONFIG_DIR`, default model `glm-5.3-flash`, no effort flag by default) and reuses Claude Code's `stream-json` `result` proof and token accounting. Offline tests cover fixtures for all windows, idle/exhausted states, key file reading and trigger plan env isolation.
- ZCode CLI is intentionally not used as the Z.ai trigger: it needs a ZCode installation-specific provider config for headless runs and shares the encrypted OAuth login; the Claude Code path is an official Z.ai-supported client for Coding Plan keys and fits the API-key credential file.
- Live follow-up (blocker): place a Z.ai API key into `accounts/<zai-profile>/api_key` (the current ZCode OAuth login cannot be read without decrypting `enc:v2`), run `tt doctor zai`, `tt list zai --json`, and `tt t zai --json` once a window is idle; verify the actual quota response fields (`level`, `limits`, `percentage`, `nextResetTime`) and trigger token proof, adjust if the service schema differs, then promote.

## Offline verification

- `cargo test --locked`: **67 passed, 0 failed** on Windows after adding Antigravity and Z.ai adapters and tests.
- CLI smoke tests (isolated temp config): experimental opt-in rejection and acceptance for both providers; `profile list`; `auth login` for Z.ai reports the `api_key` path; `doctor` for Antigravity reports CLI 1.6.5 OK, auth/usage not signed in, scheduler OK; `models --json` lists five providers with experimental flags (`antigravity`, `zai`); `list agy --json` and `tt t agy --dry-run --json` fail closed with `auth_missing`.
- CI note: the failure on run `52516819358` (docs commit `c2b0cb0`) was a cancelled `macos-latest` job (runner queue timeout); Ubuntu and Windows jobs passed, and the latest CI run `52521000444` on `e3acecc` succeeded. The `macos-latest` queue behavior is a known GitHub runner limitation, not a code failure; release builds use `macos-15`.

## Remaining blockers / follow-ups

1. **OpenCode Go live confirmation** — scheduled OS tasks fire 18:19:56–18:20:55 local (15:19:56–15:20:55Z); cleanup at 18:21:25 local; read `.cache/m3-live/idle-check-*.log` and `history.jsonl` after that and update the live report/status. Parallel agents on the same model can still anchor the window.
2. **Google Antigravity live verification** — blocked on VPN + `agy login`; implementation is Experimental and parser fixtures are based on the CLI binary's proto schema/community reference until the real signed-in `agy usage --json` and print JSON are captured.
3. **Z.ai GLM live verification** — blocked on providing a Z.ai API key file (not on registration); implementation is Experimental and the response/trigger fixtures are based on ZCode's bundled client code and the official usage plugin until verified on a real account. Direct reuse of ZCode's encrypted OAuth login is not implemented.
4. **Trusted Publishing end-to-end** — verify the OIDC publish path on the next owner-approved tagged release; no repository-side work remains.
5. **Release versioning** — functional additions (experimental providers + `--experimental`) belong to a future minor release (0.3.0) that requires explicit owner approval; no version bump or tag was created in this change.
