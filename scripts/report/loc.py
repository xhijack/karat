#!/usr/bin/env python3
"""Ukuran keluaran Karat untuk laporan milestone (docs/m5/plan.md bagian 11 butir 3; cara hitung docs/m4/report.md
bagian 3.1 dan tabel pemantauan ambang 3x docs/m4/handoff-wave2.md bagian 6).

Pemakaian:
  python3 -I scripts/report/loc.py snapshot [REV] [--json]
      Baris Rust produksi dan uji, jumlah uji Rust, skenario per direktori teratas, dan spec Playwright di REV
      (bawaan HEAD). Produksi = baris sebelum `#[cfg(test)]` pertama di berkas `crates/**/src/**/*.rs` (termasuk
      harness karat-difftest); sisanya, dan semua berkas .rs di luar src/, dihitung uji. Uji Rust = kemunculan
      `#[test]` atau `#[tokio::test...]`. Angka utama sama persis dengan skrip M1-M4 (termasuk artefak +1 per berkas,
      lihat snapshot()); `*_exact` tanpa artefak.
  python3 -I scripts/report/loc.py stages RANGE [--json]
      Baris Rust bertambah/berkurang per tahap untuk commit di RANGE (mis. `2db826c..HEAD`). Tahap dibaca dari judul
      commit (`(S12 ...)`, `(S3b)`, `(G2-fix-a)`, `(G1)`, `(ORCH ...)`, `(B0)`), lalu dari kurung pertama yang memuat
      salah satu nama itu; selain itu `?`. Berkas crates/**/*.rs tanpa direktori tests/, data/, benches/. Kolom:
      produksi, uji di src (sesudah `#[cfg(test)]` pertama), harness produksi, dan harness uji (crate karat-difftest).
Opsi bersama: --repo DIR (bawaan: repo tempat skrip ini berada).

Tidak ada nilai lokal tertanam (repo publik, docs/m5/plan.md K-M5-2): path repo dari --repo atau lokasi skrip.
"""
import argparse
import json
import os
import re
import subprocess
import sys
from collections import Counter, defaultdict

STAGE = r"S\d+[ab]?|G\d+-fix-[a-z]|G\d+-fix|G\d+|ORCH|B\d+"
STAGE_FIRST = re.compile(rf"\(({STAGE})[,): ]")
STAGE_ANY = re.compile(rf"\((?:[^()]*?\b)?({STAGE})(?![-\w])")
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
    """{path: teks} isi berkas di rev lewat satu `git cat-file --batch`."""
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
    """Nomor baris (mulai 1) `#[cfg(test)]` pertama, atau None."""
    for n, line in enumerate(text.split("\n"), 1):
        if line.strip().startswith("#[cfg(test)]"):
            return n
    return None


def ls(repo, rev, path):
    return git(repo, "ls-tree", "-r", "--name-only", rev, "--", path).decode().split("\n")


def snapshot(repo, rev):
    files = [f for f in ls(repo, rev, "crates") if f.endswith(".rs")]
    texts = blobs(repo, rev, files)
    prod = test = ntest = harness_prod = 0
    exact = Counter()
    for f, txt in texts.items():
        # Cara skrip M1-M4 (angka laporan M1-M4): split("\n") menghitung elemen kosong sesudah newline akhir sebagai
        # satu baris, jadi berkas tanpa #[cfg(test)] (produksi) atau sisa sesudahnya (uji) +1. Angka tanpa artefak
        # itu ada di production_lines_exact/test_lines_exact.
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
    top = Counter(f.split("/")[1] for f in scen if f.count("/") >= 2)
    specs = [f for f in ls(repo, rev, "e2e/tests") if f.endswith(".spec.ts")]
    return {"rev": rev, "commit": git(repo, "rev-parse", rev).decode().strip(), "production_lines": prod,
            "production_lines_harness": harness_prod, "test_lines": test, "rust_tests": ntest,
            "production_lines_exact": exact["p"], "test_lines_exact": exact["t"],
            "scenarios": len(scen), "scenarios_by_dir": dict(sorted(top.items())), "e2e_specs": len(specs)}


def stage_of(subject):
    m = STAGE_FIRST.search(subject) or STAGE_ANY.search(subject)
    return m.group(1) if m else "?"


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
        parents = git(repo, "rev-list", "--parents", "-n", "1", h).decode().split()
        parent = parents[1] if len(parents) > 1 else None
        new = blobs(repo, h, files)
        old = blobs(repo, parent, files) if parent else {}
        base = parent or git(repo, "hash-object", "-t", "tree", "/dev/null").decode().strip()
        diff = git(repo, "diff", "-U0", "--no-color", "--no-renames", base, h, "--", *files).decode(errors="replace")
        old_path = new_path = None
        header = False
        o = n = 0
        for dl in diff.split("\n"):
            if dl.startswith("diff --git "):
                header, old_path, new_path = True, None, None
                continue
            if header:  # kepala berkas sampai hunk pertama: `--- a/<lama>`, `+++ b/<baru>` (/dev/null = None)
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
                continue
            if dl.startswith("+") and new_path:
                path = new_path
                harness = path.startswith("crates/karat-difftest/")
                tsn = test_start(new.get(path, "")) if path in new else None
                kind = ("ht" if harness else "t") if tsn and n >= tsn else ("hp" if harness else "p")
                acc[st][kind + "+"] += 1
                n += 1
            elif dl.startswith("-") and old_path:
                path = old_path
                harness = path.startswith("crates/karat-difftest/")
                tso = test_start(old.get(path, "")) if path in old else None
                kind = ("ht" if harness else "t") if tso and o >= tso else ("hp" if harness else "p")
                acc[st][kind + "-"] += 1
                o += 1
    out = {}
    for st in sorted(set(acc) | set(ncommit)):
        c = acc[st]
        out[st] = {"commits": ncommit[st],
                   **{f"{k}_{s}": c[f"{code}{sign}"] for k, code in (("production", "p"), ("test_src", "t"),
                                                                     ("harness_production", "hp"),
                                                                     ("harness_test", "ht"))
                      for s, sign in (("added", "+"), ("removed", "-"))}}
    return out


def main(argv=None):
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
    a = ap.parse_args(argv)
    as_json = a.json or a.json_sub
    try:
        if a.cmd == "snapshot":
            d = snapshot(a.repo, a.rev)
            if as_json:
                print(json.dumps(d, indent=1, sort_keys=True))
            else:
                print(f"{a.rev} ({d['commit'][:7]}): produksi {d['production_lines']} (harness "
                      f"{d['production_lines_harness']}), uji {d['test_lines']}, uji Rust {d['rust_tests']}, "
                      f"skenario {d['scenarios']} {d['scenarios_by_dir']}, spec E2E {d['e2e_specs']}")
        else:
            d = stages(a.repo, a.range)
            if as_json:
                print(json.dumps(d, indent=1, sort_keys=True))
            else:
                print("tahap\tcommit\tproduksi +/-\tuji-src +/-\tharness-produksi +/-\tharness-uji +/-")
                for st, v in d.items():
                    cols = [f"+{v[k + '_added']}/-{v[k + '_removed']}"
                            for k in ("production", "test_src", "harness_production", "harness_test")]
                    print("\t".join([st, str(v["commits"]), *cols]))
    except GitError as e:
        print(f"loc.py: {e}", file=sys.stderr)
        return 2
    return 0


if __name__ == "__main__":
    sys.exit(main())
