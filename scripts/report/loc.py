#!/usr/bin/env python3
"""Size of Karat's output for the milestone reports (docs/m5/plan.md section 11 item 3; counting rules of
docs/m4/report.md section 3.1 and the monitoring table of the 3x threshold in docs/m4/handoff-wave2.md section 6).

Usage:
  python3 -I scripts/report/loc.py snapshot [REV] [--json]
      Rust lines of production and tests, number of Rust tests, scenarios per top directory, and Playwright specs at REV
      (default HEAD), including scenarios per CI cost class (scenario_class in ci-stats.py). Production = the lines
      before the first `#[cfg(test)]` in the files `crates/**/src/**/*.rs` (including the karat-difftest harness); the
      rest, and all .rs files outside src/, count as tests. Rust tests = occurrences of `#[test]` or
      `#[tokio::test...]`. The main numbers are exactly those of the M1-M4 scripts (including the artifact +1 per file, see snapshot());
      `*_exact` is without the artifact.
  python3 -I scripts/report/loc.py stages RANGE [--json]
      Rust lines added/removed per stage for the commits in RANGE (e.g. `2db826c..HEAD`). The stage is read from the
      commit subject (`(S12 ...)`, `(S3b)`, `(G2-fix-a)`, `(G1)`, `(ORCH ...)`, `(B0)`), then from the first parentheses
      that hold one of those names; M6 subjects have the form `M6 S4: ...`; otherwise `?`. Files crates/**/*.rs without
      the directories tests/, data/, benches/. Columns: production, tests in src (after the first `#[cfg(test)]`),
      harness production, and harness tests (crate karat-difftest).
  python3 -I scripts/report/loc.py limit RANGE [--plan docs/m6/plan.md] [--json]
      Lines added per M6 stage against the estimate of plan section 8.1 (M6-D25): production = Rust in src/ before
      `#[cfg(test)]` (including the harness), shell and Python in scripts/, and e2e/scripts; tests = the rest,
      crates/*/tests, scripts named *test*, and `self_test*` functions in scripts. Scenarios and specs = new files.
      Status `above the limit` if production > the upper limit, `STOP` (exit code 1) if > 3x the upper limit.
  python3 -I scripts/report/loc.py --self-test
Shared option: --repo DIR (default: the repo that holds this script).

No embedded local values (public repo, docs/m5/plan.md K-M5-2): the repo path comes from --repo or the script location.
"""
import argparse
import importlib.util
import json
import os
import re
import subprocess
import sys
import tempfile
from collections import Counter, defaultdict

STAGE = r"S\d+[ab]?|G\d+-fix-[a-z]|G\d+-fix|G\d+|ORCH|B\d+"
STAGE_FIRST = re.compile(rf"\(({STAGE})[,): ]")
STAGE_ANY = re.compile(rf"\((?:[^()]*?\b)?({STAGE})(?![-\w])")
STAGE_M6 = re.compile(rf"^(?:M\d+ ({STAGE})\b(?!-)|({STAGE}):)")
TEST_ATTR = re.compile(r"#\[(?:tokio::)?test\b")
HUNK = re.compile(r"@@ -(\d+)(?:,(\d+))? \+(\d+)(?:,(\d+))? @@")


class GitError(Exception):
    pass


def git(repo, *args, inp=None):
    try:
        r = subprocess.run(["git", "-C", repo, *args], input=inp, capture_output=True, check=True)
    except (OSError, subprocess.CalledProcessError) as e:
        err = getattr(e, "stderr", b"") or b""
        raise GitError(f"git {' '.join(args[:3])}: {err.decode(errors='replace').strip() or e}")
    return r.stdout


def blobs(repo, rev, paths):
    """{path: text} of the files at rev through one `git cat-file --batch`."""
    if not paths:
        return {}
    data = git(repo, "cat-file", "--batch", inp="".join(f"{rev}:{p}\n" for p in paths).encode())
    out, i = {}, 0
    for p in paths:
        nl = data.index(b"\n", i)
        head = data[i:nl].split()
        i = nl + 1
        if len(head) == 2 and head[1] == b"missing":
            continue
        size = int(head[2])
        out[p] = data[i:i + size].decode(errors="replace")
        i += size + 1
    return out


def test_start(text):
    """Line number (from 1) of the first `#[cfg(test)]`, or None."""
    for n, line in enumerate(text.split("\n"), 1):
        if line.strip().startswith("#[cfg(test)]"):
            return n
    return None


