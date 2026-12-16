#!/usr/bin/env python3
"""Keep the Rust-only jobs of security.yml and autofix.yml honestly gated.

cargo-audit, cargo-deny, Verus (security.yml) and the Rust autofixer (autofix.yml)
cost 7, 7, 7 and ~27 runner-minutes and can only react to Rust sources, Cargo
manifests, their own config and the workflow that runs them. They are skipped on a
pull request that touches none of those. Two ways that goes wrong silently, both
caught here:

  * a filter that does not cover something the job reads (`.cargo/audit.toml`
    drops out, a new crate with a `verus!` proof is not matched): the PR that
    breaks the job's answer is the PR that never runs it;
  * a gate that stops failing closed: a `changes` job whose failure leaves every
    gated job SKIPPED and the Security Summary green, or a scope step that no
    longer runs everything for push/schedule/dispatch or for a diff long enough to
    have been truncated.

What each job reads is DERIVED, not listed: the workspace manifests, the files that
contain `verus!`, the crates' sources, and every `infra/scripts/*` file and local
action (`./.github/actions/*`) the job's own steps invoke. A hand-written list would
go stale the day a crate is added or a step starts calling one more script, which is
the failure this guard exists to catch (review of #1120: cargo-audit ran
install-cargo-audit.sh and check-audit-ignores-live.py, and neither was in the filter,
while this guard passed because it listed only retry-dependency-check.py).

The same mechanism now covers the other jobs that used to take a runner on every pull
request: Helm Lint & kube-linter, Semgrep and Trivy (security.yml) and the TOML, Markdown
and whitespace fixers (autofix.yml), and the crate scoping of the Rust fixer
(infra/scripts/autofix-rust-scope.py). Two more promises, both caught here:

  * every job of those two workflows is either GATED or named in ALWAYS_ON with the reason
    it never is, so a new job cannot join them ungated by accident (and gitleaks, the
    secret safety net, stays ungated on purpose);
  * the scoping script's excluded crates are the ones the workflow excludes, and
    `cleanup-runner` stays `always()` (a failed fixer is still cleaned up after).

STDLIB ONLY (the ARC runner image has no PyYAML); workflows are scanned as text.
"""

from __future__ import annotations

import importlib.util
import re
import sys
from pathlib import Path

ROOT = Path(__file__).resolve().parents[2]
WORKFLOWS = ROOT / ".github" / "workflows"

_spec = importlib.util.spec_from_file_location("check_ci_scope", ROOT / "infra" / "scripts" / "check-ci-scope.py")
cs = importlib.util.module_from_spec(_spec)
_spec.loader.exec_module(cs)  # type: ignore[union-attr]
ci_scope = cs.ci_scope

# workflow file -> {gated job id: the filter it is gated on}
GATES = {
    "security.yml": {
        "cargo-audit": "rust-deps",
        "cargo-deny": "rust-deps",
        "verus-verify": "verus",
        "helm-lint": "helm",
        "semgrep": "scannable",
        "trivy-fs": "scannable",
    },
    "autofix.yml": {"rust": "rust", "toml": "toml", "markdown": "markdown", "whitespace": "whitespace"},
}
# Jobs that are deliberately NOT gated, with the reason. A job in neither table fails the guard.
ALWAYS_ON = {
    "security.yml": {
        "changes": "it is the gate",
        "gitleaks": "the secret safety net: runs on every pull request and every push to main, whatever changed",
        "security-summary": "aggregates the others; a skipped gated job counts as passed there",
    },
    "autofix.yml": {
        "guard": "anti-loop check, shallow checkout, decides nothing about files",
        "changes": "it is the gate",
        "patch-for-fork": "runs only for pull requests from forks, where no fixer can push",
        "cleanup-runner": "always() cleanup after whatever ran",
    },
}
# Filters that are a shell classification in the `changes` step, not a paths-filter block.
SHELL_CLASSIFIED = {"scannable"}
# Extensions of files Trivy and Semgrep read for their answer: a deny-list that swallows one
# of these would let a code or configuration change skip them.
# Markdown and MDX are on it too, for a different reason: .gitleaks.toml exempts docs/**/*.md, README.md,
# AGENTS.md, CHANGELOG.md and SCREAMING_CASE.md, so Trivy's secret scanner and Semgrep's p/secrets are the only
# pull-request check that reads a credential pasted into them; skipping them leaves the leak to the push to main.
MUST_BE_SCANNED = ("rs", "ts", "js", "py", "sh", "yml", "yaml", "json", "toml", "sql", "conf", "tpl", "php", "html",
                   "css", "md", "mdx")
