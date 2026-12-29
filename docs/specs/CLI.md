# CLI contract

The canonical executable is `token-trigger`; `tt` is a small shim that forwards every invocation to `token-trigger`, and all examples below use that shim. The displayed program name is `🎰 token-trigger`. This document is the contract for commands, options, output shapes and exit codes. Provider mechanics are in [PROVIDERS.md](PROVIDERS.md).

## Conventions

- Human-readable output leads with the result, separates logical blocks with one blank line and keeps tables aligned.
- `--json` produces exactly one JSON document on stdout with no presentation whitespace, hints, colors or progress text. Fatal errors before an operation starts produce `{"error":{"class":"...","message":"..."}}` in JSON mode. `schedule --json` emits one JSON object per line. Interactive `tt auth login --json` is rejected with a usage error because the provider login owns the terminal.
- Colors are used only on a terminal and are disabled by `--no-color`, `NO_COLOR` or when output is redirected.
- Tokens, auth contents and authorization headers never appear in output, JSON, verbose logs or history.
- Options may be placed before or after the subcommand. `--help` never reads configuration, touches the network or spawns processes.
- Angle-bracket tokens in command synopses are placeholders: replace the token including the brackets (for example `<PROFILE>` becomes `my-profile`).
- All times shown to the user are local time in canonical `HH:MM` form with a colon and two-digit hours and minutes.
- The full displayed program name is always `🎰 token-trigger`; `tt` is only the short command alias and never appears with the icon. Human screens that show the program identity (help, `list`, `tt s` list, `list`-style views) use this layout: one blank line before the title line, the title `🎰 token-trigger`, one blank line, then content; separate content blocks such as a timer table or command list are preceded by two blank lines.

## Global options

| Option            | Description                                                           |
| ----------------- | --------------------------------------------------------------------- |
| `--config <PATH>` | Use this configuration file instead of the platform default           |
| `--json`          | Emit machine-readable JSON                                            |
| `--no-color`      | Disable colored output                                                |
| `--verbose`       | Add diagnostic detail on stderr, still redacted; never changes stdout |
| `-h`, `--help`    | Show help for the program or subcommand                               |
| `-v`, `--version` | Print the program identity and version (`🎰 token-trigger <version>`) |

## Commands

| Command                     | Aliases | Purpose                                                               | Billable                                  |
| --------------------------- | ------- | --------------------------------------------------------------------- | ----------------------------------------- |
| `tt list [PROFILE...]`      | `ls`    | List configured profiles with state and current usage windows         | No                                        |
| `tt scan`                   |         | Find auth folders and add them as profiles                            | No                                        |
| `tt models [PROVIDER...]`   |         | Show built-in model defaults and provider overrides                   | No                                        |
| `tt models set <PROVIDER>`  |         | Set a full provider override (`--model` and `--effort` required)      | No                                        |
| `tt models reset`           |         | Reset a provider override (`<PROVIDER>`) or all overrides (`--all`)   | No                                        |
| `tt trigger [PROFILE...]`   | `t`     | Start a new usage window for profiles when their current window is idle | Yes, only for eligible profiles           |
| `tt schedule ...`           | `s`     | Manage scheduled timers per profile                                   | Yes, at each firing for eligible profiles |
| `tt profile list`           | `pl`    | List configured profiles, state and default                           | No                                        |
| `tt profile add <NAME>`     |         | Add a profile: managed auth folder by default, `--auth-dir` optional  | No                                        |
| `tt profile use <NAME>`     |         | Enable a profile                                                      | No                                        |
| `tt profile unuse <NAME>`   |         | Disable a profile                                                     | No                                        |
| `tt profile default [NAME]` |         | Set or show the default profile                                       | No                                        |
| `tt profile remove <NAME>`  |         | Remove a profile from configuration                                   | No                                        |
| `tt doctor [PROFILE...]`    | `d`     | Diagnose configuration, auth, CLI and usage access                    | No                                        |
| `tt auth login <PROFILE>`   |         | Run the provider's native login CLI with the profile's auth directory | No                                        |
| `tt purge [--yes]`          |         | Remove all token-trigger program data                                 | No                                        |
Only `tt scan` looks for new auth folders. Every other command works with the profiles already in the configuration file.

### `tt list`

```text
tt list [PROFILE...]
```

`list` (alias `ls`) lists configured profiles with their state and current usage windows when called without names, or only the named profiles. The default profile is marked with a leading `*`. Usage is read only for enabled profiles; a disabled profile is shown with state `disabled`, no usage and no network call. Enabled profiles are fetched concurrently; a failure for one profile is shown for that profile and does not hide the others. Exit 1 if any targeted enabled profile failed to produce a reading, otherwise 0. A profile whose plan has no rolling session window is shown normally, with the session column reading `none`.

Human output (illustrative values):

