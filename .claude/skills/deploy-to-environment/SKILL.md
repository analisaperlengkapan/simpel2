---
name: deploy-to-environment
description: Release/deploy SIMPel to staging or production via the mandatory staging→promote→production flow (Helm + release.yml/promote.yml + git tags), including rollback. Use when cutting a release, deploying a chart change, promoting an RC, or rolling back. Enforces "build once, promote the same digest" and "never prod-only".
---

# Deploy to environment (SIMPel)

**Read first (source of truth, don't duplicate):** `infra/AGENTS.md` →
"Pemisahan Lingkungan" → "Alur deploy WAJIB", and `infra/helm/RUNBOOK.md` →
"Release Flow (rc → promote)" + "Rollback". This Skill is the procedure +
guardrails; the values/specifics live there.

## Hard rules (non-negotiable)

- **NEVER deploy prod-only.** `simpel.kejaksaan.go.id` is a government system —
  every change goes **staging → promote → production**. No `helm upgrade` to
  `simpelv2-production` that didn't first pass `simpelv2-staging`.
- **All cluster changes via Helm** (`values-<env>.yaml` + `helm upgrade`) — never
  `kubectl edit/patch/apply` on live resources.
- **Image tags = immutable SemVer** `vMAJOR.MINOR.PATCH` (RC: `-rcN`). NEVER
  `latest`/`stag`/`prod`/empty — `values.schema.json` rejects them at `helm lint`.
- **Build once, promote the artifact.** Promotion **re-tags the identical digest**
  (no rebuild); the image that passed staging QA is bit-for-bit what runs in prod.

## Flow

> **Automated and approval-first** (`infra/AGENTS.md` → "Alur deploy WAJIB"): `Prepare Release` opens the
> bump PR; merging it creates `vX.Y.Z-rcN`, which builds and deploys staging with verification and automatic
> rollback. If staging passes, `release.yml` dispatches `promote.yml` on the rc tag ref; the production job
> waits for the owner's approval and only then creates `vX.Y.Z`, re-tags the identical digest, and deploys.
> **There is no manual final-tag path.** The steps below are the procedure, not a second way to release;
> read `infra/scripts/deploy/pipeline.py` for what is verified.

0. **Prepare release candidate** — Actions → **Prepare Release** → Run workflow. Choose a base `version`
   (e.g. `0.1.8`) or a `bump` from the latest final tag; `rc` is optional. The workflow records the rc in
   `values-staging.yaml` and the final tag in `values-production.yaml`, generates
   `infra/helm/simpel/values-release-pins.yaml` from the production deployment record + registry
   (`release-plan.py pins --write`), opens the bump PR with a GitHub App token, and enables auto-merge. The
   PR still waits for required checks and CODEOWNERS. The pins file records the verified baseline; `check`
   and the tagged build reuse it, so a production release published while the PR is open cannot move the
   plan under a green check. If `main` moves while it is open, `auto-update-release-bump.yml` updates the
   branch, regenerates and verifies `values-release-pins.yaml` against that baseline, and CI's
   `release-plan.py check` is a merge requirement; a real conflict means re-run Prepare Release for the
   next rc.
1. **Merge the bump PR** — `tag-on-merge.yml` creates and pushes `vX.Y.Z-rcN` at the merge commit with the
   App token. `release.yml` builds the changed images (immutable digest, cosign, SBOM/provenance, Trivy) and
   deploys staging.
2. **Staging is automatic** — `staging-release.yml` runs `pipeline.py`: `pg_dump`, `helm upgrade`, rollout/smoke,
   e2e, log scan, and `helm rollback` on failure. Fail → fix, run **Prepare Release** again for `rc(N+1)`.
   Destructive tests stay on staging.
3. **Promote is automatic after staging** — `release.yml` dispatches `promote.yml` on the rc tag ref.
   `promote.yml` verifies that rc is the newest successful staging deployment, then waits for the
   `production` Environment approval.
4. **Approval first, then tag** — after approval, the production job re-checks staging, re-tags the images
   rc → final (same digest, no rebuild), signs them, creates the final tag at the rc commit, deploys
   production with the same pipeline (smoke, no authenticated e2e), rolls back on failure, and publishes the
   GitHub Release. Do not run `helm upgrade` to production by hand and do not create the final tag by hand.
5. **Production verification** — the pipeline runs the rollouts, pod/image checks, smoke over HTTP and the
   log scan; a regression rolls back automatically. A failed production release is fixed forward with a new
   version.

Pre-flight: `helm lint infra/helm/simpel -f infra/helm/simpel/values-<env>.yaml -f infra/helm/simpel/values-release-pins.yaml`
and render-diff (`infra/helm/deploy.sh <env> template`) before upgrading. Render
BOTH ways — with and without the secrets overlay — and diff the objects: the
answer should be "0 objects differ", and if it is not, the overlay is load-bearing
and you have just learned which objects depend on it.

## Rollback

```bash
helm history simpel -n simpelv2-<env>
helm rollback simpel <REVISION> -n simpelv2-<env> --wait
```

Keep the previous final tag available so you can roll forward to a known-good digest.

## One-time prod prerequisites (don't skip on a fresh environment)

Bootstrap+unseal Secreton, DigiCert `simpelv2-tls-secret` in `istio-system`,
MetalLB IP pool, `secretonAuth.enabled=true`. From F2H (when activating): gRPC mTLS
cert (or `GRPC_ALLOW_INSECURE=true`), Secreton DB role for dynamic creds. See
`infra/AGENTS.md` "Bootstrap".

## Fresh-environment bootstrap (first-ever install ≠ steady-state upgrade)

> Proven @staging 2026-06-17. A first install on an EMPTY namespace exposed bugs an
> upgrade never hits (the DBs/secrets/ns pre-existed). Root causes + detail: memory
> `project-helm-namespace-footgun-safety`. Required reading before F6-A prod bootstrap.

1. **Pre-flight:** `helm uninstall` of this chart **cascade-deletes the whole namespace
   and its data** (chart renders a Helm-managed `namespace.yaml`; now guarded by
   `resource-policy: keep` + PVC retention, but **lifecycle is upgrade-only** — never
   routine-uninstall a live env). Before ANY uninstall, check if the chart templates the
   namespace. Production uninstall is guarded: `SIMPEL_CONFIRM_DESTROY=yes`.
2. **Pre-create what the chart does NOT manage** (needed before image pulls / hooks):
   - `kubectl create ns simpelv2-<env>` + labels `istio-injection=enabled`,
     `pod-security.kubernetes.io/{enforce=privileged,audit=baseline,warn=baseline}`
     (then install with `--set namespace.create=false`), and
   - `ghcr-pull` image-pull Secret. Production: create it from the `read:packages` PAT
     (RUNBOOK §1.2). A throwaway/staging-like namespace: copy it from `simpelv2-staging`, the
     namespace that actually pulls these images (never print the value):
     `kubectl get secret ghcr-pull -n simpelv2-staging -o json | jq 'del(.metadata.namespace,
     .metadata.resourceVersion,.metadata.uid,.metadata.creationTimestamp,.metadata.ownerReferences,
     .metadata.managedFields,.metadata.annotations)' | kubectl create -n simpelv2-<env> -f -`.
     Do NOT copy it from `arc-runners`: that is an older, different credential and ghcr.io
     answers 403 for these packages (rehearsal 2026-11-09: every pod `ImagePullBackOff`).
3. **Secrets:** install with `--set secrets.bootstrap=true -f values-secrets.yaml`
   (gitignored, OUTSIDE the repo tree). Staging = fresh-generated postgres +
   **MOCK** integration (`.invalid` URLs, sync off — real gov-API tokens are prod-only,
   see `layanan/integrasi/AGENTS.md`). Use a **URL-safe** pg password (`openssl rand -hex 24`).
4. **Install (no `--wait`):** `helm upgrade --install simpel infra/helm/simpel -f
   values-<env>.yaml -f values-release-pins.yaml -f values-secrets.yaml -n simpelv2-<env> --timeout 20m`.
   The pins file (`values-release-pins.yaml`) always follows the profile, before the secrets: images a release
   did not rebuild are pinned there (see `infra/AGENTS.md` → "Rilis selektif"). **No `--set`** — `global.imageTag` and `namespace.create` are recorded in
   `values-<env>.yaml`; passing them here is how the repo and the cluster came
   to describe different systems twice (rc24's tag, and `namespace.create`
   since revision 8). Bump the values file in the same commit you tag.
   `--timeout 20m` is required, not decorative: helm's default is 5m while the
   migration hook Job gets `activeDeadlineSeconds: 1800`, and staging revision 6
   failed in exactly that gap ("timed out waiting for the condition") while the
   Job was still running legitimately. Skip `--wait`:
   secreton-0 comes up **sealed** (no auto-unseal); with `secretonAuth.enabled=false`
   nothing depends on it so apps still boot from k8s secrets. `deploy.sh` forces
   `--wait 5m` → would time out; call `helm` directly here.
   - **post-install hooks run in order:** `db-create` (creates `secreton`;
     `/docker-entrypoint-initdb.d` runs only on the FIRST init of an empty PGDATA, so
     any volume that already exists — including every restore — never re-runs it and
     newly-added databases would silently not exist) → `integrasi-migrate` →
     `authenc-migrate` (each waits-for-postgres).
   - **On UPGRADE the same three run as `pre-upgrade`, not post-.** The schema must
     land before the new pods roll out; expand/contract only guarantees the reverse
     direction (old code tolerating new schema, which is what makes `helm rollback`
     safe without a DB restore). A `pre-upgrade` failure aborts the upgrade with
     nothing rolled out — the outcome you want.
     perlengkapan self-migrates on boot AFTER authenc+integrasi schemas exist (may
     crashloop briefly — tolerated by its startupProbe).
5. **Secreton:** bootstrap + unseal fresh (skill `secreton-ops`; **new** Shamir keys —
   any prior offline keys are void once the PVC is gone), then `--set
   secretonAuth.enabled=true` and `helm upgrade`.
6. **Verify:** `dbsimpelv2` has `authenc`+`integrasi`+`perlengkapan` schemas; all pods
   Ready; login HTTP 200. Seed `integrasi.*` synthetic fixtures for staging.

## Gotchas

- `release.yml` / `promote.yml` run on ARC ephemeral runners; heavy image+docker
  builds — don't trigger many releases in parallel (saturates runners).
- The `imagePullPolicy` is `IfNotPresent` in both envs (safe with immutable tags).
- If `helm lint` rejects the tag, you used a mutable/empty tag — fix to SemVer.