# Repo files the gated jobs read that are not scripts (a rename makes this stale: say so).
EXTRA_READS = {
    "helm": ["infra/lint/.kube-linter.yaml", "infra/helm/simpel/Chart.yaml", "infra/helm/simpel/values-production.yaml"],
    "scannable": ["infra/lint/trivy.yaml", ".gitleaks.toml"],
    "markdown": ["infra/lint/.markdownlint.jsonc"],
}
# Files the gated jobs read that must exist (a rename makes this list stale: say so).
MUST_EXIST = {
    "rust-deps": ["Cargo.lock", "deny.toml", ".cargo/audit.toml", "infra/scripts/retry-dependency-check.py"],
    "rust": ["Cargo.lock", "infra/scripts/check-cargo-versioning.py"],
}


def filters_of(text: str) -> dict[str, list[str]]:
    """{filter name: [globs]} from the `filters: |` block of a paths-filter step."""
    out: dict[str, list[str]] = {}
    lines = text.splitlines()
    for i, line in enumerate(lines):
        m = re.match(r"^(\s*)filters:\s*\|\s*$", line)
        if not m:
            continue
        base = len(m.group(1))
        current = None
        for follow in lines[i + 1:]:
            if follow.strip() and len(follow) - len(follow.lstrip()) <= base:
                break
            fm = re.match(r"^\s*([A-Za-z0-9_-]+):\s*$", follow)
            if fm:
                current = fm.group(1)
                out.setdefault(current, [])
                continue
            pm = re.match(r"^\s*-\s*'([^']+)'\s*$", follow)
            if pm and current:
                out[current].append(pm.group(1))
    return out


def verus_reads() -> set[str]:
    """What `verus-verify` reads, derived from the repository: every file with a `verus!` block, and the source a
    proof is named after (`<dir>/verus/<x>_proof.rs` proves `<dir>/src/<x>.rs`, by the convention in
    lib/crypto/verus/README.md). Verus runs per file, outside cargo: no manifest or lockfile is an input."""
    paths: set[str] = set()
    for f in ROOT.rglob("*.rs"):
        rel = f.relative_to(ROOT).as_posix()
        if "/target/" in f"/{rel}" or "/node_modules/" in f"/{rel}":
            continue
        try:
            if "verus!" not in f.read_text(encoding="utf-8", errors="ignore"):
                continue
        except OSError:
            continue
        paths.add(rel)
        m = re.match(r"^(.*)/verus/(.+)_proof\.rs$", rel)
        if m and (ROOT / m.group(1) / "src" / f"{m.group(2)}.rs").is_file():
            paths.add(f"{m.group(1)}/src/{m.group(2)}.rs")
    return paths


def reads(filter_name: str, graph: dict, verus_inputs=None) -> set[str]:
    """What the jobs gated on `filter_name` read, derived from the repository."""
    paths = {p for p in MUST_EXIST.get(filter_name, [])}
    if filter_name == "verus":
        return paths | (verus_inputs or verus_reads)()
    if filter_name not in ("rust-deps", "rust"):
        return paths
    paths |= {f"{info['dir']}/Cargo.toml" for info in graph.values()}
    paths.add("Cargo.toml")
    if filter_name == "rust":
        for info in graph.values():
            for entry in ("src/lib.rs", "src/main.rs"):
                if (ROOT / info["dir"] / entry).is_file():
                    paths.add(f"{info['dir']}/{entry}")
                    break
    return paths


SCRIPT_REF = re.compile(r"infra/scripts/[A-Za-z0-9_.-]+\.(?:py|sh)")
QUOTED_SCRIPT = re.compile(r"""["']([A-Za-z0-9_.-]+\.(?:py|sh))["']""")
ACTION_REF = re.compile(r"\./\.github/actions/([A-Za-z0-9_-]+)")


