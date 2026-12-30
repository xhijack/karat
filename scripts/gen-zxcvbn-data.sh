#!/usr/bin/env bash
# Generated data of the crate `karat-zxcvbn` (port of zxcvbn-python 4.5.0, FR-AUTH-6, M5-D14, docs/m5/plan.md section
# 3.2 S6).
#
# Source: the `zxcvbn` 4.5.0 package in the Python of the oracle image (`oracle/image.sh`,
# `env/lib/python3.*/site-packages/zxcvbn`), run in a single-use SANDBOX container (`docker run --rm --network none`,
# M5-D21), not in the live oracle container. Does not touch the oracle's DB, Redis, or files.
#
#   scripts/gen-zxcvbn-data.sh            rewrite crates/karat-zxcvbn/data/*.json and data/SHA256SUMS
#   scripts/gen-zxcvbn-data.sh --golden   generate the golden vectors crates/karat-zxcvbn/tests/data/golden.jsonl from
#                                         tests/data/golden-input.jsonl (the result of `zxcvbn(pw, user_inputs, 128)`)
#   scripts/gen-zxcvbn-data.sh --check    generate to a temporary directory and compare the data, SHA256SUMS, and golden
#                                         vectors with the committed ones, then compare the Rust casing (`Data::lower`,
#                                         `is_upper`, `is_lower`) with CPython for ALL code points (the dump
#                                         `unicode_exhaustive.jsonl` from the image's Python, karat-zxcvbn unit test
#                                         `pystr::tests::unicode_exhaustive_cpython`, G1D-1); exit 1 if different (writes
#                                         nothing; `cargo` uses the CARGO_TARGET_DIR of the caller)
#
# Data files:
#   frequency_lists.json  `zxcvbn/frequency_lists.py:FREQUENCY_LISTS` (dict order and word order are kept; each list is
#                         one comma-separated text as in its source)
#   adjacency_graphs.json `zxcvbn/adjacency_graphs.py:ADJACENCY_GRAPHS`
#   unicode.json          CPython predicates used by the `re` regexes and `int()` of zxcvbn that have no equivalent in
#                         the Rust std: `str.isdecimal` (`\d`, `int()`; ranges with the value of `unicodedata.decimal`)
#                         and `str.isspace` (`\s`, the strip of `int()`), from `unicodedata.unidata_version` of the
#                         oracle's Python
#   unicode_case.json     CPython casing (G1D-1 review G1, K-M5-27; separate from the S13 tables
#                         `crates/karat-core/data/unicode_*`): ranges of `str.islower()`/`str.isupper()` per
#                         character (`Py_UNICODE_ISLOWER`/`ISUPPER`), `Case_Ignorable`, and `Cased` for characters that
#                         are not case-ignorable (the final sigma context of
#                         `Objects/unicodeobject.c:handle_capital_sigma`, derived from `str.lower()` on `"A" + c + "Σ"`
#                         and `"1" + c + "Σ"`), and the `chr(c).lower()` mappings that change
#                         (`_PyUnicode_ToLowerFull`, without U+03A3). Surrogates are skipped (not a Rust `char`)
#   SHA256SUMS            sha256 of the upstream source files (`zxcvbn/*.py`) and of the data files above
#
# Golden vectors: one JSON line per case `{"password", "user_inputs", "result"|"error"}`; `error` = the upstream
# exception (`"<type>: <message>"`); `result` = the text of `json.dumps(result, default=...)` (Decimal -> float,
# `re.Match` -> `.string` like `frappe/utils/response.py:json_handler`) without `calc_time` (time) and `password`
# (dropped by `user.py:test_password_strength`).
set -euo pipefail
cd "$(dirname "$0")/.."

mode="${1:-data}"
case "$mode" in data | --golden | --check) ;; *) echo "usage: $0 [--golden|--check]" >&2; exit 2 ;; esac

image="${ZXCVBN_IMAGE:-$(oracle/image.sh)}"
crate=crates/karat-zxcvbn
data="$crate/data"
golden_in="$crate/tests/data/golden-input.jsonl"
golden_out="$crate/tests/data/golden.jsonl"

work="$(mktemp -d)"
name="karat-zxcvbn-gen-$$"
cleanup() {
  docker rm -f "$name" >/dev/null 2>&1 || true
  rm -rf "$work"
}
trap cleanup EXIT

