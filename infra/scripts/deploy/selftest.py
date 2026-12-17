"""Self-test for pipeline.py (`pipeline.py --self-test`).

The pipeline is run as a real subprocess with `helm`, `kubectl`, `gh` and `git` replaced by
shims on PATH and a local HTTP server standing in for the ingress. That tests the command
lines the pipeline really builds, and the part that matters most: what it does when a step
fails (no upgrade after a bad dump, rollback after a bad verification, a person called when
the rollback itself fails).

Every scenario asserts both what happened and what did NOT happen. The mutation list at the
bottom of the PR description names the line each check was proven to catch.
"""
from __future__ import annotations

import http.server
import json
import os
import re
import socketserver
import subprocess
import sys
import tempfile
import threading
from pathlib import Path

CANARY = "CANARY-SECRET-0123456789"


def fake_jwt() -> str:
    """A string shaped like a JWT, assembled at runtime: written out, a secret scanner flags the test file."""
    return "ey" + "J" + "a" * 20 + "." + "b" * 20 + "." + "c" * 12
SHIM = """#!{python}
import json, os, sys
tool = os.path.basename(sys.argv[0])
argv = " ".join(sys.argv[1:])
stdin = ""
if "-i" in sys.argv and "exec" in sys.argv:
    stdin = sys.stdin.read()
scn = json.load(open(os.environ["FAKE_SCENARIO"]))
with open(os.environ["FAKE_LOG"], "a") as fh:
    fh.write(tool + " " + argv + (" <stdin %d bytes>" % len(stdin) if stdin else "") + "\\n")
for i, rule in enumerate(scn.get(tool, [])):
    marker = os.path.join(os.environ["FAKE_DIR"], "marker-rolled")
    if rule.get("when") == "rolled" and not os.path.exists(marker):
        continue
    if rule.get("when") == "not-rolled" and os.path.exists(marker):
        continue
    if all(m in argv for m in rule["match"]) and not any(n in argv for n in rule.get("not", [])):
        seq = rule.get("seq")
        if seq is not None:
            cf = os.path.join(os.environ["FAKE_DIR"], "count-%s-%d" % (tool, i))
            n = int(open(cf).read()) if os.path.exists(cf) else 0
            open(cf, "w").write(str(n + 1))
            rule = seq[min(n, len(seq) - 1)]
        for eff in rule.get("effects", []):
            if eff == "mark-rolled":
                open(marker, "w").write("1")
            if eff == "fix-http":
                try:
                    os.unlink(os.path.join(os.environ["FAKE_DIR"], "broken"))
                except OSError:
                    pass
            if eff == "check-overlay":
                path = sys.argv[sys.argv.index("-f", sys.argv.index("-f") + 1) + 1]
                body = open(path).read()
                ok = oct(os.stat(path).st_mode & 0o777) == "0o600" and {canary!r} in body and "WRONG-REVISION" not in body
                open(os.path.join(os.environ["FAKE_DIR"], "overlay-ok"), "w").write("yes" if ok else "no")
        sys.stdout.write(rule.get("out", ""))
        sys.stdout.flush()
        if rule.get("sleep"):
            import time
            time.sleep(rule["sleep"])
        sys.stderr.write(rule.get("err", ""))
        sys.exit(rule.get("rc", 0))
sys.stderr.write("UNEXPECTED CALL: " + tool + " " + argv + "\\n")
sys.exit(99)
"""

DEPLOYED = [{"revision": 6, "status": "superseded"}, {"revision": 7, "status": "deployed"}]


def deploy(name, ready, want=1, image="ghcr.io/o/simpelv2-x:v0.1.0-rc52", kind="Deployment"):
    return {
        "kind": kind,
        "metadata": {"name": name, "generation": 3},
        "spec": {"replicas": want, "template": {"spec": {"containers": [{"name": "c", "image": image}]}}},
        "status": {"observedGeneration": 3, "replicas": want, "updatedReplicas": want, "readyReplicas": ready},
    }


def pod(name, restarts=0, waiting=None, last=None, owner="ReplicaSet", uid=None, finished="2999-01-01T00:00:00Z"):
    cs = {"name": "c", "restartCount": restarts, "state": {"waiting": {"reason": waiting}} if waiting else {"running": {}}}
    if last:
        cs["lastState"] = {"terminated": {"reason": last, "finishedAt": finished}}
    return {"metadata": {"name": name, "uid": uid or "uid-" + name, "ownerReferences": [{"kind": owner}]}, "status": {"containerStatuses": [cs]}}


def items(*xs):
    return json.dumps({"items": list(xs)})


def base_scenario(**over):
    s = {
        "helm": [
            {"match": ["lint"], "rc": 0},
            {"match": ["history"], "out": json.dumps(DEPLOYED)},
            {"match": ["get", "manifest"], "out": "kind: Deployment\nmetadata:\n  annotations:\n    simpel.kejaksaan.go.id/role-windows: \"true\"\n"},
            {"match": ["get", "values", "--all"], "out": json.dumps({"secretonAuth": {"enabled": False}})},
            {"match": ["get", "values"], "out": json.dumps({"global": {"imageTag": "v0.1.0-rc51"}, "secrets": {"jwt": CANARY}})},
            {"match": ["upgrade"], "effects": ["check-overlay"]},
            {"match": ["rollback"], "effects": ["fix-http", "mark-rolled"]},
        ],
        "kubectl": [
            {"match": ["exec", "postgres-0"], "out": "2549\n"},
            {"match": ["get", "deploy,sts"], "when": "rolled", "out": items(deploy("authenc", 2, 2, image="ghcr.io/o/simpelv2-x:v0.1.0-rc51"))},
            {"match": ["get", "deploy,sts"], "when": "not-rolled", "out": items(deploy("authenc", 2, 2), deploy("secreton-0", 0, 1, kind="StatefulSet"))},
            {"match": ["get", "pods"], "out": items(pod("authenc-1"), pod("authenc-2"))},
            {"match": ["logs"], "out": "INFO started\nERROR something expected 42\n"},
        ],
        "gh": [],
        "git": [],
    }
    for k, v in over.items():
        s[k] = v + s[k] if isinstance(v, list) else v
    return s


class Handler(http.server.BaseHTTPRequestHandler):
    def _github(self):
        gh = getattr(self.server, "gh", {})
        body = gh.get("statuses", []) if "/statuses" in self.path else gh.get("deployments", [])
        if gh.get("fail"):
            self.send_response(500)
            self.end_headers()
            return
        raw = json.dumps(body).encode()
        self.send_response(200)
        self.send_header("content-type", "application/json")
        self.end_headers()
        self.wfile.write(raw)

    def _answer(self):
        if self.path.startswith("/repos/"):
            return self._github()
        broken = os.path.exists(os.path.join(self.server.fake_dir, "broken"))
        pin = os.path.join(self.server.fake_dir, "pin-host")
        if os.path.exists(pin) and self.headers.get("Host") != Path(pin).read_text().strip():
            # A host-pinned gateway (production's): any other Host is a 404, whatever the path.
            self.send_response(404)
            self.end_headers()
            return
        code = {"/health": 200, "/perlengkapan/simpel/": 200, "/portal/": 200,
                "/api/v1/perlengkapan/pakaian-dinas/jenis": 401, "/api/v1/iam/users": 401,
                "/api/v1/auth/login": 422}.get(self.path, 404)
        if broken and self.path == "/health":
            code = 500
        self.send_response(code)
        self.end_headers()

    do_GET = do_POST = _answer

    def log_message(self, *a):  # keep the output quiet
        pass


