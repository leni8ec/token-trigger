# 🎰 token-trigger

> Start subscription usage windows for AI coding agents when you want — with the smallest possible request and an exact token bill.

Rust CLI for **Codex**, **Claude Code** and **OpenCode Go**, with experimental **Google Antigravity** and **Z.ai GLM Coding Plan** support.

## Problem

Subscription plans for coding agents use rolling usage windows. A five-hour window starts on the first billable request, not on a fixed schedule. If you start work later, the morning window is gone; if you want to begin early, you have to send a real request just to open it.

`token-trigger` (`tt`) starts that window when you want it to, refuses to spend quota while the window is already running, and shows exactly what the trigger cost.

## What it does

- **Shows current limits** — session, weekly and (for OpenCode Go) monthly usage, without spending model quota.
- **Starts a new window only when it makes sense** — checks fresh usage first and skips when the session is active, the weekly limit is exhausted, or the plan has no rolling session window.
- **Sends the smallest practical request** — cheapest configured model and effort, minimal prompt, empty working directory, no project rules, tools or saved session.
- **Reports the exact token bill** — reply, input split into cached and uncached, output, total, duration and window state before/after, taken from the provider's proof event.
- **Keeps your existing logins** — profiles point at auth directories and invoke the official CLIs; TokenTrigger never owns, copies or switches your credentials. (The Experimental Z.ai adapter is the documented exception: it reads a user-provided per-profile `api_key` file.)
- **Runs on your schedule** — persistent timers use Windows Task Scheduler, macOS launchd or Linux systemd user timers, with no background daemon.

Detailed behaviour and flags: [current status](docs/STATUS.md), [documentation index](docs/INDEX.md), [CLI contract](docs/specs/CLI.md), [provider specifications](docs/specs/PROVIDERS.md).

## Why TokenTrigger

Existing tools cover usage dashboards, warm-up scripts, account switchers and tray monitors separately. TokenTrigger combines guarded triggering, minimal per-provider requests, a per-trigger token receipt, native logins and OS-native scheduling in one small cross-platform CLI.

| Capability | token-trigger | CCLimitPing | codex-switcher | TokenTray | AI-Quota-Warmup |
| --- | --- | --- | --- | --- | --- |
| Providers | Codex, Claude Code, OpenCode Go; experimental Antigravity and Z.ai | Codex, Claude Code | Codex, Claude Code, Antigravity | Many providers (dashboard) | Claude, Codex |
| Main shape | CLI + native OS timers | CLI + watcher/scheduler | Desktop tray app | Windows tray dashboard | Cloud worker |
| Guarded trigger | Yes | Yes | Yes | — (monitor only) | Scheduled warm-up |
| Per-trigger token proof | Yes | Partial (local stats) | — | — | — |
| Native OS scheduler, no daemon | Yes | Internal watcher | App timers | — | Cloud runner |

Comparison reflects publicly documented features of comparable tools; `—` means not present or not documented.

## Providers

| Provider | Status | Notes |
| --- | --- | --- |
| OpenAI Codex | Supported | App-server/HTTP usage read, guard, headless `codex exec` trigger, token report |
| Claude Code | Supported | OAuth usage endpoint, headless `claude -p` trigger, token report; file-based credentials and macOS Keychain via `security` |
| OpenCode Go | In verification (idle-window live check pending) | Rolling/weekly/monthly usage, `opencode run` trigger, token report; idle placeholder anchoring fixed, retry pending |
| Google Antigravity | Experimental (`--experimental`) | Offline-verified adapter: `agy usage --json` normalization, `agy --print` trigger, token proof; live check blocked on VPN + `agy login` |
| Z.ai GLM Coding Plan | Experimental (`--experimental`) | Offline-verified adapter: `api.z.ai` quota endpoint, Claude Code CLI trigger with Z.ai env, per-profile `api_key` file; live check awaits an API key |
| Cursor, GitHub Copilot, Grok Build | Not planned | Fixed pools; a first request does not start a new allowance |

Experimental providers require explicit opt-in and rely on undocumented provider behavior; their live verification is tracked in [docs/reports/2026-12-29-stage4-closure.md](docs/reports/2026-12-29-stage4-closure.md). See [docs/specs/PROVIDERS.md](docs/specs/PROVIDERS.md) for setup details.

## Install

### Direct download

Download the archive for your platform from [GitHub Releases](https://github.com/leni8ec/token-trigger/releases/latest). Each archive contains `token-trigger` and the `tt` shim. On macOS/Linux make both executable, put the folder on `PATH`, and check `tt --version`. A `SHA256SUMS` file is attached to every release for verification.

### Debian package (Linux x86_64)

Download `token-trigger_<version>-1_amd64.deb` from [GitHub Releases](https://github.com/leni8ec/token-trigger/releases/latest) and install it with:

```sh
sudo apt install ./token-trigger_*.deb
```

### Scoop (Windows)

```powershell
scoop bucket add token-trigger https://github.com/leni8ec/token-trigger
scoop install token-trigger
```

The manifest lives at [bucket/token-trigger.json](bucket/token-trigger.json). The release pipeline updates its version, URL and SHA-256 automatically.

### crates.io (Rust developers, all platforms)

```sh
cargo install --locked token-trigger
```

Installs both `token-trigger` and `tt` into Cargo's bin directory (usually `~/.cargo/bin`). Requires a stable Rust toolchain and a C compiler/linker (bundled SQLite).

### Build from source

Requires a stable Rust toolchain and a C compiler/linker for the target (MinGW or MSVC on Windows, Xcode command-line tools on macOS, gcc on Linux).

```sh
cargo build --release
```

Cargo uses its standard `target/` directory:

- Windows host: `target\release\token-trigger.exe` and `target\release\tt.exe`
- Linux/macOS host: `target/release/token-trigger` and `target/release/tt`
- Debug builds use `target/debug` instead of `target/release`
- Cross or explicit `--target <triple>` builds use `target/<triple>/release`

`cargo install --path .` installs both binaries into Cargo's bin directory (usually `~/.cargo/bin`).

## Quick start

```sh
tt scan                                # find existing logins
tt profile add my-profile --provider codex   # or --auth-dir <existing folder>
tt auth login my-profile                     # official CLI login
# experimental: tt profile add agy --provider antigravity --experimental
# experimental: tt profile add zai --provider zai --experimental  # then put key in accounts/zai/api_key
tt list                                      # current usage windows
tt t my-profile --dry-run                    # what would be sent
tt t my-profile                              # guard + trigger + report
tt s my-profile 6.00 14:30                   # daily timers (Task Scheduler/launchd/systemd)
tt s my-profile --every 5h                   # repeat every 5h 01m
```

All commands, output shapes and exit codes are in [docs/specs/CLI.md](docs/specs/CLI.md). Every command has built-in help (`tt <command> --help`).

## Documentation

- [Current status](docs/STATUS.md) · [Documentation index](docs/INDEX.md)
- [Requirements](docs/specs/REQUIREMENTS.md) · [Architecture](docs/specs/ARCHITECTURE.md) · [CLI](docs/specs/CLI.md) · [Providers](docs/specs/PROVIDERS.md)

## Known limitations

- Usage endpoints and CLI flags are internal surfaces that change without notice. Adapters fail closed: if usage cannot be read or parsed, no trigger is sent.

## License

MIT; see [LICENSE](LICENSE).
