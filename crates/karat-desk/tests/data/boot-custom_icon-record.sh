#!/usr/bin/env bash
# Records the golden `to_symbol` of Custom Icon (boot-custom_icon.json) again with the upstream function
# frappe/core/doctype/custom_icon/custom_icon.py:to_symbol (xml.etree.ElementTree) in the oracle backend container.
# Read only: the Python in the container opens no site or DB. Input = the columns `name` and `svg` of the existing
# golden file; the column `symbol` (or `error` = name of the exception class) is written again. Used by the test
# karat_desk::boot::custom_icon (byte for byte).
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
echo "$GOLDEN: $(python3 -I -c 'import json,sys; print(len(json.load(open(sys.argv[1]))))' "$GOLDEN") cases"
