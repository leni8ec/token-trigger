# Distribution channels research

Research date: 2026-12-29. Question: what is required to distribute TokenTrigger beyond raw GitHub release archives — Scoop, Homebrew, Debian/Ubuntu APT and the Rust package manager — and what should a new small CLI project do first? This note is a recommendation, not a specification.

## Current state

- GitHub Releases already publish signed-by-GitHub release assets with `SHA256SUMS` and release notes for Windows (MSVC zip), Linux (x86_64 gnu tar.gz) and macOS (aarch64 tar.gz).
- A Scoop manifest is now added at `bucket/token-trigger.json`, which makes the repository double as a Scoop bucket.
- The Linux x86_64 binary dynamically depends only on `libc`, `libm` and `libgcc_s`; SQLite and TLS are statically linked. This makes a `.deb` package simple to build with `cargo-deb` or `nfpm`.
- `token-trigger` was free on crates.io on 2026-12-29 (`GET /api/v1/crates/token-trigger` returned 404 and `cargo search` found no exact package); verify again immediately before publishing.

## Channel comparison

| Channel | Who it serves | Effort for a new project | Main requirements | Recommendation |
| --- | --- | --- | --- | --- |
| GitHub Releases | Everyone | Done | Release workflow, checksums, notes | Primary source of binaries; keep |
| Scoop bucket in this repo | Windows CLI users | Low (manifest added) | Manifest with URL/hash/checkver; bucket subdirectory | Immediate, already available |
| crates.io / `cargo install` | Rust developers on all platforms | Medium-low | Account + `cargo publish --dry-run`; permanent versions; C compiler needed on user machine | Next best low-cost channel |
| Homebrew tap (own) | macOS and Homebrew-on-Linux users | Medium | `homebrew-tap` repo with formula, test, bottle/build | Fast path for macOS/Linux package users |
| Homebrew core | Broad macOS/Linux Homebrew users | High review bar | Acceptable formula, stable source checksum, core CI on macOS/Linux, notability | Later, after project traction |
| `.deb` + Launchpad PPA / signed apt repo | Ubuntu/Debian users | Medium | Debian package metadata, GPG-signed repo/PPA | Pragmatic first APT route |
| Official Debian/Ubuntu archive | All Ubuntu/Debian users | High/long | Debian source package, sponsor/Debian Developer, archive review | Not realistic as a first step |
| winget / Chocolatey | Windows users outside Scoop | Medium | Separate manifests/moderation | Optional later |

## Scoop (Windows)

Scoop's `Find-BucketDirectory` uses a `bucket/` subdirectory when a bucket repository contains one, and `scoop bucket add <name> <git-url>` clones any Git repository. Therefore the project repository itself works as a bucket:

```powershell
scoop bucket add token-trigger https://github.com/leni8ec/token-trigger
scoop install token-trigger
```

The manifest at `bucket/token-trigger.json` uses the release archive, SHA-256, `extract_dir`, both executables (`token-trigger.exe` and `tt.exe` as `bin`), `checkver` for GitHub releases and an `autoupdate` block. Each new release must bump the manifest version/URL/hash (or let `scoop checkver -u`/CI update it). Installing directly from a raw manifest URL also works (`scoop install <manifest-url>`), but the bucket is more convenient for updates. Submitting to central `ScoopInstaller/Main` or `Extras` can follow later once the tool meets that bucket's quality criteria; a personal bucket has no such gate.

## Homebrew (macOS and Linux)