def ls(repo, rev, path):
    return git(repo, "ls-tree", "-r", "--name-only", rev, "--", path).decode().split("\n")


def scenario_classes(repo, rev, paths):
    """{class: count} by scenario_class of ci-stats.py (one definition of the classes for size and CI cost)."""
    sys.dont_write_bytecode = True  # no __pycache__ in scripts/report
    sp = importlib.util.spec_from_file_location("ci_stats", os.path.join(os.path.dirname(os.path.abspath(__file__)),
                                                                         "ci-stats.py"))
    mod = importlib.util.module_from_spec(sp)
    sp.loader.exec_module(mod)
    c = Counter(mod.scenario_class(p[len("scenarios/"):-len(".yaml")], t) for p, t in blobs(repo, rev, paths).items())
    return dict(sorted(c.items()))


def snapshot(repo, rev):
    files = [f for f in ls(repo, rev, "crates") if f.endswith(".rs")]
    texts = blobs(repo, rev, files)
    prod = test = ntest = harness_prod = 0
    exact = Counter()
    for f, txt in texts.items():
        # The way of the M1-M4 scripts (numbers of the M1-M4 reports): split("\n") counts the empty element after the
        # final newline as one line, so a file without #[cfg(test)] (production) or the rest after it (tests) gets +1.
        # The numbers without that artifact are in production_lines_exact/test_lines_exact.
        lines = txt.split("\n")
        real = len(lines) - (1 if txt.endswith("\n") else 0)
        ntest += len(TEST_ATTR.findall(txt))
        if "/src/" in f:
            ts = test_start(txt)
            i = (ts - 1) if ts else len(lines)
            prod += i
            test += len(lines) - i
            exact["p"] += min(i, real)
            exact["t"] += real - min(i, real)
            if f.startswith("crates/karat-difftest/"):
                harness_prod += i
        else:
            test += len(lines)
            exact["t"] += real
    scen = [f for f in ls(repo, rev, "scenarios") if f.endswith(".yaml")]
    classes = scenario_classes(repo, rev, scen)
    top = Counter(f.split("/")[1] for f in scen if f.count("/") >= 2)
    specs = [f for f in ls(repo, rev, "e2e/tests") if f.endswith(".spec.ts")]
    return {"rev": rev, "commit": git(repo, "rev-parse", rev).decode().strip(), "production_lines": prod,
            "production_lines_harness": harness_prod, "test_lines": test, "rust_tests": ntest,
            "production_lines_exact": exact["p"], "test_lines_exact": exact["t"],
            "scenarios": len(scen), "scenarios_by_dir": dict(sorted(top.items())),
            "scenarios_by_class": classes, "e2e_specs": len(specs)}


def stage_of(subject):
    m = STAGE_M6.search(subject) or STAGE_FIRST.search(subject) or STAGE_ANY.search(subject)
    return next(filter(None, m.groups())) if m else "?"


def commit_lines(repo, h, files):
    """(new text, old text, [(sign, path, line number)]) of the diff of commit h against its first parent, without
    rename detection."""
    parents = git(repo, "rev-list", "--parents", "-n", "1", h).decode().split()
    parent = parents[1] if len(parents) > 1 else None
    base = parent or git(repo, "hash-object", "-t", "tree", "/dev/null").decode().strip()
    diff = git(repo, "diff", "-U0", "--no-color", "--no-renames", base, h, "--", *files).decode(errors="replace")
    out = []
    old_path = new_path = None
    header = False
    o = n = 0
    for dl in diff.split("\n"):
        if dl.startswith("diff --git "):
            header, old_path, new_path = True, None, None
            continue
        if header:  # file header up to the first hunk: `--- a/<old>`, `+++ b/<new>` (/dev/null = None)
            if dl.startswith("--- "):
                old_path = dl[6:] if dl.startswith("--- a/") else None
                continue
            if dl.startswith("+++ "):
                new_path = dl[6:] if dl.startswith("+++ b/") else None
                continue
            if not dl.startswith("@@"):
                continue
        m = HUNK.match(dl)
        if m:
            header = False
            o, n = int(m.group(1)), int(m.group(3))
            if m.group(2) == "0":
                o += 1
            if m.group(4) == "0":
                n += 1
        elif dl.startswith("+") and new_path:
            out.append(("+", new_path, n))
            n += 1
        elif dl.startswith("-") and old_path:
            out.append(("-", old_path, o))
            o += 1
    return blobs(repo, h, files), blobs(repo, parent, files) if parent else {}, out


