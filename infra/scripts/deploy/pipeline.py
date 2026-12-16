#!/usr/bin/env python3
"""Deploy pipeline for SIMPEL: one tag, one verified upgrade, one way back.

Replaces the hand-run sequence that proved itself from rc31 to rc51 (dump, carry
overlay, `helm upgrade`, reseed, suite, log scan) with the same steps in code, so a
release tag is deployed the same way every time and a failed deploy is undone without
anybody having to be awake.

    pipeline.py run        --env staging    --tag v0.1.0-rc52 --base-url http://10.1.7.121 \
                           --reseed --e2e-cmd '<command that runs the suite>'
    pipeline.py run        --env production --tag v0.1.1 --base-url http://10.152.183.240 \
                           --host-header simpel.kejaksaan.go.id
    pipeline.py smoke      --base-url http://10.152.183.240 --host-header simpel.kejaksaan.go.id
    pipeline.py promote-guard --tag v0.1.0 --repo owner/repo
    pipeline.py --self-test

Steps of `run` (each is also a subcommand):

    preflight  tag shape, values file records the tag, chart lints, release EXISTS (this
               pipeline only ever upgrades), no accidental downgrade, previous revision noted
    snapshot   pg_dump -Fc inside the postgres pod, kept in the pod's volume, TOC checked
    upgrade    helm upgrade with the secrets carry overlay derived from the live release
    verify     rollouts, no crash-looping pod, every container runs THIS tag, smoke over HTTP
    e2e        (optional) the command given with --e2e-cmd, staging only
    logscan    every simpel pod's log: no panic, no FATAL, no credential-shaped token
    rollback   helm rollback to the revision noted by preflight, then verify again

Where the smoke checks go is the one thing the runner has to be able to REACH. Staging answers on an
address of its own (http://10.1.7.121). Production's public name resolves to a device in front of the
cluster: from inside the cluster that connection times out (there is no hairpin), and the cluster's own
ingress presents a certificate that is not the public one. A deploy that checks `https://<public name>`
therefore reports `URLError` for every check and condemns a healthy release, and then the rollback cannot
be verified either (this is exactly how v0.1.1 failed its first production deploy: upgrade ok, rollouts
ok, six timeouts). So the checks can go to the ingress by an address the runner can reach, with `--host-header`
naming the host the gateway is pinned to (or `SMOKE_HOST` in the environment). The address is an IP: the runner pods
use `dnsPolicy: None` with public resolvers (infra/helm/arc/values-runner-set.yaml), so a cluster name such as
`istio-ingressgateway.istio-system.svc.cluster.local` does not resolve there (the first Smoke production run from a
runner failed on exactly that); the ingress ClusterIP `10.152.183.240` answered every check from a real runner.

Exit codes: 0 deployed and verified; 1 verification failed AND the previous revision was
restored and verified; 2 refused before anything changed; 3 failed and the rollback did not
verify either (a person is needed; the dump path is printed).

Rollback is `helm rollback`, which is only safe because migrations here are additive
(expand/contract). A release that ships a destructive migration needs the dump restored by
hand; this script prints the dump name for that and does not pretend otherwise. Before
every rollback it also revokes windowed role grants: a pre-007 authenc image does not
filter `valid_from`/`valid_until` and would treat a temporary grant as permanent.

Standard library only (the CI runner image has no PyYAML), and secret values are never
printed: `helm get values` output is parsed in memory and only the `secrets` object is
written to a mode-0600 file that is overwritten and removed afterwards.
"""
from __future__ import annotations

import argparse
import json
import os
import re
import secrets
import subprocess
import sys
import tempfile
import time
import urllib.error
import urllib.parse
import urllib.request
from pathlib import Path

REPO = Path(__file__).resolve().parents[3]
CHART = REPO / "infra" / "helm" / "simpel"
RELEASE = "simpel"
IMAGE_RE = re.compile(r"^ghcr\.io/[^/]+/simpelv2-")
TAG_RE = {
    "staging": re.compile(r"^v(\d+)\.(\d+)\.(\d+)-rc(\d+)$"),
    "production": re.compile(r"^v(\d+)\.(\d+)\.(\d+)()$"),
}
ENVS = {
    "staging": {"namespace": "simpelv2-staging", "values": "values-staging.yaml"},
    "production": {"namespace": "simpelv2-production", "values": "values-production.yaml"},
}

# Images a release did not rebuild are pinned to the tag they already run here (infra/scripts/release-plan.py
# writes it). One file for both environments, so staging and production compose the same images. Absent or
# empty: every image comes from global.imageTag, as before.
PINS_FILE = "values-release-pins.yaml"


def values_files(chart: Path, env: str) -> list[str]:
    files = ["-f", str(chart / ENVS[env]["values"])]
    pins = chart / PINS_FILE
    if pins.exists():
        files += ["-f", str(pins)]
    return files
POSTGRES_POD = "postgres-0"
POSTGRES_CONTAINER = "postgres"
DUMP_DIR = "/var/lib/postgresql/data/pre-upgrade"
DATABASE = "dbsimpelv2"
KEEP_DUMPS = 3
MIN_TOC = 500

# Reachable through the ingress without a login; what each proves is in the comment.
SMOKE = [
    ("GET", "/health", {200}),  # the gateway answers
    ("GET", "/perlengkapan/simpel/", {200}),  # the SPA is served
    ("GET", "/portal/", {200}),  # the portal is served
    ("GET", "/api/v1/perlengkapan/pakaian-dinas/jenis", {401}),  # perlengkapan alive, authenticator live
    ("GET", "/api/v1/iam/users", {401}),  # authenc alive, authenticator live
    ("POST", "/api/v1/auth/login", {422}),  # the login handler validates its body
]

# A line matching one of these in ANY simpel pod log fails the deploy. Each earlier
# release candidate that taught one of them is named, because "why is this here" is the
# first thing someone asks when it fires.
LOG_DENY = [
    (re.compile(r"panicked at"), "a Rust panic (rc31: NULL kode_satker killed the backend)"),
    (re.compile(r"\bFATAL\b"), "FATAL (rc48: the postgres probe logged one eighteen times a minute)"),
    (
        re.compile(r"eyJ[A-Za-z0-9_-]{15,}\.[A-Za-z0-9_-]{15,}\."),
        "a JWT-shaped token in a log line (rc47: a MonSAKTI token was logged)",
    ),
    (
        re.compile(r"scheduled data fetch"),
        "the integrasi server running its own scheduler (rc44: it hit the real API every 15 minutes)",
    ),
]
# Lines matching these are dropped BEFORE the deny list is applied. Add an entry only with the reason, in
# this file, next to the incident it excuses; the scan prints every line it dropped, so an entry here can
# hide one line but never a flood.
LOG_ALLOW: list[tuple[re.Pattern, str]] = [
    # v0.1.7-rc3: the 316-spec suite passed and the deploy rolled back on ONE line of this shape. Postgres
    # writes it when a client's socket disappears mid-statement: here a browser navigating away from a
    # request the backend was still serving (axum drops the handler, the pool closes that connection), or a
    # pod this upgrade terminated. It reports the CLIENT leaving, not a fault of the server, so it is not
    # what this list exists to catch (a broken probe, a database that is not there, a shutdown). Every other
    # FATAL still fails the deploy.
    (re.compile(r"FATAL:\s+connection to client lost"), "postgres reporting a client that dropped its socket"),
]

EXIT_OK, EXIT_ROLLED_BACK, EXIT_REFUSED, EXIT_MANUAL = 0, 1, 2, 3


class Refused(Exception):
    """Raised before anything has changed."""


class Failed(Exception):
    """Raised after the cluster may have changed; the caller decides about rollback."""


def log(msg: str) -> None:
    print(msg, flush=True)


