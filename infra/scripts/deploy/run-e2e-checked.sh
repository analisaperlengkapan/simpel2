#!/usr/bin/env bash
# Run the staging e2e suite and trust the run only when it proves it ran the suite.
#
# An exit code of 0 is not enough on its own: a runner whose entrypoint or command swallowed the arguments
# would exit 0 without running a single test. So this compares the number of tests the suite LISTS with the
# number the run reports (passed + skipped), and fails when they differ, when nothing is listed, or when any
# test failed. It is a guard against a misconfigured runner (and a second line behind the image checks in
# e2e-runner-image.sh), not against a runner that is hostile from the inside: the image's identity is what
# guards that.
#
# Env: E2E_IMAGE (required), BASE_URL (required), E2E_WORKERS (default 1), DOCKER (default docker)
set -uo pipefail

IMAGE="${E2E_IMAGE:?E2E_IMAGE is required}"
URL="${BASE_URL:?BASE_URL is required}"
WORKERS="${E2E_WORKERS:-1}"
DOCKER="${DOCKER:-docker}"

run_in_runner() {
  "$DOCKER" run --rm \
    -e FRONTEND_URL="$URL" -e AUTHENC_URL="$URL" -e PERLENGKAPAN_URL="$URL" -e PERLENGKAPAN_API_URL="$URL" \
    -e E2E_WORKERS="$WORKERS" "$IMAGE" "$@"
}
strip_colors() { sed -r 's/\x1b\[[0-9;]*[A-Za-z]//g'; }

listed="$(run_in_runner npx playwright test --list 2>&1 | strip_colors | sed -nE 's/^Total: ([0-9]+) tests? in .*/\1/p' | tail -n1)"
if [ -z "$listed" ] || [ "$listed" -le 0 ]; then
  echo "::error::the e2e runner lists no tests: refusing to call a run that cannot have run the suite a pass"
  exit 1
fi

out="$(mktemp)"
trap 'rm -f "$out"' EXIT
run_in_runner npx playwright test --workers="$WORKERS" --retries=0 --reporter=line 2>&1 | tee "$out"
rc="${PIPESTATUS[0]}"
[ "$rc" -eq 0 ] || exit "$rc"

summary="$(strip_colors < "$out")"
passed="$(printf '%s\n' "$summary" | sed -nE 's/^[[:space:]]*([0-9]+) passed.*/\1/p' | tail -n1)"
skipped="$(printf '%s\n' "$summary" | sed -nE 's/^[[:space:]]*([0-9]+) skipped.*/\1/p' | tail -n1)"
failed="$(printf '%s\n' "$summary" | sed -nE 's/^[[:space:]]*([0-9]+) failed.*/\1/p' | tail -n1)"
ran=$(( ${passed:-0} + ${skipped:-0} ))
if [ "${failed:-0}" -gt 0 ] || [ "$ran" -ne "$listed" ]; then
  echo "::error::the run exited 0 but reports ${passed:-0} passed, ${skipped:-0} skipped, ${failed:-0} failed of $listed listed tests"
  exit 1
fi
echo "e2e check: $listed listed, ${passed:-0} passed, ${skipped:-0} skipped"
