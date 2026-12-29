# TokenTrigger documentation

TokenTrigger is a cross-platform command-line tool that starts subscription usage windows for AI coding agents on demand with the smallest practical request, and reports exactly what that request spent.

The [README](../README.md) is the human entry point. Current blockers and release gates live in [STATUS.md](STATUS.md); this index is the map of detailed documents.

| Document                                                 | Section     | Purpose                                                                         |
| -------------------------------------------------------- | ----------- | ------------------------------------------------------------------------------- |
| [Current status](STATUS.md)                              | status      | Open verification blockers, release gates and maintenance rules                 |
| [Domain overview](domain/OVERVIEW.md)                    | domain      | Problem, concepts, use cases, product invariants and non-goals                  |
| [Requirements](specs/REQUIREMENTS.md)                    | specs       | Functional and non-functional requirements, acceptance scenarios                |
| [Architecture](specs/ARCHITECTURE.md)                    | specs       | Components, provider adapter contract, data model, security, decisions          |
| [CLI contract](specs/CLI.md)                             | specs       | Commands, flags, human and JSON output, exit codes                              |
| [Provider specifications](specs/PROVIDERS.md)            | specs       | Per-provider auth, usage reading, minimal trigger and token-accounting rules    |
| [Research index](research/INDEX.md)                      | research    | Index of active research notes                                                  |
| [Provider landscape](research/providers.md)              | research    | Background evidence for provider behavior and trigger design                    |
| [Distribution channels](research/distribution.md)        | research    | Release packaging, Scoop, APT, crates.io and desktop-Linux trade-offs           |
| [Prior art](research/prior-art.md)                       | research    | Existing tools, what they prove and how TokenTrigger differs                    |
| [Implementation archive](archive/implementation/0001-foundation.md) | archive | Completed foundation stages, decisions and carried-forward risks         |
| [BLOOD language evaluation](archive/research/blood.md)   | archive     | Archived toolchain research (not current)                                       |
| [Reports index](reports/INDEX.md)                        | reports     | Measured results and live verification logs                                     |
| [Release v0.1.0](releases/v0.1.0.md)                     | releases    | First release notes, highlights and known limitations                           |
| [Release v0.1.1](releases/v0.1.1.md)                     | releases    | Robustness, security and scheduling fixes from the implementation review         |
| [Release v0.2.0](releases/v0.2.0.md)                     | releases    | Claude macOS Keychain, Codex memory fix, OpenCode idle detection, automated packaging |