def summary(md: str) -> None:
    path = os.environ.get("GITHUB_STEP_SUMMARY")
    if path:
        with open(path, "a", encoding="utf-8") as fh:
            fh.write(md + "\n")


def _teks(bagian) -> str:
    """Output captured before a timeout: `subprocess` hands it back as bytes (even in text mode) or as None."""
    if bagian is None:
        return ""
    if isinstance(bagian, bytes):
        return bagian.decode("utf-8", errors="replace")
    return bagian


def sh(cmd: list[str], *, check: bool = True, input_text: str | None = None, timeout: int | None = None, keep_partial: bool = False):
    """Run a command. stdout/stderr are captured and NEVER echoed: some of what we run
    (`helm get values`) prints secrets. A failure reports the command name, its exit code
    and the last lines of stderr only."""
    try:
        proc = subprocess.run(cmd, input=input_text, capture_output=True, text=True, timeout=timeout)
    except subprocess.TimeoutExpired as e:
        if not check:
            # A best-effort caller (the rollback's emergency stop) must not be
            # turned into an exception by a slow API server: the rollback error
            # path has to keep returning False so cmd_run reaches exit 3.
            # `keep_partial`: what the command had already written is still evidence (a log read that returned
            # one container's lines and then stalled on the next). Opt-in, so the callers that never looked at
            # stdout of a timed-out command keep seeing an empty one.
            return subprocess.CompletedProcess(cmd, 124, _teks(e.stdout) if keep_partial else "", f"timed out after {timeout}s")
        # A timeout is a failure of the step like any other: raised as the bare exception it would skip the
        # rollback below, and the cluster would be left as the half-finished upgrade made it.
        raise Failed(f"`{cmd[0]} {cmd[1] if len(cmd) > 1 else ''}` did not finish within {timeout}s") from e
    if check and proc.returncode != 0:
        tail = " | ".join((proc.stderr or "").strip().splitlines()[-3:])[:400]
        raise Failed(f"`{cmd[0]} {cmd[1] if len(cmd) > 1 else ''}` exited {proc.returncode}: {tail}")
    return proc


def kubectl_json(ns: str, *args: str) -> dict:
    return json.loads(sh(["kubectl", "-n", ns, *args, "-o", "json"]).stdout or "{}")


def helm_values(ns: str, *, all_values: bool = False, revision: int | None = None) -> dict:
    """The values of the live release, or of ONE revision. Without a revision Helm answers for the LATEST
    one, which after a failed upgrade is the failed one, not the one that is running."""
    cmd = ["helm", "get", "values", RELEASE, "-n", ns, "-o", "json"]
    if all_values:
        cmd.insert(3, "--all")
    if revision is not None:
        cmd += ["--revision", str(revision)]
    return json.loads(sh(cmd).stdout or "null") or {}


def values_image_tag(path: Path) -> str | None:
    """`global.imageTag` from a values file, without a YAML parser: the first `imageTag:`
    after the top-level `global:` and before the next top-level key."""
    in_global = False
    for line in path.read_text(encoding="utf-8").splitlines():
        if re.match(r"^global:\s*(#.*)?$", line):
            in_global = True
            continue
        if in_global and re.match(r"^\S", line) and not line.startswith("#"):
            return None
        if in_global:
            m = re.match(r"^\s+imageTag:\s*([^\s#]+)", line)
            if m:
                return m.group(1).strip("'\"")
    return None


def tag_key(env: str, tag: str):
    m = TAG_RE[env].match(tag)
    if not m:
        return None
    major, minor, patch, rc = m.groups()
    # A final tag sorts after every rc of the same version.
    return (int(major), int(minor), int(patch), int(rc) if rc != "" else 10**9)


def any_tag_key(tag: str):
    for env in ("staging", "production"):
        k = tag_key(env, tag)
        if k:
            return k
    return None


# ───────────────────────────── preflight ─────────────────────────────


def preflight(env: str, tag: str, state: dict, *, chart: Path, allow_downgrade: bool) -> None:
    cfg = ENVS[env]
    ns = cfg["namespace"]
    if tag_key(env, tag) is None:
        want = "vX.Y.Z-rcN" if env == "staging" else "vX.Y.Z (no -rc)"
        raise Refused(f"tag {tag!r} is not a {env} tag; {env} takes {want}")

    values = chart / cfg["values"]
    recorded = values_image_tag(values)
    if recorded != tag:
        raise Refused(
            f"{values.name} records global.imageTag={recorded!r}, not {tag!r}. The bump PR must land "
            f"before the tag is cut: the chart at the tag is what gets deployed."
        )

    if sh(["helm", "lint", str(chart), *values_files(chart, env)], check=False).returncode != 0:
        raise Refused(f"helm lint fails for {values.name}")

    hist = sh(["helm", "history", RELEASE, "-n", ns, "-o", "json", "--max", "20"], check=False)
    if hist.returncode != 0 and "not found" not in (hist.stderr or "").lower():
        raise Failed(f"cannot read the release history of {RELEASE!r} in {ns}: {(hist.stderr or '').strip()[-200:]}")
    if hist.returncode != 0:
        raise Refused(
            f"no Helm release {RELEASE!r} in {ns}. This pipeline only upgrades; the first install is the "
            f"bootstrap in infra/helm/RUNBOOK.md (§1) and stays manual"
        )
    deployed = [h for h in json.loads(hist.stdout or "[]") if h.get("status") == "deployed"]
    if not deployed:
        raise Refused(f"release {RELEASE!r} in {ns} has no revision in state 'deployed' (a half-finished upgrade?)")
    current = max(deployed, key=lambda h: h["revision"])
    state["previous_revision"] = current["revision"]

    live = (helm_values(ns, revision=current["revision"]).get("global") or {}).get("imageTag")
    state["previous_tag"] = live
    if live and not allow_downgrade:
        a, b = any_tag_key(live), tag_key(env, tag)
        if a and b and b < a:
            raise Refused(f"{tag} is older than what {env} runs ({live}); pass --allow-downgrade to do that on purpose")
    log(f"preflight ok: {env} runs {live or '?'} at revision {current['revision']}, deploying {tag}")


# ───────────────────────────── snapshot ─────────────────────────────


def snapshot(env: str, tag: str, state: dict) -> None:
    ns = ENVS[env]["namespace"]
    name = f"{env}-{tag}-{time.strftime('%Y%m%dT%H%M%S', time.gmtime())}.dump"
    path = f"{DUMP_DIR}/{name}"
    script = (
        f'set -e; mkdir -p {DUMP_DIR}; '
        f'PGPASSWORD="$POSTGRES_PASSWORD" pg_dump -h 127.0.0.1 -U "$POSTGRES_USER" -Fc -d {DATABASE} -f {path}; '
        f'PGPASSWORD="$POSTGRES_PASSWORD" pg_restore -l {path} | grep -c . ; '
        f'ls -1t {DUMP_DIR}/*.dump | tail -n +{KEEP_DUMPS + 1} | xargs -r rm -f'
    )
    proc = sh(["kubectl", "-n", ns, "exec", POSTGRES_POD, "-c", POSTGRES_CONTAINER, "--", "sh", "-c", script], timeout=1800)
    lines = (proc.stdout or "").split()
    toc = int(lines[-1]) if lines and lines[-1].isdigit() else 0
    if toc < MIN_TOC:
        raise Failed(f"the dump's table of contents has {toc} entries (expected at least {MIN_TOC}); not trusting it")
    state["dump"] = f"{POSTGRES_POD}:{path}"
    log(f"snapshot ok: {state['dump']} ({toc} TOC entries)")


# ───────────────────────────── upgrade ─────────────────────────────


def secure_remove(path: str) -> None:
    try:
        size = os.path.getsize(path)
        with open(path, "r+b") as fh:
            fh.write(b"\0" * size)
            fh.flush()
            os.fsync(fh.fileno())
    except OSError:
        pass
    try:
        os.unlink(path)
    except OSError:
        pass


