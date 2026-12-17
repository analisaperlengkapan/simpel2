# GitHub Actions Workflows — SIMPEL

Overview of CI/CD workflows, their triggers, and purposes.

## Workflow Overview

| Workflow | File | Trigger | Purpose |
|----------|------|---------|---------|
| **CI - Unified Pipeline** | `ci-pipeline.yml` | Push/PR to main,develop,stag | Unified pipeline for Linting, Testing, and Building Rust/WASM (parallel) |
| **CI - Quality** | `ci-quality.yml` | Push/PR + weekly schedule | Documentation build, code metrics |
| **CI - Security** | `ci-security.yml` | Push/PR + weekly schedule | Dependency audit, SAST, secrets scan (cached tools) |
| **Integration Tests** | `integration-tests.yml` | Push/PR + daily schedule | Expanded matrix backend integration & workspace tests |
| **Prepare Release** | `prepare-release.yml` | Manual | One click: compute the next `vX.Y.Z-rcN`, record the rc/final tags in the two values files, generate the pins from the production deployment record + registry, open the bump PR with a GitHub App token, and enable auto-merge |
| **Auto-update Release Bump PR** | `auto-update-release-bump.yml` | Push to `main` + Prepare Release completion | Update every open same-repo `release/*` PR that is behind `main`, then regenerate and verify `values-release-pins.yaml` against the baseline recorded in that file. A real conflict fails the run; re-run Prepare Release for the next rc |
| **Tag Release Candidate** | `tag-on-merge.yml` | Merged `release/...` pull request | Create and push the rc tag at the merge commit with a GitHub App token (a `GITHUB_TOKEN` tag does not trigger `release.yml`) |
| **Release** | `release.yml` | Pre-release tag push only (`v*.*.*-*`, i.e. `-rcN`) | Build, package, publish release + Docker (with caching & SBOM), then **deploy to staging, verify, roll back on failure** (`staging-release.yml`: gate → deploy → dispatch, one `deploy-staging` lock, Environment `staging`). On success, dispatch `promote.yml` on the rc tag ref. No manual dispatch |
| **Promote Release** | `promote.yml` | Manual dispatch on the rc tag ref (normal) | Check the rc is the newest successful staging deployment, then **wait for the owner's approval** (Environment `production`). After approval: re-check staging, re-tag the images (no rebuild), **create the final tag**, deploy to production, and publish the release. No `push: tags` trigger — a final tag is never created by hand |
| **Deploy Check** | `deploy-check.yml` | Manual | Prove the deploy wiring (credential, preflight, image signatures, network from a dind container) without deploying or recording a deployment |
| **Benchmark** | `benchmark.yml` | Push + weekly schedule | Track WASM bundle sizes and system performance |
| **Autofix PR** | `autofix-pr.yml` | Event trigger from PRs | Automated PR-based fixes |
| **Health Check** | `health-check.yml` | Daily schedule | Workflow validation & dependency audit |
| **Sync to GitLab** | `sync-to-gitlab.yml` | Push to main | Mirror changes to GitLab |
| **Sync from GitLab** | `sync-from-gitlab.yml` | Dispatch/schedule | Pull changes from GitLab |

## Path Filters

The `ci-pipeline.yml` unified workflow uses `dorny/paths-filter` to detect changes and conditionally run only the necessary jobs:

- **backend**: `layanan/**`, `lib/**`, `Cargo.toml`, `Cargo.lock`, `.github/actions/**`, `.github/workflows/ci-pipeline.yml`
- **frontend**: `antarmuka/**`, `lib/**`, `Cargo.toml`, `Cargo.lock`, `.github/actions/**`, `.github/workflows/ci-pipeline.yml`

## Concurrency

All workflows use concurrency groups to cancel redundant runs:

```yaml
concurrency:
  group: ${{ github.workflow }}-${{ github.ref }}
  cancel-in-progress: true
```

## Shared Setup

All Rust jobs use the composite action `.github/actions/setup-rust` which handles:

- Workspace permission fixes (self-hosted runner cleanup)
- System dependency installation (clang, libssl, protobuf, etc.)
- Rust toolchain installation via `dtolnay/rust-toolchain`
- Protocol Buffers compiler (protoc 25.1)
- Rust build cache via `Swatinem/rust-cache@v2`

## Dependabot

Configuration in `.github/dependabot.yml` manages:

