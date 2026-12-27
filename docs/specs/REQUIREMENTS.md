# Requirements

This document defines what TokenTrigger must do. Terms such as profile, auth directory, usage window and trigger report are defined in the [domain overview](../domain/OVERVIEW.md).

## Scope

TokenTrigger is a command-line tool, shipped as a single native executable, that runs on Windows, macOS and Linux. It reads subscription usage for configured profiles, decides whether a new session window can be started, triggers that window through the provider's official tooling with a minimal request, and reports the cost of the trigger.

The first release targets Codex. Claude Code follows once its subscription trigger path passes the acceptance gate in [PROVIDERS.md](PROVIDERS.md). Other providers are candidates until they pass the same gate.

## Functional requirements

### 1. Profiles and configuration

- **FR-1.1** Configuration is a TOML file in the platform configuration directory. `--config <PATH>` selects another file. Configuration is read on every invocation; there is no hidden global state outside the config, the local state directory and the provider auth directories.
- **FR-1.2** A profile has a unique name, a provider identifier, an absolute `auth_dir` path and an `enabled` state (default `true`). Optional per-profile settings are `model`, `effort`, `prompt`, `cli_path` and `extra_args`. Unset values fall back to documented provider defaults. The configuration stores only the auth directory path, never credential contents.
- **FR-1.3** **Discovery is explicit, never automatic.** No command scans the filesystem at invocation except `tt scan`. `tt scan` checks the known candidate locations and adds every directory that already contains a provider login as an enabled profile in the configuration. Codex candidates: `CODEX_HOME` when set, `~/.codex`, and top-level home directories whose name starts with `.codex` containing `auth.json` either directly or in an immediate child directory (T3-style account folders). Claude Code candidates: `CLAUDE_CONFIG_DIR` when set, `~/.claude`, and top-level home directories whose name starts with `.claude` containing `.credentials.json` or `.claude.json` (on macOS the default `~/.claude` directory counts even when credentials live in the Keychain). The scan is bounded to these locations and never recurses deeper. A directory already present as a profile's `auth_dir` is skipped and its settings, state and name are preserved. New profiles get deterministic names derived from provider and directory. `tt scan` is idempotent and never deletes or disables profiles.
- **FR-1.4** Several profiles of the same provider may point at different auth directories. Every provider CLI invocation for a profile receives the provider's directory environment variable (`CODEX_HOME` or `CLAUDE_CONFIG_DIR`) pointing at that profile's `auth_dir`. Credentials are never copied between directories by TokenTrigger.
- **FR-1.5** Profile management is available without hand-editing: `tt profile list`, `tt profile add`, `tt profile use`, `tt profile unuse`, `tt profile default`, `tt profile remove`. Each profile owns a persistent auth directory; several profiles of one provider are normal and each official CLI login writes only into its profile's directory.
  - `tt profile add <NAME> --provider <PROVIDER>` needs no folder from the user: TokenTrigger creates the profile folder under the platform data directory at `accounts/<name>` (creating the directory if needed) and stores its absolute path. It never writes credential files there; `tt auth login <NAME>` lets the official CLI do that.
  - `tt profile add <NAME> --auth-dir <PATH>` is the optional custom-folder form. With an existing folder and no `--provider`, the provider is detected from auth artifacts (`auth.json` → Codex; `.credentials.json` or `.claude.json` → Claude Code) and missing detection is an error. With an explicit `--provider`, a missing custom folder is created for a future `tt auth login`.
  - Providers whose adapter does not declare auth-directory support reject `profile add` with a clear error. `tt profile list` shows the full absolute `AUTH DIR` path in its rightmost column.
