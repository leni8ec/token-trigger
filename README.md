# 🎰 token-trigger

> Start subscription usage windows for AI coding agents on your schedule — with the smallest possible request and an exact token bill.

> **Status:** M1/M2/M3 implemented (Rust): Codex, Claude Code and OpenCode Go. The CLI builds on Windows, WSL Ubuntu and macOS; 37 offline tests pass on Windows, WSL Ubuntu and macOS. **v0.1.0 is released** with Windows/Linux/macOS archives, checksums and release notes: <https://github.com/leni8ec/token-trigger/releases/tag/v0.1.0>. On a real Codex profile the live trigger spent 11,423 input tokens (6,272 cached, 5,151 uncached) + 11 output and anchored the 5-hour window; scheduled timers fired end-to-end on Windows, WSL and macOS; OpenCode Go usage reads (rolling/weekly/monthly) and the headless `opencode run` trigger were verified live on Windows; see the [live verification report](docs/reports/2026-12-28-live-verification.md). Remaining: one fresh confirmed Codex trigger re-run, an idle-window OpenCode Go confirmation, and Stage 4 candidate-provider research. The [foundation plan](docs/initiatives/0001-foundation/PLAN.md) tracks delivery.

## Why

Subscription plans for Codex, Claude Code and similar coding agents use rolling usage windows. A five-hour session window does not start on a clock — it starts when you send the first billable request. Start work at noon and the morning window is gone.

`🎰 token-trigger` (command `tt`) starts that window when you want it to, and refuses to spend quota to start a window that is already running.

## What it will do