def upgrade(env: str, tag: str, *, chart: Path, timeout: str, revision: int | None = None) -> None:
    cfg = ENVS[env]
    ns = cfg["namespace"]
    # The overlay is the secrets of the revision that RUNS (the one a rollback returns to), not of a
    # failed revision that happens to be the latest.
    carry = {"secrets": helm_values(ns, revision=revision).get("secrets", {})}
    base = os.environ.get("XDG_RUNTIME_DIR") or "/dev/shm"
    if not os.path.isdir(base) or not os.access(base, os.W_OK):
        base = tempfile.gettempdir()
    fd, overlay = tempfile.mkstemp(prefix="simpel-carry-", suffix=".json", dir=base)
    try:
        os.fchmod(fd, 0o600)
        with os.fdopen(fd, "w", encoding="utf-8") as fh:
            json.dump(carry, fh)
        # No --set: the tag lives in the values file (that is how the repo and the cluster once came to
        # describe different systems). No --wait: Secreton can legitimately sit sealed, so readiness is
        # verified per workload below, not asked of Helm.
        sh(
            [
                "helm", "upgrade", "--install", RELEASE, str(chart),
                *values_files(chart, env), "-f", overlay,
                "--namespace", ns, "--timeout", timeout,
            ],
            timeout=int(os.environ.get("DEPLOY_UPGRADE_TIMEOUT_S", "3600")),
        )
    finally:
        secure_remove(overlay)
    log(f"upgrade ok: helm applied {tag}")


# ───────────────────────────── verify ─────────────────────────────

BAD_WAITING = {"CrashLoopBackOff", "ImagePullBackOff", "ErrImagePull", "CreateContainerConfigError", "InvalidImageName"}


def workloads(ns: str) -> list[dict]:
    items = kubectl_json(ns, "get", "deploy,sts", "-l", f"app.kubernetes.io/instance={RELEASE}").get("items", [])
    return items


def required_workloads(ns: str) -> list[dict]:
    """Every Deployment and StatefulSet of the release, except Secreton while its auth is off: it
    comes up sealed after any restart and is not Ready by design."""
    auth_on = bool(((helm_values(ns, all_values=True).get("secretonAuth")) or {}).get("enabled"))
    out = []
    for w in workloads(ns):
        if w["metadata"]["name"].startswith("secreton") and not auth_on:
            continue
        out.append(w)
    return out


def rollout_problems(w: dict) -> str | None:
    st, spec, meta = w.get("status", {}), w.get("spec", {}), w["metadata"]
    want = spec.get("replicas", 1)
    if st.get("observedGeneration", 0) < meta.get("generation", 0):
        return "controller has not seen the latest spec"
    if st.get("updatedReplicas", 0) < want or st.get("readyReplicas", 0) < want or st.get("replicas", 0) > want:
        return f"{st.get('readyReplicas', 0)}/{want} ready, {st.get('updatedReplicas', 0)} updated"
    return None


def wait_rollouts(ns: str, timeout_s: int) -> list[str]:
    deadline = time.monotonic() + timeout_s
    while True:
        bad = []
        found = required_workloads(ns)
        if not found:
            # A selector that matches nothing must not read as "everything is healthy".
            return [f"no Deployment or StatefulSet carries app.kubernetes.io/instance={RELEASE} in {ns}"]
        for w in found:
            why = rollout_problems(w)
            if why:
                bad.append(f"{w['kind']}/{w['metadata']['name']}: {why}")
        if not bad or time.monotonic() >= deadline:
            return bad
        time.sleep(min(10, max(1, deadline - time.monotonic())))


def wait_authenc_stopped(ns: str, timeout_s: int = 300) -> None:
    """Wait until the authenc Deployment has zero replicas and no ready pods.

    Do not use `kubectl rollout status` here: a failed rollout keeps the
    `ProgressDeadlineExceeded` condition even after scale-down, so it would
    report failure and abort the Helm restore. Read the replica counts instead.
    """
    deadline = time.monotonic() + timeout_s
    while True:
        proc = sh(
            [
                "kubectl", "-n", ns, "get", "deployment", "authenc",
                "-o", "jsonpath={.spec.replicas} {.status.replicas} {.status.readyReplicas}",
            ],
            check=False,
            timeout=60,
        )
        if proc.returncode != 0:
            raise Failed(f"cannot read the authenc deployment: {(proc.stderr or '').strip()}")
        parts = (proc.stdout or "").split()
        spec = parts[0] if len(parts) > 0 and parts[0] else "0"
        status = parts[1] if len(parts) > 1 and parts[1] else "0"
        ready = parts[2] if len(parts) > 2 and parts[2] else "0"
        # A terminating pod can still finish an in-flight request after the
        # Deployment reports zero replicas; wait until the pods are gone too.
        pods = kubectl_json(
            ns,
            "get",
            "pods",
            "-l",
            f"app.kubernetes.io/name=authenc,app.kubernetes.io/instance={RELEASE}",
        ).get("items", [])
        if not pods and spec == "0" and status == "0" and ready == "0":
            return
        if time.monotonic() >= deadline:
            raise Failed(
                "authenc did not stop before the timeout "
                f"(spec={spec}, status={status}, ready={ready}, pods={len(pods)})"
            )
        time.sleep(min(5, max(1, deadline - time.monotonic())))


def long_running_pods(ns: str) -> list[dict]:
    pods = kubectl_json(ns, "get", "pods", "-l", f"app.kubernetes.io/instance={RELEASE}").get("items", [])
    return [p for p in pods if {o.get("kind") for o in p["metadata"].get("ownerReferences", [])} & {"ReplicaSet", "StatefulSet"}]


def restart_baseline(ns: str) -> dict[str, int]:
    """restartCount of every container of every long-running pod, by pod UID, taken BEFORE the upgrade.

    Kubernetes keeps `restartCount` and `lastState` for the life of a pod, and a StatefulSet pod
    (postgres) outlives releases. Judged by its lifetime history, a database that restarted four times
    last month would fail every deploy and every rollback; judged by what changed during this deploy, it
    does not."""
    out: dict[str, int] = {}
    for p in long_running_pods(ns):
        uid = p["metadata"].get("uid", p["metadata"]["name"])
        for cs in p.get("status", {}).get("containerStatuses", []) or []:
            out[f"{uid}/{cs['name']}"] = int(cs.get("restartCount", 0))
    return out


def pod_problems(ns: str, max_restarts: int, baseline: dict[str, int] | None = None, since: str | None = None) -> list[str]:
    """A pod that is not running, or that restarted more than `max_restarts` times DURING this deploy (a
    pod that did not exist before it is judged by its whole count), or was OOM-killed since `since`."""
    out = []
    for p in long_running_pods(ns):
        name = p["metadata"]["name"]
        uid = p["metadata"].get("uid", name)
        for cs in p.get("status", {}).get("containerStatuses", []) or []:
            waiting = (cs.get("state", {}).get("waiting") or {}).get("reason")
            terminated = cs.get("lastState", {}).get("terminated") or {}
            count = int(cs.get("restartCount", 0))
            before = (baseline or {}).get(f"{uid}/{cs['name']}")
            gained = count - before if before is not None else count
            if waiting in BAD_WAITING:
                out.append(f"{name}/{cs['name']}: {waiting}")
            elif terminated.get("reason") == "OOMKilled" and (since is None or str(terminated.get("finishedAt", "")) >= since):
                out.append(f"{name}/{cs['name']}: OOMKilled")
            elif gained > max_restarts:
                out.append(f"{name}/{cs['name']}: restarted {gained} times during this deploy")
    return out