cat >"$work/gen.py" <<'PY'
import decimal
import glob
import hashlib
import json
import os
import re
import sys
import unicodedata

import zxcvbn
from zxcvbn.adjacency_graphs import ADJACENCY_GRAPHS
from zxcvbn.frequency_lists import FREQUENCY_LISTS

mode, out = sys.argv[1], sys.argv[2]
pkg = os.path.dirname(zxcvbn.__file__)


def dump(obj):
    return json.dumps(obj, ensure_ascii=False, separators=(",", ":"))


def sha(path):
    with open(path, "rb") as f:
        return hashlib.sha256(f.read()).hexdigest()


if mode == "data":
    files = {}
    # The lists are stored as comma-separated text as in their source (`"...".split(",")`); words contain no comma.
    assert all("," not in w for lst in FREQUENCY_LISTS.values() for w in lst)
    files["frequency_lists.json"] = dump({k: ",".join(v) for k, v in FREQUENCY_LISTS.items()}) + "\n"
    files["adjacency_graphs.json"] = dump(ADJACENCY_GRAPHS) + "\n"
    decimal_runs = []
    space = []
    case = {"lower": [], "upper": [], "case_ignorable": [], "cased": []}

    def add_run(runs, cp):
        if runs and runs[-1][1] == cp - 1:
            runs[-1][1] = cp
        else:
            runs.append([cp, cp])

    lower_map = []
    for cp in range(0x110000):
        c = chr(cp)
        if not 0xD800 <= cp <= 0xDFFF:
            if c.islower():
                add_run(case["lower"], cp)
            if c.isupper():
                add_run(case["upper"], cp)
            # handle_capital_sigma: ("A" + c + "Σ") is final if c is case-ignorable (skipped back to "A") or c is Cased;
            # ("1" + c + "Σ") is final only if c is not case-ignorable and is Cased ("1" is not Cased).
            p_a = ("A" + c + "\u03a3").lower().endswith("\u03c2")
            p_1 = ("1" + c + "\u03a3").lower().endswith("\u03c2")
            if p_a and not p_1:
                add_run(case["case_ignorable"], cp)
            if p_1:
                add_run(case["cased"], cp)
            if cp != 0x3A3 and c.lower() != c:
                lower_map.append([cp, c.lower()])
        if c.isdecimal():
            v = unicodedata.decimal(c)
            last = decimal_runs[-1] if decimal_runs else None
            if last and last[1] == cp - 1 and last[2] + (cp - last[0]) == v:
                last[1] = cp
            else:
                decimal_runs.append([cp, cp, v])
        if c.isspace():
            space.append(cp)
    files["unicode.json"] = dump(
        {
            "unidata_version": unicodedata.unidata_version,
            "decimal": decimal_runs,
            "space": space,
        }
    ) + "\n"
    files["unicode_case.json"] = dump(
        {"unidata_version": unicodedata.unidata_version, **case, "lower_map": lower_map}
    ) + "\n"
    for fname, text in files.items():
        with open(os.path.join(out, fname), "w", encoding="utf-8") as f:
            f.write(text)
    sums = []
    for src in sorted(glob.glob(os.path.join(pkg, "*.py"))):
        sums.append(f"{sha(src)}  upstream/zxcvbn-4.5.0/{os.path.basename(src)}")
    for fname in sorted(files):
        sums.append(f"{sha(os.path.join(out, fname))}  {fname}")
    with open(os.path.join(out, "SHA256SUMS"), "w") as f:
        f.write("\n".join(sums) + "\n")
elif mode == "exhaustive":
    # One line per code point (without surrogates): [cp, islower, isupper, lower(c), lower("A"+c+"Σ"),
    # lower("1"+c+"Σ"), lower("Σ"+c), lower("aΣ"+c)] for the Rust test `unicode_exhaustive` (G1D-1).
    with open(os.path.join(out, "unicode_exhaustive.jsonl"), "w", encoding="utf-8") as f:
        f.write(dump({"unidata_version": unicodedata.unidata_version}) + "\n")
        for cp in range(0x110000):
            if 0xD800 <= cp <= 0xDFFF:
                continue
            c = chr(cp)
            row = [
                cp,
                c.islower(),
                c.isupper(),
                c.lower(),
                ("A" + c + "\u03a3").lower(),
                ("1" + c + "\u03a3").lower(),
                ("\u03a3" + c).lower(),
                ("a\u03a3" + c).lower(),
            ]
            f.write(dump(row) + "\n")
