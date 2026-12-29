# BLOOD language evaluation

Research date: 2026-12-28. This note records an external review/question: could TokenTrigger be implemented in the new BLOOD language, what does BLOOD provide, and what build sizes and risks should be expected? It is not a specification or a decision to migrate.

## What BLOOD is

- **Verified from primary sources:** BLOOD (repository `anomalyco/blood`) is a general-purpose, memory-safe systems programming language (no GC; ownership checking) that compiles native binaries and WebAssembly. It is **not** an AI-model-specific language; its AI/agent focus is a bundled `skills/blood/SKILL.md` and tooling aimed at coding agents.
- **Status:** early pre-alpha. Project created 2026-12-12; latest inspected release v0.0.25 (2026-12-27); the README warns of breaking changes before 1.0, known ownership-checker gaps, and unaudited cryptography/TLS.

## Capability fit for TokenTrigger

| Need                                                    | BLOOD support                                                                                                                                                             | Assessment                                                                                                  |
| ------------------------------------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | ----------------------------------------------------------------------------------------------------------- |
| Single native executable (`token-trigger` + `tt` shim)  | Yes: native ELF/Mach-O/PE via Clang/LLD, no target runtime; Wasm also supported                                                                                            | Good fit; a multi-call binary could replace the shim                                                        |
| TOML config, JSON/JSONL state                           | First-party `pkg/toml`, `std.json` typed/DOM/streaming, `std.json.Framer` for NDJSON; file locks/atomic/private modes in `std.sys.Fs`                                      | Good fit; migration work required                                                                           |
| HTTP/TLS to provider usage endpoints                    | `pkg/http` HTTP/1.1/2 with headers/bearer, timeouts, response caps, redirects/retry; pure-Blood `pkg/tls` (TLS 1.3 only)                                                    | Feasible, but TLS is unaudited and TLS 1.2-only/proxy/enterprise-inspection cases are unverified            |
| SQLite credential read (OpenCode `opencode.db`)         | `pkg/bsqlite` pure-Blood SQLite reader / WAL transaction engine; `sql.sqlite` wrapper; C FFI possible to system SQLite                                                    | Simple SELECT is possible; compatibility/locking with a live OpenCode DB is unverified                     |
| Provider adapters, OAuth refresh, credentials           | No Codex/Claude/OpenCode SDKs; `std.sys.Fs`/process/env/locks are available                                                                                               | Must be ported; macOS Keychain needs `security` CLI or FFI                                                  |
| Subprocess triggers with timeouts / process-tree kill   | `std.sys.Command` timeout, cwd, explicit env, capture caps; process-group kill on POSIX and Windows Job Objects (Windows still experimental)                              | Good primitives; Windows `.cmd`/`.bat` handling needs specific APIs                                          |
| OS-native scheduling (Task Scheduler/launchd/systemd)   | No first-party OS scheduler backend found; feasible by writing XML/plist/unit files and invoking OS CLIs via processes                                                    | Must be implemented by hand; Windows process support is experimental                                        |
| Secret redaction                                        | Regex/string tools and `std.Redacted` / constant-time helpers; no drop-in subprocess-output redactor                                                                       | Implement ourselves                                                                                         |
| Cross-platform build and tests                          | Linux x64/arm64 and macOS arm64 supported; Windows x64 experimental; macOS x64 has no native release/CI path; built-in `blood test` with mem-FS, HTTP stub, simulated clock | Windows production readiness and macOS x64 are material gaps                                                |
| CLI/help contract                                       | `std.cli` supports subcommands, aliases, hidden args, custom help/usage, completions, version; exact `🎰 token-trigger` layout needs a custom renderer                      | Medium effort                                                                                               |

## Approximate build sizes and deployment

- Sourced BLOOD measurements (Linux x64, v0.0.23): a minimal cleartext HTTP server binary was **968,416 bytes (~0.95 MiB)**; adding the HTTP client reactor (which links TLS/crypto) made it **1,985,872 bytes (~1.89 MiB)**; tiny benchmark binaries were 141–236 KB.
- **Estimate, not measured:** a BLOOD `token-trigger` would likely be **roughly 2–5 MB per native release binary** on Linux x64 (HTTP/TLS baseline ~2 MB plus SQLite/TOML/JSON/CLI); Windows/macOS sizes are unmeasured. The second `tt` binary could be a copy of the same executable or a smaller launcher.
- Deployment model would be similar to Rust: standalone native executable linked against the platform C runtime, no Blood runtime on target; build toolchain is large (~130 MB compressed) and Windows requires MSVC/Windows SDK tooling rather than the project's MinGW setup.

## Advantages and risks

Advantages: batteries-included first-party stack for this exact workload (HTTP/TLS, JSON/JSONL, TOML/config, SQLite, regex, CLI, file locks, process timeouts), explicit capability/effect declarations, replaceable test doubles (HTTP stubs, memory FS, simulated clock), memory safety without GC, native and Wasm targets, and a strong built-in test/property-test framework.

Risks: pre-alpha API churn with frequent releases and no backward-compatibility promise; **unaudited TLS/crypto on a credential path**; Windows support experimental and macOS x64 not natively tested/released; SQLite is a reimplementation rather than official SQLite; no first-party OS scheduler integration; small/young ecosystem with no central package registry; and a full port would need to reproduce existing Rust provider edge cases, OAuth refresh, Windows `.cmd` shims, scheduler semantics and help/JSON contracts.

## Bottom line

BLOOD is real, fast-moving and unusually well supplied for this kind of CLI, and a small prototype would be credible. It is not a safe drop-in replacement for TokenTrigger today: pre-alpha churn, unaudited TLS, experimental Windows support, no native macOS x64 path, unverified SQLite behavior and missing OS-scheduler integration outweigh the size advantage. Stay on Rust for the current release line and revisit if BLOOD reaches a stable release, audits its cryptography and covers all three platforms.

## Sources

- BLOOD repository, README, skill and docs (accessed 2026-12-28): <https://github.com/anomalyco/blood>, <https://blood-lang.org/>
- Targets, Windows bootstrap, packages, FFI: `docs/targets.md`, `docs/windows-bootstrap.md`, `docs/guide/packages.md`, `docs/guide/ffi.md` in the same repository.
- HTTP/TLS, SQLite, config/TOML, JSON, process, FS, CLI: `pkg/http/README.md`, `pkg/tls/README.md`, `pkg/bsqlite/README.md`, `pkg/config/README.md`, `pkg/toml/README.md`, `std/json.blood`, `std/sys.blood`, `std/sys/process.blood`, `std/cli/spec.blood` in the same repository.
- Size reports: <https://github.com/anomalyco/blood/issues/6899>, <https://github.com/anomalyco/blood/issues/7841>, `bench/wasm/README.md`.
- Release v0.0.25: <https://github.com/anomalyco/blood/releases/tag/v0.0.25>.
