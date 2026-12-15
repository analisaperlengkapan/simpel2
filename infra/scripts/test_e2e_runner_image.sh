#!/usr/bin/env bash
# Tests for e2e-runner-image.sh with a fake `docker`: the mirror is used only when its layers match the pin,
# a mismatching base is refused, and the mirror is optional. No network, no daemon.
set -uo pipefail

HERE="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
SCRIPT="$HERE/e2e-runner-image.sh"
WORK="$(mktemp -d)"
trap 'rm -rf "$WORK"' EXIT

GOOD='["sha256:aaa","sha256:bbb"]'
BAD='["sha256:evil"]'
WANT="$(printf '%s' "$GOOD" | sha256sum | cut -d' ' -f1)"

cat > "$WORK/Dockerfile.e2e" <<DOCKERFILE
ARG PLAYWRIGHT_IMAGE=mcr.example/playwright:v9.9.9-jammy@sha256:0000
ARG PLAYWRIGHT_LAYERS_SHA256=$WANT
ARG PLAYWRIGHT_CONFIG_ID=sha256:cfg
ARG PLAYWRIGHT_MANIFEST_ID=sha256:manifest
FROM \${PLAYWRIGHT_IMAGE}
DOCKERFILE

mkdir -p "$WORK/bin"
cat > "$WORK/bin/docker" <<'FAKE'
#!/usr/bin/env bash
# Behaviour is set by the test through FAKE_* variables; every call is logged.
echo "docker $*" >> "$FAKE_LOG"
case "$1" in
  pull)
    case "$2" in
      */mirror/*) [ "${FAKE_MIRROR_PULL:-ok}" = ok ] ;;
      *)          [ "${FAKE_MCR_PULL:-ok}" = ok ] ;;
    esac ;;
  push) [ "${FAKE_PUSH:-ok}" = ok ] ;;
  image)
    # docker image inspect -f <fmt> <ref>: the format asks for the layer list or for the image id
    case "$5" in
      */mirror/*) layers="${FAKE_MIRROR_LAYERS}"; id="${FAKE_MIRROR_ID}" ;;
      *)          layers="${FAKE_MCR_LAYERS}";    id="${FAKE_MCR_ID}" ;;
    esac
    case "$4" in
      *Id*) printf '%s\n' "$id" ;;
      *)    printf '%s\n' "$layers" ;;
    esac ;;
  *) exit 0 ;;
esac
FAKE
chmod +x "$WORK/bin/docker"

failures=0
run_case() { # name expected_exit [VAR=value ...]
  local name="$1" want_exit="$2"
  shift 2
  : > "$WORK/log"
  env PATH="$WORK/bin:$PATH" FAKE_LOG="$WORK/log" RETRY_BASE_DELAY=0 \
    FAKE_MIRROR_LAYERS="$GOOD" FAKE_MCR_LAYERS="$GOOD" FAKE_MIRROR_ID=sha256:cfg FAKE_MCR_ID=sha256:cfg "$@" \
    bash "$SCRIPT" runner:test "$WORK/Dockerfile.e2e" "$WORK" > "$WORK/out" 2>&1
  local got=$?
  if [ "$got" -ne "$want_exit" ]; then
    echo "FAIL $name: exit $got, wanted $want_exit"
    sed 's/^/    /' "$WORK/out"
    failures=$((failures + 1))
    return 1
  fi
  return 0
}
expect_log() { # name pattern  (pattern must appear)
  grep -q -- "$2" "$WORK/log" || { echo "FAIL $1: expected '$2' in the docker calls"; sed 's/^/    /' "$WORK/log"; failures=$((failures + 1)); }
}
reject_log() { # name pattern  (pattern must NOT appear)
  if grep -q -- "$2" "$WORK/log"; then echo "FAIL $1: unexpected '$2' in the docker calls"; sed 's/^/    /' "$WORK/log"; failures=$((failures + 1)); fi
}

# 1. A matching mirror copy is used: no pull from MCR, nothing pushed, the build takes the local base.
if run_case "mirror hit" 0 E2E_REGISTRY=reg:5000; then
  expect_log "mirror hit" "docker pull reg:5000/mirror/playwright:v9.9.9-jammy"
  reject_log "mirror hit" "docker pull mcr.example"
  reject_log "mirror hit" "docker push"
  expect_log "mirror hit" "docker build --build-arg PLAYWRIGHT_IMAGE=playwright-e2e-base:local"
fi

# 2. A mirror copy with other layers is ignored, the base is pulled from MCR and the mirror is refreshed.
if run_case "mirror tampered" 0 E2E_REGISTRY=reg:5000 FAKE_MIRROR_LAYERS="$BAD"; then
  expect_log "mirror tampered" "docker rmi reg:5000/mirror/playwright"
  expect_log "mirror tampered" "docker pull mcr.example/playwright:v9.9.9-jammy@sha256:0000"
  expect_log "mirror tampered" "docker push reg:5000/mirror/playwright:v9.9.9-jammy"
  expect_log "mirror tampered" "docker build --build-arg PLAYWRIGHT_IMAGE=playwright-e2e-base:local"
fi

# 2b. Same file system, different config (ENTRYPOINT/CMD/ENV could differ): ignored like a tampered copy.
if run_case "mirror other config" 0 E2E_REGISTRY=reg:5000 FAKE_MIRROR_ID=sha256:other; then
  expect_log "mirror other config" "docker rmi reg:5000/mirror/playwright"
  expect_log "mirror other config" "docker pull mcr.example/playwright:v9.9.9-jammy@sha256:0000"
  expect_log "mirror other config" "docker push reg:5000/mirror/playwright:v9.9.9-jammy"
fi

# 2c. Under the containerd image store the id of the image is the pinned index digest: accepted.
if run_case "mirror index id" 0 E2E_REGISTRY=reg:5000 FAKE_MIRROR_ID=sha256:0000; then
  reject_log "mirror index id" "docker pull mcr.example"
  expect_log "mirror index id" "docker build --build-arg PLAYWRIGHT_IMAGE=playwright-e2e-base:local"
fi

# 2d. A copy pushed to the mirror as a single platform reports the digest of the linux/amd64 manifest: accepted,
#     and nothing is pulled from MCR.
if run_case "mirror platform manifest" 0 E2E_REGISTRY=reg:5000 FAKE_MIRROR_ID=sha256:manifest; then
  reject_log "mirror platform manifest" "docker pull mcr.example"
  reject_log "mirror platform manifest" "docker push"
  expect_log "mirror platform manifest" "docker build --build-arg PLAYWRIGHT_IMAGE=playwright-e2e-base:local"
fi

# 2e. The manifest of another platform (not the pinned one) is refused like any other unknown id.
if run_case "mirror other manifest" 0 E2E_REGISTRY=reg:5000 FAKE_MIRROR_ID=sha256:arm64manifest; then
  expect_log "mirror other manifest" "docker rmi reg:5000/mirror/playwright"
  expect_log "mirror other manifest" "docker pull mcr.example/playwright:v9.9.9-jammy@sha256:0000"
fi

# 3. An empty mirror: MCR, then the mirror is fed for the next job.
if run_case "mirror empty" 0 E2E_REGISTRY=reg:5000 FAKE_MIRROR_PULL=fail; then
  expect_log "mirror empty" "docker pull mcr.example"
  expect_log "mirror empty" "docker push reg:5000/mirror/playwright:v9.9.9-jammy"
fi

# 4. A base from MCR that does not match the pin is refused and nothing is built.
if run_case "mcr mismatch" 1 E2E_REGISTRY=reg:5000 FAKE_MIRROR_PULL=fail FAKE_MCR_LAYERS="$BAD"; then
  reject_log "mcr mismatch" "docker build"
  reject_log "mcr mismatch" "docker push"
fi

# 4b. Right file system from MCR but another config: refused as well.
if run_case "mcr other config" 1 E2E_REGISTRY=reg:5000 FAKE_MIRROR_PULL=fail FAKE_MCR_ID=sha256:other; then
  reject_log "mcr other config" "docker build"
fi

# 5. No mirror configured: MCR only, no mirror calls.
if run_case "no mirror" 0 E2E_REGISTRY=; then
  expect_log "no mirror" "docker pull mcr.example"
  reject_log "no mirror" "mirror"
fi

# 6. A failing push never fails the build.
if run_case "push fails" 0 E2E_REGISTRY=reg:5000 FAKE_MIRROR_PULL=fail FAKE_PUSH=fail; then
  expect_log "push fails" "docker build"
fi

# 7a. A Dockerfile that pins layers but not the config id is an error as well.
sed '/PLAYWRIGHT_CONFIG_ID/d' "$WORK/Dockerfile.e2e" > "$WORK/Dockerfile.noid"
if env PATH="$WORK/bin:$PATH" FAKE_LOG="$WORK/log" bash "$SCRIPT" t "$WORK/Dockerfile.noid" "$WORK" > "$WORK/out" 2>&1; then
  echo "FAIL missing config id: expected a failure"; failures=$((failures + 1))
fi

# 7b. A Dockerfile that pins the config but not the platform manifest is an error too.
sed '/PLAYWRIGHT_MANIFEST_ID/d' "$WORK/Dockerfile.e2e" > "$WORK/Dockerfile.nomanifest"
if env PATH="$WORK/bin:$PATH" FAKE_LOG="$WORK/log" bash "$SCRIPT" t "$WORK/Dockerfile.nomanifest" "$WORK" > "$WORK/out" 2>&1; then
  echo "FAIL missing manifest id: expected a failure"; failures=$((failures + 1))
fi

# 7. A Dockerfile without the pins is an error, not a silent unpinned build.
printf 'FROM scratch\n' > "$WORK/Dockerfile.nopin"
if env PATH="$WORK/bin:$PATH" FAKE_LOG="$WORK/log" bash "$SCRIPT" t "$WORK/Dockerfile.nopin" "$WORK" > "$WORK/out" 2>&1; then
  echo "FAIL missing pins: expected a failure"; failures=$((failures + 1))
fi

# 8. The real Dockerfiles declare every pin the script needs, and the two apps agree on them.
REPO="$(cd "$HERE/../.." && pwd)"
for arg in PLAYWRIGHT_IMAGE PLAYWRIGHT_LAYERS_SHA256 PLAYWRIGHT_CONFIG_ID PLAYWRIGHT_MANIFEST_ID; do
  a="$(sed -nE "s/^ARG $arg=(.*)\$/\\1/p" "$REPO/antarmuka/perlengkapan/tests/e2e/Dockerfile.e2e" | head -n1)"
  b="$(sed -nE "s/^ARG $arg=(.*)\$/\\1/p" "$REPO/antarmuka/portal/tests/e2e/Dockerfile.e2e" | head -n1)"
  if [ -z "$a" ] || [ "$a" != "$b" ]; then
    echo "FAIL real Dockerfiles: $arg is missing or differs between the two apps ('$a' vs '$b')"
    failures=$((failures + 1))
  fi
done

if [ "$failures" -ne 0 ]; then
  echo "test_e2e_runner_image: $failures failure(s)"
  exit 1
fi
echo "test_e2e_runner_image: all cases passed"
