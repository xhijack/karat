#!/usr/bin/env python3
"""Generates the seed of `karat new-site` and its references (U5 option B, M6-D11) from the dump of a `bench new-site`
v16.63.1 that holds only frappe:

    crates/karat-cli/src/install/seed.json  initial frappe data that Karat's `install_app` does not write
                                            (`install/seed.rs`); inside the crate so that `cargo vendor` includes it
    schema.sql                              DDL of all tables and sequences, schema reference of
                                            `scripts/m6-acceptance3.sh`
    manifest.json                           upstream tag, row count of every table, and md5 of the two files above

    python3 -I fixtures/newsite-v16.63.1/build.py [--check] [--dump FILE.sql.gz]

By default it reads `fixtures/doctor-v1/fresh.sql.gz` (`fixtures/doctor-v1/build.sh`, run on the OE). `--check` does
not write and fails if the result differs from the existing files. The result depends only on the upstream tag, not on
when the site was created:

- a time after the commit of the tag is an installation time, written as `{"now": n}` (n = its position); other times
  come from upstream files and are written as they are;
- a table whose rows all have hash names is written without `name`; no other column refers to those names (checked);
- a column whose value equals the table default is not written;
- rows are sorted by their natural key, except `tabSingles`, which follows the order of the dump;
- what still differs between two `bench new-site` runs is not written, and `install/seed.rs` computes it: the additional
  roles of Administrator (their order follows the order of a Python `set` in `doctype.py:make_module_and_roles`) and
  `Expires:` in the `security.txt` preview, written as `{"expires": "<the text before it>"}`.

A dump that holds secrets, email addresses other than `@example.com`, or other dates after the commit of the tag in a
seed table is rejected.
"""

import argparse
import datetime
import decimal
import gzip
import hashlib
import json
import pathlib
import re
import sys

HERE = pathlib.Path(__file__).resolve().parent
ROOT = HERE.parent.parent
OUT = {
    "seed.json": ROOT / "crates/karat-cli/src/install/seed.json",
    "schema.sql": HERE / "schema.sql",
    "manifest.json": HERE / "manifest.json",
}

# Written by `install_app` and `karat new-site` themselves, so not part of the seed.
GENERATED = {
    "__Auth",
    "tabDocField",
    "tabDocPerm",
    "tabDocType",
    "tabDocType Action",
    "tabDocType Link",
    "tabDocType State",
    "tabModule Def",
    "tabPatch Log",
    "tabRole",
    "tabScheduled Job Type",
}

HASH = re.compile(r"[a-v0-9]{10}")
TIME = re.compile(r"\d{4}-\d\d-\d\d \d\d:\d\d:\d\d\.\d{6}")
DATE = re.compile(r"20\d\d-\d\d-\d\d")
# `security_settings.py:public_expires_section`: one year after that Single was saved, in UTC.
EXPIRES = re.compile(r"(.*\nExpires: )(\d{4}-\d\d-\d\dT\d\d:\d\d:\d\dZ)\n", re.S)
EMAIL = re.compile(r"[\w.+-]+@([\w-]+(?:\.[\w-]+)+)")
SECRET = re.compile(r"\$(?:pbkdf2|argon2|2[aby]\$|scrypt)|gAAAA[\w-]{20}|-----BEGIN|(?<![0-9a-fA-F])[0-9a-fA-F]{32,}")
SECRET_FIELD = re.compile(r"(?:password|secret|token|api_key|private_key|encryption_key|client_id|access_key)$")

ESCAPES = {"n": "\n", "t": "\t", "r": "\r", "0": "\0", "Z": "\x1a", "b": "\b"}
STRING_END = re.compile(r"[\\']")
WORD_END = re.compile(r"[ ,)]")


def literal(sql, i):
    """SQL literal that starts at `i`: (value, position after it). Numbers become Decimal."""
    if sql[i] != "'":
        end = WORD_END.search(sql, i).start()
        word = sql[i:end]
        return (None if word == "NULL" else decimal.Decimal(word)), end
    out, i = [], i + 1
    while True:
        at = STRING_END.search(sql, i).start()
        out.append(sql[i:at])
        if sql[at] == "\\":
            out.append(ESCAPES.get(sql[at + 1], sql[at + 1]))
            i = at + 2
        elif sql[at + 1] == "'":
            out.append("'")
            i = at + 2
        else:
            return "".join(out), at + 1