elif mode == "golden":
    def default(o):
        if isinstance(o, decimal.Decimal):
            return float(o)
        if isinstance(o, re.Match):
            return o.string
        raise TypeError(repr(o))

    lines = []
    with open(sys.argv[3], encoding="utf-8") as f:
        for raw in f:
            raw = raw.strip()
            if not raw or raw.startswith("//"):
                continue
            case = json.loads(raw)
            pw, inputs = case["password"], case.get("user_inputs", [])
            if len(pw) > 128:
                pw = pw[:128]
            rec = {"password": case["password"], "user_inputs": inputs}
            try:
                res = zxcvbn.zxcvbn(pw, inputs, max_length=128)
            except Exception as e:  # noqa: BLE001 - the upstream exception is compared too
                rec["error"] = f"{type(e).__name__}: {e}"
            else:
                res.pop("calc_time", None)
                res.pop("password", None)
                rec["result"] = json.dumps(res, default=default)
            lines.append(json.dumps(rec, ensure_ascii=False))
    with open(os.path.join(out, "golden.jsonl"), "w", encoding="utf-8") as f:
        f.write("\n".join(lines) + "\n")
PY

run_gen() { # <mode> <output directory> [input]
  local m="$1" outdir="$2"
  mkdir -p "$outdir"
  chmod a+rwx "$outdir"
  local extra=()
  if [ -n "${3:-}" ]; then
    cp "$3" "$work/input.jsonl"
    extra=(/in/input.jsonl)
  fi
  # Only the input, which the host owns, is opened up; the output of a previous run belongs to the container's uid.
  chmod a+rx "$work"
  chmod a+r "$work/gen.py"
  [ -e "$work/input.jsonl" ] && chmod a+r "$work/input.jsonl"
  # The image's default user (frappe) reads the bench env; the output is opened up for the host (the pattern of
  # roundtrip.sh).
  docker run --rm --name "$name" --network none \
    -v "$work:/in:ro" -v "$(realpath "$outdir"):/out" \
    --entrypoint bash "$image" -c '
      /home/frappe/frappe-bench/env/bin/python -I /in/gen.py "$@" && find /out -mindepth 1 -exec chmod a+rwX {} +' _ "$m" /out "${extra[@]}"
}

case "$mode" in
  data)
    run_gen data "$work/data"
    mkdir -p "$data"
    cp "$work"/data/{frequency_lists.json,adjacency_graphs.json,unicode.json,unicode_case.json,SHA256SUMS} "$data/"
    echo "written: $data (image $image)"
    cat "$data/SHA256SUMS"
    ;;
  --golden)
    run_gen golden "$work/golden" "$golden_in"
    cp "$work/golden/golden.jsonl" "$golden_out"
    echo "written: $golden_out ($(wc -l <"$golden_out") cases, image $image)"
    ;;
  --check)
    run_gen data "$work/data"
    run_gen golden "$work/golden" "$golden_in"
    run_gen exhaustive "$work/exhaustive"
    rc=0
    for f in frequency_lists.json adjacency_graphs.json unicode.json unicode_case.json SHA256SUMS; do
      cmp -s "$work/data/$f" "$data/$f" || { echo "DRIFT: $data/$f" >&2; rc=1; }
    done
    cmp -s "$work/golden/golden.jsonl" "$golden_out" || { echo "DRIFT: $golden_out" >&2; rc=1; }
    # G1D-1: Rust casing vs CPython for all code points (the test reads the dump through ZXCVBN_UNICODE_EXHAUSTIVE;
    # without that env the test is skipped, so `make check` does not need the image).
    if ZXCVBN_UNICODE_EXHAUSTIVE="$work/exhaustive/unicode_exhaustive.jsonl" \
      cargo test -q -p karat-zxcvbn --lib -- pystr::tests::unicode_exhaustive_cpython --exact --nocapture \
        >"$work/exhaustive.log" 2>&1; then
      grep -h "unicode_exhaustive:" "$work/exhaustive.log" || true
    else
      cat "$work/exhaustive.log" >&2
      echo "DIFF: casing of Rust karat-zxcvbn vs CPython (unicode_exhaustive_cpython)" >&2
      rc=1
    fi
    [ "$rc" = 0 ] && echo "zxcvbn data, golden vectors, and Unicode casing equal the image $image"
    exit "$rc"
    ;;
esac
