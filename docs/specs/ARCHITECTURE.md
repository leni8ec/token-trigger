# Architecture

This document defines the structure of TokenTrigger, the responsibilities of its modules and the durable technical decisions. Requirements are owned by [REQUIREMENTS.md](REQUIREMENTS.md), provider mechanics by [PROVIDERS.md](PROVIDERS.md) and the command surface by [CLI.md](CLI.md).

## Shape of the system

TokenTrigger is one native executable, `token-trigger`, with a library core and a thin CLI front end. `tt` is a small shim that execs `token-trigger` with the same arguments; all examples use the shim. The binary ships a second target `tt` for that purpose. The core is UI-agnostic so a watcher or tray application can reuse it later.

```text
              +-----------------------------------------------+
   tt CLI --->|  command layer (list, scan, trigger, schedule,|
              |  profile, doctor, auth)                       |
              +----------------------+------------------------+
                                     |
              +----------------------v------------------------+
              |  core                                         |
              |   profile registry   scanner   guard          |
              |   report builder     scheduler               |
              |   history store      error taxonomy           |
              +----+-----------------------------+------------+
                   |                             |
        +----------v-----------+     +-----------v------------+
        | provider registry    |     | local stores           |
        |  codex adapter       |     |  config.toml           |
        |  claude adapter      |     |  state: history, locks |
        |  opencode adapter    |     |  empty temp dirs       |
        |  antigravity adapter |     |                        |
        |  zai adapter         |     |                        |
        +----+------------+----+     +------------------------+
             |            |
   usage read|            |trigger (child process)
             v            v
   provider usage API   official CLI (codex / claude / opencode / agy;
   or official app      zai uses claude with Z.ai env)
   server interface
```

Only the provider adapters talk to provider-specific surfaces. The command layer, guard, report and history never branch on provider names.

## Modules and responsibilities

| Module            | Responsibility                                                                                                                                                                                                  | Owns                                                                                                                      | Does not own                                   |
| ----------------- | --------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | ------------------------------------------------------------------------------------------------------------------------- | ---------------------------------------------- |
| Command layer     | Parse arguments, select profiles, invoke core operations, render human or JSON output, map outcomes to exit codes                                                                                               | Help text, output formatting, exit codes                                                                                  | Provider rules, token parsing                  |
| Profile registry  | Load, validate and persist configuration; resolve names, enabled state and default profile                                                                                                                      | Config schema and paths, profile defaults and state                                                                       | Filesystem discovery, credentials, usage       |
| Scanner           | Run explicit `tt scan`: check bounded candidate auth locations and add unknown folders as enabled profiles without touching existing entries                                                                    | Candidate location rules, discovered profile naming                                                                       | Reading credential contents, network calls     |
| Scheduler         | Manage per-profile timers for `tt schedule`: parse time arguments (profiles first, then times), persist/list/remove timers, compute next occurrences, register/unregister OS tasks, and handle `tt s fire <ID>` | Timer store, time parsing, next-occurrence arithmetic, 5-hour `--every` buffer, canonical `HH:MM`, OS backend abstraction | Guard rules, provider mechanics, network calls |
| Schedule backends | Register, unregister and check availability of user-scoped OS scheduled tasks for a timer on Windows (Task Scheduler), macOS (launchd LaunchAgent) and Linux (systemd user timer)                               | Native task naming, XML/plist/unit generation, catch-up settings                                                          | Timer definitions, guard, trigger              |
| Provider registry | Map provider identifiers to adapter implementations and declared capabilities                                                                                                                                   | Adapter contract, capability flags                                                                                        | Guard policy                                   |
| Provider adapter  | Locate auth, read and normalize usage, evaluate provider-specific trigger preconditions, build and execute the minimal trigger, parse proof and tokens                                                          | Provider endpoints, flags, payload parsing, window semantics                                                              | Global policy, rendering, config file layout   |
| Guard             | Decide from a usage snapshot whether a trigger is allowed and why                                                                                                                                               | Eligibility rules and reason codes                                                                                        | Sending requests                               |
| Trigger runner    | Spawn the provider command with isolation, timeout, bounded capture and cleanup                                                                                                                                 | Process lifecycle, temp directories, redaction                                                                            | Command-line construction (adapter owns it)    |
| Report builder    | Combine profile, usage before/after, proof and token counters into the canonical report                                                                                                                         | Token arithmetic, report schema                                                                                           | Provider parsing details                       |
| History store     | Append reports and retry hints to local state, enforce retention                                                                                                                                                | State file format and size bounds                                                                                         | Credential or session data                     |
| Renderer          | Present profile lists, model default tables, scan results, schedule events and trigger reports in human or JSON form                                                                                            | Layout and stable JSON schema                                                                                             | Business decisions                             |

