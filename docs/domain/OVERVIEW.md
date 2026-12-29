# Domain overview

## Purpose

Subscription plans for AI coding agents limit usage through rolling windows. A five-hour session window does not run on a fixed clock: it starts when the first billable request is sent and ends five hours later. If the first request of the day happens at noon, the morning window is simply lost.

TokenTrigger starts those windows when the user wants them started. It sends the smallest request that still anchors a new window, refuses to send anything when the window is already running or the remaining quota makes the request pointless, and reports the reply together with the exact token cost split into cached and uncached input.

The same tool lists the current windows for every configured profile without consuming quota.

## Core concepts

Terms below are the canonical vocabulary for specifications, code and documentation.

| Term            | Meaning                                                                                                                                                                                                                                                                                                                                |
| --------------- | -------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| Provider        | A subscription-backed AI coding agent whose quota is enforced by the vendor, for example Codex or Claude Code. A provider adapter knows how to read its usage and how to trigger it.                                                                                                                                                   |
| Profile         | A named binding of one provider to one auth directory, plus an enabled/disabled state and optional overrides such as model, effort, prompt or CLI path. Disabled profiles stay configured but are ignored by `--all`, schedules and implicit targets.                                                                                  |
| Auth directory  | The persistent folder where an official CLI keeps its login and settings. Codex uses `CODEX_HOME` (default `~/.codex`); Claude Code uses `CLAUDE_CONFIG_DIR` (default `~/.claude`). A profile added without a custom folder gets a managed one at `<app data>/accounts/<name>`; TokenTrigger never owns or copies credential contents. |
| Usage window    | A quota period tracked by the provider. Common kinds are the rolling session window (five hours), the weekly limit and, for some providers, a monthly limit. Plans differ: a plan may have only a weekly limit.                                                                                                                        |
| Anchored window | A window whose period has started because a billable request was counted against it. Its reset time is fixed. An unanchored (idle) window has no start; usage APIs may still show a placeholder reset time that slides forward on every read.                                                                                          |
| Usage read      | A request to a provider's usage source that does not create a billable model turn and therefore never starts a window.                                                                                                                                                                                                                 |
| Trigger         | One minimal billable request sent through the provider's official CLI to anchor a new session window. Also called a warm-up or ping elsewhere.                                                                                                                                                                                         |
| Guard           | The rule set that decides whether a trigger is allowed, evaluated from a fresh usage read before any billable request is sent.                                                                                                                                                                                                         |
| Trigger report  | The record of one trigger attempt: reply, model, token breakdown, duration, optional cost estimate, proof event and window state before and after.                                                                                                                                                                                     |
| Reset credit    | A provider-granted credit that resets an exhausted limit early (for example Codex reset credits). Spending one is an explicit destructive action, separate from a trigger.                                                                                                                                                             |

## Essential use cases

1. **See and tune what the trigger will send.** `tt models` lists each provider's default model, default effort, fallback ladder and source (`built-in` or `user`). `tt models set <provider> --model <model> --effort <level>` replaces a provider's default pair for all its profiles in one call, and `tt models reset <provider>` or `--all` restores the built-in defaults.
2. **Find existing logins.** The user runs `tt scan`; TokenTrigger checks the standard locations and nearby auth folders, adds each new one as an enabled profile and reports what was added or already known. No other command touches the filesystem for accounts.
3. **See where every account stands.** The user runs `tt list` and sees every configured profile with its enabled or disabled state and, for enabled profiles, whether the session window is idle or active, percent used, reset countdown and weekly usage. The default profile is marked. No quota is consumed.
4. **Start a window without ceremony.** With a default set, or with one enabled profile, `tt t` with no arguments triggers it. The guard confirms the session window is idle, the trigger runs, and the report shows the reply and tokens spent.
5. **Start windows for several profiles.** `tt t --all` evaluates every enabled profile in turn, triggers the eligible ones, skips the rest with explicit reasons and prints a summary. `tt t my-profile` targets one profile by name.
6. **Keep profiles out of bulk runs.** `tt profile unuse old` disables a profile: it stays configured and visible as `disabled` in `tt list`, but `--all`, schedules and implicit targeting ignore it until `tt profile use old` enables it again. A new profile needs only a name and provider: `tt profile add my-profile --provider codex` creates its folder under the app data directory for you; `--auth-dir <folder>` optionally uses a folder you already have. `tt profile list` shows full absolute paths in its rightmost `AUTH DIR` column.
7. **Avoid wasting quota.** The window is already active, or the weekly limit is exhausted, or the plan has no rolling session window. The guard declines and no billable request is sent.
8. **Choose the default profile.** `tt profile default my-profile` makes `my-profile` the target of a bare `tt t`, whichever other enabled accounts exist.
9. **Preview a trigger.** `tt t my-profile --dry-run` runs the guard and prints the exact command that would be executed without sending anything. There is no schedule dry-run: `tt s` itself lists every timer with its next time.
10. **Run on a schedule.** `tt s my-profile 100` sets a one-shot timer for `my-profile` in 100 minutes (1 h 40 min); `tt s my-profile 6.00 14:30` adds daily timers at 06:00 and 14:30; `tt s my-profile --every 5h` adds a repeating timer (5 h 01 min effective; other durations are exact); `tt s --all --every 2h` does the same for every enabled profile. Timers are stored per profile and registered with the native OS scheduler; when due, the OS task runs `tt s fire <id>` through the guard. `tt s` lists stored timers and `tt s remove` / `tt s clear` delete them and their OS tasks.
11. **Sign in a new account using native tooling.** After `tt profile add my-profile --provider codex`, `tt auth login my-profile` runs the provider's official login command with that profile's auth directory; the official CLI creates the login inside the managed folder. TokenTrigger does not implement its own authentication, token entry or credential storage.