class Env:
    def __init__(self, script: Path):
        self.script = script
        self.tmp = Path(tempfile.mkdtemp(prefix="deploy-selftest-"))
        self.bin = self.tmp / "bin"
        self.bin.mkdir()
        for tool in ("helm", "kubectl", "gh", "git"):
            f = self.bin / tool
            f.write_text(SHIM.format(python=sys.executable, canary=CANARY))
            f.chmod(0o755)
        (self.tmp / "runtime").mkdir()
        self.chart = self.tmp / "chart"
        self.chart.mkdir()
        self.set_values("v0.1.0-rc52", "v0.1.0")
        socketserver.TCPServer.allow_reuse_address = True
        self.httpd = socketserver.ThreadingTCPServer(("127.0.0.1", 0), Handler)
        self.httpd.fake_dir = str(self.tmp)
        threading.Thread(target=self.httpd.serve_forever, daemon=True).start()
        self.base_url = f"http://127.0.0.1:{self.httpd.server_address[1]}"

    def set_values(self, staging, production):
        for name, tag in (("values-staging.yaml", staging), ("values-production.yaml", production)):
            (self.chart / name).write_text(f"# header\nglobal:\n  # note\n  imageTag: {tag}\n  imagePullPolicy: IfNotPresent\nother:\n  imageTag: nope\n")

    def run(self, args, scenario, *, broken=False, extra_env=None):
        for f in self.tmp.glob("count-*"):
            f.unlink()
        for name in ("broken", "overlay-ok", "calls.log", "marker-rolled"):
            (self.tmp / name).unlink(missing_ok=True)
        if broken:
            (self.tmp / "broken").write_text("1")
        (self.tmp / "scenario.json").write_text(json.dumps(scenario))
        env = dict(os.environ, PATH=f"{self.bin}:{os.environ['PATH']}", FAKE_SCENARIO=str(self.tmp / "scenario.json"),
                   FAKE_LOG=str(self.tmp / "calls.log"), FAKE_DIR=str(self.tmp), XDG_RUNTIME_DIR=str(self.tmp / "runtime"), GITHUB_API_URL=self.base_url, GITHUB_TOKEN="t", **(extra_env or {}))
        env.pop("GITHUB_STEP_SUMMARY", None)
        proc = subprocess.run([sys.executable, str(self.script), *args], capture_output=True, text=True, env=env, timeout=120)
        calls = (self.tmp / "calls.log").read_text() if (self.tmp / "calls.log").exists() else ""
        return proc, calls

    def run_env(self, env_name, tag, scenario, *extra, **kw):  # kw: broken, extra_env
        args = ["run", "--env", env_name, "--tag", tag, "--base-url", self.base_url, "--chart-dir", str(self.chart),
                "--smoke-pause", "0", "--wait", "1", *extra]
        return self.run(args, scenario, **kw)

    def leftover_overlays(self):
        return list((self.tmp / "runtime").glob("simpel-carry-*"))


FAILS: list[str] = []


def check(cond: bool, what: str, detail: str = "") -> None:
    print(("  ok   " if cond else "  FAIL ") + what)
    if not cond:
        FAILS.append(what + (f"\n         {detail}" if detail else ""))


def called(calls: str, needle: str) -> bool:
    return needle in calls