def pinned_image_tags(ns: str) -> dict[str, str]:
    """image name -> tag, for the images the live release pins (see PINS_FILE). The merged values of the
    release name each image (`image.name`) and carry the pin in `image.tag`; an unpinned image has none."""
    try:
        values = helm_values(ns, all_values=True)
    except (Failed, ValueError):
        return {}
    pins = {}
    for block in values.values():
        image = block.get("image") if isinstance(block, dict) else None
        if isinstance(image, dict) and image.get("name") and image.get("tag"):
            pins[str(image["name"])] = str(image["tag"])
    return pins


def image_problems(ns: str, tag: str) -> list[str]:
    out = []
    pins = pinned_image_tags(ns)
    for w in required_workloads(ns):
        tmpl = w.get("spec", {}).get("template", {}).get("spec", {})
        for c in (tmpl.get("containers") or []) + (tmpl.get("initContainers") or []):
            img = c.get("image", "")
            if not IMAGE_RE.match(img):
                continue
            name = img.rsplit("/", 1)[-1].split(":")[0].removeprefix("simpelv2-")
            want = pins.get(name, tag)
            if not img.endswith(":" + want):
                out.append(f"{w['metadata']['name']}/{c['name']} runs {img.split('/')[-1]}, not {want}")
    return out


HOST_RE = re.compile(r"[A-Za-z0-9]([A-Za-z0-9.-]*[A-Za-z0-9])?(:\d{1,5})?")


def check_smoke_target(base_url: str, host_header: str | None = None) -> None:
    """Where the smoke checks will go, checked BEFORE anything is changed.

    `run` upgrades the release and only then verifies it. An address that cannot work (no scheme, no host name, a
    stray port) would otherwise surface after the upgrade, as a failed check or, for some malformed values, as an
    exception, and a production release would be left upgraded and unverified. A configuration mistake is a refusal,
    with nothing touched.
    """
    parts = urllib.parse.urlsplit(base_url or "")
    if parts.scheme not in ("http", "https") or not parts.hostname:
        raise Refused(
            f"the smoke address {base_url!r} must be an http:// or https:// URL with a host name "
            f"(for example http://10.1.7.121; an IP, because the runners cannot resolve cluster names)"
        )
    try:
        parts.port  # noqa: B018 — a non-numeric or out-of-range port raises ValueError
    except ValueError:
        raise Refused(f"the smoke address {base_url!r} has an invalid port") from None
    if host_header and not HOST_RE.fullmatch(host_header):
        raise Refused(f"the Host header {host_header!r} must be a host name, optionally with a port")


def smoke(base_url: str, attempts: int = 6, pause: float = 10.0, host_header: str | None = None) -> list[str]:
    last: list[str] = []
    for i in range(attempts):
        last = []
        for method, path, ok in SMOKE:
            headers = {"content-type": "application/json"} if method == "POST" else {}
            if host_header:
                # The gateway is pinned to one host; without its name every check is a 404.
                headers["Host"] = host_header
            try:
                # Built INSIDE the try: an address `urllib` cannot even parse (no scheme) raises ValueError here, and
                # outside it that escaped the deploy handler, after the upgrade, with no rollback. check_smoke_target()
                # refuses such an address before anything changes; this keeps whatever else slips through a failed check.
                req = urllib.request.Request(
                    base_url.rstrip("/") + path,
                    method=method,
                    data=b"{}" if method == "POST" else None,
                    headers=headers,
                )
                with urllib.request.urlopen(req, timeout=15) as r:
                    code = r.status
            except urllib.error.HTTPError as e:
                code = e.code
            except Exception as e:  # noqa: BLE001 — any transport failure is a failed smoke check
                # The REASON matters: a bare `URLError` for all six checks cost a diagnosis (it was a name that does not
                # resolve on the runner, then a timeout to a device the cluster cannot reach). `reason` is the OSError
                # urllib wraps ("[Errno -2] Name or service not known", "timed out", "Connection refused").
                why = str(getattr(e, "reason", None) or e)[:160]
                last.append(f"{method} {path}: {type(e).__name__}: {why}")
                continue
            if code not in ok:
                last.append(f"{method} {path}: HTTP {code}, expected {sorted(ok)}")
        if not last:
            return []
        if i + 1 < attempts:
            time.sleep(pause)
    return last


def verify(env: str, tag: str, base_url: str, *, wait: int, max_restarts: int, pause: float = 10.0, state: dict | None = None, host_header: str | None = None) -> list[str]:
    ns = ENVS[env]["namespace"]
    problems = []
    problems += wait_rollouts(ns, wait)
    problems += pod_problems(ns, max_restarts, (state or {}).get("baseline"), (state or {}).get("deploy_started"))
    problems += image_problems(ns, tag)
    problems += smoke(base_url, pause=pause, host_header=host_header)
    return problems


# ───────────────────────────── log scan ─────────────────────────────


JWT_SHAPE = re.compile(r"eyJ[A-Za-z0-9_-]{15,}\.[A-Za-z0-9_-]{15,}\.[A-Za-z0-9_-]*")
SCRUB = [JWT_SHAPE, re.compile(r"(?i)\bbearer\s+\S+")]


def scrub(line: str) -> str:
    """A log line as it may be PRINTED: a finding quotes the line, and a line flagged for holding a token must
    not carry the token into the deploy log, where more people can read it than could read the pod's."""
    for pat in SCRUB:
        line = pat.sub("<token redacted>", line)
    return line[:160]


def scan_text(text: str) -> list[tuple[str, str]]:
    hits = []
    for line in text.splitlines():
        if any(p.search(line) for p, _ in LOG_ALLOW):
            continue
        for pat, why in LOG_DENY:
            if pat.search(line):
                hits.append((why, scrub(line)))
                break
    return hits


def allowed_text(text: str) -> list[tuple[str, str]]:
    """What the allow list dropped. The scan logs these, so an entry in LOG_ALLOW makes a line survivable
    without making it invisible: a crash-looping client shows up as a stream of them in the deploy log."""
    hits = []
    for line in text.splitlines():
        for pat, why in LOG_ALLOW:
            if pat.search(line):
                hits.append((why, scrub(line)))
                break
    return hits


def normalise(line: str) -> str:
    line = re.sub(r"[0-9a-f]{8}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{12}", "<uuid>", line)
    line = re.sub(r"\d{4}-\d\d-\d\dT[\d:.]+Z?", "<ts>", line)
    return re.sub(r"\d+", "N", line)[:140]


def since_flag(since: str) -> str:
    """`kubectl logs` takes a duration (`45m`) or a moment (`2026-11-22T23:25:25Z`) with different flags."""
    if re.fullmatch(r"\d{4}-\d\d-\d\dT\d\d:\d\d:\d\dZ", since):
        return f"--since-time={since}"
    return f"--since={since}"


def logscan_settings() -> dict:
    """The four LOGSCAN_* overrides, parsed and checked. `cmd_run` calls this BEFORE any cluster change, so a
    setting that is empty or not a number refuses the deploy (exit 2, nothing upgraded) instead of raising a
    ValueError from the first pod log read, after the upgrade and outside the rollback path. The two timeouts
    must be positive whole seconds (0 would mean "no limit" to some callers and "instant" to others); the wait
    and the poll interval may be 0 (the self-test uses that) but not negative, NaN or infinite."""
    def numero(nome: str, padrao: str, *, inteiro: bool, minimo_exclusivo: bool):
        bruto = os.environ.get(nome, padrao)
        try:
            v = int(bruto) if inteiro else float(bruto)
        except ValueError:
            raise Refused(f"{nome}={bruto!r} is not a {'whole number' if inteiro else 'number'} of seconds") from None
        if v != v or v in (float("inf"), float("-inf")) or v < 0 or (minimo_exclusivo and v == 0):
            raise Refused(f"{nome}={bruto!r} must be {'greater than' if minimo_exclusivo else 'at least'} 0 seconds")
        return v

    return {
        "start_wait": numero("LOGSCAN_START_WAIT_S", "240", inteiro=False, minimo_exclusivo=False),
        "start_poll": numero("LOGSCAN_START_POLL_S", "5", inteiro=False, minimo_exclusivo=False),
        "read_timeout": numero("LOGSCAN_READ_TIMEOUT_S", "180", inteiro=True, minimo_exclusivo=True),
        "lookup_timeout": numero("LOGSCAN_LOOKUP_TIMEOUT_S", "30", inteiro=True, minimo_exclusivo=True),
    }