## Product invariants

These rules hold for every provider adapter and every interface (CLI now, tray or scheduler later):

1. A usage read never starts a window and never spends model quota.
2. A trigger is never sent when the session window is already anchored and active, when the provider reports the limit reached, or when the relevant weekly limit is exhausted.
3. A trigger is never sent for an account whose live usage shows no rolling short window to anchor (for example a plan with only a weekly limit).
4. A trigger is reported as successful only when the provider output contains evidence that a billable turn completed. A clean process exit without that evidence is a failure.
5. Every successful trigger reports the model reply and the token breakdown: input total, cached input, uncached input, output and total. Uncached input is always `input - cached_input`.
6. TokenTrigger uses only the user's own accounts and the official CLI login flows. It does not rotate, share or pool accounts automatically, and it does not sell or proxy access.
7. Credentials and tokens are never printed, logged, copied into TokenTrigger's own files or committed. Errors are redacted.

## Scope boundaries

**In scope for the first releases**

- Codex profiles: list, models (show, set provider override, reset), scan, guard, trigger, report, JSON output, dry run and custom auth directories.
- Claude Code profiles: the same capabilities once a reliable subscription-billing trigger path is confirmed.
- Explicit profile management: `tt scan`, folder-based `tt profile add`, `use` / `unuse` enable state, `profile default`, and login delegation to the official CLI.
- Persistent per-profile timers through `tt schedule` / `tt s`: one-shot relative timers up to 24 hours, daily absolute times, and `--every` repeating intervals, executed by native OS scheduled tasks with the guard at every firing.
- Program identity `🎰 token-trigger`: the full name with the icon appears in help (also shown by bare `tt`), `--version` / `-v`, titled screens and README; `tt` is only the command alias and never carries the icon.
- Local history of trigger reports, a diagnostic command that never spends quota, `tt purge` for removing all program data safely, and a canonical `token-trigger` binary with a `tt` shim.

**Later, after the core CLI is proven**

- Reset-anchored foreground watcher that triggers after a window resets, only when the guard allows.
- Tray application on top of the same core library.
- Additional providers that meet the same evidence bar, and read-only listing of reset credits.

**Non-goals**

- Raising, bypassing or sharing provider limits, or hiding usage from the provider.
- Managing API-key or usage-based billing; only subscription windows that start with a request are relevant.
- Replacing official agents, intercepting their traffic or acting as a local inference proxy.
- Automatic account rotation when a limit is reached.
- Standalone authentication: no own OAuth login flow, token vault or credential copying. A profile points at an existing auth directory, and creating a new login delegates to the official CLI.
- Editing provider credential files as the primary way to authenticate; TokenTrigger delegates login to the official CLI whenever the provider supports it.

## Design stance

The idea is sound, but the durable value is not only the trigger itself. Other projects already warm Codex windows. What is missing is a principled tool that (a) treats the guard as a first-class safety mechanism so it never burns quota to start a window that is already running, (b) makes token cost of the trigger explicit and verifiable down to cached and uncached input, and (c) keeps provider-specific knowledge behind one adapter contract so new subscription tools can be added without rewriting the CLI.

Codex is the right first provider: a headless, ephemeral, JSON-reporting command exists and multiple profiles map cleanly to `CODEX_HOME`. Claude Code is valuable but harder: the community evidence shows its subscription trigger is sensitive to how the CLI is invoked, so it is specified separately with explicit trigger modes and an acceptance gate. For other providers the same evidence bar applies: a provider is supported only after its zero-quota usage read, anchored-window detection, guarded trigger and token accounting are demonstrated on a real account.

## Related documents

- [Requirements](../specs/REQUIREMENTS.md)
- [Architecture](../specs/ARCHITECTURE.md)
- [CLI contract](../specs/CLI.md)
- [Provider specifications](../specs/PROVIDERS.md)
- [Provider research](../research/providers.md)
