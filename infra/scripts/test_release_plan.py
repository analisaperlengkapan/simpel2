#!/usr/bin/env python3
"""Tests for release-plan.py: which images a release builds and which it reuses.

The path classification runs against the REAL crate graph and ci-scope.json of this checkout (that is the
point: the plan must follow the graph, not a list written here). The baseline logic runs against injected
git functions so no tag has to exist.
"""
from __future__ import annotations

import importlib.util
import sys
import unittest
from pathlib import Path

ROOT = Path(__file__).resolve().parents[2]
_spec = importlib.util.spec_from_file_location("release_plan", ROOT / "infra" / "scripts" / "release-plan.py")
rp = importlib.util.module_from_spec(_spec)
sys.modules["release_plan"] = rp
_spec.loader.exec_module(rp)  # type: ignore[union-attr]

CAT = rp.catalogue(ROOT)
NAMES = [c["name"] for c in CAT]
KEYS = rp.chart_keys(ROOT)
FRONTENDS = {"antarmuka-portal", "antarmuka-perlengkapan"}


def images(paths: list[str]) -> set[str]:
    return set(rp.images_for_paths(paths, ROOT, CAT))


class PathClassification(unittest.TestCase):
    def test_a_portal_change_builds_only_the_portal(self):
        self.assertEqual(images(["antarmuka/portal/src/app.rs"]), {"antarmuka-portal"})

    def test_a_ui_library_change_builds_both_frontends_and_no_backend(self):
        self.assertEqual(images(["lib/ui/src/lib.rs"]), FRONTENDS)

    def test_the_core_library_builds_everything_that_depends_on_it(self):
        self.assertEqual(images(["lib/core/src/authz.rs"]), set(NAMES))

    def test_root_manifests_and_the_lockfile_build_everything(self):
        for path in ("Cargo.lock", "Cargo.toml", "rust-toolchain.toml", ".dockerignore", ".cargo/config.toml"):
            self.assertEqual(images([path]), set(NAMES), path)

    def test_the_release_workflow_itself_builds_everything(self):
        self.assertEqual(images([".github/workflows/release.yml"]), set(NAMES))

    def test_a_dockerfile_builds_its_own_image(self):
        self.assertEqual(images(["antarmuka/portal/Dockerfile"]), {"antarmuka-portal"})
        self.assertEqual(images(["layanan/authenc/Dockerfile"]), {"layanan-authenc"})

    def test_a_script_a_dockerfile_runs_builds_the_images_that_run_it(self):
        # ci-scope calls these "e2e only"; the frontend Dockerfiles run them.
        self.assertEqual(images(["infra/scripts/csp-script-hashes.py"]), FRONTENDS)
        self.assertEqual(images(["infra/scripts/preseed-trunk-tools.sh"]), FRONTENDS)

    def test_what_never_reaches_an_image_builds_nothing(self):
        for path in (
            "README.md", "docs/adr/0006-frontend-tetap-csr.md", "tests/fixtures/e2e/seed.sql",
            "antarmuka/portal/tests/e2e/portal-pwa.spec.ts", "infra/helm/simpel/values-staging.yaml",
            "infra/scripts/deploy/pipeline.py", ".github/workflows/ci.yml", ".github/workflows/promote.yml",
            ".github/ci-scope.json", "infra/scripts/ci-scope.py",
        ):
            self.assertEqual(images([path]), set(), path)

    def test_an_unclassified_path_builds_everything(self):
        self.assertEqual(images(["weird/thing.bin"]), set(NAMES))

    def test_a_mixed_change_is_the_union(self):
        self.assertEqual(
            images(["antarmuka/portal/src/app.rs", "docs/x.md", "layanan/secreton/secreton.toml"]),
            {"antarmuka-portal", "layanan-secreton"},
        )


def plan(*, show, sha=None, diff=None, baseline="v0.1.6", exists_fn=None):
    sha = sha or (lambda tag, root: f"sha-{tag}")
    diff = diff or (lambda base, target, root: [])
    return rp.make_plan(ROOT, baseline_ref=baseline, diff_fn=diff, sha_fn=sha, show_fn=show, exists_fn=exists_fn)