def pod_is_gone(ns: str, name: str) -> bool:
    """True only when the API server itself answers NotFound for the pod. Anything else (it exists,
    access denied, the server unreachable) is "not known to be gone"."""
    # Bounded like the log read: when the API server accepts connections and never answers, an unbounded lookup
    # would hold the deploy until the job expires, before the rollback ever starts. A lookup that timed out
    # has no NotFound in it, so the pod is "not known to be gone" and the unreadable log is recorded.
    limite = logscan_settings()["lookup_timeout"]
    proc = sh(["kubectl", "-n", ns, "get", "pod", name, "-o", "name"], check=False, timeout=limite)
    return proc.returncode != 0 and "NotFound" in (proc.stderr or "")


def still_starting(stderr: str | None) -> bool:
    """kubectl's answer for a pod whose container has not started: `container "x" in pod "y" is waiting to
    start: ContainerCreating` (or PodInitializing). Such a pod has no log YET; that is not a log that
    cannot be read."""
    return "waiting to start" in (stderr or "")


def read_pod_log(ns: str, name: str, since: str):
    """`kubectl logs` for one pod, asked again while the pod is still starting (bounded).

    Rolling a StatefulSet (secreton) restarts its pods one after another, and the scan runs while one of
    them is in ContainerCreating pulling an image. v0.1.2 and v0.1.3 were each rolled back from production
    because the scan asked once, got "is waiting to start" and failed closed. A pod that starts within
    LOGSCAN_START_WAIT_S is scanned like any other; one that does not is returned with its error, and the
    caller still fails the deploy."""
    cfg = logscan_settings()
    wait, poll = cfg["start_wait"], cfg["start_poll"]
    deadline = time.monotonic() + wait
    # One read is bounded too: an API server or kubelet that accepts the connection and never answers would
    # otherwise hold the deploy forever, after the upgrade, with no rollback. A timed-out read comes back
    # as exit 124, which `logscan` reports as an unreadable log (fail closed).
    read_timeout = cfg["read_timeout"]
    while True:
        proc = sh(["kubectl", "-n", ns, "logs", name, "--all-containers", since_flag(since), "--tail=20000"], check=False, timeout=read_timeout, keep_partial=True)
        if proc.returncode == 0 or not still_starting(proc.stderr) or time.monotonic() >= deadline:
            return proc
        time.sleep(poll)


def logscan(env: str, since: str) -> list[str]:
    ns = ENVS[env]["namespace"]
    problems, error_groups = [], {}
    for p in long_running_pods(ns):
        name = p["metadata"]["name"]
        proc = read_pod_log(ns, name, since)
        # Whatever kubectl wrote is scanned FIRST, whether or not the command then failed. `--all-containers`
        # reads the containers one after another, so a pod with a sidecar can hand back the first container's
        # lines and fail on the next; throwing those lines away because the exit code was not zero would let
        # a FATAL in them through (found in review of #1203).
        out = proc.stdout or ""
        for why, line in scan_text(out):
            problems.append(f"{name}: {why}: {line}")
        for why, line in allowed_text(out):
            log(f"logscan: {name}: allowed ({why}): {line}")
        for line in out.splitlines():
            if re.search(r"\bERROR\b", line):
                k = normalise(line)
                error_groups[k] = error_groups.get(k, 0) + 1
        if proc.returncode != 0:
            # A pod the cluster says is GONE has no more log to read: a rolling upgrade terminates the old
            # ReplicaSet's pods while this scan runs (v0.1.2 was rolled back from production once for
            # exactly that). The NotFound excuses the read that FAILED, not the findings above. Only that
            # case is skipped.
            if pod_is_gone(ns, name):
                log(f"logscan: {name} no longer exists (replaced during the rollout); the part of its log that was returned has been scanned")
                continue
            # Fail closed: a log that could not be read (access denied, an unreachable kubelet) must not
            # pass for a clean one, and neither must a pod whose existence cannot be read.
            if still_starting(proc.stderr):
                problems.append(f"{name}: did not start within {os.environ.get('LOGSCAN_START_WAIT_S', '240')}s, so its log could not be read (exit {proc.returncode}: {(proc.stderr or '').strip()[-120:]})")
                continue
            problems.append(f"{name}: its log could not be read (exit {proc.returncode}: {(proc.stderr or '').strip()[-120:]})")
    if error_groups:
        top = sorted(error_groups.items(), key=lambda kv: -kv[1])[:12]
        summary("#### ERROR lines by message (informational)\n\n| count | message |\n|---:|---|\n" + "\n".join(f"| {n} | `{m}` |" for m, n in top))
    return problems


# ───────────────────────────── reseed / rollback / run ─────────────────────────────


def reseed(env: str, fixtures: Path) -> None:
    if env != "staging":
        raise Refused("fixtures are loaded into staging only; production data is never reseeded")
    ns = ENVS[env]["namespace"]
    seeds = sorted(fixtures.glob("seed-*.sql"))
    if not seeds:
        raise Refused(f"no seed-*.sql under {fixtures}")
    for f in seeds:
        sh(
            ["kubectl", "-n", ns, "exec", "-i", POSTGRES_POD, "-c", POSTGRES_CONTAINER, "--", "sh", "-c",
             f'PGPASSWORD="$POSTGRES_PASSWORD" psql -h 127.0.0.1 -U "$POSTGRES_USER" -d {DATABASE} -v ON_ERROR_STOP=1'],
            input_text=f.read_text(encoding="utf-8"),
            timeout=600,
        )
    log(f"reseed ok: {len(seeds)} fixture file(s)")


ROLLBACK_GUARD = Path(__file__).resolve().parents[3] / "layanan/authenc/migrations/007_role_validity_window_rollback.sql"
ROLE_WINDOWS_MARKER = "simpel.kejaksaan.go.id/role-windows"


def target_supports_role_windows(ns: str, rev: str) -> bool:
    """Does the revision being restored understand valid_from/valid_until?

    Read the marker from the target revision's rendered manifest. Any failure
    (missing revision, helm error) is treated as incompatible, so the cleanup
    still runs: security wins over convenience when detection is uncertain.
    """
    try:
        proc = sh(
            ["helm", "get", "manifest", RELEASE, "-n", ns, "--revision", str(rev)],
            check=False,
            timeout=300,
        )
    except Failed:
        return False
    return proc.returncode == 0 and ROLE_WINDOWS_MARKER in (proc.stdout or "")


def revoke_temporary_grants(ns: str) -> None:
    """Revoke windowed role grants before restoring a previous image.

    A pre-007 authenc binary does not filter `valid_from`/`valid_until` and would
    treat a temporary grant as permanent. The guard deletes grants with an expiry
    or a start still in the future (permanent grants stay, including an
    already-active start-only grant) and is a no-op when the columns do not
    exist, so it is safe whether the target image is pre- or post-007.
    """
    if not ROLLBACK_GUARD.exists():
        raise Failed(f"rollback guard not found: {ROLLBACK_GUARD}")
    sh(
        ["kubectl", "-n", ns, "exec", "-i", POSTGRES_POD, "-c", POSTGRES_CONTAINER, "--", "sh", "-c",
         f'PGPASSWORD="$POSTGRES_PASSWORD" psql -h 127.0.0.1 -U "$POSTGRES_USER" -d {DATABASE} -v ON_ERROR_STOP=1'],
        input_text=ROLLBACK_GUARD.read_text(encoding="utf-8"),
        timeout=600,
    )