- **See every profile's quota** without spending tokens: session window state, percent used, reset countdown, weekly usage and (for OpenCode Go) monthly usage.
- **Trigger a window on demand** with the cheapest request the official CLI allows: smallest prompt, lowest effort, cheapest model, no project rules, hooks, tools or saved session. The lightest model and lowest reasoning level are built into each provider adapter (`gpt-6-luna` at effort `none` for Codex, `haiku` at effort `low` for Claude Code, `opencode-go/hy4-flash` with no effort flag for OpenCode Go) and updated with token-trigger releases; `--model` / `--effort` on `tt profile add` override them per profile, and `tt models set codex --model ... --effort ...` replaces a provider's default pair for all its profiles (`tt models reset codex` or `--all` restores the built-in defaults). `tt models` shows the defaults and active overrides.
- **Guard before spending**: if the session window is active, the weekly limit is exhausted, or the plan has no rolling session window, nothing is sent.
- **Report what the trigger cost**: model reply, input tokens split into cached and uncached, output tokens, total, duration and window state before and after.
- **Find existing logins on demand**: `tt scan` checks the standard locations and sibling auth folders (`~/.codex`, `~/.codex-*`, `~/.claude`, `~/.claude-*`, the directory environment variables, and OpenCode's data directory holding `opencode.db` or `auth.json`) and registers what it finds. Nothing scans silently on other commands. A new profile can be added with only a name and provider: `tt profile add work --provider codex` creates its auth folder under the app data directory for you, or `--auth-dir <path>` uses a folder you already have; `tt profile add oc --provider opencode` reuses the discovered OpenCode data folder. `tt profile list` shows the full absolute folder path in its rightmost `AUTH DIR` column.
- **Control what is active**: `tt profile use` / `unuse` turn profiles on and off; `--all` only touches enabled ones and `tt list` shows each state. `tt profile default <name>` picks the target of a bare `tt t`; with a single account, `tt t` already needs no arguments.
- **Schedule launches**: `tt schedule` (alias `s`) stores timers per profile and registers them with the native OS scheduler (Windows Task Scheduler, macOS launchd, Linux systemd user timers) — no TokenTrigger background process. Relative timers are one-shot (`tt s work 100` = in 1 h 40 min, `tt s work 30m`, max 24 h); absolute times are daily (`tt s work 6.00 14:30`); `tt s work --every 5h` repeats, with a 60-second buffer only when the requested interval is exactly 5 hours (so it fires every 5 h 01 min). `tt s` lists timers.
- **Use native authentication**: 🎰 token-trigger never owns credentials and implements no login of its own for any provider. `tt auth login <profile>` launches the provider's official CLI login (for example `codex login`, `claude auth login`, or `opencode auth login`) with that profile's auth directory set where the provider uses one; the official CLI creates the credential files in that persistent folder or data directory. It supports Codex, Claude Code and OpenCode Go profiles. Several accounts of one provider are just several profiles, each with its own folder (`tt profile add work --provider codex`, then `tt auth login work`).

## Planned usage

The canonical binary is `token-trigger`; `tt` is a shim that forwards to it. Commands and output are specified in [docs/specs/CLI.md](docs/specs/CLI.md).

```sh
tt scan                    # find existing auth folders and add them as profiles
tt profile add work --provider codex   # creates managed accounts/work folder, prints its path
tt profile add oc --provider opencode  # reuses the discovered OpenCode Go data folder
tt auth login work         # official CLI signs in inside that folder
tt profile add personal --auth-dir ~/.codex-personal   # optional: use an existing folder
tt profile default work    # make "work" the target of a bare `tt t` / `tt s 100`
tt profile unuse old       # keep a profile configured but out of `--all`
tt profile list            # full absolute AUTH DIR path in the rightmost column
tt models                  # show defaults/overrides and source (built-in or user)
tt models set codex --model gpt-6-luna --effort low   # full provider override (both required)
tt models reset codex      # remove override, back to built-in defaults
tt models reset --all      # remove every provider override
tt list                    # read-only quota overview for configured profiles
tt t                       # guard and start the default (or only) profile's window
tt t work                  # target a profile by name
tt t --all --dry-run       # all enabled profiles: see what would be sent, send nothing
tt t --all --json          # machine-readable report
tt s 100                   # one-shot timer for the default profile: 100 minutes (1 h 40 min)
tt s 6.00 14:30            # daily at 06:00 and 14:30 for the default profile
tt s work --every 5h       # repeat every 5 h 01 min for work (buffer only for exact 5 h)
tt s --all --every 2h      # repeat every 2 h for all enabled profiles
tt s                       # list timers with canonical HH:MM next time
tt s remove 1              # remove a timer and its OS scheduled task
tt purge --yes             # remove all token-trigger config, state, managed accounts and tasks
```

Illustrative trigger report for one profile:

```text
Triggered work (codex, plus).

Reply   ok
Model   gpt-6-luna
Tokens  input 11850 (cached 6270, uncached 5580) · output 8 · total 11858
Time    4.2 s
Window  session: idle → active, resets in 4h 59m
```

The figures are illustrative and follow the founding Codex measurement (~11.8k input tokens, almost all of it the provider's server-side prompt and most of it cached); every real run reports its own numbers.

## Providers

| Provider                                              | Status                                 | Notes                                                                                                                                                                                         |
| ----------------------------------------------------- | -------------------------------------- | --------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| OpenAI Codex                                          | First milestone                        | Headless `codex exec --ephemeral --json`; usage via Codex app-server or usage endpoint; auth directory `CODEX_HOME`                                                                           |
| Claude Code                                           | Implemented (accepted)                 | `haiku` at `low`; zero-quota usage endpoint; native `claude auth login`; official CLI headless trigger with token accounting                                                                  |
| OpenCode Go                                           | Implemented (M3)                       | `opencode-go/hy4-flash` (no effort flag); rolling/weekly/monthly usage; native `opencode auth login`; headless `opencode run --standalone --format json --archived` trigger with token accounting |
| Google Antigravity, Z.ai GLM Coding Plan              | Candidates                             | Rolling windows exist; each needs its usage read, trigger and token accounting verified before support                                                                                        |
| Cursor, GitHub Copilot, Grok Build                    | Not planned for triggering             | Fixed monthly or weekly pools; a first request does not start a new allowance                                                                                                                 |

Provider details and evidence: [docs/specs/PROVIDERS.md](docs/specs/PROVIDERS.md) and [docs/research/providers.md](docs/research/providers.md).

## How it works

1. **Read usage** from the provider's usage source, which consumes no model quota.
2. **Evaluate the guard** against a normalized, anchored-aware view of the windows.
3. **Trigger** through the official CLI in an empty temporary directory, with the profile's auth directory, a minimal prompt and a timeout.
4. **Verify** that the provider emitted proof of a completed billable turn and that the window is now anchored.
5. **Report** the reply, cached and uncached token counters, total and duration, and append the record to local history.

🎰 token-trigger is local-first: no telemetry, no project-operated servers, no credential copies, no automatic account rotation.

## Install

Release archives are published on GitHub Releases: <https://github.com/leni8ec/token-trigger/releases/latest>.

Each release contains archives for Windows, Linux and macOS, a `SHA256SUMS` file and release notes. The archive name includes the version and target triple (for example `token-trigger-v0.1.0-x86_64-pc-windows-msvc.zip`, `token-trigger-v0.1.0-x86_64-unknown-linux-gnu.tar.gz`, `token-trigger-v0.1.0-aarch64-apple-darwin.tar.gz`), and contains both `token-trigger` and the `tt` shim.

1. Download the archive matching your platform and `SHA256SUMS`.
2. Verify the checksum:
   - Windows PowerShell: `Get-FileHash .\token-trigger-*.zip -Algorithm SHA256` and compare with the line in `SHA256SUMS`.
   - Linux: `sha256sum -c SHA256SUMS`.
   - macOS: `shasum -a 256 -c SHA256SUMS`.
3. Extract the archive. On macOS/Linux mark the binaries executable (`chmod +x token-trigger tt`).
4. Put the extracted directory on `PATH` (both `token-trigger` and `tt` stay in the same directory). Verify with `tt --version`.

Migrating from an earlier TokenTrigger release is not required for v0.1.0: this is the first release and there is no older configuration or state format to import. See [ARCHITECTURE.md](docs/specs/ARCHITECTURE.md#configuration-state-and-paths) for the configuration/state compatibility policy.

## Build from source

Prerequisites: a stable Rust toolchain (tested with Rust 1.101) and a C compiler/linker for the target - Visual Studio Build Tools or MinGW-w64 on Windows (the GNU rustup target needs MinGW), Xcode Command Line Tools on macOS, gcc on Linux.

```sh
cargo test
cargo build --release
# binaries: target/release/token-trigger and the tt shim
```

The `tt` shim forwards every invocation to `token-trigger`, so scripts can keep using short `tt` commands.

## Documentation

Everything is indexed in [docs/INDEX.md](docs/INDEX.md).

- [Domain overview](docs/domain/OVERVIEW.md) — problem, concepts, use cases, invariants, non-goals
- [Requirements](docs/specs/REQUIREMENTS.md) — functional and non-functional requirements, milestone acceptance
- [Architecture](docs/specs/ARCHITECTURE.md) — components, adapter contract, security, decisions
- [CLI contract](docs/specs/CLI.md) — commands, JSON output, exit codes
- [Provider specifications](docs/specs/PROVIDERS.md) — per-provider auth, usage read, minimal trigger, token accounting
- [Provider research](docs/research/providers.md) — what is verified, what is community-reported, what is still unknown
- [Prior art](docs/research/prior-art.md) — existing warm-up, switcher and monitor tools
- [Foundation plan](docs/initiatives/0001-foundation/PLAN.md) — decisions, stages, risks
- [Live verification report](docs/reports/2026-12-28-live-verification.md) — Windows/WSL/macOS checks and observed token baseline

## Main limitation

The usage endpoints and token-minimal triggers rely on provider CLIs and internal client APIs that can change without notice. The tool treats them as unstable adapters: it fails closed, reports the exact reason, and never sends a trigger if usage cannot be read or the guard cannot be evaluated.

## License

No license has been selected yet.
