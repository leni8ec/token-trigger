pub fn version_line() -> String {
    format!("🎰 token-trigger {}", env!("CARGO_PKG_VERSION"))
}

pub fn general_help() -> String {
    r#"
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
  -h, --help         Show help (alias: --help)
  -v, --version      Print version


Run `tt <command> --help` for arguments, rules specific to that command, and examples.
`-h` is an alias for `--help` on every command and subcommand.
"#
    .to_string()
}

fn s(title_desc: &str, body: &str) -> String {
    format!(
        "\n🎰 token-trigger\n\n{title_desc}\n\n\n{}\n\n\nHelp: -h, --help\n",
        body.trim_end()
    )
}

pub fn help_for_path(path: &[String]) -> String {
    let key: Vec<&str> = path.iter().map(|s| s.as_str()).collect();
    match key.as_slice() {
        [] => general_help(),
        ["list"] | ["ls"] => s(
            "List configured profiles with state and current usage windows (read-only).",
            r#"Usage: tt list [PROFILE...]
       tt ls [PROFILE...]

Arguments:
  [PROFILE...]        Profiles to show; with no names all configured profiles are listed

Rules:
  This command is read-only and spends no quota.
  Only configured profiles are listed; tt does not scan the filesystem here.
  Enabled profiles show PLAN, SESSION, WEEKLY and MONTHLY usage; SESSION prints "none" when the plan has no rolling window.
  MONTHLY is "-" when the provider has no monthly window (OpenCode Go reports rolling, weekly and monthly windows).
  Disabled profiles are shown with state "disabled" and are never fetched.
  The default profile is marked with a leading *.

Exit codes:
  0  every targeted profile was read
  1  at least one enabled profile failed to produce a reading
  2  usage or configuration error

Example:
  tt list
  tt ls my-profile

See also:
  tt scan --help
  tt trigger --help"#,
        ),
        ["scan"] => s(
            "Find existing auth folders and add them as profiles.",
            r#"Usage: tt scan

Rules:
  Only this command looks for auth folders; no other command scans the filesystem.
  Candidate locations are bounded to provider environment variables (CODEX_HOME, CLAUDE_CONFIG_DIR),
  the standard home folders (~/.codex, ~/.claude), top-level home directories starting with
  .codex or .claude that contain the expected auth files, and OpenCode data directories
  ($XDG_DATA_HOME/opencode, ~/.local/share/opencode, %LOCALAPPDATA%/opencode,
  %APPDATA%/opencode, ~/Library/Application Support/opencode) holding opencode.db or auth.json;
  .codex* folders are checked one child level deep for T3-style account folders.
  Found folders that are not yet a profile are added as enabled profiles with deterministic names.
  Existing profiles (matched by auth_dir) are skipped and kept unchanged.
  The scan is idempotent, never reads credential contents, never deletes or disables profiles,
  makes no network calls and never spends quota.

Exit codes:
  0  scan completed
  2  configuration error

Example:
  tt scan
  tt scan --json

See also:
  tt profile add --help
  tt list --help"#,
        ),
        ["models"] => s(
            "Show, set or reset built-in model defaults and provider overrides.",
            r#"Usage: tt models [PROVIDER...]
       tt models set <PROVIDER> --model <MODEL> --effort <LEVEL>
       tt models reset <PROVIDER>...
       tt models reset --all

Arguments:
  [PROVIDER...]       Filter the listing by provider (run without names to show all available providers)

Options for `set`:
  --model <MODEL>     Model for profiles of this provider without their own --model (required)
  --effort <LEVEL>    Effort for profiles of this provider without their own --effort (required)

Columns:
  PROVIDER, MODEL, EFFORT, FALLBACK, SOURCE, PROFILE OVERRIDES
  SOURCE is "built-in" or "user" (a provider override set with `tt models set`).
  Built-in defaults: codex gpt-6-luna / none, claude haiku / low, opencode opencode-go/hy4-flash / -,
  antigravity gemini-3.5-flash-lite / none (experimental), zai glm-5.3-flash / - (experimental).
  OpenCode has no effort flag; its EFFORT "-" is metadata and is never passed to the CLI.

Resolution (first matching value wins, resolved per field):
  model  = profile --model  ->  provider override model  ->  built-in default model
  effort = profile --effort ->  provider override effort ->  lowest effort supported by the chosen model
  Effort fallback ladder when effort is not set anywhere: none -> minimal -> low -> provider minimum.
  OpenCode Go has no effort flag: its built-in effort is `-` (metadata only) and is omitted from the trigger.
  Explicit profile values always win. `tt models reset` never changes profile-level values.

Rules:
  Listing and reset are static: no configuration read is needed for listing defaults, no provider CLI
  or network call is made. `set` writes the configuration only; invalid model/effort values fail later
  at trigger time with the provider error.
  `set` is the single setter for a provider override: both --model and --effort are required and the
  whole override is replaced atomically (no partial updates). Stored as [providers.<id>] in config.
  `reset` without an override is a successful no-op. Unknown providers exit 2.
  JSON is supported with --json.

Exit codes:
  0  success (including reset with nothing to clear)
  2  unknown provider, missing required flag or usage error

Examples:
  tt models
  tt models codex
  tt models set codex --model gpt-6-luna --effort low
  tt models reset codex
  tt models reset --all
  tt models --json

See also:
  tt profile add --help
  tt trigger --help"#,
        ),
        ["models", "set"] => s(
            "Set the default model and effort for all profiles of one provider.",
            r#"Usage: tt models set <PROVIDER> --model <MODEL> --effort <LEVEL>

Arguments:
  <PROVIDER>          Provider id (run `tt models` to see available providers)

Options:
  --model <MODEL>     Model for profiles without their own --model (required)
  --effort <LEVEL>    Effort for profiles without their own --effort (required)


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
  tt models reset --help"#,
        ),
        ["models", "reset"] => s(
            "Remove provider model overrides and return to built-in defaults.",
            r#"Usage: tt models reset <PROVIDER>...
       tt models reset --all

Arguments:
  <PROVIDER>...       Provider ids whose override is removed
  --all               Remove overrides for every provider

Rules:
  Overrides are stored in [providers.<id>] in the configuration.
  Resetting a provider without an override is a no-op with exit 0.
  Profile-level --model / --effort values are never touched.
  Unknown provider names exit 2. --json is supported.

Examples:
  tt models reset codex
  tt models reset --all

See also:
  tt models --help
  tt models set --help"#,
        ),
        ["trigger"] | ["t"] => s(
            "Start a new usage window for one or more profiles when their current window is idle.",
            r#"Usage: tt t [PROFILE...] [--all] [--dry-run] [--timeout <SECONDS>]
       tt trigger [PROFILE...] [--all] [--dry-run] [--timeout <SECONDS>]

Arguments:
  [PROFILE...]        Profiles to trigger; with no names the default profile (or sole enabled one) is used

Options:
  --all               Target every enabled profile (disabled profiles are skipped)
  --dry-run, -n       Read usage, evaluate the guard and print the command without sending anything
  --timeout <SECONDS> Override the trigger timeout for this run
  --json              Machine-readable report envelope {"reports":[...],"summary":{...}}

Target resolution:
  Named profiles must exist and be enabled; naming a disabled profile exits 2 and suggests `tt profile use <NAME>`.
  With no names: default_profile, else the sole enabled profile, else exit 2.
  --all selects every enabled profile; it never combines with profile names.

Guard (checked on a fresh usage read before any trigger):
  no_rolling_window   the plan has no rolling session window
  limit_reached       provider reports the limit reached
  window_active       the session window is already active
  weekly_exhausted    the weekly limit is exhausted
  A skipped profile sends no billable request and exits 3 when no other profile failed.

Trigger:
  Runs the official provider CLI in an empty temporary directory with its own auth directory,
  minimal prompt, lowest configured effort and no project rules, hooks, saved memories, MCP or saved session.
  Success requires proof of a completed billable turn (Codex: turn.completed JSONL event;
  Claude Code and Z.ai: result event; OpenCode Go: step_finish JSONL event with token counters;
  Google Antigravity: JSON usage counters).
  The session window is then re-read within the confirmation budget.

Model and effort:
  Resolved as profile value > provider override > built-in default; see `tt models --help`.
  Use `tt profile add ... --model/--effort` or `tt models set` to override.

Report:
  Reply, model, input (cached + uncached), output, total tokens, duration, window before/after,
  evidence, confirmation result. Optional cost is an estimate.

Exit codes:
  0  every targeted profile triggered and was confirmed (or dry run eligible)
  1  a trigger failed, was unconfirmed, or usage could not be read
  2  usage or configuration error (unknown/disabled profile, bad flags)
  3  no failures, but the guard skipped at least one targeted profile

Examples:
  tt t
  tt t my-profile
  tt t --all
  tt t my-profile --dry-run
  tt t --all --json

See also:
  tt models --help
  tt schedule --help
  tt profile default --help"#,
        ),
        ["schedule"] | ["s"] => s(
            "Manage persistent per-profile timers and run scheduled triggers.",
            r#"Usage: tt s
       tt s [PROFILE...] <TIME>...
       tt s [PROFILE...] --every <DURATION>
       tt s remove <ID>...
       tt s clear [PROFILE...] [--all]

Rules:
  Bare `tt s` lists stored timers with canonical local HH:MM next time; it never triggers anything.
  Adding timers: profiles come first, then times (order is enforced). With no profile names the
  default profile (or sole enabled profile) is used, so `tt s 100`, `tt s 6.00 14:30` and
  `tt s --every 5h` need no profile name. Disabled profiles cannot receive new timers.

Time syntax:
  Absolute (contains one of : . , -): H:MM / HH:MM daily local wall-clock time, minutes must be
  two digits (e.g. 6:00, 06.00, 6,30, 13-45). Daily timers repeat every day and persist after firing.
  Relative (digits and unit letters only): bare digits mean minutes (30 = 30m, 100 = 1h40m); units
  are d, h, m (30m, 5h, 1h30m, 1d). Relative timers are one-shot: they fire once and are removed.
  Range for every duration is 1 minute to 24 hours.

Repeating:
  --every <DURATION> uses the relative duration syntax (1 minute to 24 hours) and cannot be combined
  with positional times. Only an exact 5-hour request gets a 60-second buffer: `--every 5h` fires
  every 5h 01m. All other durations are used unchanged (`--every 2h` fires every 2h).

Execution:
  Timers are stored in schedules.json in the state directory and registered as user-scoped native
  OS scheduled tasks (Windows Task Scheduler, macOS launchd, Linux systemd user timers) that invoke
  the internal `tt s fire <ID>` entry point (hidden from help). No TokenTrigger background process or
  autostart entry is used. Each firing re-reads usage, applies the guard and triggers; after firing
  a once timer is removed, daily/every timers advance. Disabled profiles are skipped without billing.
  Missed firings caused by power-off run once at the next opportunity where the OS supports catch-up.
  All displayed times are canonical HH:MM with a colon and two-digit hours/minutes.
  There is no schedule dry-run; use `tt s` to inspect timers.

Exit codes:
  0  success
  1  scheduler or trigger failure
  2  invalid time, unknown ID/profile, disabled target or usage error

Examples:
  tt s
  tt s 100
  tt s my-profile 6.00 14:30
  tt s my-profile --every 5h
  tt s --all --every 2h
  tt s remove 1
  tt s clear my-profile
  tt s clear --all

See also:
  tt s remove --help
  tt s clear --help
  tt trigger --help"#,
        ),
        ["schedule", "remove"] | ["s", "remove"] => s(
            "Remove scheduled timers by ID and unregister their OS tasks.",
            r#"Usage: tt s remove <ID>...

Arguments:
  <ID>...             Timer ids shown by `tt s`

Rules:
  Unregisters the native OS task and deletes the timer.
  Unknown ids exit 2 without changing stored timers.

Example:
  tt s remove 1 3"#,
        ),
        ["schedule", "clear"] | ["s", "clear"] => s(
            "Remove all timers of selected profiles and unregister their OS tasks.",
            r#"Usage: tt s clear [PROFILE...] [--all]

Arguments:
  [PROFILE...]        Profiles whose timers are removed; with no names the default or sole enabled profile is used
  --all               Remove timers of every profile (cannot be combined with profile names)

Rules:
  Unregisters native OS tasks and deletes the timers.
  Unknown profile names exit 2.

Examples:
  tt s clear my-profile
  tt s clear --all"#,
        ),
        ["profile"] | ["pl"] => s(
            "Manage profiles: auth folders, enabled state, default and overrides.",
            r#"Usage: tt profile <COMMAND>

Commands:
  list                List configured profiles, state, model/effort and full AUTH DIR paths
  add <NAME> ...      Add a profile (managed auth folder by default, --auth-dir optional)
  use <NAME>          Enable a profile for --all, schedules and implicit target selection
  unuse <NAME>        Disable a profile (keeps config, timers and auth folder)
  default [NAME]      Set or show the default profile
  remove <NAME>       Remove a profile, its timers and OS tasks (never its auth folder)

Aliases: `tt pl`.
Use `tt profile <COMMAND> --help` for details.

See also:
  tt models --help
  tt auth login --help"#,
        ),
        ["profile", "list"] | ["pl", "list"] => s(
            "List configured profiles, state and full absolute auth folder paths.",
            r#"Usage: tt profile list

Rules:
  Columns: NAME, PROVIDER, STATE, MODEL, EFFORT, AUTH DIR.
  AUTH DIR is the rightmost column and always shows the full absolute path (never abbreviated with ~).
  The default profile is marked with a leading *. MODEL/EFFORT show "auto" when unset.
  --json returns default_profile and the profile records.

Example:
  tt profile list
  tt profile list --json"#,
        ),
        ["profile", "add"] | ["pl", "add"] => s(
            "Add a profile with a managed auth folder or an optional custom auth folder.",
            r#"Usage: tt profile add <NAME> --provider <PROVIDER>
           [--auth-dir <PATH>] [--model <MODEL>] [--effort <LEVEL>]
           [--prompt <TEXT>] [--cli-path <PATH>] [--extra-arg <ARG>]... [--experimental]
       tt profile add <NAME> --auth-dir <PATH> [--provider <PROVIDER>] ...

Managed folder (no --auth-dir):
  --provider is required. TokenTrigger creates <platform data dir>/accounts/<name> (creating the
  directory if needed), stores its absolute path in the profile and prints the folder and the next
  step `tt auth login <name>`. No credential files are written by TokenTrigger.
  OpenCode Go uses its own global data directory instead of a managed folder: `tt profile add NAME
  --provider opencode` discovers the existing OpenCode data folder named `opencode` (opencode.db
  or auth.json) and requires `opencode auth login` first if none is found.
  Experimental providers require explicit --experimental:
  antigravity uses the single global agy config folder (~/.gemini/antigravity-cli) and `agy login`;
  zai creates a managed accounts/<name> folder where you place your Z.ai API key in api_key.

Custom folder (--auth-dir <PATH>):
  ~ is expanded to an absolute path. With an existing folder and no --provider, the provider is
  detected from auth artifacts: opencode.db or auth.json with opencode/opencode-go entries ->
  opencode; auth.json -> codex (with a Codex tokens object); .credentials.json or .claude.json -> claude.
  With an explicit --provider, a missing custom folder is created for a future `tt auth login`
  (except OpenCode Go, whose data folder must already exist from `opencode auth login`).
  Unknown or unsupported providers exit 2.

Model and effort (optional per profile):
  Resolution order: profile --model/--effort -> provider override set by `tt models set` -> built-in
  default. Unset values are shown as "auto". Setting only --model uses the lowest effort supported
  by that model; setting only --effort keeps the default model. Invalid values fail at trigger time.

Examples:
  tt profile add my-profile --provider codex
  tt profile add personal --auth-dir ~/.codex-personal
  tt profile add my-profile --provider codex --model gpt-6-luna --effort low

See also:
  tt models --help
  tt auth login --help
  tt profile default --help"#,
        ),
        ["profile", "use"] | ["pl", "use"] => s(
            "Enable a profile for bulk, schedule and implicit target selection.",
            r#"Usage: tt profile use <NAME>

Rules:
  Sets enabled = true; idempotent. Never touches the auth folder or stored timers.
  Disabled profiles stay configured and keep timers, but excluded from --all, schedules and
  implicit targets, and their usage is not fetched by `tt list`."#,
        ),
        ["profile", "unuse"] | ["pl", "unuse"] => s(
            "Disable a profile without deleting it.",
            r#"Usage: tt profile unuse <NAME>

Rules:
  Sets enabled = false; idempotent. Keeps configuration, auth folder and stored timers.
  Disabling the default profile clears default_profile with a notice.
  Disabled profiles are excluded from --all, schedule targets and implicit selection;
  `tt list` shows them as disabled without reading usage."#,
        ),
        ["profile", "default"] | ["pl", "default"] => s(
            "Set or show the default profile.",
            r#"Usage: tt profile default <NAME>
       tt profile default

Rules:
  Sets default_profile used by bare `tt t` and by bare schedule commands such as `tt s 100`,
  `tt s 6.00 14:30` and `tt s --every 5h`.
  The named profile must exist and be enabled.
  Without a name prints the current default (or "No default profile is set.").
  Removing or disabling the default clears default_profile."#,
        ),
        ["profile", "remove"] | ["pl", "remove"] => s(
            "Remove a profile and its scheduled timers.",
            r#"Usage: tt profile remove <NAME>

Rules:
  Removes the configuration entry, the profile's stored timers and their native OS tasks.
  Never deletes the auth folder or its credentials.
  If it was the default, default_profile is cleared. Unknown names exit 2."#,
        ),
        ["doctor"] | ["d"] => s(
            "Diagnose configuration, auth, provider CLI, usage access and native scheduler.",
            r#"Usage: tt doctor [PROFILE...]

Rules:
  Checks are non-billable and never trigger anything:
  provider CLI presence and version, auth store readability, usage source reachability and whether
  a rolling session window exists, plus native scheduler backend availability.
  Disabled profiles are reported as skipped unless named explicitly.
  With no profiles, doctor suggests `tt scan` or `tt profile add`.
  --json returns per-profile checks with statuses ok, warn, fail or skip.

Exit codes:
  0  no check failed
  1  at least one check failed
  2  configuration error"#,
        ),
        ["auth"] => s(
            "Run the provider's native login CLI for a profile.",
            r#"Usage: tt auth <COMMAND>

Commands:
  login <PROFILE>     Run the native login with the profile's auth directory

TokenTrigger implements no authentication of its own. Use `tt auth login --help`."#,
        ),
        ["auth", "login"] => s(
            "Run the provider's official CLI login with the profile's auth directory.",
            r#"Usage: tt auth login <PROFILE>

Rules:
  This is a wrapper, not TokenTrigger authentication: the official CLI performs the whole login and
  stores credentials in the profile's persistent auth folder. TokenTrigger never asks for, prints,
  or stores tokens.
  Codex: runs `CODEX_HOME=<auth_dir> codex login`.
  Claude Code: runs `CLAUDE_CONFIG_DIR=<auth_dir> claude auth login`.
  OpenCode Go: runs `opencode auth login`; credentials land in the OpenCode data directory
  (opencode.db or auth.json) referenced by the profile.
  Google Antigravity: runs `agy login` (single account managed by the official CLI keyring; the
  profile auth_dir points at the global ~/.gemini/antigravity-cli folder).
  Z.ai GLM Coding Plan (experimental) has no native login wrapper: place your Z.ai API key in the
  profile's api_key file. `tt auth login` reports the path instead of running a login.
  Because login is interactive, `--json` is rejected with a usage error (run without --json).
  Usually preceded by `tt profile add my-profile --provider codex`, which creates the managed
  accounts/my-profile folder. Several accounts of one provider = several profiles with separate folders.
  The auth directory is passed through even if it does not exist yet for the native CLI to create.
  Unknown profiles exit 2.

Example:
  tt profile add my-profile --provider codex
  tt auth login my-profile

See also:
  tt profile add --help"#,
        ),
        ["purge"] => s(
            "Remove TokenTrigger's own data, leaving custom auth folders untouched.",
            r#"Usage: tt purge [--yes]

Options:
  --yes, -y           Skip the interactive confirmation prompt

Rules:
  Removes the configuration file, the state directory (history, retry state, timers,
  locks), the managed accounts/<profile> folders created by `tt profile add`, and
  unregisters all TokenTrigger OS scheduled tasks.
  Custom auth folders referenced by profiles (--auth-dir or discovered folders such as
  ~/.codex, ~/.claude or OpenCode data directories) are never touched, even if they
  live under the accounts directory. The executable itself is not removed.
  Without --yes an interactive [y/N] confirmation is required; declining exits 2.
  --json requires --yes and reports what was removed.

Examples:
  tt purge
  tt purge --yes
  tt purge --yes --json"#,
        ),
        _ => general_help(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn paths() -> Vec<Vec<String>> {
        vec![
            vec![],
            vec!["list".into()],
            vec!["scan".into()],
            vec!["models".into()],
            vec!["models".into(), "set".into()],
            vec!["models".into(), "reset".into()],
            vec!["trigger".into()],
            vec!["schedule".into()],
            vec!["schedule".into(), "remove".into()],
            vec!["schedule".into(), "clear".into()],
            vec!["profile".into()],
            vec!["profile".into(), "list".into()],
            vec!["profile".into(), "add".into()],
            vec!["profile".into(), "use".into()],
            vec!["profile".into(), "unuse".into()],
            vec!["profile".into(), "default".into()],
            vec!["profile".into(), "remove".into()],
            vec!["doctor".into()],
            vec!["auth".into()],
            vec!["auth".into(), "login".into()],
            vec!["purge".into()],
        ]
    }

    #[test]
    fn every_help_screen_has_identity_and_usage() {
        for p in paths() {
            let text = help_for_path(&p);
            assert!(
                text.starts_with("\n🎰 token-trigger\n"),
                "identity missing for {p:?}"
            );
            assert!(text.contains("Usage:"), "usage missing for {p:?}");
            assert!(text.contains("--help"), "help alias missing for {p:?}");
        }
    }

    #[test]
    fn key_nuances_are_in_help() {
        let models = help_for_path(&["models".into()]);
        assert!(models.contains("profile --model"));
        assert!(models.contains("provider override"));
        assert!(models.contains("built-in default"));
        assert!(models.contains("none -> minimal -> low"));

        let set = help_for_path(&["models".into(), "set".into()]);
        assert!(set.contains("Both --model and --effort are required"));
        assert!(set.contains("[providers.<id>]"));

        let add = help_for_path(&["profile".into(), "add".into()]);
        assert!(add.contains("accounts/<name>"));
        assert!(add.contains("auth.json -> codex"));
        assert!(add.contains("profile --model/--effort -> provider override"));

        let trigger = help_for_path(&["trigger".into()]);
        assert!(trigger.contains("window_active"));
        assert!(trigger.contains("turn.completed"));
        assert!(trigger.contains("Exit codes:"));

        let schedule = help_for_path(&["schedule".into()]);
        assert!(schedule.contains("5h 01m"));
        assert!(schedule.contains("bare digits mean minutes"));
        assert!(schedule.contains("24 hours"));
        assert!(schedule.contains("profiles come first"));

        let auth = help_for_path(&["auth".into(), "login".into()]);
        assert!(auth.contains("CODEX_HOME"));
        assert!(auth.contains("CLAUDE_CONFIG_DIR"));
        assert!(auth.contains("never asks for, prints"));
    }

    #[test]
    fn internal_fire_is_hidden_from_general_help() {
        let g = general_help();
        assert!(!g.contains("fire"));
        assert!(g.contains("-h, --help"));
    }
}