- **FR-1.6** Invalid configuration (unknown provider, missing required field, duplicate profile name, unreadable file) fails before any network call or process spawn with an actionable message and exit code 2.
- **FR-1.7** `default_profile` names the target of a bare `tt t` (and a bare `tt s`). `tt profile default <NAME>` sets it and requires an existing enabled profile; `tt profile default` without a name prints the current default. Removing or disabling the default profile clears `default_profile` with a notice. When `default_profile` is unset, the only enabled profile is the implicit default. Disabled profiles are never chosen implicitly.
- **FR-1.8** `tt profile use <NAME>` enables a profile and `tt profile unuse <NAME>` disables it; both are idempotent and never touch the auth directory. Disabled profiles are excluded from `--all` targets, from default and sole-profile resolution, and from schedule targets; an explicit trigger or schedule naming a disabled profile fails with exit 2 and points to `tt profile use <NAME>`. `tt list` shows the state of every profile and reads usage only for enabled ones.

### 2. Usage reading

- **FR-2.1** Reading usage is zero-quota: it must not send a billable model request, create a session, or mutate provider state other than the token refresh described in FR-2.7.
- **FR-2.2** Each adapter normalizes provider data into usage windows with: kind, window length in seconds, used percent, reset time, whether the window is anchored (actively running), and limit-reached state. The snapshot also carries provider, plan name when reported, and fetch time.
- **FR-2.3** Windows are classified by their reported length, never by their position or field name alone. A five-hour window and a weekly window keep their identity when a provider reorders or removes one of them.
- **FR-2.4** An idle (unanchored) window must not be reported as active. For Codex the adapter compares the server's remaining time with the full window length; a window with the full length remaining is idle even if a reset time is returned.
- **FR-2.5** If the provider reports no rolling short window for the account (for example a plan with only a weekly limit), the snapshot marks it as absent. The guard treats this as not triggerable rather than an error.
- **FR-2.6** Usage failures are classified: missing auth, expired or rejected auth, subscription access disabled, rate limited (with retry time when provided), network failure, unexpected response shape, and provider CLI unavailable. The message must name the profile and the failing step without exposing tokens.
- **FR-2.7** Token refresh, when required, goes through the provider's official local interface if one owns refresh (for example the Codex app-server). If direct refresh is unavoidable, the adapter serializes refreshes per auth directory through a lock, writes rotated tokens back atomically to the original store, preserves unknown fields and file permissions, and never refreshes concurrently with another TokenTrigger process for the same auth directory.
- **FR-2.8** A rate-limit response is honored: the adapter records the retry time per profile in local state and does not call the usage endpoint again before it expires.

### 3. Guard

- **FR-3.1** A trigger is eligible only when all of the following hold on a fresh usage read: the rolling short window exists; it is not anchored; the provider reports the limit is not reached; and the weekly window, when present, is not exhausted.
- **FR-3.2** When the rolling window is already active, the guard declines with reason `window_active` and sends nothing.
- **FR-3.3** When the weekly limit or the provider-wide limit is exhausted, the guard declines with reason `weekly_exhausted` or `limit_reached` and sends nothing.
- **FR-3.4** When no rolling short window exists for the account, the guard declines with reason `no_rolling_window`.
- **FR-3.5** `--dry-run` performs the usage read and guard evaluation, then prints the exact command that would run without executing it. A dry run that would be declined reports the same skip as a real run.
- **FR-3.6** The guard is never bypassed by ordinary flags. No override flag is provided in the initial releases.

### 4. Trigger

