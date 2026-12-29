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

As of 2026-12-29 Stages 1-4 are implemented in Rust: canonical binary `token-trigger` with `tt` shim; profiles with managed `accounts/<name>` folders and optional `--auth-dir`; explicit `tt scan`; `tt models` list/set/reset; `profile use/unuse/default/remove`; native `auth login` for Codex, Claude, OpenCode and Antigravity; `tt list`, `tt trigger`/`t`, `tt doctor`, `tt purge`; Codex and Claude Code (Supported), OpenCode Go (In verification), and Experimental Google Antigravity and Z.ai GLM Coding Plan adapters with guard; minimal triggers with token reports/history; persistent `tt schedule`/`s` timers on Windows Task Scheduler, Linux systemd user timers and macOS launchd LaunchAgents. The offline suite has **67 tests** (51 at v0.2.0); tests pass locally and GitHub Actions runs them on Windows, Ubuntu and macOS; see the [live verification report](reports/2026-12-28-live-verification.md) and the [Stage 4 closure report](reports/2026-12-29-stage4-closure.md). Stage 3 is complete with `v0.2.0` (`.deb`, Scoop auto-update, crates.io publish); Trusted Publishing was configured by the owner and `CARGO_REGISTRY_TOKEN` deleted (no GitHub secrets remain), with OIDC publish to be exercised by the next approved tag. Stage 4 is closed: OpenCode Go idle-window retry tasks `token-trigger-idle-check-01..06` and cleanup are registered in Windows Task Scheduler (outside `schedules.json`/`tt s`) for 18:19:56–18:20:55 local and cleanup 18:21:25 on 2026-12-29; Antigravity (`agy` 1.6.5 not signed in) and Z.ai (`api_key` file + Claude Code trigger; ZCode OAuth store is encrypted) remain Experimental with live verification blockers recorded. No planned stage remains; publishing a release requires explicit owner approval and functional changes bump the minor version (next 0.3.0) while patch releases only contain fixes.
