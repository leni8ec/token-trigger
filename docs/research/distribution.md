# Distribution channels research

Research date: 2026-12-29. Question: how should TokenTrigger ship beyond raw GitHub release archives — which channels to automate in the release pipeline, how comparable tools distribute, whether a self-hosted APT repository is worth it, and where Snap/Flatpak/AppImage fit. This note is a recommendation, not a specification.

## Current state and automated pipeline

- GitHub Releases are the canonical source of binaries. The tag-driven workflow `.github/workflows/release.yml` builds Windows (MSVC zip), Linux (x86_64 gnu tar.gz) and macOS (aarch64 tar.gz) archives under Cargo's standard `target/release` (or `target/<triple>/release`) directory; every archive contains `token-trigger`, `tt`, README, LICENSE and release notes.
- The release workflow is configured to build a Debian package on Ubuntu with `scripts/build-deb.sh` (`token-trigger_<version>-1_amd64.deb`) and attach it to the GitHub release alongside the archives and `SHA256SUMS`. This step was added after v0.1.1, has only been tested locally with a synthetic package, and has not yet run on a tagged release; v0.1.1 release assets do not include a `.deb`.
- After publishing the GitHub release, the same workflow computes the Windows zip SHA-256 and updates `bucket/token-trigger.json` via `scripts/update_scoop_manifest.py` (version, URL, hash, `extract_dir`), then commits the manifest to `main`. No manual manifest edit is needed for a release.
- `publish-crates` supports two automatic auth modes: the `CARGO_REGISTRY_TOKEN` repository secret (configured in GitHub on 2026-12-29; needed for the very first publish of a new crate), or crates.io Trusted Publishing through GitHub OIDC (`id-token: write` plus `rust-lang/crates-io-auth-action@v1`) once the crate exists and a trusted publisher is configured on crates.io. With neither configured, the job logs a notice and skips; see the crates.io section below. Reminder after the first release: configure Trusted Publishing and delete the `CARGO_REGISTRY_TOKEN` secret.
- Homebrew is **not** automated through a personal tap in this stage; the owner plans a personal tap later once several tools exist. The current supported path is a source-build formula submitted to official `homebrew/core` once the package meets its acceptance policy (notability thresholds, 30-day repository age, source build and livecheck); steps and the future tap PR flow are in the Homebrew section below.
- Launchpad PPA publication is not enabled yet: it needs a Launchpad account, a GPG signing key and a Debian source package (`debian/`). The `.deb` asset and signing-key setup should be settled before adding a `dput` upload step; see the APT section below.
- The Linux x86_64 binary dynamically depends only on `libc`, `libm` and `libgcc_s`; SQLite and TLS are statically linked, which makes a `.deb` straightforward.
- `token-trigger` was free on crates.io on 2026-12-29 (`GET /api/v1/crates/token-trigger` returned 404 and `cargo search` found no exact package); verify again immediately before the first publish.

Required repository secrets/configuration:

| Channel | Requirement |
| --- | --- |
| crates.io, first publish | `CARGO_REGISTRY_TOKEN` repository secret (scopes `publish-new`, `publish-update`), created on crates.io and added directly in GitHub Actions settings |
| crates.io, later releases | crates.io Trusted Publishing for `leni8ec/token-trigger`, workflow `release.yml`; no long-lived secret |
| Scoop | None beyond the workflow's `GITHUB_TOKEN` (the manifest is committed to this repository) |
| `.deb` asset | None; built on the Ubuntu release runner |
| Homebrew core | No repository secret; manual formula PR and review once eligible |

## How comparable tools ship

Popular small CLIs typically ship several channels in parallel instead of relying on one package manager:

- **uv** (Rust/Python launcher): standalone curl/PowerShell installers, PyPI, Homebrew, MacPorts, WinGet, Scoop, Docker, GitHub Releases and Cargo, presented as an explicit installation-method matrix.
- **ripgrep** (Rust CLI): precompiled GitHub release archives for Windows/macOS/Linux, Homebrew/cask/core, MacPorts, Chocolatey, Scoop, WinGet, distro repositories and crates.io.
- **Starship** (Rust CLI): install script, crates.io, Homebrew, Scoop, WinGet and many system package managers.
- **GitHub CLI (`gh`)**: precompiled binaries and an official signed APT repository (`https://cli.github.com/packages` with a keyring under `/etc/apt/keyrings`) plus an RPM repository, Homebrew, and community packages. Its Linux install guide explicitly discourages Snap; it also separates official channels from community ones.

The common pattern is: GitHub Releases or a one-line installer first; package-manager manifests for the user's ecosystem next (Scoop on Windows, Homebrew on macOS/Linux, crates.io for Rust developers); native distribution packages (`.deb`, PPA/APT) when Linux apt users are worth the extra maintenance; centralized official repositories only after adoption. TokenTrigger's pipeline follows the same order for its supported channels.

## Channel comparison

| Channel | Who it serves | Effort for a new project | Main requirements | Recommendation |
| --- | --- | --- | --- | --- |
| GitHub Releases | Everyone | Done | Release workflow, checksums, notes | Primary source of binaries; keep |
| Scoop bucket in this repo | Windows CLI users | Low (manifest + automated update) | Manifest with URL/hash/checkver | Immediate, already automated |
| crates.io / `cargo install` | Rust developers on all platforms | Medium-low | Account; token for first publish, then Trusted Publishing; permanent versions; C compiler needed on user machine | Next best low-cost channel; automated |
| Homebrew tap (own) | macOS arm64 and Homebrew-on-Linux x86_64 users | Medium | `homebrew-tap` repo + token; formula with test | Deferred until multiple tools exist; future PR flow planned |
| Homebrew core | Broad macOS/Linux Homebrew users | High review bar | Source-build formula, livecheck, core CI, notability (75 stars or 30 forks/watchers; 225/90 for self-submission), 30-day repo age | Only path for Homebrew; submit once eligible |
| `.deb` asset | Debian/Ubuntu users who download a file | Low (script implemented) | Package metadata; `dpkg-deb` on Ubuntu runner | Configured for future releases; not yet tag-verified and absent from v0.1.1 |
| Launchpad PPA | Ubuntu `apt` users | Medium | Launchpad account, GPG key, Debian source package, `dput` | Pragmatic first APT route; add after account/key setup |
| Self-hosted signed APT repo | Debian + Ubuntu users needing custom repo | Medium-high | Signing key management, repo metadata, HTTPS hosting, CI re-signing | Not worth it yet; see below |
| Official Debian/Ubuntu archive | All Ubuntu/Debian users | High/long | Debian source package, sponsor/upload rights, archive review | Not realistic as a first step |
| winget / Chocolatey | Windows users outside Scoop | Medium | Separate manifests/moderation | Optional later |
| Snap / Flatpak / AppImage | Desktop Linux users | High / poor policy fit | Store accounts, confinement/sandbox or self-managed updates | Not a fit for this CLI; see below |

## Scoop (Windows)

Scoop's `Find-BucketDirectory` uses a `bucket/` subdirectory when a bucket repository contains one, and `scoop bucket add <name> <git-url>` clones any Git repository. Therefore the project repository itself works as a bucket:

```powershell
scoop bucket add token-trigger https://github.com/leni8ec/token-trigger
scoop install token-trigger
```

The manifest at `bucket/token-trigger.json` uses the Windows release archive, SHA-256, `extract_dir`, both executables (`token-trigger.exe` and `tt.exe` as `bin`), `checkver` for GitHub releases and an `autoupdate` block. Each release updates the manifest automatically in CI. Installing directly from a raw manifest URL also works (`scoop install <manifest-url>`), but the bucket is more convenient for updates. Submitting to central `ScoopInstaller/Main` or `Extras` can follow later once the tool meets that bucket's quality criteria; a personal bucket has no such gate.