- **FR-4.1** A trigger runs the official provider CLI for the selected profile in an isolated environment: a fresh empty temporary working directory, the profile's auth directory variable, no stdin, inherited minimal process environment, and a wall-clock timeout. On timeout the entire child process tree is terminated.
- **FR-4.2** The request is minimized per provider: cheapest allowed model by default, lowest reasoning effort, a one-character prompt and, where supported, a one-character model-instructions file that replaces default instructions. Tool definitions, hooks, MCP servers, project instructions and session persistence are disabled wherever the CLI exposes switches. Provider-specific details live in [PROVIDERS.md](PROVIDERS.md).
- **FR-4.3** The trigger uses a fresh temporary directory that is removed afterwards. No transcript, history entry, session file or resume entry may remain after a trigger.
- **FR-4.4** Success requires provider-specific proof of a completed billable turn (for Codex, a `turn.completed` event carrying usage). A zero exit code without that proof is a failure.
- **FR-4.5** After a successful trigger the adapter re-reads usage within a bounded budget and records the window state before and after. If the window still does not appear anchored, the result is reported as unconfirmed and the command exits non-zero with a warning.
- **FR-4.6** `trigger --all` processes profiles sequentially in configuration order, continues after a per-profile failure or skip, prints one summary and exits with the highest-severity status.
- **FR-4.7** Standard output capture is bounded. Only the fields needed for the report and error diagnosis are retained; raw provider payloads are not printed by default.
- **FR-4.8** Each adapter carries a built-in default model and default reasoning effort, fixed in code and updated with token-trigger releases after verification against the provider CLI. The trigger never computes "cheapest available" at runtime and never queries a model catalog to choose a model. Built-in defaults per provider are listed in [PROVIDERS.md](PROVIDERS.md#model-and-effort-defaults).
- **FR-4.9** Model and effort resolution is deterministic: explicit profile `model` and `effort` override the defaults independently. If only `model` is set, effort is the lowest level supported for that model (prefer off/`none`, else `minimal`, else `low`, else the provider's minimum, else no effort flag when the model has no effort control). If only `effort` is set, the default model is used. If neither is set, the default pair is used. A provider-rejected combination fails with a clear error and is not silently raised to a more expensive setting.
- **FR-4.10** The trigger report records the model actually requested and the effort used; `tt profile list` shows `auto` for unset values, meaning the provider default pair. Changing the built-in default model or effort is a normal part of a release when a provider retires or renames the lightest option.

### 5. Trigger report and history

- **FR-5.1** Every trigger attempt produces a report containing: profile, provider, result, model used, prompt, reply text, token counters, duration, timestamp, proof kind, guard decision, window before and window after, optional cost estimate, and a redacted error on failure.
- **FR-5.2** Token counters are `input` (total input tokens), `cached_input` (input tokens served from cache), `uncached_input` (`input - cached_input`), `output` and `total` (`input + output`). When a provider separates cache writes, the write count is reported as an additional detail and counted in `uncached_input`.
- **FR-5.3** Cost is shown only when an estimate is available from provider-reported or locally configured pricing, and is labelled as an estimate. A missing estimate is `null`, never zero.
- **FR-5.4** Human output leads with the outcome, shows the reply and the token breakdown, and keeps errors and warnings explicit. `--json` output contains only machine-readable data as defined in [CLI.md](CLI.md).
- **FR-5.5** Completed trigger reports and skips are appended to a local JSONL history file in the state directory. History never contains tokens, raw HTTP headers or full raw provider events. History retention is bounded by size or entry count and can be disabled in configuration.

### 6. CLI and login delegation

- **FR-6.1** The CLI entry point is `tt`, also installed as `tokentrigger`. Commands and flags are specified in [CLI.md](CLI.md). The full displayed program name is `🎰 token-trigger` with the `🎰` icon wherever the name is shown (help, version, README, titled human screens); `tt` is only the short command alias and never appears with the icon. Running `tt` with no arguments shows the same help as `tt --help`. Titled human screens use this layout: one blank line before the title line, the title, one blank line, then content; separate content blocks (timer list, command list, and similar) are preceded by two blank lines. `--version` and its short form `-v` print `🎰 token-trigger <version>`; diagnostic verbosity is `--verbose` only.
- **FR-6.2** `tt list` (alias `ls`) works with or without named profiles: with no arguments it lists all configured profiles, marks the default, shows enabled/disabled state, and shows usage windows for enabled profiles; with profile names it shows only those. It never scans the filesystem for new accounts.
- **FR-6.3** `tt t` with no profile names targets `default_profile` when set, otherwise the only enabled profile. With several enabled profiles and no default it requires names or `--all` and exits 2 rather than triggering everything implicitly. `--all` targets every enabled profile and skips disabled ones.
- **FR-6.4** `tt doctor` checks configuration, CLI availability and version, auth store readability, usage endpoint reachability and required CLI flags per enabled profile. It never runs a billable request.
- **FR-6.5** `tt auth login <PROFILE>` runs the provider's official login command with the profile's auth directory variable set (for example `CODEX_HOME=<auth_dir> codex login`, `CLAUDE_CONFIG_DIR=<auth_dir> claude auth login`). TokenTrigger does not implement standalone authentication, its own OAuth flow, token entry or a credential vault. The command is part of M1 for Codex and is enabled for Claude Code from M2 when the Claude adapter lands. TokenTrigger never implements its own login for any provider.
- **FR-6.6** `tt profile default <NAME>` sets the default profile in the configuration file without touching the auth directory. `tt list` shows which profile is the default.
- **FR-6.7** Every command supports `--help` without configuration, network access or side effects.
- **FR-6.8** `tt scan` is the only command that discovers auth folders. It prints what was added and what was skipped, supports `--json`, never makes network calls or billable requests, and works with no existing configuration file.
- **FR-6.9** `tt models [PROVIDER...]` lists the built-in trigger defaults for every provider adapter present in the installed build: provider, default model, default effort and fallback ladder, with a note that profiles can override via `--model` and `--effort`. It reads static adapter metadata only, needs no configuration, network or provider CLI, supports `--json`, exits 0 on success and 2 for an unknown provider. `tt models` is listed in help.

### 7. Provider extensibility

- **FR-7.1** Provider knowledge is isolated in adapter modules behind the contract in [ARCHITECTURE.md](ARCHITECTURE.md). Guard rules, reporting and CLI commands do not branch on provider identifiers.
- **FR-7.2** A provider is marked supported only after demonstrating on a real account: zero-quota usage read, reliable anchored-window detection, guard behavior, a minimal trigger that anchors the window, and token accounting. Until then it is a candidate and is not exposed as a trigger target.
- **FR-7.3** Adapter response parsing must tolerate unknown fields and missing optional windows, and must fail with a schema error when required fields are missing.

## 8. Scheduling

- **FR-8.1** `tt schedule` (alias `s`) manages persistent per-profile timers. Timers are stored in `schedules.json` in the state directory and survive restarts. Each timer belongs to exactly one profile; several timers may exist per profile. Timers are executed by the operating system's native user-scoped scheduler; TokenTrigger keeps no background process and adds no TokenTrigger autostart entry.
- **FR-8.2** With no arguments, `tt s` lists all stored timers: ID, profile, kind (`once`, `daily`, `every`), original time spec, canonical next time `HH:MM` and whether the profile is disabled. Listing never triggers anything.
- **FR-8.3** **Adding timers.** `tt s [PROFILE...] <TIME>...` adds one timer per time to each selected profile. Profiles are written first, then times. Target resolution follows `tt t`: named profiles, `--all` for every enabled profile, otherwise the default or sole enabled profile; with a default set, `tt s 100`, `tt s 6.00 14:30` and `tt s --every 5h` need no profile name. A disabled profile cannot receive new timers and keeps existing timers stored but not fired while disabled. Each added timer is persisted and immediately registered with the OS scheduler to invoke `tt s fire <ID>` at its `next_at`. If registration fails, the command exits 1 with a clear message and does not leave a stored timer behind.
- **FR-8.4** **Absolute times** are local wall-clock times of day. Hours and minutes are separated by one of `:`, `.`, `,` or `-` (for example `6:00`, `06.00`, `6,30`, `13-45`). An absolute timer is daily and persists after firing; its next occurrence is today if still ahead, otherwise tomorrow. Every time shown to the user is canonical `HH:MM` with a colon and two-digit hours and minutes.
- **FR-8.5** **Relative times** are one-shot timers. They accept bare digits meaning minutes (`30` = 30 minutes, `100` = 1 h 40 min) or digits with units `d`, `h`, `m` without separators (`30m`, `5h`, `1h30m`, `1d`). Duration must be from 1 minute to 24 hours. After firing, a relative timer is removed.
- **FR-8.6** **`--every <DURATION>`** adds a repeating timer for the selected profiles and cannot be combined with positional times. It accepts the same duration syntax as relative times, from 1 minute to 24 hours. When the requested duration is exactly 5 hours, the effective period is 5 hours 1 minute; every other duration uses the requested period unchanged. After each firing the next occurrence uses the effective period and is registered again.
- **FR-8.7** **Firing.** `tt s fire <ID>` is the internal entry point invoked by the native OS task for a timer that is due. If the profile is disabled, nothing is billed: a due `once` timer is deleted with a skip record and repeating timers advance with a skip record. Otherwise it runs the normal usage read, guard and trigger pipeline, appends the report to history and outputs the report. After processing, a `once` timer is deleted, a `daily` timer moves to its next local occurrence, an `every` timer moves to the next future occurrence using the effective period (missed periods are collapsed, not burst); the next OS task is registered or the timer is removed. Firing is serialized by a lock so overlapping timers cannot trigger the same profile concurrently. `--json` emits one JSON object per firing.
- **FR-8.8** **Native backends.** Windows Task Scheduler, macOS launchd LaunchAgent and Linux systemd user timers each register a user-scoped one-shot task for `next_at`; repeating timers are re-armed by each firing. When the machine was off or asleep at `next_at`, the missed timer fires once at the next opportunity where the OS supports catch-up, still through the guard; no burst of missed firings occurs. `tt doctor` checks native scheduler availability.
- **FR-8.9** **Removing.** `tt s remove <ID>...` unregisters the OS task and deletes timers by ID. `tt s clear [PROFILE...]` removes all timers of the named profiles, or of the default or sole enabled profile when none are named; `tt s clear --all` removes timers of every profile. `tt profile remove` removes that profile's timers and OS tasks. Unknown IDs, unknown profiles or invalid times exit 2 without changing stored timers.
- **FR-8.10** The scheduler never bypasses the guard: every firing re-reads usage and applies the guard before sending anything. `schedule` has no daemon mode and no dry-run mode; timers are listed with `tt s`.

## Non-functional requirements

- **NFR-1 Platforms.** Windows 10/11 and macOS on x64 and arm64, and Linux on x64. Every provider adapter works on all three platforms or declares its limitation visibly.
- **NFR-2 Distribution.** A single native executable with no runtime requirement other than the provider CLI when triggering that provider. Config and state follow platform conventions.
- **NFR-3 Privacy.** No telemetry, analytics, update pings or calls to TokenTrigger-operated servers. The only network traffic is to provider endpoints needed for usage reading or refresh, plus the official CLI's own traffic.
- **NFR-4 Security.** Secrets never appear in stdout, stderr, logs, reports or history. Any files TokenTrigger creates that could reveal account details use user-only permissions on Unix. Error tails from provider CLIs are redacted for token-like strings.
- **NFR-5 Robustness.** Every network call and child process has a timeout with a sensible default (usage read 10 seconds, trigger 120 seconds). Output capture is capped. An interrupt terminates the child process tree and leaves no temporary directory behind.
- **NFR-6 Interactivity.** Local startup and argument parsing are effectively instantaneous; `list` latency is dominated by provider reads, which run concurrently across profiles.
- **NFR-7 Testability.** Guard evaluation is pure and unit-tested. Provider parsers are tested against sanitized recorded fixtures. Process execution sits behind a seam that tests replace with fakes. Automated tests never call real AI models or real provider accounts.
- **NFR-8 Language.** All code, documentation, comments and CLI messages are in English.

## Milestone acceptance

### M1: Codex end to end

The milestone is accepted when, on the supported OS, with at least two Codex profiles in different auth directories:

1. With no configuration file, `tt scan` finds auth directories in the standard locations and adds them as enabled profiles; a second `tt scan` adds nothing; `tt list` does not discover anything by itself.
2. `tt list` shows the profiles, distinguishes an idle from an active window, marks default and enabled/disabled state, and sends no billable request.
3. `tt profile add work --provider codex` creates `<data dir>/accounts/work`, stores its absolute path and prints it; `tt profile list` shows the full absolute path in the rightmost `AUTH DIR` column. `tt profile add old --auth-dir <folder-with-auth.json>` detects Codex without `--provider` and stores that folder; `tt profile unuse old` disables it, `tt list` shows it as disabled without reading usage, and `tt t --all` skips it; `tt profile use old` re-enables it.
4. `tt profile default work` makes `tt t` with no arguments trigger `work`; with no default and several enabled profiles, `tt t` exits 2; with exactly one enabled profile, `tt t` uses it; disabling or removing the default clears it with a notice.
5. `tt t <idle-profile>` sends the minimal command, anchors the window, exits 0, and prints reply, model, input/cached/uncached/output/total tokens and window before/after.
6. `tt t <profile>` immediately afterwards declines with `window_active`, exits 3 and sends nothing.
7. `tt t <profile> --dry-run` prints the command and sends nothing.
8. `tt t --all --json` returns a schema-valid report with one entry per enabled profile and the correct overall exit code.
9. `tt doctor` reports CLI, auth and usage reachability without spending quota.
10. A trigger with an inactive or invalid auth fails with a classified, redacted error and no leftover session or temp directory.
11. A profile on a plan without a rolling short window is declined with `no_rolling_window`.
12. `tt profile add` followed by `tt auth login <profile>` launches the official `codex login` with `CODEX_HOME` pointing at the profile's auth directory, verifiable with a fake CLI in tests and manually on a real profile; TokenTrigger itself never reads input for or writes credentials.
13. `tt s work 100` adds a relative timer for `work`; `tt s work 6.00` adds a daily timer shown as `06:00`; with `work` as default, `tt s 100` and `tt s --every 5h` add the same kinds of timers without a profile name; `tt s` lists them with canonical `HH:MM` next times; `tt s remove <id>` removes one and its OS task; `tt s clear work` removes the rest and their OS tasks. Invalid times, durations over 24 hours and reversed profile/time order errors exit 2.
14. Adding a timer registers a native scheduled task for its next firing (`tt s work 1m` on Windows Task Scheduler in the manual test). The internal `tt s fire <id>` runs the guard and trigger for a due timer, removes a fired `once` timer and its task, advances `daily` and `every` timers and re-registers them; `--every 5h` advances by 5 h 01 min while `--every 2h` advances by 2 h; a disabled profile is skipped without billing. Removal unregisters the OS task. Automated tests use a fake scheduler backend.
15. `tt` and `tt --help` start with a blank line, then `🎰 token-trigger`, a blank line, the short description, two blank lines and the command blocks; `tt list` and `tt s` use the same one-blank-line title layout with two blank lines before their content blocks; `tt -v` and `tt --version` print `🎰 token-trigger <version>`; `--verbose` is diagnostic only.

### M2: Claude Code end to end

Accepted when the official-CLI Claude trigger described in [PROVIDERS.md](PROVIDERS.md) anchors the five-hour subscription window on a real Pro or Max account, the report's token counters match the provider CLI's reported usage, `tt list` correctly shows `no_rolling_window` for an account without a five-hour limit, and `tt auth login <profile>` launches `claude auth login` with `CLAUDE_CONFIG_DIR` pointing at the profile's directory (verified with a fake CLI and manually). Automated tests remain offline.

### M3: Additional provider

Accepted per provider when the evidence listed in FR-7.2 exists and the adapter passes the same M1 scenarios. Provider order and selection are recorded in the [foundation plan](../initiatives/0001-foundation/PLAN.md).