def authenc_before(ns: str) -> dict:
    """The live authenc replicas, image and HPA manifest, for a safe restore."""
    proc = sh(["kubectl", "-n", ns, "get", "deployment", "authenc", "-o", "json"], check=False)
    dep: dict = {}
    if proc.returncode == 0:
        try:
            dep = json.loads(proc.stdout or "{}")
        except json.JSONDecodeError:
            dep = {}
    spec = dep.get("spec") or {}
    containers = (((spec.get("template") or {}).get("spec") or {}).get("containers") or [{}])
    hpa = sh(["kubectl", "-n", ns, "get", "hpa", "authenc-hpa", "-o", "yaml"], check=False)
    return {
        "replicas": int(spec.get("replicas") or 0),
        "image": (containers[0] or {}).get("image", ""),
        "hpa": hpa.stdout if hpa.returncode == 0 else None,
    }


def current_authenc_image(ns: str) -> str:
    proc = sh(
        ["kubectl", "-n", ns, "get", "deployment", "authenc",
         "-o", "jsonpath={.spec.template.spec.containers[0].image}"],
        check=False,
    )
    return (proc.stdout or "").strip() if proc.returncode == 0 else ""


def emergency_stop_authenc(ns: str) -> None:
    """Best-effort stop; never raises out of the rollback error path."""
    try:
        sh(["kubectl", "-n", ns, "scale", "deployment/authenc", "--replicas=0"], check=False, timeout=300)
    except (Failed, OSError) as e:
        log(f"ROLLBACK: could not stop authenc: {e}")


def restore_authenc(ns: str, before: dict, *, safe: bool) -> None:
    """Resume authenc after a pre-Helm abort (or a safe Helm failure).

    A pre-Helm abort leaves the window-aware image running, so restoring its
    replicas cannot expose a temporary grant. After a Helm failure the restored
    image may be a pre-007 one; `safe` is false then and authenc stays down for
    a person, rather than serving temporary grants through the old guard.
    """
    if not safe:
        log("ROLLBACK: stopping authenc; the restored image cannot be verified as window-aware")
        emergency_stop_authenc(ns)
        return
    replicas = int(before.get("replicas") or 0) or 1
    try:
        sh(["kubectl", "-n", ns, "scale", "deployment/authenc", f"--replicas={replicas}"], check=False, timeout=300)
        hpa = before.get("hpa")
        if hpa:
            sh(["kubectl", "apply", "-f", "-"], input_text=hpa, check=False)
        log(f"ROLLBACK: restored authenc to {replicas} replica(s)")
    except (Failed, OSError) as e:
        log(f"ROLLBACK: could not restore authenc: {e}")


def jwt_key_pinned(ns: str) -> bool:
    """Whether the release pins `secrets.authencJwtSecret` in its values."""
    try:
        values = helm_values(ns, all_values=True)
    except Failed:
        return False
    return bool(((values.get("secrets") or {}).get("authencJwtSecret") or "").strip())


def rotate_jwt_key(ns: str) -> None:
    """Replace the JWT key after the rollback restored the old Secret.

    `helm rollback` re-applies the stored manifest, including the old
    `authenc-jwt` Secret, so deleting it before the rollback is undone. Patch it
    afterwards and restart authenc; pinned keys are refused before the rollback.
    """
    new_key = secrets.token_hex(32)
    manifest = sh(
        ["kubectl", "-n", ns, "create", "secret", "generic", "authenc-jwt",
         f"--from-literal=JWT_SECRET={new_key}", "--dry-run=client", "-o", "yaml"],
        check=False,
    )
    if manifest.returncode != 0:
        raise Failed(f"cannot render the rotated JWT secret: {(manifest.stderr or '').strip()}")
    applied = sh(["kubectl", "apply", "-f", "-"], input_text=manifest.stdout, check=False)
    if applied.returncode != 0:
        raise Failed(f"cannot apply the rotated JWT secret: {(applied.stderr or '').strip()}")
    restarted = sh(["kubectl", "-n", ns, "rollout", "restart", "deployment/authenc"], check=False)
    if restarted.returncode != 0:
        raise Failed(f"cannot restart authenc after the key rotation: {(restarted.stderr or '').strip()}")
    sh(["kubectl", "-n", ns, "rollout", "status", "deployment/authenc", "--timeout=300s"], timeout=360)


def count_windowed_grants(ns: str) -> int:
    """Number of grants a pre-007 image would treat as permanent.

    Check the columns in a separate statement first. A static CASE still gets
    analyzed by PostgreSQL, so a pre-007 schema (no valid_from/valid_until)
    would fail before the CASE can return zero.
    """
    def run(sql: str) -> subprocess.CompletedProcess[str]:
        return sh(
            ["kubectl", "-n", ns, "exec", POSTGRES_POD, "-c", POSTGRES_CONTAINER, "--", "sh", "-c",
             f'PGPASSWORD="$POSTGRES_PASSWORD" psql -h 127.0.0.1 -U "$POSTGRES_USER" -d {DATABASE} -tA -c "{sql}"'],
            check=False,
            timeout=120,
        )

    cols = run(
        "SELECT CASE WHEN count(*) = 2 THEN 1 ELSE 0 END FROM information_schema.columns "
        "WHERE table_schema='authenc' AND table_name='user_roles' "
        "AND column_name IN ('valid_from','valid_until')"
    )
    if cols.returncode != 0:
        raise Failed(f"cannot inspect the role-window columns: {(cols.stderr or '').strip()}")
    present = (cols.stdout or "").strip()
    if present == "0":
        return 0
    if present != "1":
        raise Failed(f"unexpected role-window column check: {present!r}")

    proc = run(
        "SELECT count(*) FROM authenc.user_roles "
        "WHERE valid_until IS NOT NULL OR (valid_from IS NOT NULL AND valid_from > now())"
    )
    if proc.returncode != 0:
        raise Failed(f"cannot count windowed grants: {(proc.stderr or '').strip()}")
    try:
        return int((proc.stdout or "0").strip() or "0")
    except ValueError:
        raise Failed(f"unexpected windowed-grant count: {(proc.stdout or '').strip()!r}")


def rollback(env: str, state: dict, base_url: str, *, wait: int, max_restarts: int, pause: float, host_header: str | None = None) -> bool:
    ns = ENVS[env]["namespace"]
    rev = state.get("previous_revision")
    if not rev:
        log("rollback impossible: no previous revision was recorded")
        return False
    log(f"ROLLBACK: helm rollback {RELEASE} to revision {rev}")
    compatible = target_supports_role_windows(ns, rev)
    if not compatible and jwt_key_pinned(ns):
        # Refuse before deleting the HPA / scaling authenc to zero: a refusal
        # after the shutdown would leave sign-in offline until a person acts.
        log("ROLLBACK REFUSED: target predates role windows and secrets.authencJwtSecret is pinned; rotate it first")
        return False
    before = authenc_before(ns) if not compatible else None
    if compatible:
        log("ROLLBACK: target understands role windows; keeping scheduled grants")
    else:
        # A pre-007 image ignores the bounds, so stop the window-aware API first
        # (and the HPA that would scale it back) before deleting them. Otherwise
        # a grant created in the gap would become permanent under the old image.
        log("ROLLBACK: target predates role windows; stopping authenc and revoking windowed grants")
        try:
            sh(["kubectl", "-n", ns, "delete", "hpa", "authenc-hpa", "--ignore-not-found"], timeout=120)
            sh(["kubectl", "-n", ns, "scale", "deployment/authenc", "--replicas=0"], timeout=300)
            wait_authenc_stopped(ns)
            revoke_temporary_grants(ns)
        except (Failed, OSError) as e:
            log(f"ROLLBACK ABORTED: could not freeze authenc / revoke temporary grants: {e}")
            if before is not None:
                restore_authenc(ns, before, safe=True)
            return False
    rotated = False
    try:
        if sh(["helm", "rollback", RELEASE, str(rev), "-n", ns, "--timeout", "20m"], check=False, timeout=1800).returncode != 0:
            if before is not None:
                image = current_authenc_image(ns)
                failed_tag = str(state.get("failed_tag") or "")
                safe = compatible or (bool(failed_tag) and image.endswith(f":{failed_tag}"))
                restore_authenc(ns, before, safe=safe)
            return False
        if not compatible:
            # The old image is up. Delete anything that slipped in during the
            # restore and prove none remains before verifying it.
            revoke_temporary_grants(ns)
            remaining = count_windowed_grants(ns)
            if remaining:
                raise Failed(f"{remaining} windowed grant(s) survived the rollback")
            rotate_jwt_key(ns)
            rotated = True
        prev = state.get("previous_tag") or ""
        problems = verify(env, prev, base_url, wait=wait, max_restarts=max_restarts, pause=pause, state=state, host_header=host_header) if prev else wait_rollouts(ns, wait)
    except Failed as e:
        # Reading the cluster failed while checking the restored release: that is NOT a verified recovery,
        # and the caller must reach the exit-3 branch that names the dump, not die with a traceback.
        log(f"  the rollback could not be verified: {e}")
        if not compatible and not rotated:
            # The legacy image may be running with the old key; stop it so the
            # revoked temporary-admin token cannot be used.
            emergency_stop_authenc(ns)
            log("ROLLBACK: authenc stopped; the key rotation did not complete")
        return False
    for p in problems:
        log(f"  after rollback: {p}")
    return not problems


