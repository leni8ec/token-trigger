# Provider specifications

This document defines what each provider adapter must read, check, run and report. Evidence and source links for the claims here are collected in the [provider landscape research](../research/providers.md). Provider ordering and delivery stages are in the [foundation plan](../initiatives/0001-foundation/PLAN.md). Angle-bracket tokens in command examples are placeholders; replace them including the brackets.

## Status levels

| Status       | Meaning                                                                                       |
| ------------ | --------------------------------------------------------------------------------------------- |
| Target       | Specified here and scheduled in the current plan; acceptance scenarios apply                  |
| Candidate    | Plausible fit, mechanism not yet verified; not exposed as a trigger target                    |
| Experimental | Implemented behind an explicit per-profile opt-in because it relies on undocumented behavior  |
| Excluded     | Does not benefit from a first-request trigger (fixed reset period, not anchored by a request) |

## Capability summary

| Provider                    | Status                          | Auth directory                                                    | Usage read (zero-quota)                                                                        | Trigger path                                                                                                   | Rolling window(s)                                              |
| --------------------------- | ------------------------------- | ----------------------------------------------------------------- | ---------------------------------------------------------------------------------------------- | -------------------------------------------------------------------------------------------------------------- | -------------------------------------------------------------- |
| OpenAI Codex                | Target, M1                      | `CODEX_HOME` (default `~/.codex`)                                 | Codex app-server `account/rateLimits/read`; fallback HTTP `chatgpt.com/backend-api/wham/usage` | `codex exec` headless, ephemeral, JSONL                                                                        | Session window where the plan has one; weekly                  |
| Claude Code                 | Implemented (accepted)          | `CLAUDE_CONFIG_DIR` (default `~/.claude`); file-based credentials | HTTP `api.anthropic.com/api/oauth/usage`                                                       | Official Claude Code CLI only: headless print with `stream-json`                                               | Five-hour session and weekly on Pro/Max; Ultra has weekly only |
| OpenCode Go                 | Implemented                     | OpenCode data dir named `opencode` (`opencode.db` or `auth.json`) | HTTP `opencode.ai/zen/go/v1/usage`                                                             | `opencode run --standalone --format json --archived` (official CLI)                                           | Rolling 5h (`session`), weekly, monthly                        |
| Google Antigravity (Gemini) | Candidate                       | Antigravity sign-in, managed by `agy`                             | Through `agy` CLI                                                                              | `agy` headless mode                                                                                            | 5h and weekly (Gemini pool and Claude/GPT pool)                |
| Z.ai GLM Coding Plan        | Candidate                       | Provider-specific client login                                    | Community HUDs exist; endpoint to verify                                                       | To investigate                                                                                                 | 5h prompt window reported by community tools                   |
| Cursor                      | Excluded                        | Cursor app                                                        | Billing-month usage                                                                            | Not applicable                                                                                                 | Fixed monthly cycle                                            |
| GitHub Copilot              | Excluded                        | Copilot CLI / editor login                                        | Monthly premium requests                                                                       | Not applicable                                                                                                 | Fixed monthly reset                                            |
| Grok Build                  | Excluded                        | Grok CLI                                                          | Weekly or monthly credit pool                                                                  | Not applicable                                                                                                 | Fixed pool, not a 5h window                                    |

## Model and effort defaults

The lightest model and the lowest reasoning level are fixed per provider in the adapter and updated with token-trigger releases after verification against the current provider CLI. TokenTrigger does not compute "cheapest available" at runtime, because model catalogs and plans change and a wrong automatic choice would cost more or fail.