def run(script: Path) -> int:
    sys.path.insert(0, str(script.parent))
    import importlib.util

    spec = importlib.util.spec_from_file_location("pipeline_under_test", script)
    pl = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(pl)
    e = Env(script)

    proc = pl.sh(["sleep", "1"], check=False, timeout=0.05)
    check(proc.returncode == 124, "a check=False timeout returns a failed proc, not a raise", proc.stderr)

    print("values file parser")
    t = e.tmp / "v.yaml"
    t.write_text("x:\n  imageTag: wrong\nglobal:\n  # imageTag: commented\n  imageTag: v1.2.3-rc4  # trailing\n  y: 1\n")
    check(pl.values_image_tag(t) == "v1.2.3-rc4", "reads global.imageTag, skips comments and other blocks")
    t.write_text("global:\n  y: 1\nnext:\n  imageTag: other\n")
    check(pl.values_image_tag(t) is None, "does not read an imageTag from the next top-level block")

    print("release pins (images a release did not rebuild)")
    workload = {
        "metadata": {"name": "web"},
        "spec": {"template": {"spec": {"containers": [
            {"name": "portal", "image": "ghcr.io/o/simpelv2-antarmuka-portal:v0.1.6"},
            {"name": "authenc", "image": "ghcr.io/o/simpelv2-layanan-authenc:v0.1.7-rc1"},
        ]}}},
    }
    live = {
        "global": {"imageTag": "v0.1.7-rc1"},
        "portal": {"image": {"name": "antarmuka-portal", "tag": "v0.1.6"}},
        "authenc": {"image": {"name": "layanan-authenc", "tag": ""}},
        "replicas": 1,
    }
    saved = (pl.helm_values, pl.required_workloads)
    try:
        pl.helm_values = lambda ns, **kw: live
        pl.required_workloads = lambda ns: [workload]
        check(pl.pinned_image_tags("ns") == {"antarmuka-portal": "v0.1.6"}, "only an image with a non-empty image.tag is a pin")
        check(pl.image_problems("ns", "v0.1.7-rc1") == [], "a pinned image is expected at its pin, the others at the release tag")
        workload["spec"]["template"]["spec"]["containers"][0]["image"] = "ghcr.io/o/simpelv2-antarmuka-portal:v0.1.7-rc1"
        got = pl.image_problems("ns", "v0.1.7-rc1")
        check(len(got) == 1 and "not v0.1.6" in got[0], "a pinned image running the release tag instead of its pin is a problem", str(got))
        workload["spec"]["template"]["spec"]["containers"][0]["image"] = "ghcr.io/o/simpelv2-antarmuka-portal:v0.1.6"
        workload["spec"]["template"]["spec"]["containers"][1]["image"] = "ghcr.io/o/simpelv2-layanan-authenc:v0.1.6"
        got = pl.image_problems("ns", "v0.1.7-rc1")
        check(len(got) == 1 and "not v0.1.7-rc1" in got[0], "an unpinned image running an older tag is a problem", str(got))
        live.pop("portal"), live.pop("authenc")
        got = pl.image_problems("ns", "v0.1.7-rc1")
        check(len(got) == 2, "without pins every image is expected at the release tag (the old behaviour)", str(got))
    finally:
        pl.helm_values, pl.required_workloads = saved
    t = e.tmp / "chart-pins"
    t.mkdir(exist_ok=True)
    (t / "values-staging.yaml").write_text("global:\n  imageTag: v0.1.0-rc1\n")
    check(pl.values_files(t, "staging") == ["-f", str(t / "values-staging.yaml")], "no pins file: only the environment values")
    (t / pl.PINS_FILE).write_text("{}\n")
    check(pl.values_files(t, "staging") == ["-f", str(t / "values-staging.yaml"), "-f", str(t / pl.PINS_FILE)], "a pins file is added after the environment values")

    print("tag ordering")
    check(pl.any_tag_key("v0.1.0-rc10") > pl.any_tag_key("v0.1.0-rc9"), "rc10 sorts after rc9 (numeric, not text)")
    check(pl.any_tag_key("v0.1.0") > pl.any_tag_key("v0.1.0-rc99"), "the final tag sorts after every rc of its version")
    check(pl.tag_key("production", "v0.1.0-rc1") is None and pl.tag_key("staging", "v0.1.0") is None, "each environment accepts only its own tag shape")

    print("log scan rules")
    check(bool(pl.scan_text("thread 'main' panicked at src/x.rs:1")), "a panic is denied")
    check(bool(pl.scan_text("FATAL:  the database system is starting up")), "FATAL is denied")
    check(not pl.scan_text("2026-12-16 17:04:55.889 UTC [60426] FATAL:  connection to client lost"),
          "a client that dropped its socket is allowed (rc3 rolled back on one)")
    check(bool(pl.scan_text('FATAL:  password authentication failed for user "postgres"')),
          "a FATAL that is not a client leaving is still denied")
    check(len(pl.allowed_text("FATAL:  connection to client lost")) == 1 and not pl.allowed_text("FATAL: boom"),
          "the allow list reports exactly the lines it dropped")
    check(bool(pl.scan_text("token=" + fake_jwt())), "a JWT-shaped token is denied")
    check(bool(pl.scan_text("scheduled data fetch every 15m")), "the integrasi server scheduler line is denied")
    check(not pl.scan_text("ERROR validation failed for user 42"), "an ordinary ERROR line is not a failure")

    print("S1 staging happy path")
    p, calls = e.run_env("staging", "v0.1.0-rc52", base_scenario(), "--reseed", "--fixtures", str(Path(__file__).parents[3] / "tests/fixtures/e2e"), "--e2e-cmd", "true")
    check(p.returncode == 0, "exit 0", p.stdout[-600:] + p.stderr[-300:])
    check(calls.index("pg_dump") < calls.index("helm upgrade"), "the dump is taken BEFORE the upgrade")
    check("--set" not in calls and "--wait" not in calls.split("helm upgrade")[1].splitlines()[0], "no --set and no --wait on helm upgrade")
    check((e.tmp / "overlay-ok").read_text() == "yes" if (e.tmp / "overlay-ok").exists() else False, "the carry overlay held the secrets, mode 0600, while helm ran")
    check(not e.leftover_overlays(), "the overlay file is gone afterwards")
    check(CANARY not in p.stdout + p.stderr + calls, "no secret value reached the output or the call log")
    check(called(calls, "psql"), "fixtures were reseeded")
    check("rollback" not in calls, "no rollback on success")

    print("S2 verification fails, previous revision is restored")
    p, calls = e.run_env("staging", "v0.1.0-rc52", base_scenario(), broken=True)
    check(p.returncode == 1, "exit 1 (failed, rolled back)", p.stdout[-500:])
    check("helm rollback simpel 7" in calls, "rolls back to the revision preflight recorded (7)")
    check("scale deployment/authenc" not in calls, "a window-aware target keeps scheduled grants and stays up")
    check("rolled back to v0.1.0-rc51" in p.stdout, "says what it restored")

    print("S2b rollback to a pre-window image stops authenc first")
    incompatible = base_scenario(
        helm=[{"match": ["get", "manifest"], "out": "kind: Deployment\n"}],
        kubectl=[
            {"match": ["delete", "hpa", "authenc-hpa"], "out": ""},
            {"match": ["scale", "deployment/authenc"], "out": ""},
            {"match": ["get", "deployment", "authenc", "jsonpath"], "out": "0 0 0"},
            {"match": ["get", "deployment", "authenc"], "out": json.dumps(deploy("authenc", 2, 2))},
            {"match": ["get", "hpa", "authenc-hpa"], "out": "apiVersion: autoscaling/v2\nkind: HorizontalPodAutoscaler\nmetadata:\n  name: authenc-hpa\n"},
            {"match": ["get", "pods", "app.kubernetes.io/name=authenc"], "out": items()},
            {"match": ["create", "secret", "authenc-jwt"], "out": "apiVersion: v1\nkind: Secret\nmetadata:\n  name: authenc-jwt\nstringData:\n  JWT_SECRET: x\n"},
            {"match": ["apply", "-f", "-"], "out": "secret/authenc-jwt configured\n"},
            {"match": ["rollout", "restart", "deployment/authenc"], "out": "deployment.apps/authenc restarted\n"},
            {"match": ["rollout", "status", "deployment/authenc"], "out": "deployment \"authenc\" successfully rolled out\n"},
            {"match": ["information_schema.columns", "column_name IN"], "out": "1\n"},
            {"match": ["count(*)", "user_roles"], "out": "0\n"},
        ],
    )
    p, calls = e.run_env("staging", "v0.1.0-rc52", incompatible, broken=True)
    check(p.returncode == 1, "incompatible target still rolls back", p.stdout[-400:])
    order = [
        calls.index("delete hpa authenc-hpa"),
        calls.index("scale deployment/authenc --replicas=0"),
        calls.index("jsonpath"),
        calls.index("psql"),
        calls.index("helm rollback"),
        calls.index("create secret generic authenc-jwt"),
    ]
    check(order == sorted(order), "stops authenc, waits for zero replicas, and revokes grants BEFORE helm rollback", calls)
    check("rollout status deployment/authenc" not in calls.split("helm rollback")[0], "the pre-rollback wait does not depend on a failed rollout status")
    check("app.kubernetes.io/name=authenc" in calls, "waits for the authenc pods to disappear", calls)
    check("create secret generic authenc-jwt" in calls, "rotates the key after the rollback restored the old Secret", calls)
    check("rollout restart deployment/authenc" in calls, "restarts authenc with the new key", calls)
    check(calls.count("psql") >= 4, "re-checks windowed grants after the rollback", calls)
    check("information_schema.columns" in calls, "checks the columns before counting", calls)
    check("count(*) FROM authenc.user_roles" in calls, "verifies no windowed grants remain after the rollback", calls)

    print("S2c pre-007 schema skips the count")
    pre007 = base_scenario(
        helm=[{"match": ["get", "manifest"], "out": "kind: Deployment\n"}],
        kubectl=[
            {"match": ["delete", "hpa", "authenc-hpa"], "out": ""},
            {"match": ["scale", "deployment/authenc"], "out": ""},
            {"match": ["get", "deployment", "authenc", "jsonpath"], "out": "0 0 0"},
            {"match": ["get", "deployment", "authenc"], "out": json.dumps(deploy("authenc", 2, 2))},
            {"match": ["get", "hpa", "authenc-hpa"], "out": "apiVersion: autoscaling/v2\nkind: HorizontalPodAutoscaler\nmetadata:\n  name: authenc-hpa\n"},
            {"match": ["get", "pods", "app.kubernetes.io/name=authenc"], "out": items()},
            {"match": ["create", "secret", "authenc-jwt"], "out": "apiVersion: v1\nkind: Secret\nmetadata:\n  name: authenc-jwt\nstringData:\n  JWT_SECRET: x\n"},
            {"match": ["apply", "-f", "-"], "out": "secret/authenc-jwt configured\n"},
            {"match": ["rollout", "restart", "deployment/authenc"], "out": "deployment.apps/authenc restarted\n"},
            {"match": ["rollout", "status", "deployment/authenc"], "out": "deployment \"authenc\" successfully rolled out\n"},
            {"match": ["information_schema.columns", "column_name IN"], "out": "0\n"},
            {"match": ["count(*)", "user_roles"], "out": "2549\n"},
        ],
    )
    p, calls = e.run_env("staging", "v0.1.0-rc52", pre007, broken=True)
    check(p.returncode == 1, "pre-007 schema does not block rollback verification", p.stdout[-400:])
    check("count(*) FROM authenc.user_roles" not in calls, "skips the count when the columns are absent", calls)

    print("S2d a pinned JWT key refuses before stopping authenc")
    pinned = base_scenario(
        helm=[
            {"match": ["get", "manifest"], "out": "kind: Deployment\n"},
            {"match": ["get", "values", "--all"], "out": json.dumps({"secretonAuth": {"enabled": False}, "secrets": {"authencJwtSecret": "a" * 64}})},
        ],
    )
    p, calls = e.run_env("staging", "v0.1.0-rc52", pinned, broken=True)
    check(p.returncode == 3, "pinned key refuses the rollback", p.stdout[-400:])
    check("delete hpa authenc-hpa" not in calls and "scale deployment/authenc" not in calls, "refuses before stopping authenc", calls)
    check("helm rollback" not in calls, "does not roll back with a pinned key", calls)

    print("S2e a failed guard restores authenc")
    guard_fail = base_scenario(
        helm=[{"match": ["get", "manifest"], "out": "kind: Deployment\n"}],
        kubectl=[
            {"match": ["delete", "hpa", "authenc-hpa"], "out": ""},
            {"match": ["scale", "deployment/authenc"], "out": ""},
            {"match": ["get", "deployment", "authenc", "jsonpath"], "out": "0 0 0"},
            {"match": ["get", "deployment", "authenc"], "out": json.dumps(deploy("authenc", 2, 2))},
            {"match": ["get", "hpa", "authenc-hpa"], "out": "apiVersion: autoscaling/v2\nkind: HorizontalPodAutoscaler\nmetadata:\n  name: authenc-hpa\n"},
            {"match": ["get", "pods", "app.kubernetes.io/name=authenc"], "out": items()},
            {"match": ["apply", "-f", "-"], "out": "horizontalpodautoscaler.autoscaling/authenc-hpa configured\n"},
            {"match": ["psql", "ON_ERROR_STOP"], "rc": 1, "err": "timeout"},
        ],
    )
    p, calls = e.run_env("staging", "v0.1.0-rc52", guard_fail, broken=True)
    check(p.returncode == 3, "failed guard needs a person", p.stdout[-400:])
    check("scale deployment/authenc --replicas=2" in calls, "restores the recorded replicas on a pre-Helm abort", calls)
    check("apply -f -" in calls, "restores the autoscaler on a pre-Helm abort", calls)
    check("helm rollback" not in calls, "does not roll back after a failed guard", calls)

    print("S2f a failed key rotation stops the legacy image")
    rotate_fail = base_scenario(
        helm=[{"match": ["get", "manifest"], "out": "kind: Deployment\n"}],
        kubectl=[
            {"match": ["delete", "hpa", "authenc-hpa"], "out": ""},
            {"match": ["scale", "deployment/authenc"], "out": ""},
            {"match": ["get", "deployment", "authenc", "jsonpath"], "out": "0 0 0"},
            {"match": ["get", "deployment", "authenc"], "out": json.dumps(deploy("authenc", 2, 2))},
            {"match": ["get", "hpa", "authenc-hpa"], "out": "apiVersion: autoscaling/v2\nkind: HorizontalPodAutoscaler\nmetadata:\n  name: authenc-hpa\n"},
            {"match": ["get", "pods", "app.kubernetes.io/name=authenc"], "out": items()},
            {"match": ["information_schema.columns", "column_name IN"], "out": "1\n"},
            {"match": ["count(*)", "user_roles"], "out": "0\n"},
            {"match": ["create", "secret", "authenc-jwt"], "rc": 1, "err": "denied"},
        ],
    )
    p, calls = e.run_env("staging", "v0.1.0-rc52", rotate_fail, broken=True)
    check(p.returncode == 3, "failed key rotation needs a person", p.stdout[-400:])
    check(calls.count("scale deployment/authenc --replicas=0") >= 2, "stops the legacy image after a failed rotation", calls)
    check("MANUAL INTERVENTION" in p.stdout and "Dump:" in p.stdout, "names the backup location when a person is needed", p.stdout[-400:])

    print("S2g a failed Helm rollback with a legacy image keeps authenc down")
    helm_fail = base_scenario(
        helm=[
            {"match": ["get", "manifest"], "out": "kind: Deployment\n"},
            {"match": ["rollback"], "rc": 1, "err": "timeout"},
        ],
        kubectl=[
            {"match": ["delete", "hpa", "authenc-hpa"], "out": ""},
            {"match": ["scale", "deployment/authenc"], "out": ""},
            {"match": ["jsonpath", "image"], "out": "ghcr.io/o/simpelv2-x:v0.0.9"},
            {"match": ["get", "deployment", "authenc", "jsonpath"], "out": "0 0 0"},
            {"match": ["get", "deployment", "authenc"], "out": json.dumps(deploy("authenc", 2, 2, image="ghcr.io/o/simpelv2-x:v0.0.9"))},
            {"match": ["get", "hpa", "authenc-hpa"], "out": "apiVersion: autoscaling/v2\nkind: HorizontalPodAutoscaler\nmetadata:\n  name: authenc-hpa\n"},
            {"match": ["get", "pods", "app.kubernetes.io/name=authenc"], "out": items()},
            {"match": ["psql", "ON_ERROR_STOP"], "out": ""},
        ],
    )
    p, calls = e.run_env("staging", "v0.1.0-rc52", helm_fail, broken=True)
    check(p.returncode == 3, "failed Helm rollback needs a person", p.stdout[-400:])
    check("scale deployment/authenc --replicas=0" in calls, "keeps a legacy image down after a failed Helm rollback", calls)
    check("scale deployment/authenc --replicas=2" not in calls, "does not resume a legacy image after a failed Helm rollback", calls)

    print("S3 the rollback does not verify either")
    sc = base_scenario(helm=[{"match": ["rollback"], "effects": ["mark-rolled"]}])
    p, calls = e.run_env("staging", "v0.1.0-rc52", sc, broken=True)
    check(p.returncode == 3, "exit 3 (a person is needed)", p.stdout[-500:])
    check("MANUAL INTERVENTION" in p.stdout and ".dump" in p.stdout, "names the dump to restore from")

    print("S4 refused before anything changes")
    def untouched(label, p, calls, code=2, dumped=False):
        check(p.returncode == code, f"{label}: exit {code}", p.stdout[-400:] + p.stderr[-200:])
        check("helm upgrade" not in calls and (dumped or "pg_dump" not in calls), f"{label}: no upgrade" + ("" if dumped else ", no dump"))

    p, calls = e.run_env("production", "v0.1.0-rc52", base_scenario())
    untouched("an rc tag to production", p, calls)
    p, calls = e.run_env("staging", "v0.1.0", base_scenario())
    untouched("a final tag to staging", p, calls)
    p, calls = e.run_env("staging", "v0.1.0-rc53", base_scenario())
    untouched("values file records another tag", p, calls)
    sc = base_scenario(helm=[{"match": ["history"], "rc": 1, "err": "Error: release: not found"}])
    p, calls = e.run_env("staging", "v0.1.0-rc52", sc)
    untouched("no Helm release (first install stays manual)", p, calls)
    check("only upgrades" in p.stdout, "no release: explains that first install is manual")
    sc = base_scenario(helm=[{"match": ["get", "values"], "not": ["--all"], "out": json.dumps({"global": {"imageTag": "v0.1.0-rc60"}, "secrets": {}})}])
    p, calls = e.run_env("staging", "v0.1.0-rc52", sc)
    untouched("downgrade", p, calls)
    p, calls = e.run_env("staging", "v0.1.0-rc52", sc, "--allow-downgrade", "--dry-run")
    check(p.returncode == 0, "downgrade passes with --allow-downgrade")
    # A LOGSCAN_* override that is empty, not a number or not positive is refused BEFORE the upgrade: it used to
    # raise a ValueError from the first pod log read, after helm upgrade and outside the rollback path.
    for nome, valor in [("LOGSCAN_READ_TIMEOUT_S", ""), ("LOGSCAN_READ_TIMEOUT_S", "abc"), ("LOGSCAN_READ_TIMEOUT_S", "0"),
                        ("LOGSCAN_LOOKUP_TIMEOUT_S", ""), ("LOGSCAN_LOOKUP_TIMEOUT_S", "-5"), ("LOGSCAN_LOOKUP_TIMEOUT_S", "1.5"),
                        ("LOGSCAN_START_WAIT_S", "nan"), ("LOGSCAN_START_POLL_S", "x")]:
        p, calls = e.run_env("staging", "v0.1.0-rc52", base_scenario(), extra_env={nome: valor})
        untouched(f"{nome}={valor!r}", p, calls)
        check(nome in p.stdout, f"{nome}={valor!r}: the refusal names the setting", p.stdout[-300:])
    sc = base_scenario(helm=[{"match": ["lint"], "rc": 1}])
    p, calls = e.run_env("staging", "v0.1.0-rc52", sc)
    untouched("helm lint fails", p, calls)
    sc = base_scenario(helm=[{"match": ["history"], "rc": 1, "err": "connection refused"}])
    p, calls = e.run_env("staging", "v0.1.0-rc52", sc)
    untouched("cluster unreachable", p, calls)
    sc = base_scenario(helm=[{"match": ["history"], "out": json.dumps([{"revision": 7, "status": "failed"}])}])
    p, calls = e.run_env("staging", "v0.1.0-rc52", sc)
    untouched("no deployed revision", p, calls)
    e.set_values("v0.1.0-rc52", "v0.1.0")
    p, calls = e.run_env("production", "v0.1.0", base_scenario(), "--reseed")
    untouched("production with --reseed", p, calls)
    check("helm" not in calls, "production with --reseed: not even a helm call")
    p, calls = e.run_env("production", "v0.1.0", base_scenario(), "--e2e-cmd", "true")
    untouched("production with --e2e-cmd", p, calls)

    print("S5 dump problems stop the upgrade")
    p, calls = e.run_env("staging", "v0.1.0-rc52", base_scenario(kubectl=[{"match": ["exec", "postgres-0"], "rc": 1, "err": "pg_dump: error"}]))
    untouched("pg_dump fails", p, calls, dumped=True)
    p, calls = e.run_env("staging", "v0.1.0-rc52", base_scenario(kubectl=[{"match": ["exec", "postgres-0"], "out": "12\n"}]))
    untouched("a 12-entry dump is not trusted", p, calls, dumped=True)

    print("S5b reseed refuses production by itself")
    try:
        pl.reseed("production", Path(__file__).parents[3] / "tests/fixtures/e2e")
        check(False, "reseed(production) raises Refused")
    except pl.Refused:
        check(True, "reseed(production) raises Refused, whatever the CLI did before it")

    print("S6 --dry-run")
    p, calls = e.run_env("staging", "v0.1.0-rc52", base_scenario(), "--dry-run")
    check(p.returncode == 0 and "pg_dump" not in calls and "helm upgrade" not in calls, "stops after preflight")

    print("S7 what verification looks at")
    for label, kube in {
        "a crash-looping pod": [{"match": ["get", "pods"], "out": items(pod("authenc-1", waiting="CrashLoopBackOff"))}],
        "an OOM-killed pod": [{"match": ["get", "pods"], "out": items(pod("authenc-1", last="OOMKilled"))}],
        "a NEW pod restarted 9 times": [{"match": ["get", "pods"], "seq": [{"out": items()}, {"out": items(pod("authenc-1", restarts=9))}]}],
        "an old image still running": [{"match": ["get", "deploy,sts"], "out": items(deploy("authenc", 2, 2, image="ghcr.io/o/simpelv2-x:v0.1.0-rc51"))}],
        "a workload that is not ready": [{"match": ["get", "deploy,sts"], "out": items(deploy("authenc", 1, 2))}],
    }.items():
        p, calls = e.run_env("staging", "v0.1.0-rc52", base_scenario(kubectl=kube))
        check(p.returncode in (1, 3) and "helm rollback" in calls, f"{label}: fails verification and rolls back", p.stdout[-300:])
    p, calls = e.run_env("staging", "v0.1.0-rc52", base_scenario(kubectl=[{"match": ["get", "deploy,sts"], "out": items()}]))
    check(p.returncode in (1, 3) and "helm rollback" in calls, "no workloads found at all is a failure, not a pass")
    sec = [{"match": ["get", "deploy,sts"], "out": items(deploy("authenc", 2, 2), deploy("secreton-0", 0, 1, kind="StatefulSet"))}]
    p, _ = e.run_env("staging", "v0.1.0-rc52", base_scenario(kubectl=sec))
    check(p.returncode == 0, "sealed Secreton does not fail a deploy while its auth is off")
    sc = base_scenario(kubectl=sec, helm=[{"match": ["get", "values", "--all"], "out": json.dumps({"secretonAuth": {"enabled": True}})}])
    p, calls = e.run_env("staging", "v0.1.0-rc52", sc)
    check(p.returncode in (1, 3) and "helm rollback" in calls, "...but does once Secreton auth is on")
    pods = [{"match": ["get", "pods"], "out": items(pod("migrate-job-x", restarts=9, owner="Job"), pod("authenc-1"))}]
    p, _ = e.run_env("staging", "v0.1.0-rc52", base_scenario(kubectl=pods))
    check(p.returncode == 0, "Job-owned pods are not judged as long-running pods")

    print("S8 e2e and log scan")
    p, calls = e.run_env("staging", "v0.1.0-rc52", base_scenario())
    check(p.returncode == 0 and "--since-time=" in calls and "--since=" not in calls,
          "the log scan reads from the moment the deploy began, not a fixed look-back", calls[-300:])
    p, calls = e.run_env("staging", "v0.1.0-rc52", base_scenario(), "--log-since", "10m")
    check("--since=10m" in calls and "--since-time=" not in calls, "an explicit duration is still honoured")
    p, calls = e.run_env("staging", "v0.1.0-rc52", base_scenario(), "--e2e-cmd", "false")
    check(p.returncode == 1 and "helm rollback" in calls, "a failing suite rolls the deploy back")
    for label, line in {"a panic": "thread 'main' panicked at src/a.rs:3", "a FATAL": "FATAL: boom",
                        "a leaked token": "auth header " + fake_jwt()}.items():
        p, calls = e.run_env("staging", "v0.1.0-rc52", base_scenario(kubectl=[{"match": ["logs"], "out": line + "\n"}]))
        check(p.returncode == 1 and "helm rollback" in calls, f"{label} in a pod log rolls the deploy back")
    # v0.1.7-rc3: a green 316-spec suite was rolled back on ONE line of this shape. Postgres reports the CLIENT
    # leaving (a browser that walked away from a request, a pod this upgrade terminated), not a fault of its
    # own, so the deploy passes — and the scan still prints the line, so a flood of them stays visible.
    disconnect = base_scenario(kubectl=[{"match": ["logs"], "out": "2026-12-16 17:04:55.889 UTC [60426] FATAL:  connection to client lost\n"}])
    p, calls = e.run_env("staging", "v0.1.0-rc52", disconnect)
    check(p.returncode == 0 and "helm rollback" not in calls,
          "a client that dropped its socket does not fail the deploy", p.stdout[-400:])
    check("allowed (postgres reporting a client that dropped its socket)" in p.stdout,
          "...and the scan still reports the line it allowed", p.stdout[-400:])

    print("S8b devin review of #1127: the failure paths")
    # a command that outlives its timeout is a failure of the step, and the step has changed the cluster
    slow = base_scenario(helm=[{"match": ["upgrade"], "sleep": 4}])
    p, calls = e.run_env("staging", "v0.1.0-rc52", slow, extra_env={"DEPLOY_UPGRADE_TIMEOUT_S": "1"})
    check(p.returncode == 1 and "helm rollback simpel 7" in calls, "a helm upgrade that times out is rolled back, not abandoned", p.stdout[-400:] + p.stderr[-400:])
    check("Traceback" not in p.stderr, "...without a traceback")
    # a pod log that cannot be read is not a clean log
    unread = base_scenario(kubectl=[{"match": ["logs"], "rc": 1, "err": "forbidden: cannot get pods/log"}])
    p, calls = e.run_env("staging", "v0.1.0-rc52", unread)
    check(p.returncode == 1 and "helm rollback" in calls, "a log that could not be read fails the deploy (fail closed)", p.stdout[-300:])
    # ...but a pod that is GONE has no log to read. A rolling upgrade terminates the old ReplicaSet's pods while
    # the scan runs: v0.1.2 was rolled back from production once because the scan listed such a pod and then
    # asked for a log that went with it ("pods ... not found"). Only a pod the cluster itself says is gone is
    # skipped; one that exists, or whose existence cannot be read, still fails closed.
    nf = 'Error from server (NotFound): pods "authenc-2" not found'
    gone = base_scenario(kubectl=[{"match": ["logs", "authenc-2"], "rc": 1, "err": nf},
                                  {"match": ["get", "pod", "authenc-2"], "rc": 1, "err": nf}])
    p, calls = e.run_env("staging", "v0.1.0-rc52", gone)
    check(p.returncode == 0 and "helm rollback" not in calls, "a pod that vanished during the rollout does not fail the log scan", p.stdout[-400:])
    # ...but the lines kubectl ALREADY returned are a log like any other. `--all-containers` reads the containers
    # one after another, so a pod with a sidecar can hand back the first container's lines and then fail on the
    # next one: skipping the whole read throws those lines away, and a FATAL in them no longer stops the release
    # (review of #1203). The NotFound excuses the read that failed, not the findings of the reads that worked.
    partial = base_scenario(kubectl=[{"match": ["logs", "authenc-2"], "rc": 1, "out": "FATAL: write failed\n", "err": nf},
                                     {"match": ["get", "pod", "authenc-2"], "rc": 1, "err": nf}])
    p, calls = e.run_env("staging", "v0.1.0-rc52", partial)
    check(p.returncode == 1 and "helm rollback" in calls and "FATAL" in p.stdout,
          "a FATAL already returned by a pod that then vanished still fails the deploy", p.stdout[-400:])
    clean_partial = base_scenario(kubectl=[{"match": ["logs", "authenc-2"], "rc": 1, "out": "INFO started\n", "err": nf},
                                           {"match": ["get", "pod", "authenc-2"], "rc": 1, "err": nf}])
    p, calls = e.run_env("staging", "v0.1.0-rc52", clean_partial)
    check(p.returncode == 0 and "helm rollback" not in calls,
          "a clean partial log from a pod that then vanished does not fail the deploy", p.stdout[-400:])
    partial_exists = base_scenario(kubectl=[{"match": ["logs", "authenc-2"], "rc": 1, "out": "FATAL: write failed\n", "err": "forbidden: cannot get pods/log"},
                                            {"match": ["get", "pod", "authenc-2"], "rc": 0, "out": "pod/authenc-2\n"}])
    p, calls = e.run_env("staging", "v0.1.0-rc52", partial_exists)
    check(p.returncode == 1 and "FATAL" in p.stdout,
          "a pod that still exists reports the FATAL it returned, not only that its log could not be read", p.stdout[-400:])
    exists = base_scenario(kubectl=[{"match": ["logs", "authenc-2"], "rc": 1, "err": "forbidden: cannot get pods/log"},
                                    {"match": ["get", "pod", "authenc-2"], "rc": 0, "out": "pod/authenc-2\n"}])
    p, calls = e.run_env("staging", "v0.1.0-rc52", exists)
    check(p.returncode == 1 and "helm rollback" in calls, "a pod that still exists but whose log cannot be read still fails the deploy", p.stdout[-300:])
    unsure = base_scenario(kubectl=[{"match": ["logs", "authenc-2"], "rc": 1, "err": nf},
                                    {"match": ["get", "pod", "authenc-2"], "rc": 1, "err": "Unable to connect to the server: connection refused"}])
    p, calls = e.run_env("staging", "v0.1.0-rc52", unsure)
    check(p.returncode == 1 and "helm rollback" in calls, "a pod whose existence cannot be read is not assumed gone", p.stdout[-300:])
    # A pod that is still STARTING has no log yet. Rolling a StatefulSet (secreton) restarts its pods one after
    # another and the scan runs while one of them is in ContainerCreating: v0.1.2 and v0.1.3 were each rolled
    # back from production because the scan asked for that log once, got "is waiting to start", and failed
    # closed. A pod that is starting is waited for (bounded); one that never starts still fails the deploy.
    wait = 'Error from server (BadRequest): container "authenc" in pod "authenc-2" is waiting to start: ContainerCreating'
    fast = {"LOGSCAN_START_WAIT_S": "5", "LOGSCAN_START_POLL_S": "0"}
    starting = base_scenario(kubectl=[{"match": ["logs", "authenc-2"], "seq": [
        {"rc": 1, "err": wait}, {"rc": 1, "err": wait}, {"rc": 0, "out": "INFO started\n"}]}])
    p, calls = e.run_env("staging", "v0.1.0-rc52", starting, extra_env=fast)
    check(p.returncode == 0 and "helm rollback" not in calls,
          "a pod that is still starting is waited for, not failed on its first unreadable log", p.stdout[-400:] + p.stderr[-300:])
    check(calls.count("logs authenc-2") >= 3, "...and its log is asked for again until it can be read", calls[-400:])
    never = base_scenario(kubectl=[{"match": ["logs", "authenc-2"], "rc": 1, "err": wait}])
    p, calls = e.run_env("staging", "v0.1.0-rc52", never, extra_env={"LOGSCAN_START_WAIT_S": "0", "LOGSCAN_START_POLL_S": "0"})
    check(p.returncode == 1 and "helm rollback" in calls and "waiting to start" in p.stdout,
          "a pod that never starts still fails the deploy, and says why", p.stdout[-400:])
    # a `kubectl logs` that never answers must not hold the deploy forever: the read is bounded, and one that
    # timed out is an unreadable log, which fails the deploy like any other.
    hung = base_scenario(kubectl=[{"match": ["logs", "authenc-2"], "sleep": 30, "out": "INFO started\n"}])
    p, calls = e.run_env("staging", "v0.1.0-rc52", hung, extra_env={"LOGSCAN_READ_TIMEOUT_S": "1"})
    check(p.returncode == 1 and "helm rollback" in calls and "could not be read" in p.stdout and "timed out" in p.stdout,
          "a log read that hangs is cut off and fails the deploy, not waited for", p.stdout[-400:] + p.stderr[-300:])
    # A FATAL the log read had ALREADY returned must survive the timeout that follows it: one container answers,
    # the next one stalls, the read is cut off, and then the pod turns out to be gone. Without the partial
    # output there is neither a FATAL nor an unreadable log, and the deploy passes.
    fatal_then_hang = base_scenario(kubectl=[{"match": ["logs", "authenc-2"], "sleep": 30, "out": "FATAL: write failed\n"},
                                             {"match": ["get", "pod", "authenc-2"], "rc": 1, "err": nf}])
    p, calls = e.run_env("staging", "v0.1.0-rc52", fatal_then_hang, extra_env={"LOGSCAN_READ_TIMEOUT_S": "1"})
    check(p.returncode == 1 and "helm rollback" in calls and "FATAL" in p.stdout,
          "a FATAL returned before a log read timed out still fails the deploy, even when the pod is then gone", p.stdout[-400:] + p.stderr[-300:])
    # The existence lookup is bounded too: an API server that stalls on it must not keep the deploy from rolling back.
    hung_lookup = base_scenario(kubectl=[{"match": ["logs", "authenc-2"], "rc": 1, "err": nf},
                                         {"match": ["get", "pod", "authenc-2"], "sleep": 30, "rc": 1, "err": nf}])
    p, calls = e.run_env("staging", "v0.1.0-rc52", hung_lookup, extra_env={"LOGSCAN_LOOKUP_TIMEOUT_S": "1"})
    check(p.returncode == 1 and "helm rollback" in calls and "could not be read" in p.stdout,
          "a pod lookup that hangs is cut off and the log counts as unreadable, so the deploy rolls back", p.stdout[-400:] + p.stderr[-300:])
    fatal_after = base_scenario(kubectl=[{"match": ["logs", "authenc-2"], "seq": [
        {"rc": 1, "err": wait}, {"rc": 0, "out": "FATAL: write failed\n"}]}])
    p, calls = e.run_env("staging", "v0.1.0-rc52", fatal_after, extra_env=fast)
    check(p.returncode == 1 and "FATAL" in p.stdout, "a FATAL logged once the pod has started still fails the deploy", p.stdout[-400:])
    # the cluster cannot be read while the ROLLBACK is verified: a person is needed, with the dump named
    sc = base_scenario(kubectl=[{"match": ["get", "deploy,sts"], "when": "rolled", "rc": 1, "err": "connection refused"}])
    p, calls = e.run_env("staging", "v0.1.0-rc52", sc, broken=True)
    check(p.returncode == 3 and "MANUAL INTERVENTION" in p.stdout and ".dump" in p.stdout, "an unreadable cluster after rollback is exit 3, not a traceback", p.stdout[-400:] + p.stderr[-300:])
    check("Traceback" not in p.stderr, "...and no traceback")
    # the secret scan prints the line it found: never the token in it
    p, calls = e.run_env("staging", "v0.1.0-rc52", base_scenario(kubectl=[{"match": ["logs"], "out": "auth header " + fake_jwt() + "\n"}]))
    check(p.returncode == 1 and "<token redacted>" in p.stdout, "the finding says a token was found", p.stdout[-300:])
    check(fake_jwt() not in p.stdout + p.stderr + calls, "the token itself is not in the deploy log")
    # the latest revision is a FAILED one: the tag and the secrets come from the revision that runs
    hist = [{"revision": 6, "status": "superseded"}, {"revision": 7, "status": "deployed"}, {"revision": 8, "status": "failed"}]
    sc = base_scenario(helm=[
        {"match": ["history"], "out": json.dumps(hist)},
        {"match": ["get", "values", "--revision", "7"], "not": ["--all"], "out": json.dumps({"global": {"imageTag": "v0.1.0-rc51"}, "secrets": {"jwt": CANARY}})},
        {"match": ["get", "values"], "not": ["--all", "--revision"], "out": json.dumps({"global": {"imageTag": "v0.1.0-rc52"}, "secrets": {"jwt": "WRONG-REVISION"}})},
    ])
    p, calls = e.run_env("staging", "v0.1.0-rc53", sc, broken=True)
    e.set_values("v0.1.0-rc53", "v0.1.0")
    p, calls = e.run_env("staging", "v0.1.0-rc53", sc, broken=True)
    check(p.returncode == 1 and "rolled back to v0.1.0-rc51" in p.stdout, "after a failed revision the rollback is verified against the tag of revision 7", p.stdout[-400:])
    check("--revision 7" in calls, "values are read from the deployed revision")
    p, calls = e.run_env("staging", "v0.1.0-rc53", sc)
    check((e.tmp / "overlay-ok").read_text() == "yes", "the carry overlay holds the secrets of revision 7, not of the failed one")
    e.set_values("v0.1.0-rc52", "v0.1.0")
    # restarts are judged by what changed DURING the deploy
    old_pod = lambda n: [{"match": ["get", "pods"], "out": items(pod("postgres-0", restarts=n, owner="StatefulSet", uid="u-pg", last="OOMKilled", finished="2020-01-01T00:00:00Z"))}]
    p, calls = e.run_env("staging", "v0.1.0-rc52", base_scenario(kubectl=old_pod(9)))
    check(p.returncode == 0, "a database pod with an old restart history (and an old OOM kill) does not fail a healthy deploy", p.stdout[-300:])
    grows = [{"match": ["get", "pods"], "seq": [{"out": items(pod("postgres-0", restarts=1, owner="StatefulSet", uid="u-pg"))}, {"out": items(pod("postgres-0", restarts=9, owner="StatefulSet", uid="u-pg"))}]}]
    p, calls = e.run_env("staging", "v0.1.0-rc52", base_scenario(kubectl=grows))
    check(p.returncode in (1, 3) and "helm rollback" in calls, "...but one that restarted 8 times DURING the deploy does")
    new_oom = [{"match": ["get", "pods"], "out": items(pod("authenc-1", last="OOMKilled", finished="2999-01-01T00:00:00Z"))}]
    p, calls = e.run_env("staging", "v0.1.0-rc52", base_scenario(kubectl=new_oom))
    check(p.returncode in (1, 3) and "helm rollback" in calls, "an OOM kill after the deploy started fails it")
    p, calls = e.run_env("staging", "v0.1.0-rc52", base_scenario(kubectl=[{"match": ["get", "pods"], "rc": 1, "err": "forbidden"}]))
    check(p.returncode == 2 and "helm upgrade" not in calls, "pods that cannot be read BEFORE the upgrade: refused, nothing changed")

    print("S9 production")
    prod = [{"match": ["get", "deploy,sts"], "when": "not-rolled", "out": items(deploy("authenc", 2, 2, image="ghcr.io/o/simpelv2-x:v0.1.0"))}]
    p, calls = e.run_env("production", "v0.1.0", base_scenario(kubectl=prod, helm=[{"match": ["get", "values"], "not": ["--all"], "out": json.dumps({"global": {"imageTag": "v0.0.9"}, "secrets": {"jwt": CANARY}})}]))
    check(p.returncode == 0 and "helm upgrade" in calls and "simpelv2-production" in calls, "production upgrades in its own namespace")
    check("psql" not in calls, "production never reseeds")

    print("S10 promote-guard")
    SHA = "abc12345deadbeef"

    def guard(tag, *, tags="v0.1.0 v0.1.0-rc51\n", status="success", deployments="default", api_down=False):
        if deployments == "default":
            deployments = [{"id": 11, "sha": SHA, "ref": "v0.1.0-rc51"}]
        e.httpd.gh = {"deployments": deployments, "statuses": [{"state": status}], "fail": api_down}
        sc = {
            "git": [{"match": ["rev-list"], "out": SHA + "\n"}, {"match": ["--points-at"], "out": tags}],
            "helm": [], "kubectl": [], "gh": [],
        }
        return e.run(["promote-guard", "--tag", tag, "--repo", "o/r"], sc)

    p, calls = guard("v0.1.0")
    check(p.returncode == 0 and p.stdout.strip().splitlines()[-1] == "v0.1.0-rc51", "ok: the commit of an rc whose staging deployment is the newest and succeeded")
    check("helm" not in calls and "kubectl" not in calls and "gh " not in calls, "the guard needs neither the cluster nor the gh CLI")
    p, _ = guard("v0.1.0", deployments=[{"id": 11, "sha": SHA, "ref": "refs/tags/v0.1.0-rc51"}])
    check(p.returncode == 0, "a deployment ref spelled refs/tags/<rc> is understood")
    p, _ = guard("v0.1.0-rc51")
    check(p.returncode == 2, "an rc tag is not a final tag")
    p, _ = guard("v0.1.0", tags="v0.1.0\n")
    check(p.returncode == 2, "refused: no rc on that commit")
    # the newest staging deployment is that other rc at the same commit, so only the version match can refuse it
    p, _ = guard("v0.1.0", tags="v0.1.0 v0.2.0-rc1\n", deployments=[{"id": 11, "sha": SHA, "ref": "v0.2.0-rc1"}])
    check(p.returncode == 2, "refused: the rc belongs to another version")
    p, _ = guard("v0.1.0", status="failure")
    check(p.returncode == 2, "refused: the staging deployment did not succeed")
    p, _ = guard("v0.1.0", status="in_progress")
    check(p.returncode == 2, "refused: the staging deployment has not finished")
    p, _ = guard("v0.1.0", deployments=[])
    check(p.returncode == 2, "refused: staging has no recorded deployment")
    p, _ = guard("v0.1.0", api_down=True)
    check(p.returncode == 2 and "not guessing" in p.stdout, "refused, not guessed, when GitHub cannot be read")
    p, _ = guard("v0.1.0", deployments=[{"id": 12, "sha": "ffff0000ffff0000", "ref": "v0.1.0-rc52"}, {"id": 11, "sha": SHA, "ref": "v0.1.0-rc51"}])
    check(p.returncode == 2, "refused: a newer rc has been deployed to staging since")

    print("S10b promote-guard --source-tag (approval-first: the final tag does not exist yet)")
    OTHER = "ffff0000ffff0000"

    def source_guard(source="v0.1.0-rc51", *, target="absent", status="success", deployments="default", api_down=False):
        if deployments == "default":
            deployments = [{"id": 11, "sha": SHA, "ref": source}]
        e.httpd.gh = {"deployments": deployments, "statuses": [{"state": status}], "fail": api_down}
        target_tag = source.rsplit("-rc", 1)[0]
        if target == "absent":
            target_rule = {"match": ["rev-list", target_tag], "rc": 1, "err": "fatal: ambiguous argument"}
        elif target == "same":
            target_rule = {"match": ["rev-list", target_tag], "out": SHA + "\n"}
        else:
            target_rule = {"match": ["rev-list", target_tag], "out": OTHER + "\n"}
        sc = {
            "git": [{"match": ["rev-list", source], "out": SHA + "\n"}, target_rule],
            "helm": [], "kubectl": [], "gh": [],
        }
        return e.run(["promote-guard", "--source-tag", source, "--repo", "o/r"], sc)

    p, calls = source_guard()
    check(p.returncode == 0 and p.stdout.strip().splitlines()[-1] == "v0.1.0-rc51",
          "ok: the rc passed staging and the final tag may be created after approval")
    check("helm" not in calls and "kubectl" not in calls and "gh " not in calls,
          "the source guard needs neither the cluster nor the gh CLI")
    p, _ = source_guard(target="same")
    check(p.returncode == 0 and "retry" in p.stdout, "ok: a final tag already at the same commit is a retry")
    p, _ = source_guard(target="other")
    check(p.returncode == 2, "refused: the final tag exists at another commit")
    p, _ = source_guard(source="v0.1.0")
    check(p.returncode == 2, "refused: --source-tag must be an rc tag")
    p, _ = source_guard(deployments=[{"id": 11, "sha": SHA, "ref": "v0.1.0-rc52"}])
    check(p.returncode == 2, "refused: staging's newest deployment is a different rc")
    p, _ = source_guard(status="failure")
    check(p.returncode == 2, "refused: the staging deployment did not succeed")
    p, _ = source_guard(deployments=[])
    check(p.returncode == 2, "refused: staging has no recorded deployment")
    p, _ = source_guard(api_down=True)
    check(p.returncode == 2 and "not guessing" in p.stdout, "refused, not guessed, when GitHub cannot be read")
    # A candidate that is prepared and built but never reaches the cluster leaves no staging record. The
    # guard reads records, not tags, so the earlier candidate's approval still passes — which is what makes
    # it safe for release.yml to refuse a superseding candidate in a job that names no environment.
    p, _ = source_guard(deployments=[{"id": 11, "sha": SHA, "ref": "v0.1.0-rc51"}])
    check(p.returncode == 0, "ok: a refused candidate left no record, so the earlier rc still passes")
    p, _ = source_guard(deployments=[{"id": 12, "sha": OTHER, "ref": "v0.1.0-rc52"}, {"id": 11, "sha": SHA, "ref": "v0.1.0-rc51"}])
    check(p.returncode == 2, "refused: only a deployment, not a prepared tag, moves staging on")

    print("S11 the smoke checks reach a host-pinned ingress by naming the host")
    host = "simpel.kejaksaan.go.id"
    (e.tmp / "pin-host").write_text(host)
    problems = pl.smoke(e.base_url, attempts=1, pause=0)
    check(bool(problems) and all("HTTP 404" in x for x in problems), "without a Host header the pinned ingress answers every check with a 404", str(problems))
    check(pl.smoke(e.base_url, attempts=1, pause=0, host_header=host) == [], "with the Host header every check gets the answer it expects")
    check(pl.smoke(e.base_url, attempts=1, pause=0, host_header="other.example") != [], "a wrong Host header is still caught")
    p, _ = e.run(["smoke", "--base-url", e.base_url, "--host-header", host, "--attempts", "1", "--pause", "0"], base_scenario())
    check(p.returncode == 0 and "smoke ok" in p.stdout, "the smoke subcommand exits 0 when every check passes", p.stdout[-300:])
    p, _ = e.run(["smoke", "--base-url", e.base_url, "--attempts", "1", "--pause", "0"], base_scenario())
    check(p.returncode == 1 and "HTTP 404" in p.stdout, "...and exits 1 naming the failed checks when they do not", p.stdout[-300:])
    p, _ = e.run(["smoke", "--base-url", e.base_url, "--attempts", "1", "--pause", "0"], base_scenario(), extra_env={"SMOKE_HOST": host})
    check(p.returncode == 0, "SMOKE_HOST in the environment does the same as the flag", p.stdout[-300:])
    p, _ = e.run_env("staging", "v0.1.0-rc52", base_scenario(), "--host-header", host)
    check(p.returncode == 0, "a deploy verifies through the Host header", p.stdout[-400:])
    p, _ = e.run_env("staging", "v0.1.0-rc52", base_scenario())
    check(p.returncode == 3 and "did not verify" in p.stdout, "without it the same healthy deploy fails and so does the rollback: the failure v0.1.1 hit", p.stdout[-400:])
    (e.tmp / "pin-host").unlink()

    print("S11b a smoke address that cannot work is refused before anything changes")
    bad_urls = ["istio-ingressgateway.istio-system.svc.cluster.local", "127.0.0.1:8080", "ftp://10.1.7.121", "http://", "", "http://10.1.7.121:notaport"]
    for bad in bad_urls:
        p, calls = e.run(["run", "--env", "staging", "--tag", "v0.1.0-rc52", "--base-url", bad, "--chart-dir", str(e.chart), "--smoke-pause", "0", "--wait", "1"], base_scenario())
        check(p.returncode == 2 and "REFUSED" in p.stdout and "Traceback" not in p.stdout + p.stderr, f"run refuses the address {bad!r} (exit 2, no traceback)", (p.stdout + p.stderr)[-300:])
        check("helm upgrade" not in calls and "pg_dump" not in calls and "helm rollback" not in calls, f"...and touched nothing for {bad!r}: no dump, no upgrade, no rollback", calls[-300:])
    for bad_host in ["bad host", "a\r\nX-Evil: 1", "http://x", "-leading.example", "x/y"]:
        p, calls = e.run(["run", "--env", "staging", "--tag", "v0.1.0-rc52", "--base-url", e.base_url, "--host-header", bad_host, "--chart-dir", str(e.chart), "--smoke-pause", "0", "--wait", "1"], base_scenario())
        check(p.returncode == 2 and "helm upgrade" not in calls, f"run refuses the Host header {bad_host!r} before the upgrade")
    p, _ = e.run(["smoke", "--base-url", "istio-ingressgateway.istio-system.svc.cluster.local", "--attempts", "1", "--pause", "0"], base_scenario())
    check(p.returncode == 2 and "Traceback" not in p.stdout + p.stderr, "the smoke subcommand refuses an address without a scheme (exit 2, no traceback)", p.stdout[-300:] + p.stderr[-300:])
    try:
        got = pl.smoke("istio-ingressgateway.istio-system.svc.cluster.local", attempts=1, pause=0)
        check(bool(got) and all("ValueError" in x for x in got), "smoke() itself reports a scheme-less address as failed checks instead of raising", str(got))
    except Exception as exc:  # noqa: BLE001
        check(False, "smoke() itself reports a scheme-less address as failed checks instead of raising", repr(exc))
    refused = pl.smoke("http://127.0.0.1:1", attempts=1, pause=0)
    check(bool(refused) and all("URLError" in x and "refused" in x.lower() for x in refused), "a failed check names its REASON, not just the exception type", str(refused[:1]))
    unresolved = pl.smoke("http://no-such-host.invalid", attempts=1, pause=0)
    check(bool(unresolved) and all("URLError" in x and ("not known" in x or "resolution" in x.lower() or "nodename" in x.lower() or "Errno" in x) for x in unresolved), "...a name that does not resolve says so", str(unresolved[:1]))
    check(pl.check_smoke_target("http://10.1.7.121") is None and pl.check_smoke_target("https://simpel.kejaksaan.go.id", "simpel.kejaksaan.go.id") is None
          and pl.check_smoke_target("http://istio-ingressgateway.istio-system.svc.cluster.local", "simpel.kejaksaan.go.id:8080") is None, "the addresses and hosts this project uses are accepted")

    e.httpd.shutdown()
    if FAILS:
        print(f"\n{len(FAILS)} check(s) failed:")
        for f in FAILS:
            print(" -", f)
        return 1
    print("\nall deploy pipeline self-tests passed")
    return 0