def production(tag: str, pins: str | None = None):
    def show(ref, rel, root):
        if rel == rp.PRODUCTION_REL:
            return f"global:\n  imageTag: {tag}\n  other: 1\n"
        if rel == rp.PINS_REL:
            return pins
        return None
    return show


class BaselineLogic(unittest.TestCase):
    def test_nothing_changed_reuses_every_image_at_its_baseline_tag(self):
        p = plan(show=production("v0.1.6"))
        self.assertEqual(p["affected"], [])
        self.assertEqual(p["reuse"], {n: "v0.1.6" for n in NAMES})

    def test_a_portal_only_change_builds_one_image_and_reuses_five(self):
        p = plan(show=production("v0.1.6"), diff=lambda b, t, r: ["antarmuka/portal/src/app.rs"])
        self.assertEqual(p["affected"], ["antarmuka-portal"])
        self.assertEqual(set(p["reuse"]), set(NAMES) - {"antarmuka-portal"})
        self.assertTrue(all(tag == "v0.1.6" for tag in p["reuse"].values()))

    def test_each_image_is_measured_from_the_release_it_actually_runs(self):
        pins = rp.render_pins({"layanan-integrasi": "v0.1.5"}, KEYS)
        seen: dict[str, list[str]] = {}

        def diff(base, target, root):
            seen.setdefault(base, [])
            return {"sha-v0.1.5": ["layanan/secreton/secreton.toml"], "sha-v0.1.6": []}[base]

        p = plan(show=production("v0.1.6", pins), diff=diff)
        # integrasi runs v0.1.5, so the change since v0.1.5 is judged for IT; the rest run v0.1.6.
        self.assertEqual(set(seen), {"sha-v0.1.5", "sha-v0.1.6"})
        self.assertEqual(p["affected"], [])
        self.assertEqual(p["reuse"]["layanan-integrasi"], "v0.1.5")
        self.assertEqual(p["reuse"]["antarmuka-portal"], "v0.1.6")

    def test_no_baseline_builds_everything(self):
        p = rp.make_plan(ROOT, baseline_ref=None, show_fn=production("v0.1.6"))
        self.assertEqual(p["affected"], NAMES)
        self.assertEqual(p["reuse"], {})

    def test_an_unreadable_baseline_builds_everything(self):
        p = plan(show=lambda ref, rel, root: None)
        self.assertEqual(p["affected"], NAMES)

    def test_broken_pins_in_the_baseline_build_everything(self):
        p = plan(show=production("v0.1.6", "not a pins file\n"))
        self.assertEqual(p["affected"], NAMES)

    def test_a_baseline_that_is_not_a_final_git_tag_builds_the_image(self):
        p = plan(show=production("v0.1.6-rc1"))
        self.assertEqual(p["affected"], NAMES)

    def test_a_baseline_tag_git_does_not_know_builds_the_image(self):
        p = plan(show=production("v0.1.6"), sha=lambda tag, root: None)
        self.assertEqual(p["affected"], NAMES)

    def test_a_docs_only_release_builds_nothing(self):
        p = plan(show=production("v0.1.6"), diff=lambda b, t, r: ["docs/x.md", "README.md"])
        self.assertEqual(p["affected"], [])


def fake_github(deployments: dict[str, list[tuple[int, str]]]):
    """A GitHub API stand-in. `deployments` maps a ref to its runs, NEWEST FIRST, as (id, status state)."""
    flat = []
    states = {}
    for ref, runs in deployments.items():
        for dep_id, state in runs:
            flat.append((dep_id, ref))
            states[dep_id] = state
    flat.sort(reverse=True)  # the API lists the newest deployment first

    def get(path: str):
        if "/deployments?environment=production" in path:
            return [{"id": i, "ref": ref} for i, ref in flat]
        dep_id = int(path.split("/deployments/")[1].split("/")[0])
        return [{"state": states[dep_id]}]

    return get