def default_of(line):
    """Column default from a `CREATE TABLE` line; no DEFAULT clause = NULL."""
    at = line.find(" DEFAULT ")
    if at < 0:
        return None
    rest = line[at + 9 :].rstrip(",") + ","
    return literal(rest, 0)[0]


def parse(sql):
    """DDL per object and rows per table, in the order of the dump."""
    ddl, columns, rows = {}, {}, {}
    for m in re.finditer(r"^CREATE (?:TABLE|SEQUENCE) `([^`]+)`.*?;$", sql, re.S | re.M):
        name, text = m[1], re.sub(r" AUTO_INCREMENT=\d+", "", m[0])
        ddl[name] = text
        lines = [line for line in text.split("\n") if line.startswith("  `")]
        columns[name] = {re.match(r"  `([^`]+)`", line)[1]: default_of(line) for line in lines}
    for m in re.finditer(r"^INSERT INTO `([^`]+)` VALUES\s*", sql, re.M):
        names, i = list(columns[m[1]]), m.end()
        out = rows.setdefault(m[1], [])
        while True:
            if sql[i] != "(":
                raise ValueError(f"{m[1]}: unreadable INSERT: {sql[i : i + 40]!r}")
            values = []
            while sql[i] in "(,":
                value, i = literal(sql, i + 1)
                values.append(value)
            out.append(dict(zip(names, values, strict=True)))
            i = re.compile(r"\)\s*").match(sql, i).end()
            if sql[i] == ";":
                break
            i = re.compile(r",\s*").match(sql, i).end()
    return ddl, columns, rows


def upstream():
    """`tag`, `commit`, and `commit_time` of the pinned upstream."""
    text = (ROOT / "crates/karat-upstream/data/UPSTREAM").read_text(encoding="utf-8")
    return dict(line.split("=", 1) for line in text.split())


def is_secret(field, value):
    emails = [m for m in EMAIL.findall(value) if m != "example.com"]
    # `force_user_to_reset_password` and the like hold a number.
    named = SECRET_FIELD.search(field) and value and not value.isdigit()
    return bool(emails or SECRET.search(value) or named)


def as_json(value):
    if isinstance(value, decimal.Decimal):
        return int(value) if value == value.to_integral_value() and value.as_tuple().exponent == 0 else float(value)
    return value


def sort_key(row):
    if "parent" in row and "defkey" in row:
        return (row["parent"], row["defkey"], "", "", 0)
    if row.get("parenttype"):
        return (row["parenttype"], row["parent"], row["parentfield"], "", int(row["idx"]))
    # A hash name must not decide the order.
    return ("" if HASH.fullmatch(row["name"]) else row["name"], row["creation"], "", "", 0)


def drop_added_roles(rows):
    """The `Has Role` rows without the result of `add_roles(*get_all("Role", pluck="name"))` (`utils/install.py:
    after_install`)."""
    first = {"parent": "Administrator", "role": "Administrator"}
    admin = sorted((r for r in rows["tabHas Role"] if r["parent"] == "Administrator"), key=lambda r: r["idx"])
    by_creation = sorted(rows["tabRole"], key=lambda r: r["creation"], reverse=True)
    want = ["Administrator"] + [r["name"] for r in by_creation if r["name"] != "Administrator"]
    if [r["role"] for r in admin] != want:
        raise ValueError("the role order of Administrator is not `creation desc`")
    return [r for r in rows["tabHas Role"] if r["parent"] != "Administrator" or first.items() <= r.items()]