def invoked_by(job_body: str) -> set[str]:
    """Repo files a job's own steps call: scripts under infra/scripts and local actions, plus the
    sibling scripts those load by name (check-release-manifest.py loads release-plan.py)."""
    code = "\n".join(ln for ln in job_body.splitlines() if not ln.lstrip().startswith("#"))
    out = set(SCRIPT_REF.findall(code))
    out |= {f".github/actions/{name}/action.yml" for name in ACTION_REF.findall(code)}
    for script in sorted(out):
        path = ROOT / script
        if script.startswith("infra/scripts/") and path.is_file():
            for name in QUOTED_SCRIPT.findall(path.read_text(encoding="utf-8", errors="ignore")):
                if (ROOT / "infra" / "scripts" / name).is_file() and name != path.name:
                    out.add(f"infra/scripts/{name}")
    return out


def required_patterns(job_body: str, flt: str) -> set[str]:
    """Patterns an extension-driven fixer's filter must contain, DERIVED from its own command."""
    code = "\n".join(ln for ln in job_body.splitlines() if not ln.lstrip().startswith("#"))
    out: set[str] = set()
    if flt == "toml" and re.search(r"\btaplo fmt\b", code):
        out.add("**/*.toml")
    if flt == "markdown":
        out |= {f"**/*.{e}" for e in re.findall(r"'\*\*/\*\.(\w+)'", code)}
        out |= set(re.findall(r"--config /workdir/(\S+)", code))
    if flt == "whitespace":
        out |= {f"**/*.{e}" for e in re.findall(r"-name '\*\.(\w+)'", code)}
    return out


def scannable_problems(changes_body: str, err, job: str, reads_paths: set[str]) -> None:
    """The `scannable` classification: a deny-list of extensions that cannot change a scan."""
    m = re.search(r'NOT_SCANNED\s*=\s*re\.compile\(r"([^"]+)"', changes_body)
    if not m:
        err("the `changes` scope step has no NOT_SCANNED deny-list: the `scannable` output decides nothing")
        return
    rx = re.compile(m.group(1), re.I)
    for ext in MUST_BE_SCANNED:
        if rx.search(f"x/file.{ext}"):
            err(f"the NOT_SCANNED deny-list swallows `.{ext}`: a pull request that changes only such a file would "
                f"skip `{job}`, which reads it")
    for path in sorted(reads_paths):
        if rx.search(path):
            err(f"the NOT_SCANNED deny-list swallows `{path}`, which `{job}` reads")
    if '"true" if not files' not in changes_body:
        err("an empty file list must resolve to scannable=true (the diff could not be read, not nothing changed)")