class Args:
    """What the command line hands to resolve_baseline."""

    def __init__(self, baseline=None, repo=None, no_verify=False):
        self.baseline, self.repo, self.no_verify = baseline, repo, no_verify
        self.target, self.exclude_tag = "HEAD", None


class Nothing:
    """A subprocess stand-in for "git remote and gh find nothing"."""

    returncode = 1
    stdout = ""
    stderr = ""


def no_tools(cmd, **kw):
    return Nothing()


def answering(stdout: str, code: int = 0, stderr: str = ""):
    out = type("Done", (), {"returncode": code, "stdout": stdout, "stderr": stderr})
    return lambda cmd, **kw: out()


class VerifiedBaseline(unittest.TestCase):
    """A final git tag only TRIGGERS promotion. The baseline is the newest one production actually took."""

    TAGS = ["v0.1.8", "v0.1.7", "v0.1.6", "v0.1.5"]  # newest first, all reachable

    def tags(self, target, root):
        return list(self.TAGS)

    def test_a_newer_tag_whose_promotion_failed_is_not_the_baseline(self):
        get = fake_github({
            "v0.1.8": [(80, "failure")],
            "v0.1.7": [(70, "error")],
            "v0.1.6": [(60, "success")],
            "v0.1.5": [(50, "success")],
        })
        ok = rp.production_succeeded_tags("o/r", get)
        self.assertEqual(ok, {"v0.1.6", "v0.1.5"})
        self.assertEqual(rp.latest_final_tag("HEAD", None, ROOT, verified=ok.__contains__, tags_fn=self.tags), "v0.1.6")

    def test_nothing_promoted_means_no_baseline_and_everything_is_built(self):
        ok = rp.production_succeeded_tags("o/r", fake_github({"v0.1.8": [(80, "failure")]}))
        self.assertEqual(ok, set())
        tag = rp.latest_final_tag("HEAD", None, ROOT, verified=ok.__contains__, tags_fn=self.tags)
        self.assertIsNone(tag)
        p = rp.make_plan(ROOT, baseline_ref=tag, show_fn=production("v0.1.6"))
        self.assertEqual(p["affected"], NAMES)

    def test_only_the_newest_deployment_of_a_tag_counts(self):
        # v0.1.7 succeeded once, then a re-run failed and rolled back: it is not what production runs.
        get = fake_github({"v0.1.7": [(72, "failure"), (71, "success")], "v0.1.6": [(60, "success")]})
        self.assertEqual(rp.production_succeeded_tags("o/r", get), {"v0.1.6"})

    def test_an_unverifiable_environment_means_no_baseline(self):
        self.assertIsNone(rp.latest_final_tag("HEAD", None, ROOT, verified=None, tags_fn=self.tags))

    def test_the_version_being_released_is_never_its_own_baseline(self):
        tag = rp.latest_final_tag("HEAD", "v0.1.8", ROOT, verified=lambda t: True, tags_fn=self.tags)
        self.assertEqual(tag, "v0.1.7")

    def test_an_explicit_baseline_is_verified_too(self):
        tag, note = rp.resolve_baseline(
            Args(baseline="v0.1.7"), "o/r", ROOT, get=fake_github({"v0.1.7": [(70, "failure")]}), env={}
        )
        self.assertIsNone(tag)
        self.assertIn("no successful production deployment", note)

    def test_a_baseline_image_missing_from_the_registry_is_built(self):
        gone = {("layanan-authenc", "v0.1.6")}
        p = plan(show=production("v0.1.6"), exists_fn=lambda name, tag: (name, tag) not in gone)
        self.assertEqual(p["affected"], ["layanan-authenc"])
        self.assertIn("not in the registry", p["images"]["layanan-authenc"]["reason"])
        self.assertEqual(set(p["reuse"]), set(NAMES) - {"layanan-authenc"})


