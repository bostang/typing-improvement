# CI/CD and security checks

GitHub Actions builds, tests and scans every push and pull request, and publishes a release when you push a version tag. The workflows are in [`.github/workflows/`](../.github/workflows). None of them need secrets: the tests use local fake Claude and Gemini servers, so no API key ever goes into GitHub.

```
push or pull request
 ├─ CI ─────────── Format (rustfmt)
 │                 Lint (clippy: server and core, plus the web app for wasm32)
 │                 Tests + coverage (unit + HTTP API tests; fails below 75% of lines)
 │                 Lint workflows + scripts (actionlint, shellcheck)
 │                 Build web app (Trunk, release) ──┐
 │                 Build server (release) ──────────┴──▶ Smoke test (release build)
 ├─ Security ───── Dependencies (cargo-deny: RustSec advisories, licenses, sources)
 │  (and Mondays)  SAST (Semgrep)
 │                 Secrets (gitleaks, whole git history)
 │                 Workflow security (zizmor)
 └─ CodeQL ─────── Analyze (rust), Analyze (actions)
    (and Wednesdays)

tag v1.2.3 ─▶ Release: check version ─▶ CI + Security + SBOM ─▶ bundle, SHA256SUMS,
                                                                provenance attestation,
                                                                GitHub release
```

## What each workflow does

| Workflow | Runs on | Fails when |
|---|---|---|
| [`ci.yml`](../.github/workflows/ci.yml) | every push to `main`/`master`, every pull request, manually | code isn't `rustfmt`-formatted; clippy warns (`-D warnings`); a test fails; line coverage of `typing-core` + `typing-server` drops below 75%; actionlint or shellcheck finds a problem; a build fails; the smoke test fails |
| [`security.yml`](../.github/workflows/security.yml) | the same, plus Mondays 03:23 UTC | a dependency has a RustSec advisory (vulnerable, unmaintained, unsound or yanked), a license outside [`deny.toml`](../deny.toml)'s list, or a source other than crates.io; Semgrep reports anything; gitleaks finds a secret in any commit; zizmor finds a workflow security problem |
| [`codeql.yml`](../.github/workflows/codeql.yml) | the same, plus Wednesdays 04:41 UTC | the analysis itself breaks. Findings appear under **Security → Code scanning**, and a pull request that adds a high or critical one gets a failing **CodeQL** check |
| [`release.yml`](../.github/workflows/release.yml) | pushing a tag like `v0.2.0` | the tag doesn't match the crate versions, or anything in CI or Security fails; then nothing is published |
| [`dependabot.yml`](../.github/dependabot.yml) | Mondays | — (opens pull requests that update Cargo dependencies and the pinned actions) |

Details worth knowing:

- **Tests + coverage** runs `cargo llvm-cov` over the unit tests of both crates and the end-to-end API tests in `crates/server/tests/api.rs`. The run's summary page shows coverage per file, and `lcov.info` is kept as an artifact. To change the gate, edit `COVERAGE_MIN_LINES` in `ci.yml`. The web app's own code (`src/`) runs only in the browser, so it isn't in the figure.
- **Smoke test** runs [`scripts/smoke-test.sh`](../scripts/smoke-test.sh) against the two release builds. It starts the server on a throwaway database and checks the page and every file it loads, the Content Security Policy and other security headers, sign-in (wrong and right password, cookie flags), that cross-site requests are refused, and that signing out ends the session on the server.
- **cargo-deny** reads [`deny.toml`](../deny.toml). One advisory is accepted there with its reason: `paste` (RUSTSEC-2024-0436) is unmaintained, but it is a compile-time macro that Leptos uses and no upgrade exists.
- **Semgrep** uses the `p/rust`, `p/security-audit`, `p/secrets` and `p/github-actions` rule packs, with metrics off. The SARIF report is kept as an artifact.
- **CodeQL** runs the `security-extended` queries for Rust and for the workflow files.
- **The weekly runs** matter even when you aren't changing code: a new advisory against a dependency you already ship turns the Monday run red.

## Setting up the GitHub repository (once)