- **Cargo** dependencies (monthly, 02:00 WIB, at most 3 open PRs)
- **GitHub Actions** versions (monthly, 02:30 WIB)
- **Docker** base images (monthly, 03:00 WIB)
- **npm** (`lib/ui`, monthly, 03:30 WIB)

Updates are grouped (related crates together, every other minor/patch crate in one
`rust-minor-patch` PR) because each bot PR runs the full CI on the same runner pool
as everyone else's work. Security updates ignore the schedule. The crypto crates
stay out of the catch-all group so a minor bump there is always reviewed by a person.

## CI scoping: only what the change can affect

A pull request (and a push to `main`) runs the Rust units and e2e suites its diff can
affect, and nothing else. The decision is made once, in the `detect` job, by
`infra/scripts/ci-scope.py`:

- **The crate graph is derived**, from the workspace's own `Cargo.toml` files (normal,
  dev, build and target-specific dependencies). A change to a crate affects it and
  everything that depends on it, transitively: `lib/core` reaches nearly everything;
  `antarmuka/portal` reaches only the portal; `layanan/integrasi` reaches itself and
  `layanan/perlengkapan`, because that crate imports it.
- **What a `build.rs` reads from another crate's directory** is part of the graph too,
  although Cargo does not know it: `layanan/perlengkapan/build.rs` compiles
  `layanan/authenc/proto/*.proto` into its gRPC clients without depending on an authenc
  crate. The script is scanned for string literals that climb out of the crate and name
  a path that exists; a change under such a path runs the crate that reads it.
- **`.github/ci-scope.json`** says which crates form a *unit* (the granularity of the
  clippy/test/build jobs), holds those matrices as data, and classifies paths that are
  not inside a crate: `everything` (lockfile, toolchain, `ci.yml`), `e2e_only`
  (compose files, specs, fixtures, nginx), `no_effect` (docs, Helm values, other
  workflows, guard scripts).
- **e2e suites** run when they consume an image whose unit is affected. What a suite
  consumes is read from its own `for img in simpel2-...; do docker pull` loop in
  `ci.yml`. `e2e-build-images` builds and pushes only the union of those images.
- **A doubt is always resolved by running more.** A path that matches no rule runs
  everything, and so does a diff that could not be computed or that is long enough to
  have been truncated. Only the `no_effect` globs may skip work, and they are matched
  before ownership.