class PinsFile(unittest.TestCase):
    def test_render_and_parse_round_trip(self):
        reuse = {"antarmuka-portal": "v0.1.6", "layanan-integrasi": "v0.1.5"}
        text = rp.render_pins(reuse, KEYS)
        self.assertIn("portal:\n  image:\n    tag: v0.1.6\n", text)
        self.assertIn("layananIntegrasi:\n  image:\n    tag: v0.1.5\n", text)
        self.assertEqual(rp.parse_pins(text, KEYS), reuse)

    def test_an_empty_plan_renders_an_empty_mapping(self):
        text = rp.render_pins({}, KEYS)
        self.assertIn("\n{}\n", text)
        self.assertEqual(rp.parse_pins(text, KEYS), {})

    def test_a_key_the_chart_does_not_have_is_refused(self):
        with self.assertRaises(rp.PlanError):
            rp.parse_pins("nonsense:\n  image:\n    tag: v0.1.5\n", KEYS)

    def test_a_stray_line_is_refused(self):
        with self.assertRaises(rp.PlanError):
            rp.parse_pins("portal:\n  image:\n    tag: v0.1.5\n  replicas: 3\n", KEYS)

    def test_the_committed_pins_file_parses(self):
        self.assertIsInstance(rp.committed_pins(ROOT), dict)


class Catalogue(unittest.TestCase):
    def test_every_image_has_a_chart_key_and_a_unit(self):
        cfg = rp.ci_scope.load_config(ROOT)
        for name in NAMES:
            self.assertIn(name, KEYS)
            self.assertIn(name, cfg["units"])

    def test_the_github_outputs_carry_a_matrix_of_exactly_the_built_images(self):
        p = plan(show=production("v0.1.6"), diff=lambda b, t, r: ["antarmuka/portal/src/app.rs"])
        lines = dict(line.split("=", 1) for line in rp.github_lines(p))
        self.assertEqual(lines["any"], "true")
        self.assertEqual(lines["frontend"], "true")
        self.assertEqual(lines["backend"], "false")
        self.assertIn('"antarmuka-portal"', lines["matrix"])
        self.assertNotIn("layanan-authenc", lines["matrix"])




