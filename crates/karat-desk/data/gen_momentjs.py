#!/usr/bin/env python3
"""Generates crates/karat-desk/data/momentjs.json from frappe/utils/momentjs.py (STUB S-BOOT-15 removed, gaps G1).

The table `data` (a static copy of moment-timezone: `zones`, `rules`, `links`) is read with `ast.literal_eval`, without
executing the module. The Python dict order is kept. `source_sha256` is used by the drift test
`karat_desk::boot::momentjs::tests` against `var/apps` (a copy of the app source of the oracle).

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
        raise SystemExit(f"{path}: `data` does not have the form {{zones, rules, links}}")
    out = {
        "source": "frappe/utils/momentjs.py",
        "source_sha256": hashlib.sha256(raw).hexdigest(),
        "data": data,
    }
    json.dump(out, sys.stdout, ensure_ascii=False, indent=1)
    sys.stdout.write("\n")


if __name__ == "__main__":
    main()
