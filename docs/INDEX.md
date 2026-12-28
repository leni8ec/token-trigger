# TokenTrigger documentation

TokenTrigger is a cross-platform command-line tool that starts subscription usage windows for AI coding agents on demand with the smallest practical request, and reports exactly what that request spent.

The [README](../README.md) is the human entry point. This index maps the detailed documents.

| Document                                                 | Section     | Purpose                                                                         |
| -------------------------------------------------------- | ----------- | ------------------------------------------------------------------------------- |
| [Domain overview](domain/OVERVIEW.md)                    | domain      | Problem, concepts, use cases, product invariants and non-goals                  |
| [Requirements](specs/REQUIREMENTS.md)                    | specs       | Functional and non-functional requirements, milestone acceptance criteria       |
| [Architecture](specs/ARCHITECTURE.md)                    | specs       | Components, provider adapter contract, data model, security, decisions          |
| [CLI contract](specs/CLI.md)                             | specs       | Commands, flags, human and JSON output, exit codes                              |
| [Provider specifications](specs/PROVIDERS.md)            | specs       | Per-provider auth, usage reading, minimal trigger and token-accounting rules    |
| [Research index](research/INDEX.md)                      | research    | Index of research notes                                                         |
| [Provider landscape](research/providers.md)              | research    | What is known about Codex, Claude Code and candidate providers                  |
| [Prior art](research/prior-art.md)                       | research    | Existing tools, what they prove and how TokenTrigger differs                    |
| [Foundation plan](initiatives/0001-foundation/PLAN.md)   | initiatives | Decisions, open questions, staged plan, risks                                   |
| [Reports index](reports/INDEX.md)                        | reports     | Measured results and live verification reports                                  |

## Current status

As of 2026-12-28 Stages 1 and 2 are implemented in Rust: canonical binary `token-trigger` with `tt` shim; profiles with managed `accounts/<name>` folders and optional `--auth-dir`; explicit `tt scan`; `tt models` list/set/reset; `profile use/unuse/default/remove`; native `auth login` for Codex and Claude; `tt list`, `tt trigger`/`t`, `tt doctor`, `tt purge`; Codex and Claude usage adapters with guard; minimal triggers with token reports/history; persistent `tt schedule`/`s` timers on Windows Task Scheduler, Linux systemd user timers and macOS launchd LaunchAgents. The offline suite has 32 tests and passes on Windows, WSL Ubuntu and macOS; the [live verification report](reports/2026-12-28-live-verification.md) records the Windows Codex token baseline, guard skips and end-to-end scheduler firing on all three platforms. Claude Code is accepted as working by owner decision based on implementation and offline tests; live subscription verification is not a gate. Remaining: one fresh confirmed Codex trigger re-run (after `2026-12-28T06:30:59Z`) and Stage 3 release artifacts/CI execution; Stages 4-5 are optional.