class CannotVerifyIsAnError(unittest.TestCase):
    """"No promoted baseline" (the record was read) builds everything on purpose; "could not read the record" is
    an error. Treating a missing credential as an empty baseline wrote empty pins that the release job refused."""

    def test_no_repository_is_an_error_not_an_empty_baseline(self):
        with self.assertRaises(rp.Unverifiable):
            rp.require_repo(None, {}, no_tools)

    def test_no_token_is_an_error(self):
        with self.assertRaises(rp.Unverifiable) as ctx:
            rp.resolve_baseline(Args(), "o/r", ROOT, env={}, run=no_tools)
        self.assertIn("token", str(ctx.exception))

    def test_an_api_failure_is_an_error(self):
        def broken(path):
            raise OSError("network down")

        with self.assertRaises(rp.Unverifiable) as ctx:
            rp.resolve_baseline(Args(), "o/r", ROOT, get=broken, env={}, run=no_tools)
        self.assertIn("cannot read the production deployments", str(ctx.exception))

    def test_a_record_that_was_read_and_holds_no_success_builds_everything_on_purpose(self):
        tag, note = rp.resolve_baseline(
            Args(), "o/r", ROOT, get=fake_github({"v0.1.5": [(50, "failure")]}), env={}, run=no_tools
        )
        self.assertIsNone(tag)
        self.assertIn("building everything", note)
        p = rp.make_plan(ROOT, baseline_ref=tag, show_fn=lambda *a: None)
        self.assertEqual(p["reuse"], {})
        self.assertIn("\n{}\n", rp.render_pins(p["reuse"], KEYS))

    def test_pins_write_without_credentials_fails_and_leaves_the_file_alone(self):
        import os

        path = ROOT / rp.PINS_REL
        before = path.read_text(encoding="utf-8")
        saved = {k: os.environ.pop(k, None) for k in ("GITHUB_REPOSITORY", "GITHUB_TOKEN", "GH_TOKEN")}
        try:
            code = rp.main(["pins", "--write"], run=no_tools)
        finally:
            for k, v in saved.items():
                if v is not None:
                    os.environ[k] = v
            if path.read_text(encoding="utf-8") != before:
                path.write_text(before, encoding="utf-8")
                self.fail("pins --write overwrote the pins file although it could not verify the baseline")
        self.assertEqual(code, 1)

    def test_check_runs_to_the_end_with_matching_pins_and_fails_with_different_ones(self):
        """The `check` branch of main: it names the baseline in both of its messages (a name left undefined
        there raised NameError and blocked every release build, whether or not the pins matched)."""
        import contextlib
        import io
        from unittest import mock

        have = rp.committed_pins(ROOT)
        plan = {"baseline": "v0.1.5", "reuse": dict(have), "affected": ["antarmuka-portal"]}
        out = io.StringIO()
        with mock.patch.object(rp, "build_plan", return_value=plan), contextlib.redirect_stdout(out):
            code = rp.main(["check"], run=no_tools)
        self.assertEqual(code, 0, out.getvalue())
        self.assertIn("against v0.1.5", out.getvalue())

        other = {"baseline": "v0.1.5", "reuse": {"antarmuka-portal": "v0.1.5"}, "affected": []}
        out = io.StringIO()
        with mock.patch.object(rp, "build_plan", return_value=other), contextlib.redirect_stdout(out):
            code = rp.main(["check"], run=no_tools)
        if have == other["reuse"]:
            self.skipTest("the committed pins happen to equal the canned plan")
        self.assertEqual(code, 1)
        self.assertIn("against v0.1.5", out.getvalue())

    def test_the_repository_is_found_from_the_flag_then_the_environment_then_origin_then_gh(self):
        self.assertEqual(rp.discover_repo("a/b", {"GITHUB_REPOSITORY": "c/d"}, no_tools), "a/b")
        self.assertEqual(rp.discover_repo(None, {"GITHUB_REPOSITORY": "c/d"}, no_tools), "c/d")
        self.assertEqual(rp.discover_repo(None, {}, answering("https://github.com/e/f.git\n")), "e/f")
        self.assertEqual(rp.discover_repo(None, {}, answering("git@github.com:g/h.git\n")), "g/h")
        calls = []

        def run(cmd, **kw):
            calls.append(cmd[0])
            return answering("" if cmd[0] == "git" else "i/j\n")(cmd)

        self.assertEqual(rp.discover_repo(None, {}, run), "i/j")
        self.assertEqual(calls, ["git", "gh"])
        self.assertIsNone(rp.discover_repo(None, {}, no_tools))

    def test_the_token_comes_from_the_environment_then_gh(self):
        self.assertEqual(rp.discover_token({"GITHUB_TOKEN": "t1", "GH_TOKEN": "t2"}, no_tools), "t1")
        self.assertEqual(rp.discover_token({"GH_TOKEN": "t2"}, no_tools), "t2")
        self.assertEqual(rp.discover_token({}, answering("t3\n")), "t3")
        self.assertIsNone(rp.discover_token({}, no_tools))


