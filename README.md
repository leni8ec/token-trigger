# 🎰 token-trigger

> Start subscription usage windows for AI coding agents when you want — with the smallest possible request and an exact token bill.

Rust CLI for **Codex**, **Claude Code** and **OpenCode Go**. Latest release: [v0.1.1](https://github.com/leni8ec/token-trigger/releases/tag/v0.1.1).

## Problem

Subscription plans for coding agents use rolling usage windows. A five-hour window starts on the first billable request, not on a fixed schedule. If you start work later, the morning window is gone; if you want to begin early, you have to send a real request just to open it.

`token-trigger` (`tt`) starts that window when you want it to, refuses to spend quota while the window is already running, and shows exactly what the trigger cost.

## What it does

- **Shows current limits** — session, weekly and (for OpenCode Go) monthly usage, without spending model quota.
- **Starts a new window only when it makes sense** — checks fresh usage first and skips when the session is active, the weekly limit is exhausted, or the plan has no rolling session window.
- **Sends the smallest practical request** — cheapest configured model and effort, minimal prompt, empty working directory, no project rules, tools or saved session.
- **Reports the exact token bill** — reply, input split into cached and uncached, output, total, duration and window state before/after, taken from the provider's proof event.
- **Keeps your existing logins** — profiles point at auth directories and invoke the official CLIs; TokenTrigger never owns, copies or switches your credentials.
- **Runs on your schedule** — persistent timers use Windows Task Scheduler, macOS launchd or Linux systemd user timers, with no background daemon.

Detailed behaviour and flags: [CLI contract](docs/specs/CLI.md), [provider specifications](docs/specs/PROVIDERS.md).

## Why TokenTrigger

Existing tools proved the individual pieces: usage dashboards, warm-up scripts, account switchers and tray monitors. TokenTrigger combines guarded triggering, minimal per-provider requests, a per-trigger token receipt, native logins and OS-native scheduling in one small cross-platform CLI.

| Capability | token-trigger | CCLimitPing | codex-switcher | TokenTray | AI-Quota-Warmup |
| --- | --- | --- | --- | --- | --- |
| Providers | Codex, Claude Code, OpenCode Go | Codex, Claude Code | Codex, Claude Code, Antigravity | Many providers (dashboard) | Claude, Codex |
| Main shape | CLI + native OS timers | CLI + watcher/scheduler | Desktop tray app | Windows tray dashboard | Cloud worker |
| Guarded trigger | Yes | Yes | Yes | — (monitor only) | Scheduled warm-up |
| Per-trigger token proof | Yes | Partial (local stats) | — | — | — |
| Native OS scheduler, no daemon | Yes | Internal watcher | App timers | — | Cloud runner |

Comparison is based on the [prior-art review](docs/research/prior-art.md) (2026-12-27); `—` means not present or not documented there.

## Providers

| Provider | Status | Notes |
| --- | --- | --- |
| OpenAI Codex | Implemented (M1) | App-server/HTTP usage read, guard, headless `codex exec` trigger, token report, live verified |
| Claude Code | Implemented (M2, accepted) | OAuth usage endpoint, headless `claude -p` trigger, token report; live subscription verification not a gate |
| OpenCode Go | Implemented (M3) | Rolling/weekly/monthly usage, `opencode run` trigger, token report, live verified |
| Google Antigravity, Z.ai GLM Coding Plan | Candidates | Need live account verification before implementation |
| Cursor, GitHub Copilot, Grok Build | Not planned | Fixed pools; a first request does not start a new allowance |

## Install

### Direct download

Download the archive for your platform from [GitHub Releases](https://github.com/leni8ec/token-trigger/releases/latest). Each archive contains `token-trigger` and the `tt` shim. On macOS/Linux make both executable, put the folder on `PATH`, and check `tt --version`. A `SHA256SUMS` file is attached to every release if you want to verify the download.

### Scoop (Windows)

```powershell
scoop bucket add token-trigger https://github.com/leni8ec/token-trigger
scoop install token-trigger
```

The manifest lives at [bucket/token-trigger.json](bucket/token-trigger.json). It can also be installed directly from its raw URL with `scoop install`.

### Build from source

Requires a stable Rust toolchain and a C compiler/linker for the target (MinGW or MSVC on Windows, Xcode command-line tools on macOS, gcc on Linux).

```sh
cargo build --release
# binaries: build/release/token-trigger and the tt shim
```

Cargo output goes to `build/` (configured in `.cargo/config.toml`; Rust's default is `target/`). Both directories are ignored by Git. `cargo install --path .` is also supported.

Possible future channels (Homebrew tap/core, Debian/Ubuntu APT packages, crates.io) are assessed in [distribution research](docs/research/distribution.md).

## Quick start

```sh
tt scan                                # find existing logins
tt profile add work --provider codex   # or --auth-dir <existing folder>
tt auth login work                     # official CLI login
tt list                                # current usage windows
tt t work --dry-run                    # what would be sent
tt t work                              # guard + trigger + report
tt s work 6.00 14:30                   # daily timers (Task Scheduler/launchd/systemd)
tt s work --every 5h                   # repeat every 5h 01m
```

All commands, output shapes and exit codes are in [docs/specs/CLI.md](docs/specs/CLI.md). Every command has built-in help (`tt <command> --help`).

## Documentation

- [Requirements](docs/specs/REQUIREMENTS.md) · [Architecture](docs/specs/ARCHITECTURE.md) · [CLI](docs/specs/CLI.md) · [Providers](docs/specs/PROVIDERS.md)
- [Provider research](docs/research/providers.md) · [Prior art](docs/research/prior-art.md) · [Distribution research](docs/research/distribution.md)
- [Foundation plan](docs/initiatives/0001-foundation/PLAN.md) · [Live verification report](docs/reports/2026-12-28-live-verification.md) · [Releases](docs/releases/v0.1.1.md)
- [Documentation index](docs/INDEX.md)

## Main limitation

Usage endpoints and CLI flags are internal surfaces that change without notice. Adapters fail closed: if usage cannot be read or parsed, no trigger is sent.

## License

MIT; see [LICENSE](LICENSE).