def cmd_run(a) -> int:
    env, tag = a.env, a.tag
    chart = Path(a.chart_dir)
    state: dict = {}
    t0 = time.time()
    rows: list[tuple[str, str]] = []

    def done(step: str, text: str = "ok") -> None:
        rows.append((step, text))

    def finish(code: int, headline: str) -> int:
        body = "\n".join(f"| {s} | {t} |" for s, t in rows)
        summary(f"### {headline}\n\n| step | result |\n|---|---|\n{body}\n\nprevious: `{state.get('previous_tag')}` (revision {state.get('previous_revision')}); dump: `{state.get('dump', '-')}`")
        log(headline)
        return code

    if env == "production" and (a.reseed or a.e2e_cmd):
        log("REFUSED: --reseed and --e2e-cmd are staging only; production gets the non-destructive smoke")
        return EXIT_REFUSED
    try:
        logscan_settings()
        done("log scan settings", "ok")
    except Refused as e:
        done("log scan settings", f"REFUSED: {e}")
        log(f"REFUSED: {e}")
        return finish(EXIT_REFUSED, f"{env} {tag}: refused, nothing changed")
    try:
        check_smoke_target(a.base_url, a.host_header)
        done("smoke address", "ok")
    except Refused as e:
        done("smoke address", f"REFUSED: {e}")
        log(f"REFUSED: {e}")
        return finish(EXIT_REFUSED, f"{env} {tag}: refused, nothing changed")
    try:
        preflight(env, tag, state, chart=chart, allow_downgrade=a.allow_downgrade)
        done("preflight")
    except Refused as e:
        done("preflight", f"REFUSED: {e}")
        log(f"REFUSED: {e}")
        return finish(EXIT_REFUSED, f"{env} {tag}: refused, nothing changed")
    except Failed as e:
        done("preflight", f"error: {e}")
        return finish(EXIT_REFUSED, f"{env} {tag}: preflight could not complete, nothing changed")

    if a.dry_run:
        done("dry-run", "stopped after preflight")
        return finish(EXIT_OK, f"{env} {tag}: dry run ok")

    try:
        snapshot(env, tag, state)
        done("snapshot", state["dump"])
    except Failed as e:
        done("snapshot", f"FAILED: {e}")
        log(f"snapshot failed, not upgrading: {e}")
        return finish(EXIT_REFUSED, f"{env} {tag}: no usable dump, nothing changed")

    # What the pods look like BEFORE anything changes: restarts and OOM kills are judged by what happens
    # during this deploy. If the cluster cannot even be read now, nothing has changed yet.
    try:
        state["deploy_started"] = time.strftime("%Y-%m-%dT%H:%M:%SZ", time.gmtime())
        state["baseline"] = restart_baseline(ENVS[env]["namespace"])
    except Failed as e:
        done("baseline", f"FAILED: {e}")
        log(f"cannot read the pods, not upgrading: {e}")
        return finish(EXIT_REFUSED, f"{env} {tag}: the cluster could not be read, nothing changed")

    failure = None
    try:
        upgrade(env, tag, chart=chart, timeout=a.helm_timeout, revision=state.get("previous_revision"))
        done("upgrade")
        problems = verify(env, tag, a.base_url, wait=a.wait, max_restarts=a.max_restarts, pause=a.smoke_pause, state=state, host_header=a.host_header)
        if problems:
            raise Failed("verification failed:\n  " + "\n  ".join(problems))
        done("verify", "rollouts, pods, images, smoke")
        if a.reseed:
            reseed(env, Path(a.fixtures))
            done("reseed")
        if a.e2e_cmd:
            if subprocess.run(a.e2e_cmd, shell=True).returncode != 0:  # noqa: S602 — the operator's own command
                raise Failed("the e2e suite failed")
            done("e2e", "passed")
        # The scan judges what THIS deploy and its suite logged. A fixed look-back (it was 45 minutes) also
        # read whatever happened before the upgrade began: a person's `kubectl exec psql` that ended
        # abruptly 26 minutes earlier logged a postgres FATAL, and rc53 was rolled back after a green
        # 235-test suite.
        problems = logscan(env, state["deploy_started"] if a.log_since == "deploy" else a.log_since)
        if problems:
            raise Failed("log scan:\n  " + "\n  ".join(problems[:20]))
        done("logscan", "clean")
    except (Failed, Refused) as e:
        failure = str(e)
        done("FAILED", failure.splitlines()[0])
        log(f"FAILED: {failure}")

    if failure is None:
        return finish(EXIT_OK, f"{env} {tag}: deployed and verified")

    if a.no_rollback:
        return finish(EXIT_MANUAL, f"{env} {tag}: failed, rollback disabled by --no-rollback")
    state["failed_tag"] = tag
    if rollback(env, state, a.base_url, wait=a.wait, max_restarts=a.max_restarts, pause=a.smoke_pause, host_header=a.host_header):
        done("rollback", f"restored {state.get('previous_tag')} (revision {state['previous_revision']}) and verified")
        return finish(EXIT_ROLLED_BACK, f"{env} {tag}: FAILED and rolled back to {state.get('previous_tag')}")
    done("rollback", "FAILED: needs a person")
    log(f"MANUAL INTERVENTION: the rollback did not verify. Dump: {state.get('dump', 'none taken')}")
    return finish(EXIT_MANUAL, f"{env} {tag}: FAILED and the rollback did not verify")


def github_get(path: str):
    """GET from the GitHub REST API with the standard library: the ARC runner image has no `gh` CLI
    (release.yml and labeler.yml work around the same gap). GITHUB_API_URL lets the self-test stand in."""
    base = os.environ.get("GITHUB_API_URL", "https://api.github.com").rstrip("/")
    token = os.environ.get("GITHUB_TOKEN") or os.environ.get("GH_TOKEN") or ""
    headers = {"Accept": "application/vnd.github+json", "X-GitHub-Api-Version": "2022-11-28"}
    if token:
        headers["Authorization"] = f"Bearer {token}"
    try:
        with urllib.request.urlopen(urllib.request.Request(base + path, headers=headers), timeout=30) as r:
            return json.loads(r.read() or b"[]")
    except urllib.error.HTTPError as e:
        raise Failed(f"GitHub API {path.split('?')[0]}: HTTP {e.code}") from e
    except (urllib.error.URLError, TimeoutError) as e:
        raise Failed(f"GitHub API {path.split('?')[0]}: {e}") from e