def seed(columns, rows, tag_time):
    kept = {t: r for t, r in rows.items() if t not in GENERATED}
    kept["tabHas Role"] = drop_added_roles(rows)
    kept["tabDefaultValue"] = [r for r in rows["tabDefaultValue"] if r["defkey"] != "installed_apps"]
    # One ordinary name that happens to look like a hash is enough to drop the assumption for its whole table.
    unnamed = {t for t, rs in kept.items() if t != "tabSingles" and all(HASH.fullmatch(r["name"]) for r in rs)}
    hashed = {r["name"] for t in unnamed for r in kept[t]}
    cells = [(t, r, c, v) for t, rs in kept.items() for r in rs for c, v in r.items() if isinstance(v, str)]
    for table, row, column, value in cells:
        field = row["field"] if (table, column) == ("tabSingles", "value") else column
        if is_secret(field, value):
            raise ValueError(f"{table}.{field} holds a secret or an email address")
        if column != "name" and value in hashed:
            raise ValueError(f"{table}.{column} refers to the hash name {value}")
    stamps = sorted({v for *_, v in cells if TIME.fullmatch(v) and v > tag_time})
    order = {v: {"now": i} for i, v in enumerate(stamps)}
    for table, row, column, value in cells:
        expires = EXPIRES.fullmatch(value)
        if expires and (row.get("doctype"), row.get("field")) == ("Security Settings", "security_txt"):
            order[value] = {"expires": expires[1]}
        elif value not in order and any(d > tag_time[:10] for d in DATE.findall(value)):
            raise ValueError(f"{table}.{column} holds an installation date: {value!r}")
    out = {}
    for table, rs in sorted(kept.items()):
        ordered = rs if table == "tabSingles" else sorted(rs, key=sort_key)
        defaults = columns[table]
        out[table] = [
            {
                c: order.get(v, as_json(v)) if isinstance(v, str) else as_json(v)
                for c, v in row.items()
                if v != defaults[c] and not (c == "name" and table in unnamed)
            }
            for row in ordered
        ]
    return out


def render(sql):
    up = upstream()
    ddl, columns, rows = parse(sql)
    # The installation time uses the zone `Asia/Kolkata` (`utils/data.py:get_system_timezone`), ahead of UTC.
    tag_time = datetime.datetime.fromtimestamp(int(up["commit_time"]), datetime.timezone.utc).strftime("%Y-%m-%d %H:%M:%S")
    version = re.search(r"^-- version = (.+)$", sql, re.M)
    if version is None or f"v{version[1]}" != up["tag"]:
        raise ValueError(f"the dump is not {up['tag']}: {version and version[1]}")
    apps = [r["defvalue"] for r in rows["tabDefaultValue"] if r["defkey"] == "installed_apps"]
    if apps != ['["frappe"]']:
        raise ValueError(f"the dump must hold only frappe: {apps}")
    dumps = lambda v: json.dumps(v, ensure_ascii=False)  # noqa: E731
    tables = [
        f"{dumps(table)}: [\n" + ",\n".join(dumps(row) for row in rs) + "\n]"
        for table, rs in seed(columns, rows, tag_time).items()
    ]
    files = {
        "seed.json": "{\n" + ",\n".join(tables) + "\n}\n",
        "schema.sql": "\n".join(ddl[name] for name in sorted(ddl)) + "\n",
    }
    manifest = {
        "upstream": up["tag"],
        "commit": up["commit"],
        "md5": {name: hashlib.md5(text.encode()).hexdigest() for name, text in files.items()},
        "generated": sorted(GENERATED),
        "rows": {table: len(rows[table]) for table in sorted(rows)},
    }
    files["manifest.json"] = json.dumps(manifest, ensure_ascii=False, indent=1) + "\n"
    return files


def main():
    parser = argparse.ArgumentParser(description=__doc__.split("\n", 1)[0])
    parser.add_argument("--check", action="store_true")
    parser.add_argument("--dump", type=pathlib.Path, default=ROOT / "fixtures/doctor-v1/fresh.sql.gz")
    args = parser.parse_args()
    try:
        files = render(gzip.decompress(args.dump.read_bytes()).decode("utf-8"))
    except ValueError as e:
        sys.exit(f"build.py: {e}")
    stale = []
    for name, text in files.items():
        path = OUT[name]
        if not args.check:
            path.write_text(text, encoding="utf-8")
        elif not path.exists() or path.read_text(encoding="utf-8") != text:
            stale.append(name)
    if stale:
        sys.exit(f"build.py: differs from the generated result: {', '.join(stale)}")


if __name__ == "__main__":
    main()