```text
  PROFILE     PROVIDER  STATE     PLAN  SESSION                                    WEEKLY                            MONTHLY
* my-profile  codex     enabled   pro   active, 34% used, resets in 2h 05m        41% used, resets in 1d 2h        -
  personal    codex     enabled   plus  idle (not started)                        12% used, resets in 3d 4h        -
  old       codex     disabled  -     -                                         -                                 -
  claude    claude    enabled   max   active, 18% used, resets in 4h 10m        60% used, resets in 2d 6h        -
  opencode  opencode  enabled   -     active, 2% used, resets in 4h 24m         5% used, resets in 6d 9h        86% used
```

The `MONTHLY` column shows the monthly window when the provider reports one (`-` otherwise); OpenCode Go reports rolling, weekly and monthly windows.

JSON shape:

```json
{
  "default_profile": "my-profile",
  "profiles": [
    {
      "profile": "my-profile",
      "default": true,
      "enabled": true,
      "provider": "codex",
      "plan": "pro",
      "fetched_at": "2026-12-27T12:00:00Z",
      "limit_reached": false,
      "windows": {
        "session": {
          "kind": "session",
          "window_seconds": 18000,
          "used_percent": 34.0,
          "resets_at": "2026-12-27T14:05:00Z",
          "anchored": true,
          "limit_reached": false
        },
        "weekly": {
          "kind": "weekly",
          "window_seconds": 604800,
          "used_percent": 41.0,
          "resets_at": "2026-12-28T14:00:00Z",
          "anchored": true,
          "limit_reached": false
        }
      }
    }
  ]
}
```

Window fields: `kind` (`session`, `weekly`, `monthly`, or a provider-scoped name), `window_seconds`, `used_percent`, `resets_at` (RFC 3339 UTC or `null` when idle or unknown), `anchored`, `limit_reached`. A window the provider does not report for this account is `null` or omitted under `windows` (for example `monthly` is omitted for Codex and Claude); an idle five-hour window on Codex is present with `anchored: false` and `resets_at: null`. OpenCode Go reports `session` (rolling 5h), `weekly` and `monthly` (2592000 s). A profile that failed carries `"error":{"class":"...","message":"..."}` and `"windows":null`. A disabled profile carries `"enabled":false`, `"fetched_at":null`, `"limit_reached":null` and `"windows":null`. Additional provider-scoped windows, when present, appear under `windows.scoped` as an array of window objects with a `label`.

### `tt models`

```text
tt models [PROVIDER...]
tt models set <PROVIDER> --model <MODEL> --effort <LEVEL>
tt models reset <PROVIDER>
tt models reset --all
```

Lists the trigger model defaults for every provider adapter present in the installed build (optional arguments filter by provider name), or sets and resets provider-wide overrides. All forms read or write static metadata and configuration only: no provider CLI, network call or billable request is involved. Unknown provider names exit 2.

**Listing.** The table shows each provider's effective provider-level default model and effort, the fallback ladder used when no effort is set anywhere, the source of the values and the available per-profile overrides:

```

🎰 token-trigger

Model defaults: lightest model and lowest supported effort per provider.


PROVIDER     MODEL                    EFFORT  FALLBACK       SOURCE    PROFILE OVERRIDES
codex        gpt-6-luna               none    minimal, low   built-in  --model, --effort
claude       haiku                    low     -              built-in  --model, --effort
opencode     opencode-go/hy4-flash    -       -              built-in  --model, --effort
antigravity  gemini-3.5-flash-lite    none    low, medium    built-in  --model, --effort
zai          glm-5.3-flash            -       -              built-in  --model, --effort
```

`SOURCE` is `built-in` or `user`. Claude Code appears with `haiku`, effort `low`, fallback `-`; OpenCode Go appears with `opencode-go/hy4-flash`, effort `-` (metadata only: the CLI has no effort flag and none is passed) and fallback `-`; `antigravity` and `zai` are Experimental providers (usable only via `profile add --experimental`). Candidate providers appear only after implementation. No timer or trigger runs when listing. JSON shape: `{"providers":[{"provider":"codex","model":"gpt-6-luna","effort":"none","effort_fallback":["minimal","low"],"source":"built-in","experimental":false}]}` (`experimental` is `true` for the Experimental providers).

**Setting an override.** `tt models set <PROVIDER> --model <MODEL> --effort <LEVEL>` is the single setter for a provider: both `--model` and `--effort` are required, and the call replaces the whole override for that provider atomically. There is no partial update form. The override is stored in the configuration as:

```toml
[providers.codex]
model = "gpt-6-luna"
effort = "low"
```

The override applies to every profile of that provider that does not set its own `model`/`effort`; explicit profile values still win. `set` never calls the provider, so a value that the provider rejects fails later at trigger time with the provider error. Success prints `Model override for codex: gpt-6-luna, effort low.`; with `--json`: `{"provider":"codex","model":"gpt-6-luna","effort":"low","source":"user"}`.