1. **Create an empty repository** on GitHub, without a README, license or `.gitignore` (the project has its own). Public or private both work; see [Private repositories](#private-repositories) for the differences.
2. **Format the code once**, so the first CI run is green, and check that nothing secret is about to be committed:

   ```bash
   cargo fmt --all
   ```

   ```bash
   git status --short --ignored
   ```

   `.env` and `data/` must show as ignored (`!!`), never as `??`.
3. **Commit and push.** The workflows run on `main` and on `master`; `main` is GitHub's default, so renaming is a good idea:

   ```bash
   git add -A && git commit -m "Initial commit"
   ```

   ```bash
   git branch -M main
   ```

   ```bash
   git remote add origin git@github.com:YOUR-USER/typing-improvement.git
   ```

   ```bash
   git push -u origin main
   ```

4. **Turn on the free security features** under **Settings → Advanced Security** (called "Code security" on some plans):
   - **Dependabot alerts** and **Dependabot security updates**.
   - **Secret scanning** and **Push protection**, which refuses a push that contains a recognised API key (Anthropic and Google keys included). Free on public repositories.
   - **Private vulnerability reporting** (public repositories).
   - Leave **CodeQL → Default setup** off: `codeql.yml` is the "advanced setup", and the two can't both run.
5. **Protect `main`** under **Settings → Rules → Rulesets → New branch ruleset**: target the default branch, block force pushes and deletion, and add **Require status checks to pass** with the checks below. A check can only be picked after it has run once, so do this after the first push.

   `Format (rustfmt)`, `Lint (clippy)`, `Tests + coverage`, `Lint workflows + scripts`, `Build web app (wasm, release)`, `Build server (release)`, `Smoke test (release build)`, `Dependencies (cargo-deny)`, `SAST (Semgrep)`, `Secrets (gitleaks)`, `Workflow security (zizmor)`, and on a public repository `Analyze (rust)` and `Analyze (actions)`.

   Working alone, you can still push straight to `main`; with **Require a pull request before merging** on, every change goes through a pull request and its checks first.
6. **Protect release tags** with a tag ruleset for `v*` that only you can create, update or delete, so nobody else can publish a release.

## Running the checks on your computer

The quick ones (formatting, clippy for the server and the web app, the tests, and cargo-deny if it's installed):

```bash
scripts/ci-local.sh
```

`scripts/ci-local.sh --fix` formats the code instead of only checking it. To run the smoke test, build both halves first:

```bash
cargo build --release -p typing-server && trunk build --release
```

```bash
scripts/smoke-test.sh
```

It uses `target/release/typing-server` and `dist/`, a temporary database and port 18080 (`SMOKE_PORT` changes it). It never reads your `.env` or `data/`.

The other tools are optional to install locally:

| Tool | Install | Run |
|---|---|---|
| cargo-deny | `cargo install cargo-deny --locked` | `cargo deny check` |
| cargo-llvm-cov | `cargo install cargo-llvm-cov --locked` and `rustup component add llvm-tools-preview` | `cargo llvm-cov -p typing-core -p typing-server --open` |
| zizmor | `pipx install zizmor` | `zizmor .` |
| actionlint | [releases page](https://github.com/rhysd/actionlint/releases) | `actionlint` |
| gitleaks | [releases page](https://github.com/gitleaks/gitleaks/releases) | `gitleaks git --redact .` |
| Semgrep | `pipx install semgrep` | `semgrep scan --metrics=off --config p/rust --config p/security-audit .` |

## Releasing (CD)

1. Pick the version, for example `0.2.0`, and set `version = "0.2.0"` in all three `Cargo.toml` files: the root one, `crates/core/Cargo.toml` and `crates/server/Cargo.toml`.
2. Run `cargo check` so `Cargo.lock` picks up the new versions, then commit and push to `main` and wait for CI to pass.
3. Tag that commit and push the tag:

   ```bash
   git tag v0.2.0
   ```

   ```bash
   git push origin v0.2.0
   ```

The **Release** workflow checks that the tag matches the crate versions, runs CI and Security again on the tagged commit (release builds don't use the build cache), creates the SBOMs, and publishes a GitHub release with generated notes. A tag with a suffix, such as `v0.2.0-rc.1`, becomes a pre-release. The release contains:

| File | Contents |
|---|---|
| `typing-coach-0.2.0-x86_64-linux.tar.gz` | `typing-server`, the built web app in `dist/`, `.env.example`, `README.md` and `docs/`: the exact files CI built and smoke-tested in that run |
| `typing-server-0.2.0.cdx.json`, `typing-coach-web-0.2.0.cdx.json` | Software bills of materials (CycloneDX) for the server and the web app |
| `SHA256SUMS` | Checksums of the files above |

The server is built on Ubuntu 24.04 for x86_64 Linux, so use a distribution at least that recent (glibc 2.39 or newer: Ubuntu 24.04, Debian 13, Fedora 40 or later). To use a release:

```bash
sha256sum --check --ignore-missing SHA256SUMS
```

```bash
gh attestation verify typing-coach-0.2.0-x86_64-linux.tar.gz --repo YOUR-USER/typing-improvement
```

```bash
tar -xzf typing-coach-0.2.0-x86_64-linux.tar.gz && cd typing-coach-0.2.0-x86_64-linux
```

Then put your API key in `.env` (copy `.env.example`, `chmod 600 .env`), create an account with `./typing-server user add yourname`, and start it with `./typing-server serve`. The server looks for `.env`, `dist/` and `data/` in the folder you start it from. The attestation check works for releases of public repositories (see below).

## When a check fails

| Check | What to do |
|---|---|
| Format | `cargo fmt --all`, commit. |
| Clippy | Fix the warning. If clippy is wrong, allow that lint on the item with `#[allow(clippy::…)]` and a comment saying why. A new Rust release can add lints, so this can fail without a code change. |
| Tests + coverage | A failing test prints its name and assertion. If coverage dropped below the gate, add tests for the new code; lower `COVERAGE_MIN_LINES` only on purpose. |
| Smoke test | Each `FAIL` line names the check; the server's log is printed below them. |
| cargo-deny: advisory | `cargo update -p <crate>` usually pulls in the fixed version. If no fix exists and the problem doesn't affect this app, add the ID to `ignore` in `deny.toml` with the reason and a date to look again. |
| cargo-deny: license | Check the new crate's license. If it's acceptable for how you share the app, add it to `allow` in `deny.toml`. |
| gitleaks | **If it's a real key, treat it as leaked**: revoke it in the Claude Console or Google AI Studio, create a new one and put it in `.env`. Removing it from the git history (for example with `git filter-repo`) is a second step and doesn't make the old key safe. For a false positive, add its fingerprint (printed in the log) to a `.gitleaksignore` file. |
| Semgrep | Fix it, or add `// nosemgrep: <rule-id>` on the line with a comment saying why it's safe. |
| zizmor | Fix it (`zizmor --fix` can fix some findings), or add `# zizmor: ignore[<audit>]` to the line with a reason, as `release.yml` does for its two `uses: ./…` lines. |
| CodeQL | Open the alert under **Security → Code scanning**. Fix it, or dismiss it there with a reason. |
| Release: version check | The tag and the three `Cargo.toml` versions differ, or `Cargo.lock` wasn't updated. Delete the tag (`git push --delete origin v0.2.0` and `git tag -d v0.2.0`), fix the versions, and tag again. |

## Private repositories

Everything works in a private repository except two features GitHub doesn't offer there for free:

- **CodeQL** needs GitHub Code Security (Advanced Security). `codeql.yml` skips itself in a private repository; if you have Code Security, set the repository variable `CODE_SCANNING` to `true` (**Settings → Secrets and variables → Actions → Variables**). Semgrep, clippy and the other checks still run.
- **Build-provenance attestations** need GitHub Enterprise Cloud for private repositories, so the release step skips them there. The checksums are still published.

Private repositories also have a monthly quota of Actions minutes that depends on your plan. Each push runs about a dozen jobs in parallel; your account's **Billing** settings show what you've used. Public repositories on GitHub-hosted runners don't use the quota.

## Keeping the pipeline up to date

- **Dependabot** opens weekly pull requests: one grouped update of compatible Cargo dependencies (breaking ones come separately), and one with new commit SHAs for the actions. A release must be at least 7 days old before Dependabot proposes it.
- **Actions are pinned to full commit SHAs**, with the version in a comment (`@3d3c42e… # v7.0.1`). Dependabot updates both. A tag can be moved to other code; a commit SHA can't.
- **Tools installed with `taiki-e/install-action`** (`trunk@0.22`, `cargo-deny@0.22`, `cargo-llvm-cov@0.9`, `zizmor@1`, `cargo-cyclonedx@0.5`) are checksum-verified and get new patch releases whenever Dependabot updates install-action. Change the version after `@` for a bigger jump.
- **actionlint and gitleaks** are downloaded from their GitHub releases and checked against a SHA-256 kept in the workflow (`ACTIONLINT_VERSION`/`ACTIONLINT_SHA256` in `ci.yml`, `GITLEAKS_VERSION`/`GITLEAKS_SHA256` in `security.yml`). To update one, change the version and take the new checksum from the release's `checksums.txt`.
- **Semgrep** runs from its official image, pinned by tag and digest (`SEMGREP_IMAGE` in `security.yml`). To update it, use the digest shown for the new tag on Docker Hub.
- **Rust** is the latest stable release on every run. If you need a fixed version, add a `rust-toolchain.toml`.

## How the workflows are hardened

- Every workflow starts with no permissions (`permissions: {}`), and each job asks only for what it needs: `contents: read` almost everywhere, `security-events: write` to upload CodeQL results, and `contents: write` plus `id-token: write` and `attestations: write` only in the job that publishes a release.
- `actions/checkout` never leaves the token behind in `.git/config` (`persist-credentials: false`).
- No workflow uses `pull_request_target` or puts `${{ … }}` expressions straight into a shell script, so a pull request can't inject commands. Values such as the tag name go through environment variables.
- Pull request runs can read the build cache but not write it. Release builds don't use it at all, so a poisoned cache can't end up in a published binary.
- The release publishes the artifacts that CI built and smoke-tested in the same run, rather than building them again.
- zizmor checks all of the above on every run. It reports no findings with its stricter `pedantic` settings either.