## Provider adapter contract

Each adapter exposes the following conceptual operations through the Rust adapter trait.

1. **Static description** — provider identifier, display name, directory environment variable, declared capabilities (can read usage, can trigger, trigger requires a terminal, supports plan-limited windows), built-in default model, default effort, effort fallback ladder and the `experimental` flag. `tt models` renders these fields directly (JSON includes `experimental`).
2. **Probe(profile)** — check that the CLI exists when required, auth store is readable, and settings are valid. Never billable. Used by `doctor` and before trigger.
3. **ReadUsage(profile, auth, deadline)** — return a normalized `UsageSnapshot`. Must not create a model turn. May use the adapter's own auth refresh path under the locking rules below.
4. **EvaluateTrigger(profile, snapshot)** — provider-specific preconditions beyond the generic guard (for example: confirm the detected window is short enough to be a rolling window; confirm a selected model exists). Returns allowed or a reason code.
5. **PrepareTrigger(profile, snapshot)** — produce a `TriggerPlan`: command path and arguments, environment overrides, working directory kind, timeout, expected proof kind, parser selection. Pure and inspectable, so `--dry-run` prints it.
6. **ExecuteTrigger(plan, runner)** — run through the shared runner and parse stdout/stderr into `TriggerEvidence`: proof present, reply text, model, token counters, provider-reported cost when present.
7. **Confirm(profile, auth, window_kind, deadline)** — re-read usage within a short bounded budget and report whether the expected window is now anchored.

Adapters return classified errors instead of strings. Any provider-specific quirk stays inside the adapter module and is exercised by offline fixture tests.

## Data model

Conceptual records; field names for JSON output are fixed in [CLI.md](CLI.md).

**Profile** — `name`, `provider`, `auth_dir`, `enabled` (default `true`), `experimental` (default `false`; config validation requires `true` for Experimental providers), optional `model`, `effort`, `prompt`, `cli_path`, `extra_args`.

**UsageSnapshot** — `profile`, `provider`, `plan` (optional), `fetched_at`, `windows` keyed by kind (`session`, `weekly`, `monthly`, plus optional scoped windows such as per-model weekly), `limit_reached`, `raw_retry_after` (optional).

**UsageWindow** — `kind`, `window_seconds`, `used_percent`, `resets_at` (optional), `anchored` (bool), `limit_reached` (bool). A window reported by the provider but not currently enforced is absent, not a zero-usage window. An enforced window with no running period is present, unanchored, and usually at zero percent.

**Eligibility** — `allowed` (bool), `reason` (one of `eligible`, `window_active`, `weekly_exhausted`, `limit_reached`, `no_rolling_window`, `trigger_unsupported`, `not_anchored_unknown`), `window_kind` to be started.

**TriggerPlan** — `program`, `args`, `env_overrides`, `cwd_kind` (empty temp directory), `timeout`, `proof_kind`, `expected_window`.

**TriggerReport** — `profile`, `provider`, `result`, `triggered_at`, `model`, `prompt`, `reply`, `tokens`, `cost_usd`, `duration_ms`, `evidence`, `guard`, `window_before`, `window_after`, `confirmed`, `error`.

**TokenCounters** — `input`, `cached_input`, `uncached_input`, `output`, `total`; invariants: all non-negative; `uncached_input = input - cached_input`; `total = input + output`.

## Guard rules

The generic guard runs on a fresh usage snapshot, before any trigger plan is executed.

```text
if adapter cannot trigger this profile          -> trigger_unsupported
if session window is absent                     -> no_rolling_window
if provider limit_reached or session used 100%  -> limit_reached
if session window is anchored                   -> window_active
if weekly window exists and used 100%           -> weekly_exhausted
if adapter-specific checks fail                 -> adapter reason
otherwise                                       -> eligible (window_kind = session)
```