SELF_TEST = re.compile(r"^(?:def self_test\w*\(|self_test\w*\(\) \{)")


def self_test_lines(text):
    """Line numbers inside the top-level `self_test*` functions of a Python or shell script."""
    out, inside = set(), False
    for n, line in enumerate(text.split("\n"), 1):
        if SELF_TEST.match(line):
            inside = True
        elif inside and re.match(r"(?:def |class |[A-Za-z_]\w*\s*=|if __name__|@)", line):
            inside = False
        if inside:
            out.add(n)
            if line == "}":
                inside = False
    return out


def kind_m6(path, text):
    """`p`/`t` for a whole file, a function (line number -> kind) for a mixed file, None = not counted."""
    if path.startswith("crates/") and path.endswith(".rs"):
        parts = set(path.split("/"))
        if parts & {"data"}:
            return None
        if parts & {"tests", "benches"}:
            return "t"
        start = test_start(text)
        return lambda n: "t" if start and n >= start else "p"
    if path.startswith(("scripts/", "e2e/scripts/")) and path.endswith((".sh", ".py", ".ts")):
        if "test" in os.path.basename(path):
            return "t"
        mine = self_test_lines(text)
        return lambda n: "t" if n in mine else "p"
    return None


def limits(plan):
    """{stage: (low, high)} production lines from the table of plan section 8.1 (second column, thousands of lines with
    a decimal comma)."""
    out = {}
    try:
        with open(plan, encoding="utf-8") as f:
            text = f.read()
    except OSError as e:
        raise GitError(f"cannot read the plan: {e}")
    sect = re.search(r"^### 8\.1 .*?(?=^### 8\.2 )", text, re.M | re.S)
    for m in re.finditer(r"^\| (S\d+[ab]?) \| ([\d,]+)–([\d,]+) \|", sect.group(0) if sect else "", re.M):
        out[m.group(1)] = tuple(round(float(x.replace(",", ".")) * 1000) for x in m.group(2, 3))
    if not out:
        raise GitError(f"table 8.1 not found in {plan}")
    return out


def budget(repo, rng, plan):
    lim = limits(plan)
    acc = defaultdict(Counter)
    for line in git(repo, "log", "--reverse", "--format=%H %s", rng).decode().splitlines():
        h, _, subj = line.partition(" ")
        st = stage_of(subj)
        acc[st]["commits"] += 1
        names = [x.split("\t") for x in git(repo, "diff-tree", "--no-commit-id", "-r", "--no-renames", "--name-status",
                                            "--root", h).decode().splitlines()]
        for status, path in names:
            acc[st]["scenarios"] += status == "A" and path.startswith("scenarios/") and path.endswith(".yaml")
            acc[st]["specs"] += status == "A" and path.startswith("e2e/tests/") and path.endswith(".spec.ts")
        files = [p for _, p in names if kind_m6(p, "") is not None]
        if not files:
            continue
        new, old, lines = commit_lines(repo, h, files)
        kinds = {("+", p): kind_m6(p, t) for p, t in new.items()} | {("-", p): kind_m6(p, t) for p, t in old.items()}
        for sign, path, n in lines:
            k = kinds[(sign, path)]
            acc[st][(k if isinstance(k, str) else k(n)) + sign] += 1
    out = {}
    for st, c in sorted(acc.items()):
        lo, hi = lim.get(st, (None, None))
        res = "-" if hi is None else "STOP: > 3x the upper limit" if c["p+"] > 3 * hi else (
            "above the limit" if c["p+"] > hi else "ok")
        out[st] = {"commits": c["commits"], "production_added": c["p+"], "production_removed": c["p-"],
                   "test_added": c["t+"], "test_removed": c["t-"], "scenarios": c["scenarios"], "specs": c["specs"],
                   "limit": [lo, hi], "status": res}
    return out


