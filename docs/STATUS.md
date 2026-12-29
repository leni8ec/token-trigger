# Current status

Updated: 2026-12-29. Released version: **v0.2.0**. Unreleased on `main`: Experimental Antigravity and Z.ai adapters (`0.3.0` requires owner approval). Offline suite: **67 tests pass**.

No planned implementation stages remain. Completed stages and the foundation decisions are in the [implementation archive](archive/implementation/0001-foundation.md); measured results and live logs are in [reports](reports/INDEX.md). This file tracks only unresolved verification items and release gates.

## Open blockers and follow-ups

| Item | State / blocker | Next action | Evidence |
| --- | --- | --- | --- |
| OpenCode Go idle-window confirmation | Adapter is **In verification**; live `triggered` + `confirmed: true` run is not recorded yet. Six one-shot Windows tasks `token-trigger-idle-check-01..06` and `token-trigger-idle-check-cleanup` are Ready (last result 267011, never run at 16:38 local) for 18:19:56, 18:20:00, 18:20:05, 18:20:15, 18:20:25, 18:20:55 local, cleanup 18:21:25 on 2026-12-29. These are ad-hoc OS tasks outside `schedules.json`, so they do not appear in `tt s`. | After 18:21 local read `.cache/m3-live/idle-check-*.log` and `.cache/m3-live/state/history.jsonl`. On success update this file and promote OpenCode Go to Supported in [PROVIDERS.md](specs/PROVIDERS.md); ensure cleanup removed the tasks. Parallel agents on the same model can still anchor the window. | [Live verification](reports/2026-12-28-live-verification.md#opencode-go-m3), [Stage 4 closure](reports/2026-12-29-stage4-closure.md) |
| Google Antigravity live verification | Adapter is **Experimental** (`tt profile add ... --provider antigravity --experimental`); offline fixtures only. `agy` 1.6.5 is installed on this host but not signed in; VPN is needed for `agy login`. | With VPN available run `agy login`, then `tt doctor agy`, `tt list agy --json`, `tt t agy --dry-run`, `tt t agy --json`. Compare real `agy usage --json` and print JSON shapes with parser fixtures; adjust if needed and promote when the promotion checklist passes. | [Provider spec](specs/PROVIDERS.md#google-antigravity-gemini--experimental) |
| Z.ai GLM Coding Plan live verification | Adapter is **Experimental**; offline fixtures only. Needs a Z.ai API key in `accounts/<name>/api_key`. ZCode is installed and registered on this host, but its OAuth credentials are encrypted (`enc:v2`) and its bundled CLI has no quota/usage command; the desktop app uses private/internal quota endpoints. TokenTrigger does not decrypt or scrape ZCode's credential store. | Put a Z.ai API key into the Experimental profile's `accounts/<name>/api_key`, run `tt doctor zai`, `tt list zai --json`, `tt t zai --json`; verify real quota fields and trigger tokens, then promote when the promotion checklist passes. | [Provider spec](specs/PROVIDERS.md#zai-glm-coding-plan--experimental) |
| crates.io Trusted Publishing OIDC | Configured by the owner 2026-12-29; `CARGO_REGISTRY_TOKEN` deleted and `gh secret list` reports no secrets. The OIDC `publish-crates` path has not run on a tag yet. | On the next owner-approved release confirm the `publish-crates` job authenticates via OIDC and publishes the version. | [Live verification](reports/2026-12-28-live-verification.md#release-v020-2026-12-29), [Distribution research](research/distribution.md) |
| Release `0.3.0` approval | Experimental providers and `--experimental` are functional additions not yet released; no version bump or tag was created. | Ask the owner to approve a minor release when ready; update version and tag through the existing release workflow. | [Provider spec](specs/PROVIDERS.md#experimental-providers) |

## Maintenance rules

- A provider is marked Supported in [PROVIDERS.md](specs/PROVIDERS.md) only after its live promotion checklist passes; offline fixtures alone are not enough.
- Releases are explicit owner-approved, tag-driven milestone events; functional changes go to a minor version and patches contain fixes only.
- Reports and logs are append-only evidence; do not rewrite historical reports when current status changes.