The guard is evaluated again for each profile in `trigger --all`. A skipped profile is a normal reported outcome, not a failure. Exit code semantics are defined in [CLI.md](CLI.md).

## Trigger flow

1. Resolve profiles from configured profiles only (no discovery): named profiles must exist and be enabled; `--all` selects every enabled profile; with no names the target is `default_profile`, otherwise the sole enabled profile, otherwise a usage error. A disabled profile named explicitly is a usage error pointing to `tt profile use <NAME>`.
2. For each profile in order:
   1. Probe the adapter (CLI present, auth readable) without billing.
   2. Read usage fresh, unless local state holds an unexpired retry time for this profile.
   3. Evaluate guard and adapter preconditions. If declined, emit a skip report and continue.
   4. Build the trigger plan. On `--dry-run`, emit the plan and stop for this profile.
   5. Create a fresh empty temporary directory; start the child process with the plan's environment, closed stdin, timeout and bounded stdout/stderr capture.
   6. Wait for exit with timeout. On timeout or interrupt kill the process tree; always delete the temporary directory.
   7. Require proof of a completed billable turn. Missing proof is a failure even on exit code 0.
   8. Normalize token counters and reply from provider output.
   9. Re-read usage within a bounded confirmation budget; record whether the expected window is anchored.
   10. Assemble the report, append it to history, emit it.
3. After all profiles, print a summary for multiple targets and exit with the aggregate code.

## Configuration, state and paths

Configuration and state follow platform conventions through the platform path helpers in `src/paths.rs` rather than hard-coded home paths.

| Kind     | Windows                                          | macOS                                                          | Linux                                                                                              |
| -------- | ------------------------------------------------ | -------------------------------------------------------------- | -------------------------------------------------------------------------------------------------- |
| Config   | `%APPDATA%\token-trigger\config.toml`            | `~/Library/Application Support/token-trigger/config.toml`      | `$XDG_CONFIG_HOME/token-trigger/config.toml` or `~/.config/token-trigger/config.toml`              |
| State    | `%LOCALAPPDATA%\token-trigger\`                  | `~/Library/Application Support/token-trigger/`                 | `$XDG_STATE_HOME/token-trigger/` or `~/.local/state/token-trigger/`                                |
| Accounts | `%LOCALAPPDATA%\token-trigger\accounts\<name>\`  | `~/Library/Application Support/token-trigger/accounts/<name>/` | `$XDG_DATA_HOME/token-trigger/accounts/<name>/` or `~/.local/share/token-trigger/accounts/<name>/` |

State contents: `history.jsonl` (bounded report history), `retry.json` (per-profile retry times from rate-limit responses), `schedules.json` (persistent per-profile timers: id, profile, kind `once`/`daily`/`every`, original spec, next firing time UTC, effective period for `every`) and `locks/` (per-auth-directory refresh locks, per-profile trigger locks used by concurrent scheduled firings). Temporary trigger directories live under the OS temporary directory and are removed after each run.

**Versioning and migration.** Configuration (`config.toml`), state (`state_dir`), history and timers are created directly in the documented format. Any release that changes a persisted shape must keep the `version` field, add an explicit migration before any operation that reads or writes the changed structure, preserve unknown fields where feasible, and document the migration and rollback behaviour in release notes. Users can always recover by editing or removing the configuration file or running `tt purge`; provider credential folders are never touched by TokenTrigger.

**Managed account folders.** `tt profile add <name> --provider <provider>` without `--auth-dir` creates the profile's persistent auth directory under the platform data directory at `accounts/<name>` and stores its absolute path in the configuration. The official CLI writes credentials there when `tt auth login <name>` runs; TokenTrigger creates only the empty directory and never writes credential files. Profiles added with `--auth-dir` (or found by `tt scan`) keep pointing at the user's existing folder. Removing a profile never deletes its auth directory. Experimental exceptions: `antigravity` reuses the single global `~/.gemini/antigravity-cli` folder managed by `agy login`; `zai` creates the managed `accounts/<name>` folder and the user places the Z.ai API key in `<auth_dir>/api_key` (TokenTrigger only reads it at runtime). Experimental providers are not discovered by `tt scan` and require `--experimental` in `profile add`.

Configuration shape:

```toml
version = 1
default_profile = "my-profile"  # optional; a bare `tt t` or `tt s 100` targets it