def self_test():
    """Cases of `limit` and of M6 subjects on a synthetic git repo; the snapshot/stages cases are in test-cost.sh."""
    fails = []

    def check(name, got, want):
        if got != want:
            fails.append(f"{name}: got {got!r}, want {want!r}")

    for subj, want in (("M6 S4: move a port", "S4"), ("M6 S7a: x (S3)", "S7a"), ("M6 G2-fix-b: x", "G2-fix-b"),
                       ("M6 ORCH: x", "ORCH"), ("K-M6-4: x", "?"), ("FR-X (S1): x", "S1"), ("M6 S4 (b): x", "S4")):
        check(f"stage {subj!r}", stage_of(subj), want)
    check("stage in a commit subject", [stage_of(x) for x in ("M6 S4: tool", "S14: print (FR-DESK-13)", "M6 G4-fix: x",
          "M6: K-M6-106, merge the email part of S14 (FR-X)", "K-M6-115: G4 passed")], ["S4", "S14", "G4-fix", "?", "?"])
    check("self_test shell", sorted(self_test_lines("a\nself_test() {\n  x\n}\nb\n")), [2, 3, 4])
    check("self_test Python", sorted(self_test_lines("x = 1\ndef self_test_m6(c):\n    y\n\ndef main():\n    z\n")), [2, 3, 4])
    with tempfile.TemporaryDirectory() as d:
        env = {"GIT_AUTHOR_NAME": "u", "GIT_AUTHOR_EMAIL": "u", "GIT_COMMITTER_NAME": "u", "GIT_COMMITTER_EMAIL": "u",
               "GIT_CONFIG_GLOBAL": "/dev/null", "PATH": os.environ.get("PATH", "")}

        def commit(subject, **files):
            for name, text in files.items():
                p = os.path.join(d, name.replace("__", "/").replace("_DOT_", "."))
                os.makedirs(os.path.dirname(p), exist_ok=True)
                with open(p, "w", encoding="utf-8") as f:
                    f.write(text)
            for args in (("add", "-A"), ("-c", "commit.gpgsign=false", "commit", "-q", "-m", subject)):
                subprocess.run(["git", "-C", d, *args], env=env, check=True, capture_output=True)

        subprocess.run(["git", "init", "-q", d], env=env, check=True, capture_output=True)
        commit("start (ORCH)", docs__plan_DOT_md="### 8.1 Per stage\n| Stage | P |\n| S4 | 0,002–0,004 | x |\n"
               "| S5 | 0,001–0,002 | x |\n| S6 | 0,001–0,002 | x |\n### 8.2 Other\n| S9 | 1,0–2,0 | x |\n")
        commit("M6 S4: tool", scripts__a_DOT_sh="a\nb\nself_test() {\n  c\n}\nd\n", scripts__a_test_DOT_sh="x\ny\n",
               crates__k__src__a_DOT_rs="fn a() {}\n#[cfg(test)]\nmod t {}\n", crates__k__tests__t_DOT_rs="x\n",
               crates__k__data__g_DOT_rs="x\nx\n", docs__x_DOT_md="x\n", scenarios__read__a_DOT_yaml="isolation: reset\n",
               e2e__tests__a_DOT_spec_DOT_ts="x\n")
        commit("M6 S5: three lines", crates__k__src__b_DOT_rs="1\n2\n3\n")
        commit("M6 S6: seven lines", crates__k__src__c_DOT_rs="1\n2\n3\n4\n5\n6\n7\n")
        commit("M6 S6: delete", crates__k__src__c_DOT_rs="1\n")
        got = budget(d, "HEAD", os.path.join(d, "docs/plan.md"))
        check("production S4", (got["S4"]["production_added"], got["S4"]["test_added"], got["S4"]["scenarios"], got["S4"]["specs"]),
              (4, 8, 1, 1))
        check("status", [got[s]["status"] for s in ("S4", "S5", "S6", "ORCH")],
              ["ok", "above the limit", "STOP: > 3x the upper limit", "-"])
        check("limit from table 8.1", got["S4"]["limit"], [2, 4])
        check("removed lines", got["S6"]["production_removed"], 6)
        check("scenario classes", snapshot(d, "HEAD")["scenarios_by_class"], {"reset": 1})
        check("exit code of STOP", main(["--repo", d, "limit", "HEAD", "--plan", os.path.join(d, "docs/plan.md"), "--json"],
                                        quiet=True), 1)
        check("plan without the table", main(["--repo", d, "limit", "HEAD", "--plan", os.path.join(d, "docs/x.md")], quiet=True), 2)
    for f in fails:
        print("FAILED:", f, file=sys.stderr)
    print(f"loc --self-test: {len(fails)} failed")
    return 1 if fails else 0