def check(texts: dict[str, str], graph: dict, exists=lambda p: (ROOT / p).exists(), verus_inputs=None) -> list[str]:
    problems: list[str] = []
    for wf, gated in GATES.items():
        text = texts[wf]
        file = f".github/workflows/{wf}"
        err = lambda msg, file=file: problems.append(f"::error file={file}::{msg}")  # noqa: E731
        bodies = cs.job_bodies(text)
        if "changes" not in bodies:
            err("no `changes` job: nothing decides when the Rust-only jobs run")
            continue
        filters = filters_of(bodies["changes"])
        scope = bodies["changes"]
        if not re.search(r"-ge\s+2900\b", scope):
            err("the `changes` scope step no longer runs everything for a file list that may be truncated (2900)")
        if wf == "security.yml" and not re.search(r'!=\s*"pull_request"', scope):
            err("the `changes` scope step no longer makes push, schedule and dispatch runs full")
        if "all" not in filters:
            err("the `changes` job lacks the catch-all `all` filter its truncation check counts")

        for job, flt in gated.items():
            body = bodies.get(job)
            if body is None:
                err(f"gated job `{job}` no longer exists; update GATES in check-rust-job-gating.py")
                continue
            needs = re.search(r"^ {4}needs:\s*(.*)$", body, re.M)
            if not needs or "changes" not in needs.group(0) + body.split("steps:")[0]:
                err(f"job `{job}` does not `needs: changes`: its gate would read an output that does not exist")
            if f"needs.changes.outputs.{flt}" not in cs.job_if(body):
                err(f"job `{job}` is not gated on needs.changes.outputs.{flt}: it would run on every pull request")
            if flt in SHELL_CLASSIFIED:
                own = {f".github/workflows/{wf}"} | set(EXTRA_READS.get(flt, [])) | invoked_by(body)
                scannable_problems(scope, err, job, {p for p in own if exists(p)})
                continue
            patterns = filters.get(flt)
            if not patterns:
                err(f"filter `{flt}` (gate of `{job}`) is missing from the `changes` job")
                continue
            compiled = [ci_scope.glob_to_regex(p) for p in patterns]
            for must in MUST_EXIST.get(flt, []):
                if not exists(must):
                    err(f"`{must}` no longer exists; update MUST_EXIST in check-rust-job-gating.py")
            for want in sorted(required_patterns(body, flt)):
                if want not in patterns:
                    err(f"`{job}` works on `{want}`, but the `{flt}` filter has no such pattern: a pull request that "
                        "changes only such a file would skip the fixer that exists to fix it")
            reads_all = reads(flt, graph, verus_inputs) | set(EXTRA_READS.get(flt, [])) | invoked_by(body) | {f".github/workflows/{wf}"}
            for path in sorted(reads_all):
                if exists(path) and not any(rx.match(path) for rx in compiled):
                    err(f"`{job}` reads `{path}`, but no pattern of the `{flt}` filter matches it: a pull request that "
                        "changes only that file would skip the job that depends on it")

    for wf, allowed in ALWAYS_ON.items():
        file = f".github/workflows/{wf}"
        jobs_only = texts[wf].split("\njobs:", 1)[1]
        for job in cs.job_bodies(jobs_only):
            if job not in GATES[wf] and job not in allowed:
                problems.append(
                    f"::error file={file}::job `{job}` has neither a gate nor a written exception: add it to GATES "
                    "(and gate it on the `changes` job) or to ALWAYS_ON in check-rust-job-gating.py, with the reason"
                )
        for job in allowed:
            if job not in cs.job_bodies(jobs_only):
                problems.append(f"::error file={file}::ALWAYS_ON names `{job}`, which no longer exists")

    auto = texts["autofix.yml"]
    abodies = cs.job_bodies(auto)
    excluded_in_wf = set(re.findall(r"--exclude ([A-Za-z0-9_-]+)", abodies.get("rust", "")))
    spec = importlib.util.spec_from_file_location("autofix_rust_scope", ROOT / "infra" / "scripts" / "autofix-rust-scope.py")
    ars = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(ars)  # type: ignore[union-attr]
    if excluded_in_wf != set(ars.EXCLUDED_CRATES):
        problems.append(
            "::error file=.github/workflows/autofix.yml::the crates `cargo fix` excludes "
            f"({sorted(excluded_in_wf)}) differ from EXCLUDED_CRATES in autofix-rust-scope.py "
            f"({sorted(ars.EXCLUDED_CRATES)}): the scoper would skip or fix the wrong crates"
        )
    if "autofix-rust-scope.py" not in abodies.get("rust", ""):
        problems.append("::error file=.github/workflows/autofix.yml::the rust job no longer scopes the semantic fixers")
    cleanup = abodies.get("cleanup-runner", "")
    if "always()" not in cs.job_if(cleanup):
        problems.append("::error file=.github/workflows/autofix.yml::cleanup-runner is no longer `always()`: a failed fixer would not be cleaned up after")

    sec = texts["security.yml"]
    summary = cs.job_bodies(sec).get("security-summary", "")
    for job in GATES["security.yml"]:
        if not re.search(rf"^\s*-\s*{re.escape(job)}\s*$", summary, re.M):
            problems.append(f"::error file=.github/workflows/security.yml::security-summary does not `needs: {job}`: its result would never be read")
    if not re.search(r"^\s*-\s*changes\s*$", summary, re.M):
        problems.append("::error file=.github/workflows/security.yml::security-summary does not `needs: changes`")
    blocking = re.search(r'BLOCKING="([^"]*)"', summary)
    if not blocking or "changes" not in blocking.group(1).split():
        problems.append(
            "::error file=.github/workflows/security.yml::`changes` is not in BLOCKING: if the scope job fails, "
            "cargo-audit/cargo-deny/verus are SKIPPED and the Security Summary turns green with nothing checked"
        )
    return problems


# A proof and the source it is named after, as the Verus mutants below see them. They are injected, not read from
# the checkout, so removing the one real proof (or renaming it) cannot turn a mutation check into a false failure:
# the mutants test the guard, and the guard is tested against a fixture that always has a proof to lose.
VERUS_FIXTURE = {"lib/crypto/verus/shamir_proof.rs", "lib/crypto/src/shamir.rs"}
VERUS_FIXTURE_FILTER = """            verus:
              - '**/verus/**'
              - 'lib/crypto/src/shamir.rs'
              - '.github/workflows/security.yml'
              - '.github/actions/setup-rust/**'
"""


