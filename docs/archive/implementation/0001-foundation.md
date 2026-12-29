# Implementation archive — 0001 foundation

Archived 2026-12-29. This document preserves the completed foundation initiative: its durable decisions and stage outcomes. Current release state and open verification blockers live in [STATUS.md](../../STATUS.md); normative behavior lives in [specs](../../specs/REQUIREMENTS.md); measured evidence remains in [reports](../../reports/INDEX.md).

## Durable decisions

| Decision | Choice |
| --- | --- |
| Implementation language | Rust: one small native executable with a `tt` shim; strong typing for the adapter contract, mature crates for CLI, HTTP, TOML and credentials. |
| Authentication model | Native authentication only: managed `accounts/<name>` folders (or the provider's existing data folder) and `tt auth login` delegating to the official CLI. Experimental providers opt in with `--experimental`: Antigravity uses the single global `agy` login; Z.ai reads a per-profile `api_key` file and triggers through the official Claude Code CLI configured for Z.ai. TokenTrigger never copies credentials or decrypts another application's store. |
| Account discovery and profiles | Discovery only via explicit `tt scan` (Codex, Claude Code, OpenCode bounded locations). `profile add` creates managed folders (or reuses OpenCode's data folder / Antigravity's global folder); `use`/`unuse` toggle participation; `profile default` sets the bare-`tt t` target. Experimental providers are not auto-scanned. |
| Usage and guard | Provider adapters normalize windows into `session` (5h), `weekly` (7d) and optional `monthly`; idle placeholders are unanchored and never block a trigger; the guard reads fresh usage and refuses to trigger when the session window is active, the weekly/provider limit is exhausted, or no rolling session window exists. |
| Triggers and proof | Official provider CLIs only: Codex `codex exec` (`turn.completed`), Claude Code headless `claude -p` (`result`), OpenCode Go `opencode run --standalone` (`step_finish`), Antigravity `agy --print` (`antigravity_json` usage). Direct model APIs with subscription credentials are rejected. Token accounting and confirmation come from provider output and a bounded usage re-read. |
| Model and effort defaults | Built-in lightest model and lowest supported effort per provider; resolved per field as profile → provider override (`tt models set/reset`) → built-in. No runtime cheapest-model lookup. |
| Trigger command surface | `list`/`ls`, `models`, `scan`, `trigger`/`t` (`--all`, `--dry-run`), `schedule`/`s`, `profile`, `doctor`, `auth login`, `purge`, `-h/--help`, `-v/--version`, plus `profile add --experimental`. |
| Scheduling | Persistent per-profile timers in `schedules.json`, executed by native user-scoped schedulers (Windows Task Scheduler, macOS launchd, Linux systemd user timers) through internal `tt s fire <ID>`; no daemon or autostart; 5-hour `--every` gets a 60-second buffer. |
| Release and distribution | Releases are explicit owner-approved, tag-driven milestone events. Functional changes bump minor versions (0.2, 0.3, ...), patches contain fixes only. GitHub Releases are primary with `.deb`, checksums, Scoop manifest auto-update and crates.io publication (v0.2.0 used `CARGO_REGISTRY_TOKEN`; Trusted Publishing OIDC configured by the owner 2026-12-29 and the secret deleted; next tag validates OIDC). |
| Scope discipline | Simple working solution first; no workaround-heavy features. `watch`, tray, reset credits and extra distribution channels are out of scope for the foundation initiative. |

## Stage outcomes

### Stage 1 — Codex MVP (M1)

Completed and accepted. Rust workspace with canonical `token-trigger` and `tt` shim; config/state/profile registry; explicit `scan`; managed and custom auth directories; `models` list/set/reset; `list`/`trigger`/`doctor`/`auth login`/`purge`; Codex adapter (app-server `account/rateLimits/read` with HTTP fallback), guard, runner, report builder and history; persistent timers with Windows Task Scheduler, macOS launchd and Linux systemd backends. Live Windows verification: confirmed trigger (`turn.completed`, ~11.9k input, 9 output), guard skips, OS timer firing; offline CI matrix on Windows, Ubuntu and macOS. The Codex trigger passes `--no-read-memories` when supported to keep saved memories out of synthetic prompts.

### Stage 2 — Claude Code adapter (M2)

Completed and accepted by the owner 2026-12-28. Auth-directory discovery, file-based credentials plus macOS Keychain read/write via `/usr/bin/security` (synthetic Keychain roundtrip verified), OAuth usage normalization, refresh write-back with per-directory locking, native `claude auth login`, headless official-CLI trigger with `stream-json` proof and token accounting. Live subscription verification is not a release gate.

### Stage 3 — Release readiness

Completed. Release pipeline builds archives plus `.deb`, computes checksums, updates the Scoop manifest and publishes crates.io. Releases: [v0.1.0](../../releases/v0.1.0.md), [v0.1.1](../../releases/v0.1.1.md) (post-review locking, redaction, scheduling and safety fixes), [v0.2.0](../../releases/v0.2.0.md) (Claude macOS Keychain, Codex memory fix, OpenCode idle detection, automated packaging; release workflow all jobs succeeded). CI runs `cargo test --locked` and build on Windows, Ubuntu and macOS. Trusted Publishing configured 2026-12-29; OIDC publication is exercised on the next approved tag.

### Stage 4 — Additional providers (M3)

Closed 2026-12-29. See the [Stage 4 closure report](../../reports/2026-12-29-stage4-closure.md) for measured evidence and the current [STATUS.md](../../STATUS.md) for remaining verification blockers.

- **OpenCode Go (In verification):** data-folder discovery, SQLite/`auth.json` credential lookup, rolling/weekly/monthly usage through `opencode.ai/zen/go/v1/usage`, guard, headless `opencode run --standalone --format json --archived` trigger with `step_finish` proof, `models` row and native login. Live usage read and direct trigger path verified; idle-placeholder anchoring fixed. Remaining live confirmation is tracked in status.
- **Google Antigravity (Experimental):** opt-in `--experimental`; global `~/.gemini/antigravity-cli` auth with `agy login`; `agy usage --json` parser (camelCase proto-JSON and snake_case, Gemini group primary, 5h/weekly, scoped pools); `agy --print --mode plan --output-format json` trigger with usage proof; default `gemini-3.5-flash-lite` / effort `none`. Offline fixtures cover parsers and trigger plan.
- **Z.ai GLM Coding Plan (Experimental):** opt-in `--experimental`; per-profile `api_key` file; `GET https://api.z.ai/api/monitor/usage/quota/limit` mapping `TOKENS_LIMIT` unit 3/number 5 → session, unit 6 → weekly, `TIME_LIMIT` unit 5/number 1 → monthly; trigger through official Claude Code CLI with `ANTHROPIC_BASE_URL=https://api.z.ai/api/anthropic`, `ANTHROPIC_AUTH_TOKEN` and isolated `CLAUDE_CONFIG_DIR`; default `glm-5.3-flash`. Offline fixtures cover quotas, idle/exhausted states, key loading and trigger isolation. ZCode's encrypted OAuth store and private desktop protocol were intentionally not reused.

## Risks carried forward

| Risk | Mitigation |
| --- | --- |
| Unofficial usage endpoints or CLI JSON shapes change | Isolated adapters with fixtures; fail closed; schema errors visible in `doctor`/`list`; Experimental status until live evidence. |
| Refresh-token rotation races | Prefer official local interfaces (Codex app-server, OpenCode-owned refresh); per-auth-directory locks and atomic write-back where direct refresh is unavoidable (Claude). |
| Plan shape or idle-window differences | Classify windows by reported duration; anchored check from remaining time versus full length; never infer a rolling window from plan name. |
| Trigger leaves artifacts | Fresh temp cwd, ephemeral/archived/no-session flags, closed stdin, bounded environment, timeout and cleanup; locks per profile. |
| Native scheduler drift or duplicates | One OS task per timer ID; unregister before delete; fire handler verifies timer state; guard re-reads usage before every trigger. |
| Scope creep | Completed initiative archived; new work requires a new initiative or explicit owner direction. |