def stages(repo, rng):
    commits = git(repo, "log", "--reverse", "--format=%H %s", rng).decode().splitlines()
    acc = defaultdict(Counter)
    ncommit = Counter()
    for line in commits:
        h, _, subj = line.partition(" ")
        st = stage_of(subj)
        ncommit[st] += 1
        files = [f for f in git(repo, "diff-tree", "--no-commit-id", "-r", "--name-only", "--root", h).decode()
                 .split("\n") if f.startswith("crates/") and f.endswith(".rs")]
        files = [f for f in files if not ({"tests", "data", "benches"} & set(f.split("/")))]
        if not files:
            continue
        new, old, lines = commit_lines(repo, h, files)
        for sign, path, n in lines:
            tst = test_start((new if sign == "+" else old).get(path, ""))
            harness = path.startswith("crates/karat-difftest/")
            kind = ("ht" if harness else "t") if tst and n >= tst else ("hp" if harness else "p")
            acc[st][kind + sign] += 1
    out = {}
    for st in sorted(set(acc) | set(ncommit)):
        c = acc[st]
        out[st] = {"commits": ncommit[st],
                   **{f"{k}_{s}": c[f"{code}{sign}"] for k, code in (("production", "p"), ("test_src", "t"),
                                                                     ("harness_production", "hp"),
                                                                     ("harness_test", "ht"))
                      for s, sign in (("added", "+"), ("removed", "-"))}}
    return out


def main(argv=None, quiet=False):
    if (sys.argv[1:] if argv is None else argv)[:1] == ["--self-test"]:
        return self_test()
    show = (lambda *_a, **_k: None) if quiet else print
    here = os.path.dirname(os.path.abspath(__file__))
    ap = argparse.ArgumentParser(description=__doc__.split("\n\n")[0])
    ap.add_argument("--repo", default=os.path.dirname(os.path.dirname(here)))
    ap.add_argument("--json", action="store_true")
    sub = ap.add_subparsers(dest="cmd", required=True)
    s1 = sub.add_parser("snapshot")
    s1.add_argument("rev", nargs="?", default="HEAD")
    s1.add_argument("--json", action="store_true", dest="json_sub")
    s2 = sub.add_parser("stages")
    s2.add_argument("range")
    s2.add_argument("--json", action="store_true", dest="json_sub")
    s3 = sub.add_parser("limit")
    s3.add_argument("range")
    s3.add_argument("--plan")
    s3.add_argument("--json", action="store_true", dest="json_sub")
    a = ap.parse_args(argv)
    as_json = a.json or a.json_sub
    try:
        if a.cmd == "snapshot":
            d = snapshot(a.repo, a.rev)
            if as_json:
                print(json.dumps(d, indent=1, sort_keys=True))
            else:
                print(f"{a.rev} ({d['commit'][:7]}): production {d['production_lines']} (harness "
                      f"{d['production_lines_harness']}), tests {d['test_lines']}, Rust tests {d['rust_tests']}, "
                      f"scenarios {d['scenarios']} {d['scenarios_by_dir']} {d['scenarios_by_class']}, E2E specs {d['e2e_specs']}")
        elif a.cmd == "limit":
            d = budget(a.repo, a.range, a.plan or os.path.join(a.repo, "docs", "m6", "plan.md"))
            if as_json:
                show(json.dumps(d, indent=1, sort_keys=True))
            else:
                show("stage\tcommits\tproduction +/-\ttests +/-\tscenarios\tspecs\tlimit 8.1\tstatus")
                for st, v in d.items():
                    lo, hi = v["limit"]
                    show(f"{st}\t{v['commits']}\t+{v['production_added']}/-{v['production_removed']}\t+{v['test_added']}/"
                         f"-{v['test_removed']}\t{v['scenarios']}\t{v['specs']}\t{'-' if hi is None else f'{lo}-{hi}'}\t"
                         f"{v['status']}")
            return 1 if any(v["status"].startswith("STOP") for v in d.values()) else 0
        else:
            d = stages(a.repo, a.range)
            if as_json:
                print(json.dumps(d, indent=1, sort_keys=True))
            else:
                print("stage\tcommits\tproduction +/-\ttests-src +/-\tharness-production +/-\tharness-tests +/-")
                for st, v in d.items():
                    cols = [f"+{v[k + '_added']}/-{v[k + '_removed']}"
                            for k in ("production", "test_src", "harness_production", "harness_test")]
                    print("\t".join([st, str(v["commits"]), *cols]))
    except GitError as e:
        show(f"loc.py: {e}", file=sys.stderr)
        return 2
    return 0


if __name__ == "__main__":
    sys.exit(main())