def cmd_smoke(a) -> int:
    """Only the smoke checks, against an address the caller can reach: is this environment answering?"""
    try:
        check_smoke_target(a.base_url, a.host_header)
    except Refused as e:
        log(f"REFUSED: {e}")
        return EXIT_REFUSED
    problems = smoke(a.base_url, attempts=a.attempts, pause=a.pause, host_header=a.host_header)
    if problems:
        log(f"smoke FAILED against {a.base_url}" + (f" (Host: {a.host_header})" if a.host_header else ""))
        for p in problems:
            log(f"  {p}")
        return EXIT_ROLLED_BACK
    log(f"smoke ok: every check answered as expected ({a.base_url}" + (f", Host: {a.host_header}" if a.host_header else "") + ")")
    return EXIT_OK


def _staging_deployment_passed(repo: str, sha: str, refs: set[str]) -> tuple[bool, str, str]:
    """Did the NEWEST staging deployment deploy one of `refs` at `sha`, and succeed?

    GitHub's deployment history is the record (a job that names `environment: staging` writes one with
    the result of the job), so this needs no access to the cluster. Returns (ok, ref, reason).
    """
    try:
        deps = github_get(f"/repos/{repo}/deployments?environment=staging&per_page=10")
    except Failed as e:
        return False, "", f"cannot read the staging deployment history ({e}); not guessing"
    if not deps:
        return False, "", "staging has no recorded deployment"
    latest = deps[0]
    ref = str(latest.get("ref", "")).replace("refs/tags/", "")
    if latest.get("sha") != sha or ref not in refs:
        return False, ref, (
            f"the newest staging deployment is {ref or '?'} at {str(latest.get('sha'))[:8]}; expected "
            f"{', '.join(sorted(refs))} at {sha[:8]}. Staging has moved on, or this rc never ran there"
        )
    try:
        sts = github_get(f"/repos/{repo}/deployments/{latest['id']}/statuses?per_page=1")
    except Failed as e:
        return False, ref, f"cannot read the deployment status ({e}); not guessing"
    state = sts[0].get("state") if sts else None
    if state != "success":
        return False, ref, f"the staging deployment of {ref} ended as {state or 'unknown'}, not success"
    return True, ref, f"{ref} at {sha[:8]}"


def cmd_promote_guard(a) -> int:
    """Approval-first promotion: `--source-tag vX.Y.Z-rcN` names the rc that passed staging; the final tag
    `vX.Y.Z` is derived and may not exist yet (it is created after the owner approves). `--tag vX.Y.Z` is
    the legacy check for an already-created final tag and is no longer a deploy path.

    In both forms the NEWEST staging deployment GitHub recorded must be that rc at that commit and must
    have succeeded, so an approval that waited while staging moved on is refused."""
    if a.source_tag:
        source = a.source_tag
        if tag_key("staging", source) is None:
            log(f"REFUSED: {source!r} is not an rc tag (vX.Y.Z-rcN)")
            return EXIT_REFUSED
        target = re.sub(r"-rc\d+$", "", source)
        if tag_key("production", target) is None:
            log(f"REFUSED: cannot derive a final tag from {source!r}")
            return EXIT_REFUSED
        sha = sh(["git", "rev-list", "-n", "1", source]).stdout.strip()
        if not sha:
            log(f"REFUSED: {source!r} has no commit")
            return EXIT_REFUSED
        existing = sh(["git", "rev-list", "-n", "1", target], check=False)
        if existing.returncode == 0 and existing.stdout.strip():
            if existing.stdout.strip() != sha:
                log(f"REFUSED: {target} already exists at {existing.stdout.strip()[:8]}, not at {sha[:8]}")
                return EXIT_REFUSED
            log(f"note: {target} already exists at the same commit; this run is a retry")
        ok, _, why = _staging_deployment_passed(a.repo, sha, {source})
        if not ok:
            log(f"REFUSED: {why}")
            return EXIT_REFUSED
        log(f"promote-guard ok: {source} passed staging ({why}); {target} may be created after approval")
        print(source)
        return EXIT_OK

    tag = a.tag
    if tag_key("production", tag) is None:
        log(f"REFUSED: {tag!r} is not a final tag")
        return EXIT_REFUSED
    sha = sh(["git", "rev-list", "-n", "1", tag]).stdout.strip()
    rcs = [t for t in sh(["git", "tag", "--points-at", sha]).stdout.split() if tag_key("staging", t) and t.startswith(tag + "-rc")]
    if not rcs:
        log(f"REFUSED: no {tag}-rcN tag points at {sha[:8]}; a final tag must sit on the commit that passed staging")
        return EXIT_REFUSED
    ok, ref, why = _staging_deployment_passed(a.repo, sha, set(rcs))
    if not ok:
        log(f"REFUSED: {why}")
        return EXIT_REFUSED
    log(f"promote-guard ok: {tag} = {why}, the newest staging deployment, verified")
    print(ref)
    return EXIT_OK


def main(argv=None) -> int:
    if argv is None:
        argv = sys.argv[1:]
    if argv[:1] == ["--self-test"]:
        sys.path.insert(0, str(Path(__file__).parent))
        import selftest  # noqa: PLC0415

        return selftest.run(Path(__file__))
    ap = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    sub = ap.add_subparsers(dest="cmd", required=True)
    r = sub.add_parser("run", help="preflight, snapshot, upgrade, verify, e2e, logscan, rollback on failure")
    r.add_argument("--env", choices=ENVS, required=True)
    r.add_argument("--tag", required=True)
    r.add_argument("--base-url", required=True, help="where the smoke checks go, e.g. http://10.1.7.121")
    r.add_argument("--host-header", default=os.environ.get("SMOKE_HOST") or None,
                   help="Host header for the smoke checks (the gateway is pinned to one host); defaults to $SMOKE_HOST")
    r.add_argument("--chart-dir", default=str(CHART))
    r.add_argument("--fixtures", default=str(REPO / "tests" / "fixtures" / "e2e"))
    r.add_argument("--reseed", action="store_true", help="staging only: reapply the e2e fixtures after the upgrade")
    r.add_argument("--e2e-cmd", help="staging only: command that runs the suite; non-zero fails the deploy")
    r.add_argument("--helm-timeout", default="20m")
    r.add_argument("--wait", type=int, default=900, help="seconds to wait for rollouts")
    r.add_argument("--max-restarts", type=int, default=3)
    r.add_argument("--smoke-pause", type=float, default=10.0)
    r.add_argument("--log-since", default="deploy",
                   help="how far back the log scan reads: `deploy` (from when this deploy began, the default) "
                        "or a duration such as 45m")
    r.add_argument("--allow-downgrade", action="store_true")
    r.add_argument("--no-rollback", action="store_true")
    r.add_argument("--dry-run", action="store_true", help="stop after preflight")
    m = sub.add_parser("smoke", help="only the smoke checks, against an address the caller can reach")
    m.add_argument("--base-url", required=True)
    m.add_argument("--host-header", default=os.environ.get("SMOKE_HOST") or None)
    m.add_argument("--attempts", type=int, default=3)
    m.add_argument("--pause", type=float, default=5.0)
    g = sub.add_parser("promote-guard", help="may this rc be promoted to production?")
    src = g.add_mutually_exclusive_group(required=True)
    src.add_argument("--source-tag", help="the rc tag that passed staging (vX.Y.Z-rcN); the final tag is derived")
    src.add_argument("--tag", help="legacy: check an already-created final tag")
    g.add_argument("--repo", required=True)
    a = ap.parse_args(argv)
    return {"run": cmd_run, "smoke": cmd_smoke, "promote-guard": cmd_promote_guard}[a.cmd](a)


if __name__ == "__main__":
    sys.exit(main())
