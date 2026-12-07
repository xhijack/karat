#!/usr/bin/env python3
"""Bangkitkan crates/karat-desk/data/momentjs.json dari frappe/utils/momentjs.py (STUB S-BOOT-15 dihapus, gaps G1).

Tabel `data` (salinan statis moment-timezone: `zones`, `rules`, `links`) dibaca dengan `ast.literal_eval`, tanpa
mengeksekusi modul. Urutan dict Python dipertahankan. `source_sha256` dipakai uji drift
`karat_desk::boot::momentjs::tests` terhadap `var/apps` (salinan source app oracle).

    python3 -I crates/karat-desk/data/gen_momentjs.py var/apps/frappe/frappe/utils/momentjs.py \
        > crates/karat-desk/data/momentjs.json
"""

import ast
import hashlib
import json
import sys


def main() -> None:
    path = sys.argv[1]
    with open(path, "rb") as f:
        raw = f.read()
    data = None
    for node in ast.parse(raw).body:
        if (
            isinstance(node, ast.Assign)
            and len(node.targets) == 1
            and isinstance(node.targets[0], ast.Name)
            and node.targets[0].id == "data"
        ):
            data = ast.literal_eval(node.value)
    if not isinstance(data, dict) or list(data) != ["zones", "rules", "links"]:
        raise SystemExit(f"{path}: `data` tidak berbentuk {{zones, rules, links}}")
    out = {
        "source": "frappe/utils/momentjs.py",
        "source_sha256": hashlib.sha256(raw).hexdigest(),
        "data": data,
    }
    json.dump(out, sys.stdout, ensure_ascii=False, indent=1)
    sys.stdout.write("\n")


if __name__ == "__main__":
    main()
