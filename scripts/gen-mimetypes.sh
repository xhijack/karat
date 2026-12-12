#!/usr/bin/env bash
# Tabel `mimetypes` Python oracle untuk Karat (FR-API-6/7, M4-D9, files.md J17; tahap S11).
#
# `Content-Type` berkas privat (`frappe/utils/response.py:send_private_file`: `mimetypes.guess_type(file_name)`),
# `File.file_type`, `ALLOWED_MIMETYPES` upload, dan `as_raw` (`download_file`) memakai modul `mimetypes` Python
# container oracle, yang membaca `/etc/mime.types` image. Karat memakai salinan tabelnya
# (`crates/karat-doc/src/file/py_mimetypes.json`, dimuat `karat_doc::file::mime`), dibangkitkan
# `crates/karat-doc/src/file/gen_py_mimetypes.py` di Python container backend oracle (hanya baca, `python3 -I`).
# Naik image/tag upstream berarti tabel harus dibangkitkan ulang; `--check` adalah uji drift-nya.
#
#   scripts/gen-mimetypes.sh            tulis ulang py_mimetypes.json dari container oracle
#   scripts/gen-mimetypes.sh --check    bandingkan dengan container; exit 1 bila beda (tanpa menulis apa pun)
#
# Butuh container `backend` oracle yang berjalan (`docker compose -p karat-oracle`); tidak menyentuh DB, Redis, atau
# berkas oracle.
set -euo pipefail
cd "$(dirname "$0")/.."

mode="${1:-}"
case "$mode" in '' | --check) ;; *) echo "pemakaian: $0 [--check]" >&2; exit 2 ;; esac

gen=crates/karat-doc/src/file/gen_py_mimetypes.py
# GEN_MIMETYPES_TABLE: tabel pembanding lain, hanya untuk uji negatif --check.
table="${GEN_MIMETYPES_TABLE:-crates/karat-doc/src/file/py_mimetypes.json}"
export ORACLE_IMAGE="${ORACLE_IMAGE:-$(oracle/image.sh)}"
compose=(docker compose -f oracle/compose.yaml -p karat-oracle)
"${compose[@]}" ps --status running --services 2>/dev/null | grep -qx backend ||
  { echo "oracle backend belum jalan: make oracle-up" >&2; exit 2; }

tmp="$(mktemp)"
trap 'rm -f "$tmp"' EXIT
"${compose[@]}" exec -T backend python3 -I - <"$gen" >"$tmp"
python3 -I -c 'import json, sys; json.load(open(sys.argv[1]))' "$tmp" ||
  { echo "keluaran generator bukan JSON" >&2; exit 1; }

if [ "$mode" = --check ]; then
  if cmp -s "$tmp" "$table"; then
    echo "tabel mimetypes sama dengan container oracle ($table)"
    exit 0
  fi
  echo "DRIFT: $table berbeda dari mimetypes Python container oracle; jalankan $0 lalu periksa diff" >&2
  diff -u "$table" "$tmp" | head -40 >&2 || true
  exit 1
fi
cp "$tmp" "$table"
echo "ditulis: $table"
