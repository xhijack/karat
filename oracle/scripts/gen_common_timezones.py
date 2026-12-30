"""Generator of crates/karat-desk/data/common_timezones.txt (M5 S15, docs/m5/plan.md section 3.2 S15).

`frappe/core/doctype/user/user.py:get_timezones` returns `{"timezones": sorted(pytz.common_timezones)}`
(`_get_timezones`, `lru_cache`). Karat does not ship pytz; this list is generated from the pytz in the bench Python of
the same oracle image (a sandbox container, not the live oracle; docs/m5/plan.md section 9 "Oracle"):

    docker run --rm --network none -i --entrypoint /home/frappe/frappe-bench/env/bin/python \
      karat-oracle:v16.63.1 -I - < oracle/scripts/gen_common_timezones.py \
      > crates/karat-desk/data/common_timezones.txt

Format: one zone name per line, in Python `sorted()` order (code points), with a newline at the end. The pytz version is
printed to stderr and recorded in docs/m5/handoff-s15.md section "Notice"; the test
`karat_desk::user_admin::user_read::tests` pins the number of lines and the sha256 of the file.
"""

import sys

import pytz


def main() -> None:
    zones = sorted(pytz.common_timezones)
    for z in zones:
        if "\n" in z or z != z.strip():
            raise SystemExit(f"unexpected zone name: {z!r}")
        sys.stdout.write(z + "\n")
    sys.stderr.write(f"pytz {pytz.__version__}: {len(zones)} zones\n")


if __name__ == "__main__":
    main()
