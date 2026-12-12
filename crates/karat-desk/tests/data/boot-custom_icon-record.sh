#!/usr/bin/env bash
# Rekam ulang golden `to_symbol` Custom Icon (boot-custom_icon.json) dengan fungsi upstream
# frappe/core/doctype/custom_icon/custom_icon.py:to_symbol (xml.etree.ElementTree) di container backend oracle.
# Hanya membaca: Python di container tidak membuka site atau DB. Masukan = kolom `name` dan `svg` berkas golden
# yang ada; kolom `symbol` (atau `error` = nama kelas exception) ditulis ulang. Dipakai uji
# karat_desk::boot::custom_icon (byte demi byte).
#
#   crates/karat-desk/tests/data/boot-custom_icon-record.sh
set -euo pipefail
cd "$(dirname "$0")/../../../.."

GOLDEN="crates/karat-desk/tests/data/boot-custom_icon.json"
compose=(docker compose -f oracle/compose.yaml -p karat-oracle)
work="$(mktemp -d)"
trap 'rm -rf "$work"' EXIT

python3 -I -c '
import json, sys
cases = json.load(open(sys.argv[1], encoding="utf-8"))
json.dump([{"name": c["name"], "svg": c["svg"]} for c in cases], sys.stdout, ensure_ascii=False)
' "$GOLDEN" >"$work/cases.json"

read -r -d '' GEN <<'PY' || true
import json
import sys

from frappe.core.doctype.custom_icon.custom_icon import to_symbol

out = []
for c in json.load(sys.stdin):
    r = {"name": c["name"], "svg": c["svg"]}
    try:
        r["symbol"] = to_symbol(c["name"], c["svg"])
    except Exception as e:
        r["error"] = type(e).__name__
    out.append(r)
json.dump(out, sys.stdout, ensure_ascii=False, indent=1)
sys.stdout.write("\n")
PY

"${compose[@]}" exec -T -w /home/frappe/frappe-bench/sites backend /home/frappe/frappe-bench/env/bin/python -I -c "$GEN" \
  <"$work/cases.json" >"$work/golden.json"
mv "$work/golden.json" "$GOLDEN"
echo "$GOLDEN: $(python3 -I -c 'import json,sys; print(len(json.load(open(sys.argv[1]))))' "$GOLDEN") kasus"