## Homebrew (macOS and Linux)

The owner will not maintain a personal `homebrew-tap` repository yet; it is planned later when several tools exist. For now official `homebrew/core` is the Homebrew target, and it is a reviewed source-build formula, not a prebuilt-binary manifest.

Current blockers for `token-trigger`:
- [Package Acceptance Policy](https://docs.brew.sh/Package-Acceptance-Policy): a new package must have public interest beyond its author. For a GitHub project the normal thresholds are at least **30 forks, 30 watchers or 75 stars**; a **self-submission by the repository owner** (or a commit author whose email is at the project homepage) requires at least **90 forks, 90 watchers or 225 stars**. A code repository less than 30 days old is normally not eligible. Maintainers have discretion, but meeting the thresholds is the realistic path.
- [Acceptable Formulae](https://docs.brew.sh/Acceptable-Formulae) requires building from source on the current `homebrew/core` macOS/Linux CI matrix (platform-specific prebuilt binaries belong in a cask), an immutable versioned source URL with SHA-256, a Debian-free-software-compatible license (MIT qualifies), no self-updating, a working livecheck and a meaningful test.
- `token-trigger` is a Rust CLI with both `token-trigger` and `tt` binaries; the formula builds with `depends_on "rust" => :build` and `system "cargo", "install", *std_cargo_args`. Bundled SQLite comes through `rusqlite`; maintainers may ask about the vendored-dependency exception during review.

Steps when the project is eligible ([Adding Software to Homebrew](https://docs.brew.sh/Adding-Software-to-Homebrew), [Formula Cookbook](https://docs.brew.sh/Formula-Cookbook)):
1. Search open/closed PRs in `Homebrew/homebrew-core` for `token-trigger`; install Homebrew and fork/tap `homebrew/core` with `HOMEBREW_NO_INSTALL_FROM_API=1`.
2. Create a formula from the immutable source archive: `brew create --rust https://github.com/leni8ec/token-trigger/archive/refs/tags/vX.Y.Z.tar.gz --tap homebrew/core` (or `brew create --tap homebrew/core URL` and choose the Rust template). Fill `desc`, `homepage`, `url`, `sha256`, `license "MIT"`, `depends_on "rust" => :build`, `def install; system "cargo", "install", *std_cargo_args; end`, a `livecheck` block for release tags, and a `test` asserting `tt --version` mentions `token-trigger`.
3. Validate locally: `HOMEBREW_NO_INSTALL_FROM_API=1 brew install --build-from-source token-trigger`, `brew test token-trigger`, `brew audit --strict --new --online token-trigger`, `brew style --fix --formula token-trigger`, then `brew lgtm --online` from the contribution checkout.
4. Open a PR against `Homebrew/homebrew-core` following its template and AI-disclosure instructions; respond to review.
5. Future updates are PRs (`brew bump-formula-pr`) or BrewTestBot/livecheck bumps; the release workflow here does not push to `homebrew/core`. Homebrew's own review and merge replace any "own tap" automation.

Future personal tap (owner plan once several tools exist; not implemented now): the release workflow can open a pull request against the owner's `homebrew-tap` using a fine-grained PAT/secret, instead of pushing directly. If the PR must be authored by the owner's account, GitHub does not count self-approval for required reviews; auto-merge can still work when the tap's ruleset requires status checks but zero human approvals (or an owner/admin bypass applies), with a tap-side workflow enabling `gh pr merge --auto` for `leni8ec`'s PRs, or with a bot as PR author plus owner review. A ruleset with a required human approval cannot auto-merge an owner-authored PR.

Homebrew on Linux exists, but it does not replace native Ubuntu `.deb`/APT packaging for most Linux users.

## Ubuntu / Debian APT

There is no quick path into the official `archive.ubuntu.com`/`deb.debian.org` repositories for a new third-party tool:

1. **Official Ubuntu/Debian archive:** requires a Debian source package (`debian/control`, `rules`, `changelog`, `copyright`, tests, lintian clean, reproducibility), a Debian Developer sponsor or upload rights, and archive team review; Ubuntu syncs/imports from Debian. Long-term maintenance commitment, not appropriate for first releases.
2. **Launchpad PPA:** create a PPA on Launchpad, build and upload source packages with `dput` signed by a GPG key; users add it with `add-apt-repository` and install via `apt`. PPA is personal to the owner, supports Ubuntu releases, and avoids Debian archive review; Launchpad builds binaries per Ubuntu series. Still requires maintaining `debian/` metadata and uploading each release (this can be added to CI later once the account, PPA name and GPG key are known).
3. **Self-hosted signed APT repository:** build `.deb` with `cargo-deb`, `nfpm` or the existing script, generate `Packages`/`Release`/`InRelease` signed with a project GPG key, host under HTTPS (for example GitHub Pages), document the repository line and signing key. It supports Debian and multiple Ubuntu versions and architectures and gives full control, but adds key management, repo signing on every release, metadata correctness, hosting/bandwidth limits and a security-sensitive failure surface.
4. **Direct `.deb` asset:** future tagged releases will include `token-trigger_<version>-1_amd64.deb` (v0.1.1 predates this step and the workflow step has not yet run on a tag); users install with `sudo apt install ./token-trigger_<version>-1_amd64.deb`. This needs no repository infrastructure.

**Is a self-hosted signed APT repo worth it?** Not yet. The project is a single small CLI with one Ubuntu-relevant binary; PPA gives Ubuntu apt users automatic updates without running repository infrastructure, and the GitHub release `.deb` serves everyone else. A self-hosted repo becomes justified when TokenTrigger needs Debian coverage as well, multiple Ubuntu series/architectures in one repo, or independence from Launchpad's limits and review; large projects such as GitHub CLI and Tailscale run their own signed apt repositories because they ship multiple packages/architectures and want control of the distribution channel, which is a different scale of maintenance. Prefer direct `.deb` now, add PPA when Launchpad/GPG setup is approved, and revisit self-hosting only if those constraints appear. If self-hosted later, sign with a dedicated offline-capable key and publish metadata from CI, never with a long-lived personal key in the repository.

## Snap, Flatpak and AppImage trade-offs

- **Snap (Snap Store):** `snapcraft` packages an app with an update mechanism and store distribution. Strictly confined snaps need interfaces for home directories, network, spawning external CLIs and managing host timers; classic confinement is required for broad host access and goes through manual store review/approval. Publishing is automated with store credentials, but the sandbox mismatches TokenTrigger's job (reading provider auth folders, spawning `codex`/`claude`/`opencode`, registering Task Scheduler/launchd/systemd tasks). The GitHub CLI install guide explicitly discourages installing `gh` via Snap due to runtime issues. Not recommended.
- **Flatpak / Flathub:** Flathub is a curated store for sandboxed graphical desktop applications; its inclusion requirements state that console software is not accepted (with narrow exceptions for Flatpak/Flathub tooling), and development tools/terminals/IDEs with broad host access are generally not well suited to the sandbox. A CLI that reads host credentials and spawns host CLIs would need `--filesystem=host`/`--talk-name` holes or `flatpak-spawn --host`, undermining the sandbox and likely failing review. Not a fit.
- **AppImage:** a single self-contained executable for many glibc Linux distros with no store moderation or packaging review. It still depends on host FUSE/glibc; updates require built-in update code (AppImageUpdate/electron-updater style) or manual replacement; it does not integrate with `apt` or provide repository metadata; desktop integration is optional. Low policy friction, but higher maintenance than the existing Linux tarball and `.deb` for little benefit; optional later, not a priority.

Snap/Flatpak/AppImage are desktop-user alternatives and do not replace `apt` expectations. For TokenTrigger, the Linux release tarball plus `.deb`/PPA covers the actual CLI users with less sandbox and store-maintenance cost.

## Rust / crates.io

`cargo publish` is the native Rust distribution channel: users run `cargo install token-trigger` (or `cargo install --locked token-trigger`), building the crate from source. Publishing requires a crates.io account, verified email and package metadata (`license`, `description`, `repository`, `readme`, present in `Cargo.toml`). Publishing a version is effectively permanent: versions cannot be overwritten or deleted (only yanked). Because the project bundles SQLite through `rusqlite` (`bundled`), users need a C compiler and linker (MSVC/Build Tools or MinGW on Windows, Xcode CLT on macOS, gcc on Linux). `cargo-binstall` can optionally consume prebuilt GitHub release artifacts; plain `cargo install` always builds from source.

Authentication:
- **First publish:** crates.io requires an API token for a crate that does not exist yet. The owner creates a scoped token at crates.io → Account Settings → API Tokens with `publish-new` and `publish-update`, then stores it as the GitHub repository secret `CARGO_REGISTRY_TOKEN` (Settings → Secrets and variables → Actions → New repository secret, or locally `gh secret set CARGO_REGISTRY_TOKEN --repo leni8ec/token-trigger`). GitHub secrets are encrypted, cannot be read back, are masked in logs, and are not part of the public Git repository; never put a token in repository Variables, workflow files, issues or chat. The release workflow passes it only to `cargo publish --locked`.
- **Later releases:** configure crates.io Trusted Publishing for the existing crate (crate Settings → Trusted Publishing → GitHub: owner `leni8ec`, repository `token-trigger`, workflow `release.yml`, environment optional). The workflow requests a short-lived OIDC token with `id-token: write` and `rust-lang/crates-io-auth-action@v1`; no long-lived API token is needed once configured. The `CARGO_REGISTRY_TOKEN` secret can then be deleted.

Recommended timing: owner approves the next release and adds the token (or runs the first `cargo publish --locked` locally with a one-time token), then switches to Trusted Publishing. Verify the crate name and that release tag/version match `Cargo.toml`.

crates.io REST API change (announced 2026-12-18, effective 2027-02-01): `GET /api/v1/crates/{name}` stops returning `versions`, `keywords` and `categories` by default (`?include=versions`/`?include=full` become 400; `?include=keywords,categories` still works); `GET /api/v1/crates/{name}/versions` is always paginated (10 per page by default, max 100, follow `meta.next_page`, 1 request/second); for all versions use the sparse index (`https://index.crates.io/<path>`), which has no such rate limit. `cargo` itself is unaffected. TokenTrigger's code and release workflow do not call these REST endpoints; any future script that inspects crate versions must follow the new rules.

## Recommended order for TokenTrigger

1. **GitHub Releases + checksums + `.deb`** - canonical binaries; `.deb` configured automatically for future tags (not yet tag-verified).
2. **Scoop manifest/bucket** — automated version/URL/hash update in the release workflow.
3. **crates.io** — low implementation cost, high developer reach; first publish with owner-created GitHub secret, then automatic with Trusted Publishing OIDC.
4. **Homebrew core** — no own tap; submit a source-build formula once the project meets the 30-day and notability thresholds, then maintain via PRs/`brew bump-formula-pr`.
5. **Launchpad PPA** — add once Launchpad/GPG setup is approved; automates Ubuntu apt updates; direct `.deb` remains the no-setup path.
6. **Optional later:** self-hosted signed APT repo only if Debian/multi-distro needs appear; central Scoop bucket, winget/Chocolatey, AppImage.
7. **Not recommended:** Snap or Flatpak due to confinement/console-policy mismatch.

## What small, new repositories actually do

Tools with a handful of stars do not start in central repositories. They normally use GitHub Releases (archives + copy-paste install commands), a package-registry publish when the ecosystem makes it cheap (crates.io for Rust, PyPI/npm for Python/JS), an install script (`curl ... | sh` or PowerShell), and optionally a personal Scoop bucket or Homebrew tap. Many Rust projects use `cargo-dist`/`dist` to generate GitHub release installers, `cargo-binstall` metadata and Homebrew tap automation; official `homebrew/core`, Debian/Ubuntu archives, Flathub and Snap Store require notability, sponsorship or store review that a new 1–10-star repository usually does not have. TokenTrigger's realistic small-project stack is therefore: GitHub Releases, the in-repo Scoop bucket, direct `.deb`, crates.io, and an install script if desired; Homebrew core and PPA wait for eligibility/setup.

## Sources (accessed 2026-12-29)

- uv installation methods: <https://docs.astral.sh/uv/getting-started/installation/> (repository docs source `docs/getting-started/installation.md`).
- ripgrep installation list: <https://github.com/BurntSushi/ripgrep#installation>.
- Starship installation: <https://starship.rs/guide/#%F0%9F%9A%80-installation>.
- GitHub CLI Linux install, official signed APT repository and discouraged Snap section: <https://github.com/cli/cli/blob/trunk/docs/install_linux.md>.
- Scoop bucket discovery (`Find-BucketDirectory`, `add_bucket`): <https://github.com/ScoopInstaller/Scoop/blob/master/lib/buckets.ps1> and current manifest example <https://github.com/ScoopInstaller/Main/blob/master/bucket/ripgrep.json>.
- Ubuntu packaging guide: <https://packaging.ubuntu.com/html/packaging-new-software.html>; Launchpad PPA documentation: <https://help.launchpad.net/Packaging/PPA>.
- Cargo Book: [Publishing on crates.io](https://doc.rust-lang.org/cargo/reference/publishing.html); crates.io [Trusted Publishing](https://crates.io/docs/trusted-publishing), `rust-lang/crates-io-auth-action@v1`, and [API changes for crate versions](https://blog.rust-lang.org/2026/12/18/crates-io-api-crate-versions/) (effective 2027-02-01).
- Homebrew: [Taps](https://docs.brew.sh/Taps), [Adding Software to Homebrew](https://docs.brew.sh/Adding-Software-to-Homebrew), [Package Acceptance Policy](https://docs.brew.sh/Package-Acceptance-Policy), [Acceptable Formulae](https://docs.brew.sh/Acceptable-Formulae), [Formula Cookbook](https://docs.brew.sh/Formula-Cookbook).
- Small-project Rust release tooling: `cargo-dist` (<https://github.com/axodotdev/cargo-dist>) and `cargo-binstall` (<https://github.com/cargo-bins/cargo-binstall>).
- `cargo-deb` README: <https://github.com/kornelski/cargo-deb>; `nfpm`: <https://github.com/goreleaser/nfpm>.
- Flathub: [Submission](https://docs.flathub.org/docs/for-app-authors/submission), [Requirements](https://docs.flathub.org/docs/for-app-authors/requirements) (console software excluded; sandboxed graphical app focus).
- Snap: [Channels](https://documentation.ubuntu.com/snapcraft/stable/reference/channels/), [Classic confinement](https://snapcraft.io/docs/explanation/security/classic-confinement/), [Classic confinement guidelines](https://snapcraft.io/docs/reference/administration/reviewing-classic-confinement-snaps/).
- AppImage: [Advantages](https://docs.appimage.org/introduction/advantages.html).
- Local checks on 2026-12-29: `GET https://crates.io/api/v1/crates/token-trigger` returned 404; local `ldd` on the Linux release binary showed only `libc`, `libm`, `libgcc_s`, `linux-vdso` and the dynamic loader; pipeline scripts tested with a sample Scoop manifest and a synthetic `.deb` root.