[providers.codex]          # optional provider-wide override set by `tt models set`
model = "gpt-6-luna"
effort = "low"

# `auth_dir` is always an absolute path. When `tt profile add` is called
# without `--auth-dir`, it is filled automatically with the managed
# `accounts/<name>` path under the platform data directory.

[defaults]
timeout_seconds = 120
confirm_timeout_seconds = 15
history = true

[profiles.personal]
provider = "codex"
auth_dir = "~/.codex"

[profiles.my-profile]
provider = "codex"
auth_dir = "~/.codex-my-profile"

[profiles.claude]
provider = "claude"
auth_dir = "~/.claude"
```

Optional per-profile keys are listed in FR-1.2. A `[defaults]` table holds timeouts and history toggle. Trigger tuning values such as the prompt default live beside the adapter defaults in code and are overridable per profile. Experimental providers require `experimental = true` on the profile (written by `tt profile add --experimental`; omitted/false in older configs remains valid for non-experimental providers).

Explicit profile settings override provider-level overrides, which override provider adapter defaults. Provider overrides live in `[providers.<id>]` and are written by `tt models set` (both `model` and `effort` stored together) and removed by `tt models reset`; absence of the table means the adapter's built-in pair is used. The `[defaults]` table holds run-level settings only (timeouts, confirmation budget, history toggle). Each profile has an `enabled` flag, `true` when omitted. No command except `tt scan` reads candidate auth locations; every other command uses the configuration file only. The profile's `auth_dir` is always used explicitly, never an ambient provider variable (`antigravity` uses the global `agy` keyring instead of a directory variable; `zai` reads only its profile `api_key` file).

**`tt scan`.** The scanner runs only when invoked and:

- Checks `CODEX_HOME` (when set), `~/.codex`, and top-level home entries matching `.codex*` that contain `auth.json` directly or in an immediate child directory (T3-style account folders such as `.codex-t3/work`).
- Checks `CLAUDE_CONFIG_DIR` (when set), `~/.claude`, and top-level home entries matching `.claude*` that contain `.credentials.json` or `.claude.json`; on macOS the default `~/.claude` directory counts even when credentials live in the Keychain.
- Adds each folder not already present as a profile's `auth_dir` to configuration as an enabled profile. Existing profiles are never modified, disabled or removed. Names derive deterministically from provider and directory: `.codex` → `codex`, `.codex-work` or `.codex_work` → `codex-work`, `.codex-t3/work` → `codex-work`, `.claude-personal` → `claude-personal`; collisions get a numeric suffix.
- Touches only these bounded paths, checks only for existence of expected auth artifacts, and never reads credential contents or makes network calls.

**Profile state and default.** `tt profile use` sets `enabled = true`; `tt profile unuse` sets `enabled = false`. Disabled profiles are excluded from `--all`, schedule targets, default resolution and implicit sole-profile resolution, and `tt list` does not read their usage. `default_profile` names the target of a bare `tt t`; `tt profile default <NAME>` writes it and requires an enabled profile. Removing or disabling the default profile clears it with a notice. When `default_profile` is absent, the only enabled profile is used implicitly. `tt list` marks the default with `*` and shows the state of every profile.

## Scheduling

`tt schedule` (alias `s`) separates persistent timer definitions from execution. Timers are executed by the operating system's native user-scoped scheduler, so there is no TokenTrigger daemon, no background process and no TokenTrigger autostart entry.

**Timer store.** `schedules.json` in the state directory holds an ordered list of timers: increasing numeric ID, profile name, kind (`once`, `daily`, `every`), the user's original `spec`, `next_at` in UTC, and for `every` the effective period in seconds. Adding a timer persists it and registers its OS task; registration failure rolls the store back and exits 1. `tt s` lists timers without side effects. `tt s remove`, `tt s clear` and `tt profile remove` unregister the OS tasks before deleting the entries. Disabling a profile keeps its timers and OS tasks; the task still fires but the fire handler skips without billing and advances or deletes the timer.

**Parsing.** Input order is profiles first, then times. Each time token is absolute (contains one of `: . , -`, daily local `H:MM`/`HH:MM`, minutes exactly two digits) or relative (digits and unit letters only: bare digits are minutes, units `d`, `h`, `m`; range 1 minute to 24 hours, one-shot). A non-time token after times have started is a usage error. `--every <DURATION>` uses the same duration syntax (1 minute to 24 hours) and is exclusive with positional times; when the requested duration is exactly 5 hours its effective period is 5 h 1 min, otherwise the requested value. All displayed times are local `HH:MM`.

**OS backends.** A schedule backend registers one user-scoped one-shot task for a timer's `next_at` that invokes `tt s fire <ID>`; repeating timers are re-armed by each firing:

| OS      | Backend             | Task shape                                                                                                                                                                |
| ------- | ------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| Windows | Task Scheduler      | User task named `token-trigger-<id>`, one-shot start at `next_at`, "start when available" for catch-up; hidden entry point                                                |
| macOS   | launchd LaunchAgent | Plist in `~/Library/LaunchAgents` with a calendar trigger; the fire handler verifies `next_at` so a stale calendar slot cannot fire early; unloaded and removed on delete |
| Linux   | systemd user timer  | `token-trigger-<id>.timer` and matching `.service` with an exact `OnCalendar` time and `Persistent=true`; managed with `systemctl --user`                                 |

`tt doctor` checks backend availability. A missing backend makes timer creation fail cleanly; providers and guards are unaffected. When the machine is off or asleep at `next_at`, the task fires once at the next opportunity the OS provides; missed periods of an `every` timer are collapsed by advancing `next_at` to the next future occurrence instead of firing repeatedly.

**Firing.** `tt s fire <ID>` is the internal entry point run by the OS task. It takes the per-profile trigger lock, loads the timer, and if the profile is disabled records a skip and advances/deletes the timer without any billable call. Otherwise it runs the same usage read, guard and trigger pipeline as `tt t`, appends the report to history, then deletes a `once` timer or computes the next `next_at` for `daily`/`every`, persists it, and registers the next OS task. A firing that is overdue still runs once through the guard. Ctrl-C, timer listing and manual triggers never interfere with registered OS tasks. There is no `tt s run` daemon command and no schedule dry-run.

**Identity output.** Help, version and titled screens use the full name `🎰 token-trigger`; `tt` is only the command alias and never carries the icon. Titled human screens start with one blank line, the title line, one blank line, content; separate content blocks are preceded by two blank lines. `-v`/`--version` print `🎰 token-trigger <version>`; `--verbose` is diagnostics only.

## Credential and token handling

TokenTrigger does not own a credential store and does not implement its own login. It reads credentials in three ways only: through the provider's official local interface (preferred, for example Codex app-server for usage), by reading the same files the official CLI reads, or by letting the official CLI process use them through the directory environment variable. Experimental exceptions: Google Antigravity lets `agy` use its own OS keyring/login; Z.ai GLM reads only the user-provided `<auth_dir>/api_key` file for its profile. TokenTrigger never decrypts another application's credential store (for example ZCode's `enc:v2` credential file) and never copies credentials between directories.

Rules:

- **Read, do not copy.** Auth files stay in the provider directory. TokenTrigger never writes a copy into its config, state, history, logs or temp directories.
- **Prefer the official owner of refresh.** Where the provider ships a local interface that returns usage using its own auth stack, use it; this avoids racing the official CLI on rotating refresh tokens.
- **Write-back when unavoidable.** When a direct refresh must be performed (Claude usage today), take an exclusive lock for the auth directory, re-read the store before refresh, send the refresh with the provider's public client identifier, write rotated tokens atomically back to the original store preserving unknown fields, and release the lock. If the store changed during the request, do not overwrite blindly.
- **macOS Keychain.** Claude Code stores credentials in the login Keychain on macOS by default, with a service name that depends on whether `CLAUDE_CONFIG_DIR` is custom. TokenTrigger reads the item through `/usr/bin/security find-generic-password -s <service> -w` (service `Claude Code-credentials`, or `Claude Code-credentials-<first 8 hex of sha256(config dir)>` for a custom directory), falls back to `<config_dir>/.credentials.json` when the Keychain item is unavailable or access is denied, and on refresh updates the same Keychain item via `security add-generic-password -U` preserving its `acct` attribute and unknown JSON fields (or writes the file atomically when the file was the source).
- **Redaction.** Before including provider stderr or error text in output, strip bearer tokens, long base64/hex-like strings and cookie values. Never print authorization headers.
- **File permissions.** Created state files use user-only permissions on Unix. TokenTrigger checks auth directories for existence and readability but never changes their permissions.

Further per-provider stores and refresh endpoints are specified in [PROVIDERS.md](PROVIDERS.md).

## Process isolation and limits

A trigger is a synthetic request and must behave like one:

- Working directory is a fresh empty temporary directory owned by this run; it is removed even on failure or interrupt.
- Stdin is closed (null device), because provider CLIs may otherwise wait for piped input when a prompt argument is also present.
- The child receives the profile's auth-directory variable and a minimal inherited environment (PATH, home, temp and proxy-related variables); provider-specific disable variables are added by the adapter.
- Feature switches that exist in the installed CLI are detected from its `--help` output and only passed when supported, so a newer TokenTrigger tolerates an older provider CLI. The detected capability set is cached per binary path and version for the process lifetime.
- Defaults: usage read timeout 10 seconds; trigger timeout 120 seconds; confirmation re-read budget 15 seconds with two or three attempts. All are configurable under `[defaults]` or `--timeout`; adapters document hard minimums.
- Captured stdout and stderr are capped (default 1 MiB combined per stream, only the last portion needed for diagnosis is kept). JSONL event parsing streams or scans lines without retaining unrelated events.
- On timeout, cancellation or Ctrl-C the child process tree is killed, then cleanup runs. Nothing is left in the provider's session list.

## Error taxonomy

| Class                  | Typical cause                                                             | User-facing effect                                                                | Exit code |
| ---------------------- | ------------------------------------------------------------------------- | --------------------------------------------------------------------------------- | --------- |
| Usage error            | Bad arguments, invalid config, unknown profile                            | Message plus hint, nothing executed                                               | 2         |
| Guard skip             | Window active, weekly exhausted, no rolling window, unsupported trigger   | Skip report with reason, nothing sent                                             | 3         |
| Auth error             | Missing credentials, rejected refresh token, subscription access disabled | Classified error naming profile and remedy; other profiles continue under `--all` | 1         |
| Rate limited           | Usage endpoint throttled                                                  | Error with retry time; retry time remembered in state                             | 1         |
| Network/provider error | Timeout, DNS/TLS failure, 5xx, unexpected response shape                  | Classified error; no trigger is attempted if usage could not be read              | 1         |
| Trigger error          | CLI missing, exit non-zero, timeout, missing proof event                  | Report with redacted tail and `failed` result                                     | 1         |
| Unconfirmed trigger    | Proof seen but usage re-read does not show an anchored window             | Report with `unconfirmed` result and warning                                      | 1         |
| Internal error         | Bug or I/O failure in TokenTrigger                                        | Concise message, no stack trace unless verbose                                    | 1         |

`--all` continues after per-profile errors and exits 1 if any profile failed or was unconfirmed, else 3 if any profile was skipped, else 0. Exit codes are defined normatively in [CLI.md](CLI.md#exit-codes).

## Decisions

### Accepted

- **Rust is the implementation language.** One native executable with a UI-agnostic core, strong adapter typing and `portable-pty` available if the Claude interactive trigger is needed; see the rationale below.
- **Official CLI for triggers.** Provider terms, billing classification and tokenisation belong to the official client; TokenTrigger orchestrates it. Direct provider HTTP calls are not used as a trigger path.
- **Auth directory as the profile identity.** Matches how Codex (`CODEX_HOME`) and Claude Code (`CLAUDE_CONFIG_DIR`) isolate accounts, including T3 Code account folders, without copying credentials. Configuration stores only the directory path; credentials stay in the provider's store and are read at runtime.
- **No standalone authentication.** TokenTrigger does not implement its own OAuth login or token vault. A profile points at an existing auth directory, and creating a new login delegates to the provider's official CLI with that directory variable set.
- **Static provider trigger defaults with explicit overrides.** Each adapter compiles in the lightest model and lowest supported effort for its provider; defaults change only with a token-trigger release after verification. Users can replace a provider's default pair with `tt models set` (stored in `[providers.<id>]`, removed by `tt models reset`) and override it per profile with `model`/`effort`; when no effort is set anywhere the adapter picks the lowest effort that model supports. No runtime cheapest-model lookup.
- **Guard-first execution.** No surrounding tool should trigger first and check later; status and trigger share the same normalized snapshot model.
- **Evidence-based success.** A completed-turn proof event is mandatory, and confirmation is a usage re-read rather than trusting exit codes.
- **TOML configuration with adapter-owned defaults.** One editable file, no database, easy inspection and versioning by the user.
- **Explicit `tt scan`, enable/disable state and selectable default.** Scanning happens only when the user runs `tt scan`; it adds findings to configuration. `profile use` / `unuse` control whether a profile participates in `--all` and implicit targets; `profile default` (or the sole enabled profile) is what `tt t` uses without arguments. Runtime commands never scan the filesystem.
- **Persistent timers executed by native OS schedulers.** `tt schedule` stores per-profile one-shot relative timers (max 24 h, bare numbers are minutes), daily absolute times and `--every` repeating timers (only an exact 5-hour interval gets a 60-second buffer); `tt s` lists them and OS tasks run `tt s fire <ID>` through the guarded trigger pipeline. No TokenTrigger daemon, no autostart entry, no schedule dry-run; a reset-anchored watcher and tray come later.
- **`tt purge`.** The only destructive data command: unregisters native tasks, removes config, state and managed `accounts`; custom auth folders and the executable are untouched. Requires interactive confirmation or `--yes`.
- **Program identity.** Full displayed name `🎰 token-trigger` with the `🎰` icon in help, version, titled screens and README; the short `tt` alias never carries the icon; `tt` with no arguments prints help; `-v` is version and `--verbose` is diagnostics.
- **Provider classification by window length.** Providers have changed which window occupies `primary_window`; length is the stable discriminator.

### Rejected

- **Standalone authentication** (own OAuth flow, token vault or credential import). It duplicates provider security-sensitive flows (PKCE, browser callback, SSO/2FA, workspace selection, rotating refresh tokens), would store a second copy of credentials, relies on undocumented public client ids and adds permanent maintenance without adding capability: the official CLI already performs login and is required for triggering anyway. Delegating login to the official CLI with the profile's directory variable covers new profiles with no extra credential handling.
- **Direct HTTP `/v1/messages` for Claude as a trigger.** Cheapest on paper, but uses consumer OAuth credentials outside the official client, depends on undocumented headers and carries terms-of-service and breakage risk. Rejected as a supported mode (see [PROVIDERS.md](PROVIDERS.md)).
- **Background daemon in the first release.** A watcher multiplies the cost of guard mistakes; prove manual guarded triggers first.
- **Runtime cheapest-model discovery.** Querying provider catalogs on every trigger is nondeterministic and can silently change cost when plans or catalogs shift. Each adapter instead carries a verified built-in default model and lowest effort, refreshed with releases and overridable per profile.
- **Automatic token refresh that writes concurrent with the official CLI.** Race on rotating refresh tokens; official local interfaces are preferred and locks are mandatory where write-back remains.

### Decision: implementation language

**Rust** gives a small native executable, strong types for the provider adapter contract, mature crates for the needed pieces (`clap`, `ureq`, `serde`/`toml`, `rusqlite`, `sha2`, with ecosystem crates available for future PTY/tray follow-ups) and lets the trigger, guard and report logic be unit-tested without a runtime. The cost is longer compile cycles and a steeper contribution barrier, accepted for a long-lived local tool.

Alternatives considered and not chosen: **Go** (fast builds and simple cross-compilation, but Windows ConPTY needs a third-party terminal package and the tray story is less uniform) and **TypeScript with Bun** (fast iteration, but a larger distribution and weaker PTY/keychain fit for a single executable).

## Extensibility: watcher and tray

A future `watch` loop periodically reads usage for enabled profiles, wait until an anchored session window resets (plus a small buffer), re-evaluates the guard and triggers if still eligible. It reuses the same adapter, guard, runner and report modules, adds a scheduler owned by one process (lock file in the state directory prevents duplicate watchers) and appends to the same history. A tray application links the same core library; only the command layer is replaced. Neither feature introduces provider-specific logic.

## Related documents

- [Requirements](REQUIREMENTS.md)
- [CLI contract](CLI.md)
- [Provider specifications](PROVIDERS.md)