| Provider                | Built-in default model                           | Built-in default effort                                                          | Notes                                                                                                                                                                                            |
| ----------------------- | ------------------------------------------------ | -------------------------------------------------------------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------ |
| OpenAI Codex            | `gpt-6-luna`                                     | `none` (off), then `minimal`, then `low` if the model/CLI does not accept `none` | Model name from the initial project notes; exact availability and the `none` level are verified on codex-cli 0.180.0 in M1 and the constant is updated with a release if the provider changes it |
| Claude Code             | `haiku` alias                                    | `low`                                                                            | The alias follows the current lightest Haiku automatically; Claude Code 2.1.358 exposes `--effort` values `low`, `medium`, `high`, `xhigh`, `max` and no off level, so `low` is the floor        |
| OpenCode Go             | `opencode-go/hy4-flash`                          | `-` (no effort flag)                                                             | "Hy4 Flash" resolved to the OpenCode CLI model id `opencode-go/hy4-flash` on opencode v2.6.7; the CLI has no reasoning-effort flag, so `-` is metadata only and is omitted from the trigger command |

**Resolution.** Model and effort are resolved independently per field, first matching value wins:

1. **Model:** profile `model` → provider override `model` → adapter built-in default model.
2. **Effort:** profile `effort` → provider override `effort` → the lowest effort supported by the chosen model (prefer off/`none`, else `minimal`, else `low`, else the provider's minimum effort, else no effort flag when the model has no effort control).

A **provider override** is a user-level replacement of the provider's default model and effort pair, written only through `tt models set <PROVIDER> --model <MODEL> --effort <LEVEL>` (both values together in one call) and removed by `tt models reset <PROVIDER>` or `tt models reset --all`. It is stored in `[providers.<id>]` in the configuration and applies to every profile of that provider without explicit values. `tt models` shows the provider-level result with source `built-in` or `user`, and the fallback ladder. If the provider rejects a resolved combination, the trigger fails with the provider error; the user changes the profile or provider override. Profile-level values are never changed by `tt models reset`.

The trigger report always records the model actually requested and the effort used when the provider reports it. Raw reasoning effort is not part of the token report. Built-in defaults are owned by the adapter next to its command construction and covered by unit tests, so updating a default is a one-line release change.

## Provider contract

Every adapter must provide the operations defined in [ARCHITECTURE.md](ARCHITECTURE.md#provider-adapter-contract). The following rules apply to all of them:

- **Normalize by length.** Map provider windows to canonical kinds using reported duration: 5 hours (18,000 s) is `session`, 7 days (604,800 s) is `weekly`, monthly (provider-reported monthly window, normalized as 30 days) is `monthly`. Never rely on field order or the names `primary` / `secondary`.
- **Distinguish idle from active.** An idle window is present but not anchored. Only an anchored window blocks a trigger.
- **Respect plan shape.** If there is no rolling session window, return `no_rolling_window`. Do not fall back to triggering for the weekly window.
- **Prove success.** The adapter names the proof event and parses token counters only from it.
- **Fail closed.** If usage cannot be read or parsed, no trigger is sent.

---

## OpenAI Codex (M1 target)

### Auth

- Auth directory: `CODEX_HOME`, default `~/.codex`. The adapter sets `CODEX_HOME` for every `codex` child process and reads only that directory for the profile.
- Subscription auth lives in `<auth_dir>/auth.json` as ChatGPT OAuth tokens. File-based credential storage (`cli_auth_credentials_store = "file"` or default) is required; an API-key-only login or credentials held only in an OS keyring is reported as `trigger_unsupported` with a remedy to use a file-based ChatGPT login, because API keys have no subscription windows.
- Multiple accounts: separate auth directories, created with `CODEX_HOME=<dir> codex login` (the same pattern T3 Code uses for account folders). T3 Code account folders that hold only `auth.json` are valid.
- `auth.json` is read, never rewritten by TokenTrigger on the usage path when the app-server route is available. The official Codex binary owns token refresh.

### Usage read

Two sources, in preference order:

1. **`codex app-server` JSON-RPC `account/rateLimits/read`** (preferred). Spawn `codex app-server` with the profile's `CODEX_HOME`, perform the `initialize` / `initialized` handshake, call the method, read the result, close stdin and wait for exit. This uses Codex's own account stack, including token refresh and backend origin, and avoids racing the CLI on refresh tokens. Exact response field names must be confirmed against the installed version during M1.
2. **HTTP `GET https://chatgpt.com/backend-api/wham/usage`** (fallback when the app-server or method is unavailable). Headers: `Authorization: Bearer <access_token>`, `ChatGPT-Account-Id: <account_id>` from `auth.json`, an Accept header and a Codex-compatible User-Agent. This endpoint is unofficial and may change. On 401 the adapter refreshes once using the official refresh-token grant with Codex's public OAuth client and writes the rotated tokens back atomically under the auth-directory lock, preserving `id_token` and unknown fields as observed in community implementations.

Normalization from the HTTP payload (observed community schema):

- `plan_type` maps to the snapshot `plan`.
- `rate_limit.primary_window` and `rate_limit.secondary_window` are each optional. Classify a window with length of at least two days as `weekly`, shorter as `session`. This is required because the five-hour limit has been temporarily removed and the weekly window has appeared in `primary_window`.
- Each window carries `used_percent`, `limit_window_seconds`, `reset_after_seconds` and `reset_at`.
- **Anchored test.** The backend never reports "no window running": for an idle window it returns `used_percent = 0`, `reset_after_seconds = limit_window_seconds` and a `reset_at` that slides forward on every read. A window is anchored only when `reset_after_seconds < limit_window_seconds` (or, if that field is absent, `reset_at - now` is shorter than the full length minus a small skew tolerance). An unanchored window is exposed with `anchored: false` and `resets_at: null`.
- `rate_limit.limit_reached` maps to `limit_reached`.
- Unknown fields are ignored; missing required window fields produce a schema error.

Plan notes: plans differ in whether a five-hour window exists, and OpenAI has changed this over time. The adapter must never assume a five-hour window from the plan name: it triggers only when a short window is actually returned.

### Minimal trigger

Baseline command built by the adapter (flags present in Codex CLI 0.180.0; the adapter probes `codex exec --help` and omits unsupported flags for older versions):

```text
codex exec --ephemeral --json --skip-git-repo-check \
  --ignore-user-config --ignore-rules \
  --sandbox read-only --disable hooks \
  -C <empty-temp-dir> \
  -m <model> --effort <effort> \
  -c model_instructions_file=<one-char-file> \
  "."
```

Rules and rationale:

- `--ephemeral` keeps the synthetic turn out of sessions and the resume list; `--json` emits JSONL so the completed turn and its usage can be verified.
- The working directory is a fresh empty temporary directory (`-C`) and `--skip-git-repo-check` allows it to be outside Git. `--ignore-user-config` skips the user's `config.toml`; `--ignore-rules` skips execpolicy rules; `--sandbox read-only` and `--disable hooks` keep the synthetic session inert.
- `model_instructions_file` points at a generated file containing exactly one character (`.`) to replace default model instructions. An empty file is rejected by Codex; one character is the practical minimum. `-c` overrides remain active with `--ignore-user-config`.
- Model and effort follow the resolution order in [Model and effort defaults](#model-and-effort-defaults): default model `gpt-6-luna` with effort `none`, or the profile's explicit values. The adapter does not query the local model catalog at runtime; changing the default is a release update after verification.
- Prompt: profile prompt or the adapter default `"."`.
- Stdin is closed; environment is minimal plus `CODEX_HOME`; the child runs with the shared timeout and cleanup.
- Proof: a JSONL event with `"type":"turn.completed"` carrying `usage.input_tokens`, `usage.cached_input_tokens` and `usage.output_tokens`. `output_tokens` already includes reasoning tokens. Without this event the trigger failed even if the process exited 0.

Token accounting:

- `input = usage.input_tokens`
- `cached_input = usage.cached_input_tokens`
- `uncached_input = input - cached_input`
- `output = usage.output_tokens`
- `total = input + output`

Expected cost: the initial TokenTrigger measurement, using `gpt-6-luna` at effort `none`, recorded about 11,850 input tokens per trigger, of which about 6,270 came from cache and about 5,550 were uncached, plus about 8 output tokens. Most of the input is server-side system prompt and built-in tool schemas added for ChatGPT-authenticated requests and cannot be removed by client flags. Treat these numbers as the expected order of magnitude and verify per model, CLI version and plan; the report records the actual values every time.

### Confirmation

After proof, re-read usage via the same source until the session window is anchored (bounded budget, default 15 seconds). If proof exists but the window never anchors, report `unconfirmed`.

### Reset credits (not in M1)

Codex also exposes banked limit reset credits (usage response inline count, HTTP `GET /backend-api/wham/rate-limit-reset-credits`, consume endpoint, and an app-server consume method). Listing them is read-only and may be added to status later. Spending a credit is an explicit destructive action and is not part of the trigger flow.

---

## Claude Code (implemented)

### Auth

- Config directory: `CLAUDE_CONFIG_DIR` if set, otherwise `~/.claude`. This is Anthropic's documented mechanism for using several accounts. Each directory holds its own login and settings. The global config file is `~/.claude.json`, or `.claude.json` inside `CLAUDE_CONFIG_DIR` when the variable is set.
- Credentials: on Linux and Windows, `<config_dir>/.credentials.json` (mode 0600) containing `claudeAiOauth.accessToken`, `refreshToken`, `expiresAt` and related fields. On macOS the same JSON is stored in the login Keychain under service `Claude Code-credentials` (a per-directory item with a hashed suffix when `CLAUDE_CONFIG_DIR` is custom), with the file as fallback when the Keychain is unavailable. This layout is observed from community implementations and Anthropic's troubleshooting docs, not a public API.
- Login delegation: `CLAUDE_CONFIG_DIR=<dir> claude auth login`.
- Access tokens are refreshed with `POST https://platform.claude.com/v1/oauth/token`, `grant_type=refresh_token`, Claude Code's public client id as observed in community source, and rotated tokens are written back to the same store. Verify both endpoint and client id in M2 before implementation; this is the main reason the lock and atomic write-back rules in [ARCHITECTURE.md](ARCHITECTURE.md#credential-and-token-handling) matter.

### Usage read

`GET https://api.anthropic.com/api/oauth/usage` with the OAuth bearer token, `anthropic-beta: oauth-2025-04-20`, `anthropic-version: 2023-06-01` and a Claude Code compatible User-Agent. Response fields observed in community implementations:

- `five_hour` and `seven_day`, each with `utilization` (percent used) and `resets_at` (ISO time).
- Optional scoped buckets: `seven_day_opus`, `seven_day_sonnet`, `seven_day_fable` and similar `seven_day_*` / `five_hour_*` keys, plus a `limits` array used for per-model rows. These are exposed as `windows.scoped`.
- A `429` is ambiguous: it can mean the usage endpoint is throttled or that subscription access is disabled for the account/organization. Diagnose with a non-billable probe to `POST /v1/messages/count_tokens` (which does not create a Message) only when needed, and report subscription-disabled separately from rate limiting. Honor `Retry-After`.

Plan shape: Pro and Max plans have a five-hour session limit and a weekly limit; Ultra accounts without a temporary limit have only a weekly limit. When `five_hour` is absent or null the snapshot marks the session window absent and the guard returns `no_rolling_window`. A weekly limit is never triggered in its place.

### Trigger: official CLI only

Chosen approach (decided 2026-12-27): TokenTrigger triggers Claude through the official Claude Code CLI and never calls Anthropic's model API directly. A direct `POST /v1/messages` with a subscription OAuth token is rejected: it uses consumer credentials outside the official client, relies on undocumented headers and carries terms-of-service and breakage risk. There is no per-profile trigger-mode switch; the adapter owns one mechanism.

Billing classification depends on how the CLI is invoked, so M2 starts with a short live check on a real Pro or Max account, in this order:

1. **Headless print mode first.** It is the simplest, cross-platform and least invasive option:
   ```text
   claude -p "." --output-format stream-json --verbose --no-session-persistence \
     --strict-mcp-config --tools "" --model haiku --effort low \
     --settings '{"disableAllHooks":true,"promptSuggestionEnabled":false}'
   ```
   with `CLAUDE_CONFIG_DIR` set, `CLAUDE_CODE_DISABLE_CLAUDE_MDS=1`, `CLAUDE_CODE_SKIP_PROMPT_HISTORY=1`, a fresh empty temp directory, closed stdin and a timeout. `stream-json` with `--verbose` exposes the `result` event with usage and `rate_limit_event` with the unified five-hour reset time. Do not pass `--bare`: Anthropic documents that bare mode does not use the claude.ai subscription login and that it will become the default for `-p` in a future release. A community CI warm-up updated 2026-12-04 uses exactly `claude -p "hi" --model haiku --output-format stream-json --verbose` with `CLAUDE_CODE_OAUTH_TOKEN` from `claude setup-token` and reads `unifiedWindows.five_hour.resetsAt` from `rate_limit_event`; however, that token differs from a normal directory login. During the M2 check, with the profile's existing login, confirm that the request appears in `/usage` and that our own usage read changes the five-hour window from idle to anchored. If it does, this is the single implemented trigger and no PTY code is written.
2. **Interactive PTY session, only if headless does not anchor the subscription window.** Community evidence (`CCLimitPing`, December 2026) reports that print mode is billed through Agent SDK/API credits rather than subscription limits and drives an interactive session instead. That fallback spawns an interactive Claude Code session through a real pseudo-terminal (ConPTY on Windows), submits a one-character prompt, waits for the reply, terminates the session and deletes its transcript file under `<config_dir>/projects/*/<session-id>.jsonl` together with the sidecar directory. It uses a fresh session UUID, disables hooks and prompt suggestions in settings, passes `--strict-mcp-config` and `--tools ""`, prefers a directory already trusted by Claude Code without project settings (or the empty temp directory when acceptable), and reads token counters from the CLI's output. It costs more tokens than headless and is more fragile, which is why it is the fallback rather than the starting point.

M2 acceptance requires whichever mechanism succeeds to anchor the five-hour subscription window and match the reported token counters to the CLI's usage. The result of the live check and the selected mechanism are recorded in a dated report and reflected in this section.

Token accounting for Claude:

- From headless JSON output, usage comes from the final result or assistant usage records: `input_tokens`, `cache_read_input_tokens`, `cache_creation_input_tokens`, `output_tokens`.
- Anthropic counts `input_tokens` as uncached input excluding tokens read from or written to cache. Normalize: `cached_input = cache_read_input_tokens`; `uncached_input = input_tokens + cache_creation_input_tokens`; `input = cached_input + uncached_input`; `output = output_tokens`; `total = input + output`. The cache-write portion is also reported in the human detail when non-zero.
- Interactive mode may emit multiple assistant usage records; use the final accumulated usage reported by the session, not a sum of overlapping records. Verify against the CLI's own `/usage` or transcript totals during M2.

---

## OpenCode Go (implemented)

### Auth

- Data directory: `$XDG_DATA_HOME/opencode`, otherwise `~/.local/share/opencode`; on Windows also `%LOCALAPPDATA%/opencode` and `%APPDATA%/opencode`, on macOS `~/Library/Application Support/opencode`. `tt scan` adds a discovered folder containing `opencode.db` or `auth.json` as an `opencode` profile; `tt profile add NAME --provider opencode` reuses the discovered data folder (no managed `accounts/<name>` folder is created), and `--auth-dir <PATH>` points at an existing data folder.
- Credentials are read only from the profile's data folder: the active `opencode-go` row then active `opencode` row in the SQLite credential table (`select value from credential where integration_id = ?1 and coalesce(active, 1) = 1 order by (active is 1) desc limit 1`), then the same keys in legacy `auth.json`. Ambient environment keys (for example `OPENCODE_GO_API_KEY`) are not used, so the profile cannot silently switch to another account. The data folder must be named `opencode` (the standard `$XDG_DATA_HOME/opencode` shape); the trigger sets `XDG_DATA_HOME` to its parent. The database is read read-only (`rusqlite`, bundled SQLite). Older `auth.json` entries are arrays of accounts.
- Provider entry values are either OAuth entries (`type: "oauth"`, using `access` unless a numeric `expires` is in the past) or API keys (`key`, `apiKey`, `access`, `token`). Credentials are read, never written or refreshed by TokenTrigger; OpenCode owns login and refresh.
- Login delegation: `opencode auth login` (OpenCode stores the result in its own data directory).

### Usage read

`GET https://opencode.ai/zen/go/v1/usage` with `Authorization: Bearer <credential>` and `Accept: application/json`. Response observed live on 2026-12-28:

```json
{"usage":{
  "rolling":{"status":"ok","percent":2,"resetsAt":"2026-12-28T19:06:57Z"},
  "weekly":{"status":"ok","percent":5,"resetsAt":"2027-01-04T00:00:00Z"},
  "monthly":{"status":"ok","percent":86,"resetsAt":"2027-01-16T13:43:09Z"}
}}
```

- Normalization: `rolling` becomes `session` with 18,000 s, `weekly` becomes `weekly` with 604,800 s, and `monthly` becomes `monthly` with 2,592,000 s (30 days). At least one recognizable window is required; missing windows are omitted.
- Anchoring: a window is anchored when `percent > 0` or a `resetsAt` timestamp is still in the future; a zero-percent window without a future reset is idle. Live observation confirmed the active case; an idle OpenCode payload has not been captured yet (the test window was active), so this is the one OpenCode rule waiting for an idle-window live check. `resetsAt` is exposed only for anchored windows.
- `limit_reached` is true when any reported window reports 100% or more.
- Candidate loop: a `401` credential is skipped and the next candidate is tried; `403` with `error.type == "EntitlementError"` marks an account without a Go subscription and tries the next candidate (all unentitled → `subscription_required`); other HTTP errors fail closed (`usage_http`, `rate_limited`, `network`).

### Minimal trigger

```text
opencode run --standalone --model <model> --format json --title token-trigger --archived "<prompt>"
```

Rules and rationale:

- `--standalone` uses a private server for the run; `--format json` emits JSONL events; `--archived` keeps the synthetic session out of session lists; `--title token-trigger` labels it. The run happens in a fresh empty temporary directory with the shared timeout.
- Child environment is sanitized (`clear_env`): only standard system variables (`PATH`, `HOME`/`USERPROFILE`, `APPDATA`/`LOCALAPPDATA`, `TEMP`/`TMP`, locale/proxy/TLS variables), the user's XDG directories and `OPENCODE_CONFIG_CONTENT` are passed. `XDG_DATA_HOME` is set to the parent of the profile's `opencode` data folder so the CLI uses that profile's credentials; `OPENCODE_GO_API_KEY` and other ambient provider keys are not inherited. The user's XDG/OpenCode configuration remains available; project configuration cannot load because the cwd is empty.
- Model: resolved profile → provider override → built-in `opencode-go/hy4-flash`. No effort flag is passed (the CLI has none). Prompt: profile prompt or the adapter default `Reply with exactly: ok. Do not use any tools.` (an exploratory `"."` prompt caused tool calls and was rejected during verification).
- Proof: a JSONL `step_finish` event (part type `step-finish`) carrying `tokens`. The reply is the text of the last `text` event. An `error` event or process failure fails the trigger.

Token accounting (OpenCode reports cache separately from input):

- `uncached_input = tokens.input + tokens.cache.write`
- `cached_input = tokens.cache.read`
- `input = uncached_input + cached_input`
- `output = tokens.output + tokens.reasoning`
- `total = input + output`

Live trigger measurement on 2026-12-28 (opencode v2.6.7, model `opencode-go/hy4-flash`): reply `ok`, evidence `step_finish`, input 12,336 (cached 8,192, uncached 4,144), output 26 (including reasoning), total 12,362, duration ~9.5 s. The earlier manual probe reported input 11,032 (cached 1,280, uncached 9,752), output 3 + reasoning 68, cost 0. Cache hit rate varies per run; the report records actual numbers.

### Confirmation

After proof, re-read usage until the rolling session window is anchored (bounded budget, default 15 seconds). When the trigger runs while the rolling window is already active the guard skips the request; the live confirmation is pending the next idle rolling window.

---

## Candidates

Candidates are recorded so the adapter shape and roadmap account for them, not as implementation instructions yet. Each needs a research spike answering: can usage be read without billing, is there an anchored rolling window, can an official headless command start it, and how are tokens reported?

### Google Antigravity (Gemini)

- Windows: 5-hour and weekly limits for Gemini models, and separate pooling for Claude and GPT models inside Antigravity. Evidence: two community desktop tools that read limits and offer warm-up.
- Mechanism: limits and warm-up are read and triggered through Google's `agy` CLI, which manages its own sign-in. Headless mode is documented by Google for programmatic use.
- Open questions: exact `agy` invocation for a minimal Gemini request, parsing of its limit output, availability on all three platforms, and whether other pools share the same window start.
- Local spike (2026-12-28): `agy` 1.6.4 is installed on Windows and its help exposes `usage --json`, `models` and headless print flags (`-p`, `--model`, `--mode`, `--settings`, `--print-timeout`, `--output-format json`). The machine is not signed in, so the usage JSON shape and trigger output remain unverified and no adapter is implemented yet.
- Why candidate: official CLI exposes both reading and triggering; only the adapter needs to be written.

### Z.ai GLM Coding Plan

- Community quota HUDs for the Claude Code status line report a 5-hour prompt window and weekly pool for GLM Coding Plan. Evidence is thin in this research: endpoints, auth storage and a minimal trigger were not verified.
- Why candidate: the product is sold with a rolling 5-hour prompt budget, which matches the trigger use case. Needs a dedicated spike before any spec.

### Excluded providers

| Provider             | Reason                                                                                                                                                                                                       |
| -------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------ |
| Cursor               | Included usage follows the billing month with a fixed reset date; a first request does not anchor a new usage window. Monitoring could be added independently, but triggering has no effect.                 |
| GitHub Copilot       | Premium requests and related allowances reset on a monthly cycle; no rolling request-anchored window was found.                                                                                              |
| Grok Build           | Community monitor reports a weekly or monthly credit pool, not a rolling 5-hour window; triggering does not start a new pool.                                                                                |
| Gemini CLI free tier | Quotas described for the standalone CLI are clock-based (per minute/day); no evidence found that a request anchors a rolling window. Revisit if Antigravity support reveals a shared request-anchored limit. |

## Promotion checklist

Before a candidate becomes a target, record in the [foundation plan](../initiatives/0001-foundation/PLAN.md) and its research note:

1. Zero-quota usage read verified on a real account, with recorded sanitized response shape.
2. Anchored versus idle window semantics verified, including what an idle window looks like from the API.
3. Plan shapes documented, including accounts without a rolling window.
4. Official minimal trigger verified to anchor the window with proof from output and a usage re-read.
5. Token report verified against provider-reported usage or cost.
6. Cross-platform behavior known; any OS limitation declared.
7. Terms-of-service assessment: only official CLI or documented interfaces as the default trigger.
