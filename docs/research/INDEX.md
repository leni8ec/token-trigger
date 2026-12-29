# Research index

Research notes record questions, evidence and findings that inform TokenTrigger's specifications. Claims here are separated into what was directly verified, what primary sources state and what community projects report. Neither note is a specification; normative behavior lives in [docs/specs](../specs/REQUIREMENTS.md).

| Note                               | Question                                                                                                                                    | Feeds                                                                                               |
| ---------------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------- | --------------------------------------------------------------------------------------------------- |
| [Provider landscape](providers.md) | How do Codex, Claude Code and other subscription tools track usage, expose it without billing, and accept a minimal trigger?                | [Provider specifications](../specs/PROVIDERS.md), [Requirements](../specs/REQUIREMENTS.md)          |
| [Prior art](prior-art.md)          | What have existing tools already proven about usage reads, warm-ups, guards and multi-account handling, and where does TokenTrigger differ? | [Domain overview](../domain/OVERVIEW.md), [Foundation plan](../initiatives/0001-foundation/PLAN.md) |
| [BLOOD language](blood.md)         | Could the new BLOOD language replace Rust for TokenTrigger, what does it cover and what sizes/risks would it bring?                       | Foundation plan (toolchain evaluation)                                                              |
| [Distribution channels](distribution.md) | How TokenTrigger ships via GitHub Releases, Scoop, `.deb`, Homebrew, crates.io and APT, what comparable CLIs do, and Snap/Flatpak/AppImage trade-offs | Release packaging automation and installation                                                       |

Research was performed on 2026-12-27, with follow-ups on 2026-12-28 (BLOOD/provider verification) and 2026-12-29 (distribution channels). External sources are cited in each note with their access date.