def verus_fixture_texts(texts: dict[str, str]) -> dict[str, str]:
    """`texts` with the `verus` filter block replaced by the one the fixture proof is covered by."""
    sec = texts["security.yml"]
    block = re.search(r"^ {12}verus:\n(?: {14}.*\n)+", sec, re.M)
    out = dict(texts)
    if block:
        out["security.yml"] = sec[:block.start()] + VERUS_FIXTURE_FILTER + sec[block.end():]
    return out


def self_test(texts: dict[str, str], graph: dict) -> int:
    failures = 0
    # The crate scoper has its own table of cases and mutants; run them here so CI does.
    spec = importlib.util.spec_from_file_location("autofix_rust_scope_st", ROOT / "infra" / "scripts" / "autofix-rust-scope.py")
    ars_st = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(ars_st)  # type: ignore[union-attr]
    failures += ars_st.self_test(graph)

    def expect(description: str, needle: str, wf: str, old: str, new: str, fixture: bool = False) -> None:
        nonlocal failures
        base = verus_fixture_texts(texts) if fixture else texts
        if base[wf].count(old) < 1:
            print(f"::error::self-test is stale: `{old[:50]}` not found in {wf}")
            failures += 1
            return
        mutated = dict(base)
        mutated[wf] = base[wf].replace(old, new, 1)
        kwargs = {}
        if fixture:
            kwargs = {"exists": lambda p: p in VERUS_FIXTURE or (ROOT / p).exists(), "verus_inputs": lambda: VERUS_FIXTURE}
        if any(needle in p for p in check(mutated, graph, **kwargs)):
            print(f"  ok   detects: {description}")
        else:
            print(f"::error::self-test FAILED — guard did not detect: {description}")
            failures += 1

    expect("`.cargo/**` drops out of rust-deps (cargo-audit reads .cargo/audit.toml)", "audit.toml",
           "security.yml", "              - '.cargo/**'\n              - 'rust-toolchain*'\n", "              - 'rust-toolchain*'\n")
    expect("cargo-audit's installer drops out of rust-deps (the miss found in review)", "install-cargo-audit.sh",
           "security.yml", "              - 'infra/scripts/install-cargo-audit.sh'\n", "")
    expect("cargo-audit's ignore checker drops out of rust-deps", "check-audit-ignores-live.py",
           "security.yml", "              - 'infra/scripts/check-audit-ignores-live.py'\n", "")
    clean = check(verus_fixture_texts(texts), graph, exists=lambda p: p in VERUS_FIXTURE or (ROOT / p).exists(),
                  verus_inputs=lambda: VERUS_FIXTURE)
    if any("verus" in p for p in clean):
        print("::error::self-test FAILED — the Verus fixture is not clean before it is mutated:", *clean, sep="\n  ")
        failures += 1
    expect("a proof file is no longer matched by the verus filter", "shamir_proof.rs",
           "security.yml", "              - '**/verus/**'\n", "", fixture=True)
    expect("the source a proof is named after drops out of the verus filter", "src/shamir.rs",
           "security.yml", "              - 'lib/crypto/src/shamir.rs'\n", "", fixture=True)
    expect("the toolchain action drops out of the verus filter", "setup-rust",
           "security.yml", "              - '.github/actions/setup-rust/**'\n            helm:", "            helm:", fixture=True)
    expect("verus-verify is gated on every Rust change again", "outputs.verus",
           "security.yml", "    if: needs.changes.outputs.verus == 'true'\n", "    if: needs.changes.outputs.rust-deps == 'true'\n")
    expect("cargo-deny loses its gate", "cargo-deny",
           "security.yml", "  cargo-deny:\n    name: cargo-deny\n    needs: changes\n    if: needs.changes.outputs.rust-deps == 'true'\n",
           "  cargo-deny:\n    name: cargo-deny\n    needs: changes\n    if: true\n")
    expect("a failing scope job would leave the summary green", "BLOCKING",
           "security.yml", 'BLOCKING="gitleaks helm-lint changes"', 'BLOCKING="gitleaks helm-lint"')
    expect("the scope step stops failing open on a truncated list", "truncated",
           "security.yml", 'if [ "$n" -ge 2900 ]', 'if [ "$n" -ge 29000 ]')
    expect("push, schedule and dispatch stop being full", "push, schedule",
           "security.yml", 'if [ "$EVENT" != "pull_request" ]', 'if [ "$EVENT" = "never" ]')
    expect("the Rust autofixer loses its gate", "`rust`",
           "autofix.yml", " && needs.changes.outputs.rust == 'true'\n", "\n")
    expect("a helm script drops out of the helm filter", "check-netpol-service-ports.py",
           "security.yml", "              - 'infra/scripts/check-netpol-service-ports.py'\n", "")
    expect("the script check-release-manifest loads drops out of the helm filter", "release-plan.py",
           "security.yml", "              - 'infra/scripts/release-plan.py'\n", "")
    expect("the kube-linter config drops out of the helm filter", ".kube-linter.yaml",
           "security.yml", "              - 'infra/lint/.kube-linter.yaml'\n", "")
    expect("helm-lint loses its gate", "helm-lint",
           "security.yml", "    if: needs.changes.outputs.helm == 'true'\n", "    if: true\n")
    expect("semgrep loses its gate", "semgrep",
           "security.yml", "    needs: changes\n    if: needs.changes.outputs.scannable == 'true'\n    runs-on: arc-simpel\n    timeout-minutes: 30\n    steps:\n      - uses: actions/checkout@v7\n      - name: Run Semgrep",
           "    runs-on: arc-simpel\n    timeout-minutes: 30\n    steps:\n      - uses: actions/checkout@v7\n      - name: Run Semgrep")
    expect("the deny-list starts swallowing yaml (the workflow itself)", "swallows",
           "security.yml", "(png|jpe?g", "(ya?ml|png|jpe?g")
    expect("the deny-list starts swallowing markdown (gitleaks exempts docs, so this is the only PR-time secret check)",
           "swallows `.md`", "security.yml", "(png|jpe?g", "(md|png|jpe?g")
    expect("an empty file list stops meaning scannable", "empty file list",
           "security.yml", '"true" if not files or any(', '"true" if any(')
    expect("the TOML fixer loses its gate", "`toml`",
           "autofix.yml", " && needs.changes.outputs.toml == 'true'\n", "\n")
    expect("the Markdown filter loses markdownlint's own config", ".markdownlint.jsonc",
           "autofix.yml", "              - 'infra/lint/.markdownlint.jsonc'\n", "")
    expect("the whitespace filter loses sql", "*.sql",
           "autofix.yml", "              - '**/*.sql'\n", "")
    expect("cleanup-runner stops being always()", "always()",
           "autofix.yml", "      always() && (contains(needs.*.result, 'success') ||", "      (contains(needs.*.result, 'success') ||")
    expect("a new job joins the workflow ungated", "neither a gate nor a written exception",
           "security.yml", "  security-summary:\n    name: Security Summary\n",
           "  brand-new-scan:\n    name: Brand new scan\n    runs-on: arc-simpel\n    steps:\n      - run: echo hi\n\n  security-summary:\n    name: Security Summary\n")
    expect("the scoper and the workflow disagree about the excluded crates", "EXCLUDED_CRATES",
           "autofix.yml", "--exclude portal-microfrontend", "--exclude some-other-crate")
    expect("the security summary stops reading helm-lint", "security-summary does not `needs: helm-lint`",
           "security.yml", "      - gitleaks\n      - helm-lint\n", "      - gitleaks\n")
    return failures


def main() -> int:
    texts = {wf: (WORKFLOWS / wf).read_text(encoding="utf-8") for wf in GATES}
    graph = ci_scope.load_workspace(ROOT)
    if self_test(texts, graph):
        return 1
    problems = check(texts, graph)
    for p in problems:
        print(p)
    if problems:
        print(f"\n{len(problems)} Rust job gating problem(s) found.", file=sys.stderr)
        return 1
    verus = sorted(p for p in reads("verus", graph) if p.endswith("_proof.rs") or "verus!" in (ROOT / p).read_text(errors="ignore"))
    print(f"Job gating is consistent: {sum(len(g) for g in GATES.values())} gated jobs "
          f"({sum(len(a) for a in ALWAYS_ON.values())} always-on, each with a reason), "
          f"{len(graph)} crates, {len(verus)} Verus source(s) covered by the filters.")
    return 0


if __name__ == "__main__":
    sys.exit(main())