- **Safety net:** `workflow_dispatch` is always full. There is no nightly run of `ci.yml`
  (removed on the owner's decision), so nothing re-runs everything by itself behind a
  classification mistake: run a full CI by hand (`gh workflow run ci.yml --ref main -f
  run_e2e=true`) on the commit you are about to tag as a release candidate.
- **Guards:** `check-ci-scope.py` fails if a per-unit job or an e2e suite is not wired
  to the decision (it would run on every PR again) or if `ci-scope.json` stops matching
  the workspace; `test_ci_scope.py` proves the derivation. A new crate must be added to
  a unit; a new `test-<unit>` job needs the `contains(fromJson(needs.detect.outputs.units), ...)`
  condition; both are enforced. The guard also fails if a change to `ci-scope.json`, the
  scope scripts or `ci.yml` would not run the `enforce-versioning` job that hosts these
  guards (the gate is read from that job's own `if:`).
- **Reading a run:** the `detect` job's summary lists every unit and suite with why it
  ran or was skipped.

## Selective security and autofix jobs

`security.yml` and `autofix.yml` used to take a runner for most jobs on every pull request,
whatever it touched. A small `changes` job in each (`dorny/paths-filter`) now decides from
the paths the pull request touches, and the gated jobs are skipped when it finds none:

| Job | Runs when the pull request touches | Cost avoided (runner-min, one run) |
|---|---|---|
| `cargo-audit`, `cargo-deny` | Cargo manifests, the lockfile, their config | 14.7, 10.2 |
| Verus | a proof (`**/verus/**`), the source a proof is named after (`lib/crypto/src/shamir.rs`), the workflow or the toolchain action; **not** other Rust sources or manifests (Verus runs per file, outside cargo) | 11.1 |
| Helm Lint & kube-linter | `infra/helm/**`, the kube-linter config, the scripts its steps call | 1.9 (it used to take a runner and detect INSIDE a step) |
| Semgrep, Trivy fs | anything that is not an image, font or PDF (a deny-list; Markdown is deliberately scanned: `.gitleaks.toml` exempts docs, so these are the only pull-request secret check for them) | 1.6, 5.2 |
| Autofix TOML / Markdown / whitespace | `**/*.toml`; `**/*.md` and the markdownlint config; `yml yaml json sh sql` | 2.6, 3.5, 2.5 |
| Autofix Rust | Rust sources or manifests; and `cargo fix`/`clippy --fix` then run only on the changed crates (`infra/scripts/autofix-rust-scope.py`): a frontend-only pull request runs `cargo fmt` and no `cargo fix` at all | up to ~40 |

- **Gitleaks is never gated** (secret safety net: every pull request, every push to `main`;
  a docs-only change can carry a pasted token). `Enforce Structure` (0.5 min) stays ungated
  too. Both are written down as exceptions with their reason in the guard.
- **Always full:** push to `main`, the daily schedule and `workflow_dispatch`, and any pull
  request whose file list may have been truncated (2,900 files). A newly published advisory
  against an unchanged lockfile therefore surfaces in the scheduled run, no longer on an
  unrelated pull request; that run is the one to watch.
- **Gated per job, not per workflow:** a workflow-level `paths:` filter would stop the
  workflow from reporting, and a required check that never reports blocks the pull request.
  A job skipped by its `if:` counts as passed, in the Security Summary and in the ruleset.
- **`changes` is blocking in the Security Summary:** if it fails, the gated jobs are skipped
  and the summary would otherwise be green with nothing checked.
- **`cleanup-runner` (autofix)** stays `always()`, so a failed fixer is still cleaned up after,
  but takes no runner when every fixer was skipped.
- **Guard:** `infra/scripts/check-rust-job-gating.py` derives what each gated job reads
  (workspace manifests, files that contain `verus!` and the source each proof is named after, the scripts and local actions its steps
  call and the scripts those load, the extensions a fixer's own command works on) and fails if
  a filter does not cover it, a gate stops failing closed, or a job of either workflow is
  neither gated nor listed as an exception with its reason; it has a mutation self-test.

## Image builds and the BuildKit cache

- **Every trigger** (pull request, push to `main`/`staging`, `workflow_dispatch`) compiles each of the six images
  exactly once, in `e2e-build-images` (`infra/scripts/ci-build-e2e-images.sh`), because the e2e jobs need them.
  There is no separate `Build Docker` job, and no gate-only `Build Backend` / `Build * Microfrontend` job either:
  clippy, the tests and the e2e image build of the same Dockerfile already compile every crate, and
  `release.yml` builds the images again (full release profile) before anything is promoted.
- **What reaches an image build:** the scope decision (`infra/scripts/ci-scope.py`) selects the e2e suites that pull
  the image of every affected unit, and `e2e-build-images` builds the images of the selected suites. Files an image
  reads from outside its own directory (root `.dockerignore`, the `infra/scripts/*` the Dockerfiles run) are
  classified `e2e_only` (or are unclassified, which runs everything), and
  `infra/scripts/check-image-build-scope.py` derives that list from the Dockerfiles, runs each path through the real
  scope decision and fails when one does not select its image's build. `check-ci-scope.py` additionally fails when
  an image is pulled by no suite.
- **Cache:** BuildKit's registry cache in the in-cluster registry
  (`172.15.10.252:32000`, `cache/<image>-e2e:main`; builders trust it through
  `.github/buildkitd.toml`). The images CI builds use the cheap `e2e` Cargo profile
  (root `Cargo.toml`), and those layers are what the ref holds.
  `ci.yml`'s builds read it; a miss only means a cold build.
  **`release.yml` never uses it**: the registry is plain HTTP without authentication, so
  anyone on the runner network could replace a cached layer and have it end up in an image
  that gets promoted. Release images are built from source only; the same guard fails if
  `release.yml` ever imports the cache.
  Only a push to `main` that changed a Cargo manifest, a Dockerfile or a workflow
  writes it (or `workflow_dispatch` with `run_e2e` and `refresh_cache` on `main`).
- **Why not write on every push:** `mode=max` also exports the `cargo build` layer,
  which differs on every commit, and the registry has no garbage collector. The
  blobs a rewritten cache ref leaves behind are reclaimed only by running
  `registry garbage-collect` in the registry pod (an operator step, not automated).
