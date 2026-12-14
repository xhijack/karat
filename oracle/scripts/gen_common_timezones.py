"""Pembangkit crates/karat-desk/data/common_timezones.txt (M5 S15, docs/m5/plan.md bagian 3.2 S15).

`frappe/core/doctype/user/user.py:get_timezones` mengembalikan `{"timezones": sorted(pytz.common_timezones)}`
(`_get_timezones`, `lru_cache`). Karat tidak membawa pytz; daftar ini dibangkitkan dari pytz di Python bench image
oracle yang sama (container sandbox, bukan oracle hidup; docs/m5/plan.md bagian 9 "Oracle"):

    docker run --rm --network none -i --entrypoint /home/frappe/frappe-bench/env/bin/python \
      karat-oracle:v16.63.1 -I - < oracle/scripts/gen_common_timezones.py \
      > crates/karat-desk/data/common_timezones.txt

Format: satu nama zona per baris, urutan `sorted()` Python (titik kode), diakhiri newline. Versi pytz dicetak ke
stderr dan dicatat di docs/m5/handoff-s15.md bagian "Notice"; uji `karat_desk::user_admin::user_read::tests`
mem-pin jumlah baris dan sha256 berkas.
"""

import sys

import pytz


def main() -> None:
    zones = sorted(pytz.common_timezones)
    for z in zones:
        if "\n" in z or z != z.strip():
            raise SystemExit(f"nama zona tidak terduga: {z!r}")
        sys.stdout.write(z + "\n")
    sys.stderr.write(f"pytz {pytz.__version__}: {len(zones)} zona\n")


if __name__ == "__main__":
    main()
