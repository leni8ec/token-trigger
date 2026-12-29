# TokenTrigger documentation

TokenTrigger is a cross-platform command-line tool that starts subscription usage windows for AI coding agents on demand with the smallest practical request, and reports exactly what that request spent.

The [README](../README.md) is the human entry point. This index maps the detailed documents.

| Document                                                 | Section     | Purpose                                                                         |
| -------------------------------------------------------- | ----------- | ------------------------------------------------------------------------------- |
| [Domain overview](domain/OVERVIEW.md)                    | domain      | Problem, concepts, use cases, product invariants and non-goals                  |
| [Requirements](specs/REQUIREMENTS.md)                    | specs       | Functional and non-functional requirements, acceptance scenarios                |
| [Architecture](specs/ARCHITECTURE.md)                    | specs       | Components, provider adapter contract, data model, security, decisions          |
| [CLI contract](specs/CLI.md)                             | specs       | Commands, flags, human and JSON output, exit codes                              |
| [Provider specifications](specs/PROVIDERS.md)            | specs       | Per-provider auth, usage reading, minimal trigger and token-accounting rules    |
| [Research index](research/INDEX.md)                      | research    | Index of research notes                                                         |
| [Provider landscape](research/providers.md)              | research    | What is known about Codex, Claude Code and candidate providers                  |
| [Distribution channels](research/distribution.md)        | research    | Automated release packaging plus Scoop, Homebrew, APT, crates.io and desktop-Linux trade-offs |
| [Prior art](research/prior-art.md)                       | research    | Existing tools, what they prove and how TokenTrigger differs                    |
| [Foundation plan](initiatives/0001-foundation/PLAN.md)   | initiatives | Decisions, open questions, staged plan, risks                                   |
| [Reports index](reports/INDEX.md)                        | reports     | Measured results and live verification reports                                  |
| [Release v0.1.0](releases/v0.1.0.md)                     | releases    | First release notes, highlights and known limitations                           |
| [Release v0.1.1](releases/v0.1.1.md)                     | releases    | Robustness, security and scheduling fixes from the implementation review         |
| [Release v0.2.0](releases/v0.2.0.md)                     | releases    | Claude macOS Keychain, Codex memory fix, OpenCode idle detection, automated packaging |

## Current status

As of 2026-12-29 Stages 1-3 are implemented in Rust: canonical binary `token-trigger` with `tt` shim; profiles with managed `accounts/<name>` folders and optional `--auth-dir`; explicit `tt scan`; `tt models` list/set/reset; `profile use/unuse/default/remove`; native `auth login` for Codex, Claude and OpenCode; `tt list`, `tt trigger`/`t`, `tt doctor`, `tt purge`; Codex, Claude Code and OpenCode Go usage adapters with guard; minimal triggers with token reports/history; persistent `tt schedule`/`s` timers on Windows Task Scheduler, Linux systemd user timers and macOS launchd LaunchAgents. The offline suite has 51 tests (46 at v0.1.1); Windows and macOS pass locally and GitHub Actions runs the suite on Windows, Ubuntu and macOS; the [live verification report](reports/2026-12-28-live-verification.md) records the Windows Codex token baseline, guard skips, end-to-end scheduler firing on all three platforms, and OpenCode Go usage/trigger measurements. Release archives, checksums and release notes are produced by the tag-driven release workflow; future tagged releases add `.deb` packaging and Scoop manifest updates (new steps not yet tag-verified); crates.io publication uses a first-publish secret and then Trusted Publishing OIDC; see [Release v0.1.1](releases/v0.1.1.md) and [Distribution channels](research/distribution.md). The fresh confirmed Codex trigger was verified live on 2026-12-28 (triggered + confirmed, 11,874 input / 9 output): M1 is accepted. Stage 3 is complete with `v0.2.0` (pipeline verified: `.deb`, Scoop auto-update, crates.io publish). Current/next: OpenCode Go idle-window confirmation, then Stage 4 candidate providers (Antigravity after `agy login`, then Z.ai GLM if verified). Release policy: publishing a release requires explicit owner approval; functional changes bump the minor version and patch releases only contain fixes.
