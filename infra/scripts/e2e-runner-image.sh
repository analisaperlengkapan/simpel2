#!/usr/bin/env bash
# Build an e2e runner image whose Playwright base comes from the in-cluster registry when it is there.
#
# WHY: every e2e job and the staging verification build `FROM mcr.microsoft.com/playwright:<tag>`.
# Measured on the v0.1.6-rc1 staging deploy: that one pull took 15m38s (834 MB at under 1 MB/s) and the
# rest of the image (`npm ci`, COPY) took about a minute. The same bytes from the in-cluster registry
# take seconds.
#
# TRUST: the in-cluster registry is plain HTTP without authentication, so nothing read from it is
# trusted on its own. The base is accepted only when BOTH hold, read from the image the local daemon
# holds after the pull (not from anything the registry claims):
#   - the hash of its RootFS layer list equals PLAYWRIGHT_LAYERS_SHA256 from the Dockerfile (the file
#     system: layer diff IDs are content hashes);
#   - its image id is one of three content digests, each of which hashes the config and the layers:
#       PLAYWRIGHT_CONFIG_ID    classic image store: the digest of the config JSON (ENTRYPOINT, CMD, ENV, user);
#       PLAYWRIGHT_MANIFEST_ID  containerd image store, a copy pushed to the mirror as a single platform: the
#                               digest of the linux/amd64 manifest (it names that config and those layers);
#       PLAYWRIGHT_IMAGE's own  containerd image store, pulled from MCR: the digest of the index.
# Layers alone are not enough: a copy with the right file system and a different config could make the
# runner exit 0 without running the suite. A mirror copy that fails is ignored and the base is pulled
# from MCR, which must pass the same checks or the script fails. This is an e2e runner, not a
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
WANT_CONFIG_ID="$(arg_default PLAYWRIGHT_CONFIG_ID)"
WANT_MANIFEST_ID="$(arg_default PLAYWRIGHT_MANIFEST_ID)"
WANT_INDEX_ID=""
case "$BASE_REF" in *@sha256:*) WANT_INDEX_ID="sha256:${BASE_REF##*@sha256:}" ;; esac
if [ -z "$BASE_REF" ] || [ -z "$WANT_LAYERS" ] || [ -z "$WANT_CONFIG_ID" ] || [ -z "$WANT_MANIFEST_ID" ] || [ -z "$WANT_INDEX_ID" ]; then
  echo "::error::$DOCKERFILE must declare ARG PLAYWRIGHT_IMAGE (pinned by digest), PLAYWRIGHT_LAYERS_SHA256, PLAYWRIGHT_CONFIG_ID and PLAYWRIGHT_MANIFEST_ID"
  exit 1
fi

# Both the file system and the config must match what the Dockerfile pins.
base_matches() {
  local got id
  got="$("$DOCKER" image inspect -f '{{json .RootFS.Layers}}' "$1" 2>/dev/null | tr -d '\n' | sha256sum | cut -d' ' -f1)"
  [ "$got" = "$WANT_LAYERS" ] || return 1
  id="$("$DOCKER" image inspect -f '{{.Id}}' "$1" 2>/dev/null | tr -d '\n')"
  [ "$id" = "$WANT_CONFIG_ID" ] || [ "$id" = "$WANT_MANIFEST_ID" ] || [ "$id" = "$WANT_INDEX_ID" ]
}

# `mcr.microsoft.com/playwright:v1.60.0-jammy@sha256:...` -> `v1.60.0-jammy`
without_digest="${BASE_REF%@*}"
BASE_TAG="${without_digest##*:}"
MIRROR=""
[ -n "$REGISTRY" ] && MIRROR="$REGISTRY/mirror/playwright:$BASE_TAG"

have_base=0
if [ -n "$MIRROR" ] && "$DOCKER" pull "$MIRROR" >/dev/null 2>&1; then
  if base_matches "$MIRROR"; then
    "$DOCKER" tag "$MIRROR" "$LOCAL_BASE" && have_base=1
    echo "e2e base: taken from the in-cluster mirror ($MIRROR)"
  else
    echo "::warning::mirror copy of $BASE_TAG does not match the pinned layers and config; ignored"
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
  if ! base_matches "$BASE_REF"; then
    echo "::error::$BASE_REF does not match the pinned layers and config: refusing to build the runner"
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