class RegistryProbe(unittest.TestCase):
    def test_found_missing_and_unknown_are_three_different_answers(self):
        self.assertTrue(rp.registry_has("o", "antarmuka-portal", "v0.1.5", answering("")))
        self.assertFalse(rp.registry_has("o", "antarmuka-portal", "v0.1.5", answering("", 1, "manifest unknown")))
        self.assertFalse(rp.registry_has("o", "antarmuka-portal", "v0.1.5", answering("", 1, "no such manifest: ghcr.io/o/x")))
        with self.assertRaises(rp.Unverifiable) as ctx:
            rp.registry_has("o", "antarmuka-portal", "v0.1.5", answering("", 1, "unauthorized: authentication required"))
        self.assertIn("docker login ghcr.io", str(ctx.exception))

    def test_no_docker_is_an_error_not_a_missing_image(self):
        def gone(cmd, **kw):
            raise FileNotFoundError("docker")

        with self.assertRaises(rp.Unverifiable):
            rp.registry_has("o", "antarmuka-portal", "v0.1.5", gone)

    def test_an_empty_or_malformed_owner_is_an_error_never_a_broken_reference(self):
        calls = []

        def spy(cmd, **kw):
            calls.append(cmd)
            return answering("")(cmd)

        for owner in ("", "-bad", "a/b", "has space"):
            with self.assertRaises(rp.Unverifiable, msg=owner):
                rp.registry_has(owner, "antarmuka-portal", "v0.1.5", spy)
        self.assertEqual(calls, [], "no docker command may be run with an invalid owner")
        with self.assertRaises(rp.Unverifiable):
            rp.owner_of("no-slash")
        with self.assertRaises(rp.Unverifiable):
            rp.owner_of("/name")
        self.assertEqual(rp.owner_of("analisaperlengkapan/simpel2"), "analisaperlengkapan")


class OwnerIsFoundOnce(unittest.TestCase):
    """Without any Actions variable the owner comes from the same discovery as the repository: the image
    references the registry probe builds must carry it."""

    def run_pins(self, origin: str):
        docker_calls: list[str] = []

        def run(cmd, **kw):
            if cmd[:3] == ["git", "remote", "get-url"]:
                return answering(origin + "\n")(cmd)
            if cmd[:3] == ["gh", "auth", "token"]:
                return answering("token-from-gh\n")(cmd)
            if cmd[:2] == ["docker", "manifest"]:
                docker_calls.append(cmd[3])
                return answering("")(cmd)
            return Nothing()

        args = type("A", (), {"cmd": "pins", "baseline": "v0.1.6", "target": "HEAD", "exclude_tag": None,
                              "no_verify": False, "repo": None, "check_images": False})()
        saved = {k: __import__("os").environ.pop(k, None) for k in ("GITHUB_REPOSITORY", "GITHUB_REPOSITORY_OWNER", "GITHUB_TOKEN", "GH_TOKEN")}
        try:
            plan = rp.build_plan(
                args, run=run, env={}, get=fake_github({"v0.1.6": [(60, "success")]}),
                diff_fn=lambda b, t, r: ["antarmuka/portal/src/app.rs"],
                sha_fn=lambda tag, root: f"sha-{tag}", show_fn=production("v0.1.6"),
            )
        finally:
            for k, v in saved.items():
                if v is not None:
                    __import__("os").environ[k] = v
        return plan, docker_calls

    def check(self, origin: str):
        plan, docker_calls = self.run_pins(origin)
        self.assertEqual(plan["affected"], ["antarmuka-portal"])
        self.assertEqual(len(docker_calls), 5, "one probe per unchanged image")
        for image in docker_calls:
            self.assertTrue(image.startswith("ghcr.io/analisaperlengkapan/simpelv2-"), image)
            self.assertNotIn("ghcr.io//", image)
            self.assertTrue(image.endswith(":v0.1.6"), image)
        # and the pins file is written from that plan
        import tempfile

        with tempfile.TemporaryDirectory() as tmp:
            target = Path(tmp) / "pins.yaml"
            target.write_text(rp.render_pins(plan["reuse"], KEYS), encoding="utf-8")
            self.assertEqual(len(rp.parse_pins(target.read_text(encoding="utf-8"), KEYS)), 5)

    def test_an_https_origin_without_any_actions_variable(self):
        self.check("https://github.com/analisaperlengkapan/simpel2.git")

    def test_an_ssh_origin_without_any_actions_variable(self):
        self.check("git@github.com:analisaperlengkapan/simpel2.git")

    def test_an_origin_that_is_not_github_stops_before_any_probe(self):
        with self.assertRaises(rp.Unverifiable):
            self.run_pins("https://gitlab.example.com/x/y.git")


if __name__ == "__main__":
    unittest.main(verbosity=1)