- **Own tap (recommended first):** create `leni8ec/homebrew-tap` with `Formula/token-trigger.rb`; install with `brew tap leni8ec/tap` then `brew install token-trigger`. `brew create URL --tap <tap>` generates a starting formula (the `--rust` template is available in recent Homebrew). A formula can either build from source (`depends_on "rust" => :build` and `system "cargo", "install", *std_cargo_args`) or install prebuilt binaries from GitHub release archives using `on_macos`/`on_linux` and `on_arm`/`on_intel` blocks. A `test do` block is expected. Because the crate includes a bundled SQLite C build, source builds need a C compiler and should be tested on both macOS architectures and Linux.
- **Homebrew core:** the official `homebrew/core` formula requires meeting the shared acceptance policy and [Acceptable Formulae](https://docs.brew.sh/Acceptable-Formulae) rules: supported-platform CI builds, stable immutable source URL with SHA-256, open-source license, no self-updating, test coverage and sufficient notability. New niche CLIs normally start in their own tap instead of going straight to core. A core submission is a PR against `Homebrew/homebrew-core`; once accepted, `brew install token-trigger` works without tapping.
- Homebrew also works on Linux (Homebrew on Linux), but it does not replace native Ubuntu `.deb`/APT packaging for most Linux users.

## Ubuntu / Debian APT

There is no quick path into the official `archive.ubuntu.com`/`deb.debian.org` repositories for a new third-party tool:

1. **Official Ubuntu/Debian archive:** requires a Debian source package (`debian/control`, `rules`, `changelog`, `copyright`, tests, lintian clean, reproducibility), a Debian Developer sponsor or upload rights, and archive team review; Ubuntu syncs/imports from Debian. This is a long-term maintenance commitment and is not appropriate for the first releases.
2. **Launchpad PPA (recommended if Ubuntu APT distribution is wanted soon):** create a PPA on Launchpad, build and upload source packages with `dput` (signed with a GPG key); users add the PPA with `add-apt-repository` and install via `apt`. It is personal to the project owner and avoids official archive review.
3. **Self-hosted signed APT repository on GitHub Pages:** build `.deb` with `cargo-deb` or `nfpm`, publish `Packages`/`Release`/`InRelease` (GPG-signed) under a static HTTPS site, document the repository line and signing key. More setup than a PPA, but no Launchpad account dependency and works with GitHub Pages.
4. **Direct `.deb` asset:** at minimum build a `.deb` per release (`cargo deb` writes under Cargo's target directory, e.g. `build/debian/token-trigger_<version>-1_amd64.deb` with this repo's `.cargo/config.toml`; `cargo-deb` still uses the logical `target/release/` source prefix in its metadata) and attach it to GitHub Releases; users install with `sudo dpkg -i`/`apt install ./file.deb`. Add `[package.metadata.deb]` metadata and include both binaries (`token-trigger` and `tt`) if desired.

Snap/Flatpak/AppImage are optional alternatives for desktop Linux; they add store accounts and sandboxing/signing work and do not solve `apt-get` expectations.

## Rust / crates.io

`cargo publish` is the native Rust distribution channel: users run `cargo install token-trigger` (or `cargo install --locked token-trigger`), which builds the crate from source. Publishing requires a crates.io account, verified email and API token, plus final package metadata: `license`, `description`, `repository`, `homepage`, `readme` (now present); run `cargo publish --dry-run` first and then `cargo publish`. Publishing a version is effectively permanent: versions cannot be overwritten or deleted (only yanked). Because the project bundles SQLite through `rusqlite` (`bundled`), users need a C compiler and linker (MSVC/Build Tools or MinGW on Windows, Xcode CLT on macOS, gcc on Linux). `cargo-binstall` can optionally consume prebuilt GitHub release artifacts for `cargo binstall token-trigger`, but plain `cargo install` always builds from source.

Recommended timing: after a stable API/release and explicit owner approval; add `cargo publish --dry-run` to a pre-release checklist. Check the crate name and make sure release notes/tag match `Cargo.toml` version before publishing.

## Recommended order for TokenTrigger

1. **Keep GitHub Releases + checksums** as the canonical binaries for all platforms.
2. **Scoop manifest/bucket** — done in `bucket/token-trigger.json`; update it with each release.
3. **crates.io** — low implementation cost, high developer reach; source builds only; requires owner decision to publish.
4. **Homebrew tap** (`leni8ec/homebrew-tap`) — then a `homebrew/core` PR only once the project meets notability/CI criteria.
5. **Ubuntu/Debian `.deb` + Launchpad PPA or signed GitHub Pages APT repo** — do not aim for official Ubuntu archive membership yet.
6. **Optional later:** Scoop central bucket, winget/Chocolatey manifests, Snap/Flatpak/AppImage.

For a new CLI, the common practice is GitHub Releases first, then one low-friction package channel per ecosystem (Scoop on Windows, Homebrew tap on macOS/Linux, crates.io for Rust, Launchpad PPA or a self-hosted signed APT repo for Ubuntu), and only then submit to centralized official repositories when adoption justifies the maintenance and review cost.

## Sources (accessed 2026-12-29)

- Scoop source (`Find-BucketDirectory`, `add_bucket`): <https://github.com/ScoopInstaller/Scoop/blob/master/lib/buckets.ps1> and a current manifest schema example <https://github.com/ScoopInstaller/Main/blob/master/bucket/ripgrep.json>; local Scoop `scoop help install` shows raw manifest URL installs.
- Homebrew: [Taps](https://docs.brew.sh/Taps), [Adding Software to Homebrew](https://docs.brew.sh/Adding-Software-to-Homebrew), [Acceptable Formulae](https://docs.brew.sh/Acceptable-Formulae), [Formula Cookbook](https://docs.brew.sh/Formula-Cookbook).
- Ubuntu packaging guide: <https://packaging.ubuntu.com/html/packaging-new-software.html>; Launchpad PPA documentation: <https://help.launchpad.net/Packaging/PPA>.
- Cargo Book: [Publishing on crates.io](https://doc.rust-lang.org/cargo/reference/publishing.html).
- `cargo-deb` README: <https://github.com/kornelski/cargo-deb> (binary metadata, assets, target/release prefix semantics, `.deb` output path).
- Repository checks: `GET https://crates.io/api/v1/crates/token-trigger` returned 404 on 2026-12-29; local `ldd` on the Linux release binary showed only `libc`, `libm`, `libgcc_s`, `linux-vdso` and the dynamic loader.
