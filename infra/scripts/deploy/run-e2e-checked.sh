#!/usr/bin/env bash
# Run the staging e2e suite and trust the run only when it proves it ran the suite.
#
# An exit code of 0 is not enough on its own: a runner whose entrypoint or command swallowed the arguments
# would exit 0 without running a single test. So this compares the number of tests the suite LISTS with the
# number the run reports (passed + skipped), and fails when they differ, when nothing is listed, or when any
# test failed. "The tests the suite lists" is asked per PHASE, the way run-phases.sh runs them: with more than one
# worker the suite runs in two phases and the `setup` project runs in both (its auth state is refreshed for the
# exclusive one), so a run reports the plain list plus the setup tests a second time. Comparing the run to the plain
# list failed v0.1.6-rc4 at staging although all 360 tests of its 312 + 48 passed. It is a guard against a misconfigured runner (and a second line behind the image checks in
# e2e-runner-image.sh), not against a runner that is hostile from the inside: the image's identity is what
# guards that.
#
# Env: E2E_IMAGE (required), BASE_URL (required), E2E_WORKERS (default 1), DOCKER (default docker)
set -uo pipefail

IMAGE="${E2E_IMAGE:?E2E_IMAGE is required}"
URL="${BASE_URL:?BASE_URL is required}"
WORKERS="${E2E_WORKERS:-1}"
DOCKER="${DOCKER:-docker}"

# PHASE (optional): the E2E_PHASE the runner is asked about, as run-phases.sh sets it.
run_in_runner() {
  local phase=()
  [ -n "${PHASE:-}" ] && phase=(-e "E2E_PHASE=$PHASE")
  "$DOCKER" run --rm ${phase[@]+"${phase[@]}"} \
    -e FRONTEND_URL="$URL" -e AUTHENC_URL="$URL" -e PERLENGKAPAN_URL="$URL" -e PERLENGKAPAN_API_URL="$URL" \
    -e E2E_WORKERS="$WORKERS" "$IMAGE" "$@"
}
strip_colors() { sed -r 's/\x1b\[[0-9;]*[A-Za-z]//g'; }

list_total() { # the number of tests Playwright lists for the phase in $1 ("" = the whole suite)
  PHASE="$1" run_in_runner npx playwright test --list 2>&1 | strip_colors | sed -nE 's/^Total: ([0-9]+) tests? in .*/\1/p' | tail -n1
}
# The same decision run-phases.sh makes: a non-number or one worker runs the whole suite at once; more run two phases.
case "$WORKERS" in '' | *[!0-9]*) phased=0 ;; *) [ "$WORKERS" -gt 1 ] && phased=1 || phased=0 ;; esac
if [ "$phased" -eq 1 ]; then
  parallel="$(list_total parallel)"
  exclusive="$(list_total exclusive)"
  if [ -z "$parallel" ] || [ -z "$exclusive" ]; then
    echo "::error::the e2e runner could not list the tests of its two phases: refusing to call the run a pass"
    exit 1
  fi
  listed=$(( parallel + exclusive ))
else
  listed="$(list_total "")"
fi
if [ -z "$listed" ] || [ "$listed" -le 0 ]; then
  echo "::error::the e2e runner lists no tests: refusing to call a run that cannot have run the suite a pass"
  exit 1
fi

out="$(mktemp)"
trap 'rm -f "$out"' EXIT
run_in_runner sh ./run-phases.sh --retries=0 --reporter=line 2>&1 | tee "$out"
rc="${PIPESTATUS[0]}"
[ "$rc" -eq 0 ] || exit "$rc"

summary="$(strip_colors < "$out")"
# A run in two phases prints one summary per phase: add them up.
count_of() { printf '%s\n' "$summary" | sed -nE "s/^[[:space:]]*([0-9]+) $1.*/\\1/p" | awk '{ s += $1 } END { print s + 0 }'; }
passed="$(count_of passed)"
skipped="$(count_of skipped)"
failed="$(count_of failed)"
ran=$(( ${passed:-0} + ${skipped:-0} ))
if [ "${failed:-0}" -gt 0 ] || [ "$ran" -ne "$listed" ]; then
  echo "::error::the run exited 0 but reports ${passed:-0} passed, ${skipped:-0} skipped, ${failed:-0} failed of $listed listed tests"
  exit 1
fi
echo "e2e check: $listed listed, ${passed:-0} passed, ${skipped:-0} skipped"