**Resetting.** `tt models reset <PROVIDER>` removes that provider's override from the configuration and returns it to the built-in defaults. `tt models reset --all` removes every provider override. Resetting a provider without an override is a no-op with exit 0. `--json` returns `{"reset":["codex"]}` (or the list of providers actually cleared for `--all`). Profile-level `--model`/`--effort` values are never touched by `models reset`.

### `tt scan`

```text
tt scan
```

Scans known candidate locations for existing logins and adds each new auth folder as an enabled profile in the configuration file. Candidate rules, naming and bounds are specified in [ARCHITECTURE.md](ARCHITECTURE.md#configuration-state-and-paths). Locations include Codex (`CODEX_HOME`, `~/.codex`, top-level `.codex*`), Claude Code (`CLAUDE_CONFIG_DIR`, `~/.claude`, top-level `.claude*`) and an OpenCode data folder containing `opencode.db` or `auth.json` (`$XDG_DATA_HOME/opencode`, `~/.local/share/opencode`, `%LOCALAPPDATA%/opencode`, `%APPDATA%/opencode`, `~/Library/Application Support/opencode`). Existing profiles whose `auth_dir` matches a found folder are skipped and left unchanged. `scan` never deletes, disables or edits existing profiles, never reads credential contents and never makes network calls. It creates the configuration file if it does not exist.

Human output (illustrative):

```text
Scanned 4 locations, added 1 profile.

Added    codex-work  codex  ~/.codex-work
Skipped  codex       codex  ~/.codex (already configured)
```

JSON output:

```json
{
  "added": [
    { "name": "codex-work", "provider": "codex", "auth_dir": "/home/user/.codex-work" }
  ],
  "skipped": [
    { "name": "codex", "provider": "codex", "auth_dir": "/home/user/.codex", "reason": "already_configured" }
  ]
}
```

Name collisions with an existing profile pointing at a different folder get a numeric suffix (`codex-work-2`). `reason` is `already_configured` or `name_taken`.

### `tt trigger`

```text
tt t [PROFILE...] [--all] [--dry-run|-n] [--timeout <SECONDS>]
```

`trigger` and its alias `t` are the same command; `tt t my-profile` is the common form. Resolution when no profile names and no `--all` flag are given: the configured default profile; otherwise the only enabled profile; otherwise exit 2 with a usage message listing profiles and suggesting `tt t <profile>` or `tt t --all`. `--all` targets every enabled profile in configuration order; disabled profiles are skipped without a report entry. Naming a disabled profile exits 2 with a message pointing to `tt profile use <NAME>`. Named profiles run in the order given. Profiles run sequentially.

| Option                | Description                                                               |
| --------------------- | ------------------------------------------------------------------------- |
| `--all`               | Target every enabled profile                                              |
| `--dry-run`, `-n`     | Read usage, evaluate the guard and print the command without executing it |
| `--timeout <SECONDS>` | Override the trigger timeout for this run                                 |

Human output for one triggered profile (illustrative values):

```text
Triggered my-profile (codex, pro).

Reply   ok
Model   gpt-6-luna
Tokens  input 11850 (cached 6270, uncached 5580) · output 8 · total 11858
Time    4.2 s
Window  session: idle → active, resets in 4h 59m
```

Human output for several profiles ends with a summary block separated by a blank line:

```text
Triggered personal (codex).
Skipped my-profile (codex): session window is already active, resets in 2h 05m.
Failed claude (claude): authentication expired; run `claude auth login` with CLAUDE_CONFIG_DIR set.

Summary  1 triggered · 1 skipped · 1 failed
```

JSON output is always an envelope, whether one profile or several were targeted:

```json
{
  "reports": [
    {
      "profile": "my-profile",
      "provider": "codex",
      "result": "triggered",
      "triggered_at": "2026-12-27T12:00:00Z",
      "model": "gpt-6-luna",
      "prompt": ".",
      "reply": "ok",
      "tokens": {
        "input": 11850,
        "cached_input": 6270,
        "uncached_input": 5580,
        "output": 8,
        "total": 11858
      },
      "cost_usd": null,
      "duration_ms": 4200,
      "evidence": "turn.completed",
      "skip_reason": null,
      "command": ["codex", "exec", "..."],
      "window_before": {
        "kind": "session",
        "window_seconds": 18000,
        "used_percent": 0.0,
        "resets_at": null,
        "anchored": false,
        "limit_reached": false
      },
      "window_after": {
        "kind": "session",
        "window_seconds": 18000,
        "used_percent": 0.0,
        "resets_at": "2026-12-27T16:59:40Z",
        "anchored": true,
        "limit_reached": false
      },
      "confirmed": true,
      "error": null
    }
  ],
  "summary": {
    "triggered": 1,
    "skipped": 0,
    "dry_run": 0,
    "failed": 0,
    "unconfirmed": 0
  }
}
```

Report field rules:

| Field                           | Type            | Meaning                                                                               |
| ------------------------------- | --------------- | ------------------------------------------------------------------------------------- |
| `result`                        | string          | `triggered`, `skipped`, `dry_run`, `failed` or `unconfirmed`                          |
| `triggered_at`                  | string          | UTC time the attempt was evaluated                                                    |
| `model`                         | string or null  | Model the trigger actually requested or that the provider reported; null when unknown |
| `prompt`                        | string or null  | Prompt sent; null when nothing was sent                                               |
| `reply`                         | string or null  | Model reply text, trimmed for presentation; full reply capped at 1024 bytes           |
| `tokens`                        | object or null  | Token counters; null unless proof with usage was parsed                               |
| `cost_usd`                      | number or null  | Estimate only; null when unavailable                                                  |
| `duration_ms`                   | integer or null | Wall time of the trigger process                                                      |
| `evidence`                      | string or null  | Proof kind observed, for example `turn.completed`, `result`, `step_finish` or `antigravity_json` |
| `skip_reason`                   | string or null  | Guard reason when `result` is `skipped`                                               |
| `command`                       | array or null   | Executable and arguments; never includes environment values or secrets                |
| `window_before`, `window_after` | object or null  | Normalized session window before the trigger and after confirmation                   |
| `confirmed`                     | boolean or null | Whether the window was observed anchored after the trigger; null when not applicable  |
| `error`                         | object or null  | `{"class":"...","message":"..."}`, redacted                                           |

`dry_run` includes `command` and `window_before`, with `confirmed: null` and no tokens. `skipped` includes `skip_reason` and `window_before` and has no `command`, tokens or confirmation. `unconfirmed` includes tokens, proof and `confirmed: false`.

### `tt schedule`

```text
tt s [PROFILE...] <TIME>...
tt s [PROFILE...] --every <DURATION>
tt s
tt s remove <ID>...
tt s clear [PROFILE...] [--all]
tt s fire <ID>
```

`schedule` and its alias `s` manage timers stored per profile in the state directory and executed by the operating system's native scheduler. No TokenTrigger process stays in the background and no TokenTrigger autostart entry is created.

**Adding timers.** Profiles come first, then the time or `--every`: `tt s my-profile 100`, `tt s my-profile 6.00 14:30`, `tt s my-profile --every 5h`. Profile tokens are read until the first time token or `--every`; any later positional token that is not a valid time is a usage error (exit 2), so the order is enforced rather than guessed. With no profile names the target is the default profile (so when a default is set, `tt s 100`, `tt s 6.00 14:30` and `tt s --every 5h` work without a profile) or the sole enabled profile; `--all` adds the timer to every enabled profile. A disabled profile cannot receive new timers. Each added or updated timer is persisted and immediately registered with the OS scheduler for its next firing at `next_at`; the OS task invokes `tt s fire <ID>`. A missing target or a disabled profile exits 2.

**Time syntax.**

| Form     | Accepted                                                                                                                                   | Meaning                                                                                                |
| -------- | ------------------------------------------------------------------------------------------------------------------------------------------ | ------------------------------------------------------------------------------------------------------ |
| Absolute | `H:MM`, `HH:MM`, `H.MM`, `H,MM`, `H-MM`; hours 0–23, minutes exactly two digits 00–59                                                      | Daily local wall-clock time; next occurrence is today if still ahead, otherwise tomorrow               |
| Relative | Bare digits meaning minutes (`30`, `100` = 1 h 40 min), or digits with units `d`, `h`, `m` without separators (`30m`, `5h`, `1h30m`, `1d`) | One-shot timer: fires once after that delay and is removed. Duration must be from 1 minute to 24 hours |

Absolute times contain one of `:`, `.`, `,`, `-`; relative times never do. All times printed by `tt` are canonical local `HH:MM` with a colon and two-digit hours and minutes. For example `6.00` displays `06:00`; a relative timer `100` added at 12:00 shows next time `13:40`.

**Repeating interval.** `tt s [PROFILE...] --every <DURATION>` adds one repeating timer per selected profile and cannot be combined with positional times. `<DURATION>` uses the relative syntax, from 1 minute to 24 hours. When the requested duration is exactly 5 hours, the effective period is 5 hours 1 minute; every other duration uses the requested period unchanged. The one-minute buffer exists only for the 5-hour window so the window has actually reset before the next guarded trigger is evaluated. A repeating timer is stored as its next firing; after each firing the next one is computed and registered again.

**Listing.** `tt s` with no arguments lists every stored timer with its canonical next time:

```

🎰 token-trigger

Timers


ID  PROFILE     KIND   SPEC   NEXT
1   my-profile  once   100    13:40
2   my-profile  daily  06:00  06:00
3   personal    every  5h     17:05
```

No timer is fired by listing. JSON shape: `{"timers":[{"id":1,"profile":"my-profile","kind":"once","spec":"100","next_at":"2026-12-27T13:40:00+03:00","disabled":false}]}`. `kind` is `once`, `daily` or `every`; `spec` is the original entry; `next_at` is RFC 3339 with local offset; `disabled` reflects the profile state.

**Firing.** `tt s fire <ID>` is the internal entry point invoked by the OS scheduler task for a timer that is due. It loads the timer, skips without billing if the profile is disabled, otherwise runs the normal usage read, guard and trigger pipeline for the timer's profile and appends the report to history. After processing: a `once` timer is deleted, a `daily` timer moves to its next local occurrence, an `every` timer advances by its effective period; the next OS task is registered or the timer removed. A due `once` timer whose profile is disabled is removed with a skip event; repeating timers advance with a skip event. Firing is serialized by a lock so overlapping timers cannot trigger the same profile concurrently. `--json` emits one JSON object: `{"at":"06:00","timer":{...},"reports":[...],"summary":{...}}`.

**Native scheduling.** The OS task is user-scoped and named after the timer: Windows Task Scheduler task, macOS launchd LaunchAgent, or Linux systemd user timer. Tasks are one-shot at `next_at`; repeating timers are re-armed by each firing. Missed firings caused by power-off or sleep run once at the next opportunity where the OS supports catch-up; the guard still applies. If the native scheduler is unavailable, adding a timer fails with exit 1 and a clear message; `tt doctor` reports the check.

**Removing.** `tt s remove <ID>...` unregisters the OS task and deletes the timer. `tt s clear [PROFILE...]` removes all timers of the named profiles; with no names it uses the default or sole enabled profile; `tt s clear --all` removes timers of every profile. Removing a profile removes its timers and OS tasks. Unknown IDs or profiles exit 2.

### `tt profile`

```text
tt profile list
tt profile add <NAME> --provider <PROVIDER>
    [--auth-dir <PATH>] [--model <MODEL>] [--effort <LEVEL>]
    [--prompt <TEXT>] [--cli-path <PATH>] [--extra-arg <ARG>]... [--experimental]
tt profile add <NAME> --auth-dir <PATH>
    [--provider <PROVIDER>] [--model <MODEL>] [--effort <LEVEL>]
    [--prompt <TEXT>] [--cli-path <PATH>] [--extra-arg <ARG>]... [--experimental]
tt profile use <NAME>
tt profile unuse <NAME>
tt profile default [NAME]
tt profile remove <NAME>
```

- `add` has two modes and always stores an absolute `auth_dir` path in the configuration.
  - **Managed folder (no `--auth-dir`).** `--provider` is required. TokenTrigger creates the profile folder `<platform data dir>/accounts/<name>` (see [ARCHITECTURE.md](ARCHITECTURE.md#configuration-state-and-paths)), creates the directory if needed, and stores its path. It prints the folder and the next step (`tt auth login <name>`). No credential file is written by TokenTrigger; the official CLI does that during login. **OpenCode Go exception:** it reuses its existing global data folder named `opencode` discovered from `$XDG_DATA_HOME/opencode` (or the platform app-data alternatives) containing `opencode.db` or `auth.json`; no `accounts/<name>` folder is created, and the command fails with a remedy (`opencode auth login` or `--auth-dir`) when no data folder is found or its name is not `opencode`. **Experimental providers require `--experimental`:** `antigravity` reuses the existing single global `~/.gemini/antigravity-cli` folder managed by `agy login` (fails with a remedy if the folder is missing); `zai` creates the managed `accounts/<name>` folder and prints the next step: create `<auth_dir>/api_key` with the Z.ai API key.
  - **Custom folder (`--auth-dir <PATH>`).** Uses the given folder, expanding `~` to an absolute path. If the folder already contains provider auth artifacts and `--provider` is omitted, the provider is detected (`opencode.db`, or `auth.json` with `opencode`/`opencode-go` entries → `opencode`; `auth.json` with a Codex `tokens` object → `codex`; `.credentials.json` or `.claude.json` → `claude`). With an explicit `--provider`, a missing folder is created for a future `tt auth login` (for OpenCode Go the data folder must already exist). If the provider cannot be detected, or the adapter does not support auth directories, the command exits 2 with a clear message.
  New profiles are enabled. Adding an existing name replaces that profile's settings after a clear message. Validation finishes before the file is written; writes are atomic.
- `--model` and `--effort` are optional per-profile overrides. When omitted, `auto` means the provider's built-in default pair from [PROVIDERS.md](PROVIDERS.md#model-and-effort-defaults): the lightest model fixed in the release (`gpt-6-luna` for Codex, `haiku` for Claude Code, `opencode-go/hy4-flash` for OpenCode Go) at the lowest supported reasoning level (`none` for Codex when accepted, `low` for Claude Code, `-`/no effort flag for OpenCode Go). Setting only `--model` uses the lowest effort supported for that model; setting only `--effort` keeps the default model. Defaults are updated with token-trigger releases; explicit profile values never change on update.
- `list` prints columns `NAME`, `PROVIDER`, `STATE`, `MODEL` (default shown as `auto`), `EFFORT` (default `auto`) and `AUTH DIR` as the rightmost column; the default profile is marked with `*`. The `AUTH DIR` column always shows the full absolute path, never abbreviated with `~`:

  ```text
  NAME        PROVIDER  STATE     MODEL  EFFORT  AUTH DIR
* my-profile  codex     enabled   auto   auto    C:\Users\me\AppData\Local\token-trigger\accounts\my-profile
  personal    codex     enabled   auto   auto    C:\Users\me\.codex-personal
  ```

  `--json` returns `{"default_profile":"my-profile","profiles":[{"name":"...","default":true,"enabled":true,"provider":"...","auth_dir":"...","model":null,"effort":null,"cli_path":null,"experimental":false}]}` (`experimental` is serialized only when `true` in the config file; `profile list --json` shows the boolean for every profile).
- `use` sets `enabled = true`, `unuse` sets `enabled = false`; both are idempotent and touch only the configuration entry. Disabling the default profile clears `default_profile` with a notice, as does disabling the sole enabled profile (no implicit default remains while disabled). Stored timers are kept while disabled and not fired.
- `default <NAME>` sets `default_profile`; the profile must exist and be enabled. `default` without a name prints the current default or `No default profile is set.`
- `remove` deletes the configuration entry and that profile's stored timers, never files in the auth directory. Removing the default clears `default_profile`. Unknown names exit 2.

### `tt doctor`

Checks without billable requests: configuration, provider CLI found and version detected, required CLI flags supported by that version, auth store found and readable, token refresh possible when applicable, usage source reachable and parseable, and whether a rolling short window exists. Findings are `OK`, `WARN` or `FAIL` with a short remedy. Disabled profiles are reported as skipped unless named explicitly. If no profiles exist, doctor suggests `tt scan` or `tt profile add`. Exit 0 when no check failed, 1 otherwise, 2 for configuration errors. `--json` returns `{"profiles":[{"profile":"...","checks":[{"name":"...","status":"ok","detail":"..."}]}]}`.

### `tt auth login`

`tt auth login <PROFILE>` runs the provider's native login command attached to the current terminal with the profile's auth directory variable set: `CODEX_HOME=<auth_dir> codex login` for Codex, `CLAUDE_CONFIG_DIR=<auth_dir> claude auth login` for Claude Code, `opencode auth login` for OpenCode Go (OpenCode stores credentials in its own data directory, the folder referenced by the profile), and `agy login` for Google Antigravity (single global account managed by `agy`). It prints the command first. This is not TokenTrigger authentication: the official CLI performs the whole login and stores credentials in its own directory; TokenTrigger never asks for, prints or stores a token. Profiles whose provider has no native CLI login wrapper fail with exit 2. The Experimental Z.ai provider has no native login wrapper: `tt auth login` exits 2 and reports the `<auth_dir>/api_key` path to create. The command supports Codex, Claude Code, OpenCode Go and Antigravity profiles; TokenTrigger never implements its own login for any provider. Multiple accounts of Codex/Claude are simply several enabled profiles pointing at different auth directories: either a managed `accounts/<name>` folder created by `tt profile add <name> --provider <provider>`, or a custom folder. The credentials are created and stored by the official CLI in that persistent directory, never in a temporary folder. An unknown profile exits 2; the Codex/Claude auth directory is passed through even if it does not exist yet, in which case the official CLI creates it.

### `tt purge`

```text
tt purge [--yes]
```

Removes TokenTrigger's own program data after unregistering its native OS scheduled tasks: the configuration file, the state directory (history, retry state, schedules, locks), and the managed `accounts/<profile>` folders created by `tt profile add` for configured profiles. It never touches custom auth folders referenced by profiles (`--auth-dir` profiles or discovered folders such as `~/.codex`, `~/.claude`, OpenCode data directories), even if they live under the accounts directory, and never removes the executable.

Without `--yes` / `-y` an interactive `[y/N]` confirmation is required; declining exits 2. `--json` requires `--yes` and prints a summary such as `{"config":true,"state_dir":true,"accounts_dir":true,"tasks":[1]}`. With nothing to remove it prints `Nothing to remove.` and exits 0.

### Planned commands

- `tt watch [PROFILE...]` - reset-anchored foreground loop that waits for the active session window to reset and then triggers through the guard. Not implemented; its contract will be specified before implementation.
- `tt redeem` - list and explicitly spend provider reset credits (banked credits that reset an exhausted limit early, e.g. Codex reset credits / Claude reset cards). Not implemented.

## Exit codes

| Code | Meaning                                                                                                                                                                                                                 |
| ---- | ----------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| 0    | Operation succeeded: list, models, scan, doctor, timer management or version/help healthy, profile change applied, dry run eligible, schedule runner stopped cleanly, or every targeted profile triggered and confirmed |
| 1    | Runtime failure: any profile failed or was unconfirmed, list could not read a profile, doctor found a failed check, or an internal error occurred                                                                       |
| 2    | Usage or configuration error: bad arguments, invalid config or time, unknown or disabled profile without an enabled target, unsupported provider                                                                        |
| 3    | No failures, but the guard skipped at least one targeted profile                                                                                                                                                        |

Higher severity wins: 1 over 3 over 0. A skip is an expected guard outcome, not an error; scripts that treat it as success should accept both 0 and 3.

## Help, version and identity

The full displayed program name is always `🎰 token-trigger` and carries the `🎰` icon wherever the name appears (help, version, README, titled screens). The short `tt` is only the command alias and is never combined with the icon.

Every help screen uses the same layout: one blank line before the title line, the title `🎰 token-trigger`, one blank line, a one-line description, then content blocks (usage, arguments, options, rules, examples) separated from the description and from each other by two blank lines. Help must succeed without configuration, network or provider CLI, and never creates files or spawns processes.

### General help

Running `tt` with no arguments prints the same general help as `tt --help`. General help stays short: identity, one-line purpose, command list with aliases, global options and a pointer to per-command help. Nuances such as the model resolution chain or the time grammar are intentionally not in general help.

```text

🎰 token-trigger

Start subscription usage windows with a minimal request, on demand or on a schedule.


Usage: tt <COMMAND> [OPTIONS]

Commands:
  list, ls           List profiles and usage windows without spending quota
  scan               Find existing auth folders and add them as profiles
  models             Show, set or reset built-in model defaults per provider
  trigger, t         Guard and trigger one or more profiles
  schedule, s        Manage scheduled timers per profile
  profile, pl        Manage profiles: add, use, unuse, default, remove
  doctor, d          Diagnose configuration, auth and provider access
  auth               Run the provider's native login for a profile
  purge              Remove all token-trigger program data

Options:
  --config <PATH>    Use this configuration file
  --json             Emit machine-readable JSON
  --no-color         Disable colored output
  --verbose          Diagnostic detail on stderr (redacted)
  -h, --help         Show help
  -v, --version      Print version


Run `tt <command> --help` for arguments, rules specific to that command, and examples.
```

### Per-command help

Every command and subcommand has self-contained `--help` with `-h` as an alias (for example `tt models --help` or `tt models -h`, `tt models set --help`, `tt profile add --help`, `tt schedule remove --help`). Each screen must cover its purpose, synopsis, arguments and options, the behavioral nuances listed below, at least one concrete example and related commands. Exit codes are listed when the command can fail, skip or return special codes.

| Help screen                                             | Nuances that must be documented there                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                    |
| ------------------------------------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------ |
| `tt --help`, `tt`                                       | Identity, short purpose, commands with aliases, global options, pointer to per-command help                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                              |
| `tt list --help`                                        | Read-only; profile state enabled/disabled; disabled profiles are listed but never fetched; session/weekly/plan columns; `none` session; exit 1 if any enabled profile failed                                                                                                                                                                                                                                                                                                                                                                                                                                             |
| `tt scan --help`                                        | Only command that looks for auth folders; bounded locations (env overrides, home `.codex*` / `.claude*`, one child level, expected auth files); adds unknown folders as enabled profiles; existing profiles untouched; idempotent; no credential contents read, no network                                                                                                                                                                                                                                                                                                                                               |
| `tt models --help`                                      | Table columns and `SOURCE` (`built-in` or `user`); provider overrides apply to all that provider's profiles without explicit values; full resolution chain **profile → provider override → built-in**; effort fallback ladder when effort is not set anywhere (`none` → `minimal` → `low` → provider minimum); provider filter; `--json`; points to `models set` / `models reset`                                                                                                                                                                                                                                        |
| `tt models set --help`                                  | Single setter for a provider override; **both `--model` and `--effort` are required**; whole override replaced atomically; stored as `[providers.<id>]`; no partial update; no network validation (provider rejects later at trigger); profile values still win                                                                                                                                                                                                                                                                                                                                                          |
| `tt models reset --help`                                | `reset <PROVIDER>` or `reset --all`; returns to built-in defaults; no-op with exit 0 when nothing to reset; profile-level `--model`/`--effort` are never touched; `--json`                                                                                                                                                                                                                                                                                                                                                                                                                                               |
| `tt trigger --help`                                     | Alias `t`; target resolution (named profiles, `--all` enabled only, no names → default → sole enabled → error; disabled named → error with `tt profile use` hint); guard rules and skip reasons; `--dry-run` prints the command and sends nothing; `--timeout`; proof and confirmation; report fields (input, cached, uncached, output, total); model/effort precedence summary pointing to `tt models --help`; exit codes 0/1/2/3                                                                                                                                                                                       |
| `tt schedule --help`                                    | Alias `s`; bare `tt s` lists timers; **profiles first, then times**; positional time classification (separator `: . , -` = absolute daily local time; digits/units only = relative one-shot); bare digits are minutes (`100` = 1 h 40 min); units `d`, `h`, `m`; range 1 minute to 24 hours; `--every` repeats and only an exact 5-hour request gets the 60-second buffer (5 h 01 min); default/sole-enabled target resolution; timers stored per profile and registered with the native OS scheduler; disabled profiles skipped; missed firing runs once at next opportunity; canonical `HH:MM` display; no `--dry-run` |
| `tt schedule remove --help`, `tt schedule clear --help` | Removing by ID or by profile / `--all`; unregisters the OS task; unknown ID or profile exits 2; profile removal removes its timers                                                                                                                                                                                                                                                                                                                                                                                                                                                                                       |
| `tt profile --help`                                     | Subcommand list and that profiles bind one auth folder and optional overrides                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                            |
| `tt profile add --help`                                 | Managed folder default: `<platform data dir>/accounts/<name>` created automatically when `--auth-dir` is omitted (`--provider` required); `--auth-dir <PATH>` optional custom folder, provider auto-detected from `auth.json` / `.credentials.json` / `.claude.json` when `--provider` omitted; explicit `--provider` allows a missing custom folder; next step `tt auth login <name>`; `--experimental` required for Experimental providers (antigravity uses global `~/.gemini/antigravity-cli`; zai creates accounts folder with `api_key` file); `--model` / `--effort` override precedence (profile → provider override → built-in) and that unset means `auto` |
| `tt profile list --help`                                | Columns `NAME PROVIDER STATE MODEL EFFORT AUTH DIR`; `AUTH DIR` is the rightmost column and always a full absolute path; `*` marks the default; `auto` for unset model/effort; `--json`                                                                                                                                                                                                                                                                                                                                                                                                                                  |
| `tt profile use --help`, `unuse --help`                 | Enables/disables; disabled profiles stay configured and keep timers, are excluded from `--all`, schedules and implicit targets; disabling the default clears it with a notice; idempotent; auth folder untouched                                                                                                                                                                                                                                                                                                                                                                                                         |
| `tt profile default --help`                             | Sets the default target for bare `tt t` and bare `tt s 100`; requires an existing enabled profile; without a name prints the current default; removing/disabling the default clears it                                                                                                                                                                                                                                                                                                                                                                                                                                   |
| `tt profile remove --help`                              | Removes configuration entry, stored timers and OS tasks; never touches the auth directory; clears default if it was the default                                                                                                                                                                                                                                                                                                                                                                                                                                                                                          |
| `tt doctor --help`                                      | Non-billable checks (config, CLI, capability flags, auth readability, refresh, usage source, rolling window, native scheduler backend); disabled profiles skipped unless named; exit codes; suggests `tt scan` / `tt profile add` when empty                                                                                                                                                                                                                                                                                                                                                                             |
| `tt auth login --help`                                  | Wrapper only, not TokenTrigger authentication; runs `CODEX_HOME=<auth_dir> codex login`, `CLAUDE_CONFIG_DIR=<auth_dir> claude auth login`, `opencode auth login`, or `agy login`; official CLI stores credentials in the persistent profile folder or OpenCode data directory; several accounts = several profiles; TokenTrigger never asks for or stores tokens; default managed folder comes from `tt profile add`; Experimental Z.ai has no login wrapper and reports the `api_key` path |
| `tt purge --help`                                       | Removes only TokenTrigger's own data (config, state, managed `accounts/<profile>` folders created by `tt profile add`, OS tasks); custom auth folders referenced by profiles are never touched even under the accounts directory; executable never removed; `--yes` skips confirmation; `--json` requires `--yes`; declining exits 2                                                                                                                                                                                                                                                                                           |

Internal `tt s fire <ID>` is invoked by OS scheduled tasks and is intentionally hidden from general and command help; its contract stays in this document and in [ARCHITECTURE.md](ARCHITECTURE.md#scheduling).

Example of a single-command help screen showing rules and precedence:

```text

🎰 token-trigger

Set the default model and effort for all profiles of one provider.


Usage: tt models set <PROVIDER> --model <MODEL> --effort <LEVEL>

Arguments:
  <PROVIDER>          Provider id (run `tt models` to see available providers)

Options:
  --model <MODEL>     Model for profiles without their own --model (required)
  --effort <LEVEL>    Effort level for profiles without their own --effort (required)


Rules:
  Both --model and --effort are required; the whole provider override is replaced.
  Stored in the config as [providers.<id>].
  Resolution: profile value > provider override > built-in default.
  Effort fallback ladder when effort is not set anywhere: none > minimal > low.
  Explicit profile values always win and are never changed by `tt models reset`.
  No provider CLI or network call is made; invalid values fail later at trigger time.


Examples:
  tt models set codex --model gpt-6-luna --effort low
  tt models set codex --model gpt-6-luna --effort none


See also:
  tt models --help
  tt models reset --help
```

`-v` and `--version` print the identity and version, for example `🎰 token-trigger 0.1.0`. Help and version work with no configuration file present and no provider installed. Diagnostic verbosity is `--verbose` only; `-v` belongs to version.
