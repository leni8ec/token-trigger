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

## Current status

As of 2026-12-27 Stage 1 (Codex MVP) is in progress. The Rust CLI (`tt`) is implemented: profile management with managed `accounts/<name>` folders and optional `--auth-dir`, explicit `tt scan`, `tt models` list/set/reset with `[providers.<id>]` overrides, `tt profile use/unuse/default`, `tt auth login` native wrapper for Codex, Codex usage read with normalization and guard, minimal `codex exec` trigger with token report and history, `tt list`, `tt trigger`/`t`, `tt doctor`, `tt schedule`/`s` with time parsing, persistent timers and a Windows Task Scheduler backend, plus the `🎰 token-trigger` help/version contract. Offline tests pass (`cargo test`, 25 tests). On real Windows Codex profiles, `tt list` read live usage and `tt trigger` skipped active/limit-reached windows. The canonical binary is `token-trigger` with a `tt` shim. The Claude Code adapter is implemented (usage read + refresh, `models` row `haiku`/`low`, native `claude auth login`, headless `claude -p` trigger with token accounting; live subscription check pending because the host Claude credentials are empty). Linux systemd user timers and macOS launchd LaunchAgents are implemented and exercised offline in WSL Ubuntu and on the Mac over SSH (30 tests pass on Windows, Linux and macOS). `tt purge` removes config, state, managed accounts and OS tasks. Pending before release: live trigger anchoring on an idle window, live Claude subscription verification, Windows Task Scheduler fire end-to-end, packaging. Decisions, stages and open questions are tracked in the [foundation plan](initiatives/0001-foundation/PLAN.md).
