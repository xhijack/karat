#!/usr/bin/env bash
# Data terbangkit crate `karat-zxcvbn` (port zxcvbn-python 4.5.0, FR-AUTH-6, M5-D14, docs/m5/plan.md bagian 3.2 S6).
#
# Sumber: paket `zxcvbn` 4.5.0 di Python image oracle (`oracle/image.sh`, `env/lib/python3.*/site-packages/zxcvbn`),
# dijalankan di container SANDBOX sekali pakai (`docker run --rm --network none`, M5-D21), bukan di container oracle
# hidup. Tidak menyentuh DB, Redis, atau berkas oracle.
#
#   scripts/gen-zxcvbn-data.sh            tulis ulang crates/karat-zxcvbn/data/*.json dan data/SHA256SUMS
#   scripts/gen-zxcvbn-data.sh --golden   bangkitkan vektor emas crates/karat-zxcvbn/tests/data/golden.jsonl dari
#                                         tests/data/golden-input.jsonl (hasil `zxcvbn(pw, user_inputs, 128)`)
#   scripts/gen-zxcvbn-data.sh --check    bangkitkan ke direktori sementara dan bandingkan data, SHA256SUMS, dan vektor
#                                         emas dengan yang di-commit, lalu bandingkan casing Rust (`Data::lower`,
#                                         `is_upper`, `is_lower`) dengan CPython untuk SEMUA code point (dump
#                                         `unicode_exhaustive.jsonl` dari Python image, uji unit karat-zxcvbn
#                                         `pystr::tests::unicode_exhaustive_cpython`, G1D-1); exit 1 bila beda (tanpa
#                                         menulis apa pun; `cargo` memakai CARGO_TARGET_DIR pemanggil)
#
# Berkas data:
#   frequency_lists.json  `zxcvbn/frequency_lists.py:FREQUENCY_LISTS` (urutan dict dan urutan kata dipertahankan; tiap
#                         daftar satu teks berpisah koma seperti sumbernya)
#   adjacency_graphs.json `zxcvbn/adjacency_graphs.py:ADJACENCY_GRAPHS`
#   unicode.json          predikat CPython yang dipakai regex `re` dan `int()` zxcvbn tetapi tidak ada padanannya di
#                         std Rust: `str.isdecimal` (`\d`, `int()`; rentang dengan nilai `unicodedata.decimal`) dan
#                         `str.isspace` (`\s`, `int()` strip), dari `unicodedata.unidata_version` Python oracle
#   unicode_case.json     casing CPython (G1D-1 review G1, K-M5-27; terpisah dari tabel S13 `crates/karat-core/data/
#                         unicode_*`): rentang `str.islower()`/`str.isupper()` per karakter (`Py_UNICODE_ISLOWER`/
#                         `ISUPPER`), `Case_Ignorable` dan `Cased` untuk karakter yang tidak case-ignorable (konteks sigma
#                         akhir `Objects/unicodeobject.c:handle_capital_sigma`, diturunkan dari `str.lower()` atas
#                         `"A" + c + "Σ"` dan `"1" + c + "Σ"`), dan pemetaan `chr(c).lower()` yang berubah
#                         (`_PyUnicode_ToLowerFull`, tanpa U+03A3). Surrogat dilewati (bukan `char` Rust)
#   SHA256SUMS            sha256 berkas sumber upstream (`zxcvbn/*.py`) dan berkas data di atas
#
# Vektor emas: satu baris JSON per kasus `{"password", "user_inputs", "result"|"error"}`; `error` = exception
# upstream (`"<tipe>: <pesan>"`); `result` = teks
# `json.dumps(hasil, default=...)` (Decimal -> float, `re.Match` -> `.string` seperti
# `frappe/utils/response.py:json_handler`) tanpa `calc_time` (waktu) dan `password` (dibuang
# `user.py:test_password_strength`).
set -euo pipefail
cd "$(dirname "$0")/.."

mode="${1:-data}"
case "$mode" in data | --golden | --check) ;; *) echo "pemakaian: $0 [--golden|--check]" >&2; exit 2 ;; esac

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
    # Daftar disimpan sebagai teks berpisah koma seperti sumbernya (`"...".split(",")`), kata tidak memuat koma.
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
            # handle_capital_sigma: ("A" + c + "Σ") final bila c case-ignorable (dilewati sampai "A") atau c Cased;
            # ("1" + c + "Σ") final hanya bila c tidak case-ignorable dan Cased ("1" tidak Cased).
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
    # Satu baris per code point (tanpa surrogat): [cp, islower, isupper, lower(c), lower("A"+c+"Σ"),
    # lower("1"+c+"Σ"), lower("Σ"+c), lower("aΣ"+c)] untuk uji Rust `unicode_exhaustive` (G1D-1).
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
            except Exception as e:  # noqa: BLE001 - exception upstream juga dibandingkan
                rec["error"] = f"{type(e).__name__}: {e}"
            else:
                res.pop("calc_time", None)
                res.pop("password", None)
                rec["result"] = json.dumps(res, default=default)
            lines.append(json.dumps(rec, ensure_ascii=False))
    with open(os.path.join(out, "golden.jsonl"), "w", encoding="utf-8") as f:
        f.write("\n".join(lines) + "\n")
PY

run_gen() { # <mode> <direktori keluaran> [masukan]
  local m="$1" outdir="$2"
  mkdir -p "$outdir"
  chmod a+rwx "$outdir"
  local extra=()
  if [ -n "${3:-}" ]; then
    cp "$3" "$work/input.jsonl"
    extra=(/in/input.jsonl)
  fi
  # Hanya masukan milik host yang dibuka; keluaran run sebelumnya milik uid container.
  chmod a+rx "$work"
  chmod a+r "$work/gen.py"
  [ -e "$work/input.jsonl" ] && chmod a+r "$work/input.jsonl"
  # User bawaan image (frappe) membaca env bench; keluaran dibuka untuk host (pola roundtrip.sh).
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
    echo "ditulis: $data (image $image)"
    cat "$data/SHA256SUMS"
    ;;
  --golden)
    run_gen golden "$work/golden" "$golden_in"
    cp "$work/golden/golden.jsonl" "$golden_out"
    echo "ditulis: $golden_out ($(wc -l <"$golden_out") kasus, image $image)"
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
    # G1D-1: casing Rust vs CPython untuk semua code point (uji membaca dump lewat ZXCVBN_UNICODE_EXHAUSTIVE; tanpa
    # env itu uji dilewati, jadi `make check` tidak butuh image).
    if ZXCVBN_UNICODE_EXHAUSTIVE="$work/exhaustive/unicode_exhaustive.jsonl" \
      cargo test -q -p karat-zxcvbn --lib -- pystr::tests::unicode_exhaustive_cpython --exact --nocapture \
        >"$work/exhaustive.log" 2>&1; then
      grep -h "unicode_exhaustive:" "$work/exhaustive.log" || true
    else
      cat "$work/exhaustive.log" >&2
      echo "BEDA: casing Rust karat-zxcvbn vs CPython (unicode_exhaustive_cpython)" >&2
      rc=1
    fi
    [ "$rc" = 0 ] && echo "data, vektor emas, dan casing Unicode zxcvbn sama dengan image $image"
    exit "$rc"
    ;;
esac
