#!/usr/bin/env bash
# Build an e2e runner image whose Playwright base comes from the in-cluster registry when it is there.
#
# WHY: every e2e job and the staging verification build `FROM mcr.microsoft.com/playwright:<tag>`.
# Measured on the v0.1.6-rc1 staging deploy: that one pull took 15m38s (834 MB at under 1 MB/s) and the
# rest of the image (`npm ci`, COPY) took about a minute. The same bytes from the in-cluster registry
# take seconds.
#
# TRUST: the in-cluster registry is plain HTTP without authentication, so nothing read from it is
# trusted on its own. The base is accepted only when the hash of its RootFS layer list equals
# PLAYWRIGHT_LAYERS_SHA256 from the Dockerfile (the layer diff IDs are content hashes, so a different
# image cannot produce the same list). A mirror copy that fails the check is ignored and the base is
# pulled from MCR, which must pass the same check or the script fails. This is an e2e runner, not a
# release artifact: release images are still built from source with no shared store
# (check-image-build-scope.py), and this script is never run for them.
#
# Usage: e2e-runner-image.sh <tag> <dockerfile> <context>
# Env:   E2E_REGISTRY  host:port of the in-cluster registry (default below; empty disables the mirror)
#        DOCKER        docker binary (tests substitute a fake)
set -uo pipefail

TAG="${1:?usage: e2e-runner-image.sh <tag> <dockerfile> <context>}"
DOCKERFILE="${2:?missing dockerfile}"
CONTEXT="${3:?missing build context}"
DOCKER="${DOCKER:-docker}"
REGISTRY="${E2E_REGISTRY-172.15.10.252:32000}"
LOCAL_BASE="playwright-e2e-base:local"
HERE="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"

arg_default() { sed -nE "s/^ARG $1=(.*)\$/\\1/p" "$DOCKERFILE" | head -n1; }
BASE_REF="$(arg_default PLAYWRIGHT_IMAGE)"
WANT_LAYERS="$(arg_default PLAYWRIGHT_LAYERS_SHA256)"
if [ -z "$BASE_REF" ] || [ -z "$WANT_LAYERS" ]; then
  echo "::error::$DOCKERFILE must declare ARG PLAYWRIGHT_IMAGE and ARG PLAYWRIGHT_LAYERS_SHA256"
  exit 1
fi

layers_match() {
  local got
  got="$("$DOCKER" image inspect -f '{{json .RootFS.Layers}}' "$1" 2>/dev/null | tr -d '\n' | sha256sum | cut -d' ' -f1)"
  [ "$got" = "$WANT_LAYERS" ]
}

# `mcr.microsoft.com/playwright:v1.60.0-jammy@sha256:...` -> `v1.60.0-jammy`
without_digest="${BASE_REF%@*}"
BASE_TAG="${without_digest##*:}"
MIRROR=""
[ -n "$REGISTRY" ] && MIRROR="$REGISTRY/mirror/playwright:$BASE_TAG"

have_base=0
if [ -n "$MIRROR" ] && "$DOCKER" pull "$MIRROR" >/dev/null 2>&1; then
  if layers_match "$MIRROR"; then
    "$DOCKER" tag "$MIRROR" "$LOCAL_BASE" && have_base=1
    echo "e2e base: taken from the in-cluster mirror ($MIRROR)"
  else
    echo "::warning::mirror copy of $BASE_TAG does not match the pinned layers; ignored"
    "$DOCKER" rmi "$MIRROR" >/dev/null 2>&1 || true
  fi
fi

if [ "$have_base" -eq 0 ]; then
  echo "e2e base: pulling $BASE_REF"
  attempt=1
  delay=10
  until "$DOCKER" pull "$BASE_REF"; do
    if [ "$attempt" -ge 4 ]; then
      echo "::error::could not pull $BASE_REF after $attempt attempts"
      exit 1
    fi
    echo "::warning::pull attempt $attempt failed; retrying in ${delay}s"
    sleep "$delay"
    attempt=$((attempt + 1))
    delay=$((delay * 2))
  done
  if ! layers_match "$BASE_REF"; then
    echo "::error::$BASE_REF does not match the pinned layers (PLAYWRIGHT_LAYERS_SHA256): refusing to build the runner"
    exit 1
  fi
  "$DOCKER" tag "$BASE_REF" "$LOCAL_BASE" || exit 1
  # Feed the mirror for the next job. Best effort: a failure here never fails the build.
  if [ -n "$MIRROR" ]; then
    "$DOCKER" tag "$BASE_REF" "$MIRROR" && "$DOCKER" push "$MIRROR" >/dev/null 2>&1 \
      || echo "::warning::could not publish the base to the mirror (next job pulls from MCR again)"
  fi
fi

export DOCKER_BUILD_EXTRA_ARGS="--build-arg PLAYWRIGHT_IMAGE=$LOCAL_BASE"
export SKIP_BASE_PREPULL=1
exec "$HERE/docker-build-with-retry.sh" "$TAG" "$DOCKERFILE" "$CONTEXT"
