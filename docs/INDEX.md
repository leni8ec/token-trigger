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

As of 2026-12-27 the design decisions are confirmed: Rust; reuse of provider auth directories with explicit `tt scan` discovery, `tt profile add <name> --provider <provider>` creating a managed account folder under the app data directory by default (optional `--auth-dir`), `tt models` listing defaults plus `tt models set` (both `--model` and `--effort`) / `tt models reset <provider>|--all` for provider-wide overrides, full absolute paths in the rightmost `AUTH DIR` column of `profile list`, enable/disable via `profile use` / `unuse`, a `profile default` selection and login delegated to the official CLIs; `list`/`ls` for the quota overview; `tt t` as the short trigger command; `tt s` for persistent per-profile timers (one-shot relative timers up to 24 hours, daily absolute times and `--every` intervals whose 60-second buffer applies only to an exact 5-hour duration) executed by native OS schedulers through the internal `tt s fire`, with no schedule dry-run; the `🎰 token-trigger` program identity and output layout; and official-CLI-only triggering for Claude Code (native `claude auth login` delegation is enabled in M2). The original project brief has been folded into these documents and removed. The Rust toolchain is installed (`rustup-gnu` via Scoop, GCC host, rustc/cargo 1.101.0). Implementation of Stage 1 (Codex MVP) has not started. Decisions, stages and open questions are tracked in the [foundation plan](initiatives/0001-foundation/PLAN.md).
