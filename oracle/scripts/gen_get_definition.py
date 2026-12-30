"""Generator of the Frappe v16 schema sync golden files for Karat (FR-DB-8, docs/m5/plan.md S12, M5-D10 a-b).

Run on an ephemeral oracle (OE, scripts/oracle-sandbox.sh; a container of the same oracle image, not the live oracle)
because the `--ddl` part runs DDL on probe tables in the OE DB and `get_definition` of a Link reads tabDocType:

    export SANDBOX_STAGE=s12 SANDBOX_DB=karat_m5s12_oe SANDBOX_HTTP_PORT=19712 SANDBOX_REDIS_PORT=19812
    scripts/oracle-sandbox.sh serve
    scripts/oracle-sandbox.sh exec env/bin/python -I - unit < oracle/scripts/gen_get_definition.py \
      > crates/karat-db/tests/data/get_definition.v16.63.1.json
    scripts/oracle-sandbox.sh exec env/bin/python -I - ddl < oracle/scripts/gen_get_definition.py \
      > crates/karat-db/tests/data/get_definition.ddl.v16.63.1.json

The v16.63.1 golden files in the repo were generated on 14 Dec 2026 in a second, equivalent way (both OE slots were
held by other stages): a throw-away container `docker run --rm --network host` of the image `karat-oracle:v16.63.1`
with a temporary sites directory (`apps.txt` frappe + karat_fixtures, site `oracle.localhost` with
`db_name`/`db_user`/`db_password`/`encryption_key` from the private Karat config of S12 `var/sites-karat_m5s12`, the
DB `karat_m5s12` made by `scripts/karat-env.sh` from the same snapshot, `db_host` 127.0.0.1:3320) and a temporary Redis
`redis:7.2 --rm` on 127.0.0.1:19812 (OE port of S12, stops by itself after <= 900 seconds); the command is
`env/bin/python -I - <mode>` with `-w /home/frappe/frappe-bench` and this script as stdin. The probe tables are created
and DROPped in that private DB.

Mode `unit` (no writes): the matrix `get_definition(fieldtype, precision, length)` of 37 fieldtypes x 10 lengths x 4
precisions (1,480 cases), Link with `options` (UUID through tabDocType), `DbColumn.get_definition(for_modification)`,
`frappe.db.escape`, `DbColumn.default_changed` (including decimal and Time), and `validate_column_name`.

Mode `ddl`: the probe table `tabKarat Schema Probe` is created by `MariaDBTable.create` from a fake meta, then the
phases `MariaDBTable(doctype, meta).validate(); sync(); frappe.db.commit()` (the body of `updatedb` without the
tabDocType check). Recorded per phase: the DDL (`frappe.db.sql_ddl` wrapped by a recorder), the `message_log` messages,
the exception, and `information_schema` (COLUMNS, STATISTICS) afterwards. The second probe table `tabKarat Schema Probe
Err` is for errors that depend on the data. Both tables are DROPped at the end. The Karat test data reads the phase
specification from this output (a single source).
"""

import json
import sys

import frappe

MODE = sys.argv[1] if len(sys.argv) > 1 else "unit"
SITE = "oracle.localhost"
# `MariaDBTable.run_alter` prints "Failed to alter schema ..." to stdout: the JSON output is written to the original
# stdout.
OUT = sys.stdout
sys.stdout = sys.stderr

frappe.init(site=SITE, sites_path="sites")
frappe.connect()

from frappe.database.mariadb.schema import MariaDBTable  # noqa: E402
from frappe.database.schema import DbColumn, get_definition, validate_column_name  # noqa: E402

FIELDTYPES = [
    *frappe.db.type_map.keys(),
    "Section Break",
    "Table",
    "Button",
]
LENGTHS = [None, 0, 1, 10, 11, 12, 30, 64, 255, 1001]
PRECISIONS = [None, "", "3", "30"]


def exc_info(e):
    return {"exc": type(e).__name__, "message": str(e)}


def unit():
    out = {"generator": "oracle/scripts/gen_get_definition.py unit", "frappe": frappe.__version__}
    out["fieldtypes"] = FIELDTYPES
    matrix = []
    for ft in FIELDTYPES:
        for length in LENGTHS:
            for precision in PRECISIONS:
                matrix.append([ft, length, precision, get_definition(ft, precision, length)])
    out["matrix"] = matrix

    links = []
    for options in ["KT UUID", "KT Simple", "kt uuid", "KT Tidak Ada", "", None]:
        for length in [None, 30]:
            links.append([options, length, get_definition("Link", None, length, options=options)])
    out["links"] = links

    columns = []
    specs = [
        {"fieldtype": ft}
        for ft in FIELDTYPES
    ] + [
        {"fieldtype": "Int", "default": "7"},
        {"fieldtype": "Int", "default": "1.9"},
        {"fieldtype": "Int", "default": "abc"},
        {"fieldtype": "Int", "default": " 12 "},
        {"fieldtype": "Check", "default": "1"},
        {"fieldtype": "Check", "default": "2"},
        {"fieldtype": "Currency", "default": "12.5", "precision": "2"},
        {"fieldtype": "Float", "default": "1,234.5"},
        {"fieldtype": "Float", "default": "1e20"},
        {"fieldtype": "Float", "default": "1e-7"},
        {"fieldtype": "Float", "default": "1_000"},
        {"fieldtype": "Percent", "default": "abc"},
        {"fieldtype": "Duration", "default": "5"},
        {"fieldtype": "Rating", "default": "0.5"},
        {"fieldtype": "Data", "default": "10%"},
        {"fieldtype": "Data", "default": "a`b'c\"d\\e"},
        {"fieldtype": "Data", "default": "Today"},
        {"fieldtype": "Data", "default": "__user"},
        {"fieldtype": "Data", "default": ":Company"},
        {"fieldtype": "Data", "default": ""},
        {"fieldtype": "Data", "unique": 1},
        {"fieldtype": "Data", "unique": 1, "not_nullable": 1},
        {"fieldtype": "Data", "not_nullable": 1},
        {"fieldtype": "Data", "not_nullable": 1, "default": "x"},
        {"fieldtype": "Text", "unique": 1},
        {"fieldtype": "Long Text", "unique": 1, "not_nullable": 1},
        {"fieldtype": "Date", "not_nullable": 1},
        {"fieldtype": "Duration", "not_nullable": 1},
        {"fieldtype": "Rating", "not_nullable": 1},
        {"fieldtype": "Long Int", "not_nullable": 1},
        {"fieldtype": "Table", "not_nullable": 1},
        {"fieldtype": "Int", "length": 15, "unique": 1},
        {"fieldtype": "Select", "default": "A", "length": 30},
        {"fieldtype": "Time", "default": "10:30"},
        {"fieldtype": "JSON", "unique": 1},
        {"fieldtype": "Link", "options": "KT UUID", "unique": 1},
    ]
    for spec in specs:
        col = DbColumn(
            table=None,
            fieldname="f",
            fieldtype=spec["fieldtype"],
            length=spec.get("length"),
            default=spec.get("default"),
            set_index=spec.get("search_index"),
            options=spec.get("options"),
            unique=spec.get("unique"),
            precision=spec.get("precision"),
            not_nullable=spec.get("not_nullable"),
        )
        columns.append([spec, col.get_definition(), col.get_definition(for_modification=True)])
    out["columns"] = columns

    strings = [
        "",
        "A",
        "10%",
        "10%`x",
        "it's",
        'say "hi"',
        "back\\slash",
        "nl\nline",
        "cr\rx",
        "nul\x00x",
        "sub\x1ax",
        "tab\tx",
        "é ✓ 名前",
        "%%",
        "``",
    ]
    out["escape"] = [[s, frappe.db.escape(s)] for s in strings]

    changed = []
    cases = [
        ("Int", None, {"type": "int(11)", "default": "0", "not_nullable": 1}),
        ("Int", "5", {"type": "int(11)", "default": "5", "not_nullable": 1}),
        ("Int", "1", {"type": "int(11)", "default": "NULL", "not_nullable": 0}),
        ("Check", "1", {"type": "tinyint(4)", "default": "1", "not_nullable": 1}),
        ("Data", "A", {"type": "varchar(140)", "default": "'A'", "not_nullable": 0}),
        ("Data", None, {"type": "varchar(140)", "default": "NULL", "not_nullable": 0}),
        ("Data", "", {"type": "varchar(140)", "default": "NULL", "not_nullable": 0}),
        ("Data", None, {"type": "varchar(140)", "default": None, "not_nullable": 1}),
        ("Data", None, {"type": "varchar(140)", "default": "''", "not_nullable": 1}),
        ("Data", "it's", {"type": "varchar(140)", "default": "'it''s'", "not_nullable": 0}),
        ("Data", "a\\b", {"type": "varchar(140)", "default": "'a\\\\b'", "not_nullable": 0}),
        ("Data", "10%", {"type": "varchar(140)", "default": "'10%%'", "not_nullable": 0}),
        ("Small Text", "x", {"type": "text", "default": "'x'", "not_nullable": 0}),
        ("Currency", None, {"type": "decimal(21,9)", "default": "0.000000000", "not_nullable": 1}),
        ("Currency", "1.5", {"type": "decimal(21,9)", "default": "1.500000000", "not_nullable": 1}),
        ("Currency", "2", {"type": "decimal(21,9)", "default": "NULL", "not_nullable": 0}),
        ("Currency", "abc", {"type": "decimal(21,9)", "default": "NULL", "not_nullable": 0}),
        ("Currency", "abc", {"type": "decimal(21,9)", "default": "1.000000000", "not_nullable": 1}),
        ("Currency", "", {"type": "decimal(21,9)", "default": "2.000", "not_nullable": 1}),
        ("Float", "1", {"type": "varchar(140)", "default": "'1.0'", "not_nullable": 0}),
        ("Duration", "3", {"type": "decimal(21,9)", "default": "NULL", "not_nullable": 0}),
        ("Time", "10:30", {"type": "time(6)", "default": "'10:30:00.000000'", "not_nullable": 0}),
        ("Time", "10:30:01", {"type": "time(6)", "default": "'10:30:00'", "not_nullable": 0}),
        ("Time", "1:2:3.4", {"type": "time(6)", "default": "'01:02:03.400000'", "not_nullable": 0}),
        ("Time", "24:00", {"type": "time(6)", "default": "'24:00'", "not_nullable": 0}),
        ("Time", "10:30:60", {"type": "time(6)", "default": "'10:30:60'", "not_nullable": 0}),
        ("Time", None, {"type": "time(6)", "default": "NULL", "not_nullable": 0}),
        ("Date", "2026-01-01", {"type": "date", "default": "'2026-01-01'", "not_nullable": 0}),
        ("Date", None, {"type": "date", "default": "NULL", "not_nullable": 0}),
        ("Date", "", {"type": "date", "default": None, "not_nullable": 1}),
        ("Long Int", None, {"type": "bigint(20)", "default": "NULL", "not_nullable": 0}),
        ("Long Int", None, {"type": "bigint(20)", "default": "0", "not_nullable": 1}),
    ]
    for fieldtype, default, current in cases:
        col = DbColumn(
            table=None,
            fieldname="f",
            fieldtype=fieldtype,
            length=None,
            default=default,
            set_index=0,
            options=None,
            unique=0,
            precision=None,
            not_nullable=None,
        )
        try:
            result = {"changed": bool(col.default_changed(frappe._dict(current)))}
        except Exception as e:
            result = exc_info(e)
        changed.append([fieldtype, default, current, result])
    out["default_changed"] = changed

    names = []
    for n in ["custom_x1", "a-b c-", "x.y", "a'b", "a`b", "câmpo", "名前", "_x", "X9", "a\nb", "a%b"]:
        try:
            validate_column_name(n)
            names.append([n, None])
        except Exception as e:
            names.append([n, exc_info(e)])
    frappe.local.message_log = []
    out["validate_column_name"] = names
    return out


class FakeMeta(frappe._dict):
    """Fake meta for MariaDBTable: field dicts, `get_fieldnames_with_value(with_field_meta=True)`."""

    def get(self, key, default=None):
        # `Document.get(key, default=...)` (MariaDBTable.create uses the keyword argument).
        return dict.get(self, key, default)

    def get_fieldnames_with_value(self, with_field_meta=False, with_virtual_fields=False):
        no_value = frappe.model.no_value_fields
        fields = [
            frappe._dict(f)
            for f in self.fields
            if f["fieldtype"] not in no_value and (with_virtual_fields or not f.get("is_virtual"))
        ]
        if with_field_meta:
            return fields
        return [f.fieldname for f in fields]


PROBE = "Karat Schema Probe"
PROBE_ERR = "Karat Schema Probe Err"


def F(fieldname, fieldtype, **kw):
    d = {"fieldname": fieldname, "fieldtype": fieldtype}
    d.update(kw)
    return d


P1 = [
    F("d_data", "Data"),
    F("d_len10", "Data", length=10),
    F("d_len255", "Data", length=255),
    F("d_def_pct", "Data", default="10%"),
    F("d_def_tick", "Data", default="a`b'c\"d\\e"),
    F("d_uniq", "Data", unique=1),
    F("d_idx", "Data", search_index=1),
    F("d_nn", "Data", not_nullable=1),
    F("i_int", "Int"),
    F("i_len5", "Int", length=5),
    F("i_len15", "Int", length=15),
    F("i_def", "Int", default="7"),
    F("i_uniq_idx", "Int", unique=1, search_index=1),
    F("l_int", "Long Int"),
    F("c_check", "Check", default="1"),
    F("cur", "Currency", precision="2"),
    F("flt", "Float", length=25, precision="4"),
    F("pct", "Percent", default="12.5"),
    F("dur", "Duration"),
    F("rat", "Rating"),
    F("dt", "Date", default="Today"),
    F("dtt", "Datetime"),
    F("tm", "Time", default="10:30"),
    F("txt", "Text", unique=1),
    F("stxt", "Small Text"),
    F("ltxt", "Long Text"),
    F("code", "Code"),
    F("ted", "Text Editor"),
    F("md", "Markdown Editor"),
    F("html_ed", "HTML Editor"),
    F("pwd", "Password"),
    F("att", "Attach"),
    F("atti", "Attach Image"),
    F("sig", "Signature"),
    F("bar", "Barcode"),
    F("geo", "Geolocation"),
    F("js", "JSON"),
    F("lnk", "Link", options="KT Simple"),
    F("lnk_uuid", "Link", options="KT UUID"),
    F("dyn", "Dynamic Link", options="lnk"),
    F("sel", "Select", default="A", options="A\nB"),
    F("ro", "Read Only"),
    F("col", "Color"),
    F("ico", "Icon"),
    F("ph", "Phone"),
    F("auto", "Autocomplete"),
    F("sb", "Section Break"),
    F("tbl", "Table", options="KT Child"),
    F("virt", "Data", is_virtual=1),
    F("d_colon", "Data", default=":Company"),
]


def modify(fields, changes, drop=(), add=()):
    out = []
    for f in fields:
        if f["fieldname"] in drop:
            continue
        f = dict(f)
        f.update(changes.get(f["fieldname"], {}))
        out.append(f)
    return out + list(add)


P2 = modify(
    P1,
    {
        "d_data": {"fieldtype": "Small Text"},
        "i_int": {"length": 15},
        "d_idx": {"search_index": 0},
        "d_len255": {"search_index": 1, "length": 100},
        "d_uniq": {"unique": 0},
        "sel": {"unique": 1},
        "d_def_pct": {"default": "20%"},
        "c_check": {"default": "0"},
        "d_nn": {"not_nullable": 0},
        "ph": {"not_nullable": 1},
        "cur": {"precision": "3"},
        "tm": {"default": "10:30:00"},
        "pct": {"default": "12.50"},
        "js": {"fieldtype": "Long Text"},
    },
    add=[F("n_new", "Data", unique=1), F("n_clash", "Data")],
)
P3 = modify(P2, {"n_clash": {"unique": 1}}, drop=("sel", "i_uniq_idx"))
# A plain index with the same name as the column (name clash when a unique one is added) and a composite index
# (get_column_index skips it; `i_def` has no search_index but is the first column of the composite index).
P3_SETUP = [
    "ALTER TABLE `tabKarat Schema Probe` ADD INDEX `n_clash` (`n_clash`)",
    "ALTER TABLE `tabKarat Schema Probe` ADD INDEX `comp_idx` (`i_def`, `i_len5`)",
]

PHASES = [
    {"name": "p1_add", "doctype": PROBE, "fields": P1, "sort_field": "creation", "track_seen": 1},
    {"name": "p2_modify", "doctype": PROBE, "fields": P2, "sort_field": "modified", "track_seen": 1},
    {
        "name": "p3_drop_meta",
        "doctype": PROBE,
        "fields": P3,
        "sort_field": "modified",
        "track_seen": 1,
        "setup_sql": P3_SETUP,
    },
    {"name": "p4_idem", "doctype": PROBE, "fields": P3, "sort_field": "modified", "track_seen": 1},
]

E0 = [
    F("e_data", "Data"),
    F("e_text", "Data"),
    F("e_short", "Data", length=200),
    F("e_dup", "Data"),
]
ERR_PHASES = [
    {"name": "e0_base", "doctype": PROBE_ERR, "fields": E0, "setup_sql": []},
    {
        "name": "e1_dup_unique",
        "doctype": PROBE_ERR,
        "fields": modify(E0, {"e_dup": {"unique": 1}}),
        "setup_sql": [
            "insert into `tabKarat Schema Probe Err` (name, e_dup, e_text, e_short) values "
            "('r1', 'same', 'abc', '%s'), ('r2', 'same', '12', 'x')" % ("y" * 150),
        ],
    },
    {
        "name": "e2_truncate",
        "doctype": PROBE_ERR,
        "fields": modify(E0, {"e_text": {"fieldtype": "Int"}}),
        "setup_sql": [],
    },
    {
        "name": "e3_shrink_revert",
        "doctype": PROBE_ERR,
        "fields": modify(E0, {"e_short": {"length": 100}}),
        "setup_sql": [],
    },
    {
        "name": "e4_name_too_long",
        "doctype": PROBE_ERR,
        "fields": modify(E0, {}, add=[F("f" * 64, "Data")]),
        "setup_sql": [],
    },
    {
        "name": "e5_varchar_length",
        "doctype": PROBE_ERR,
        "fields": modify(E0, {}, add=[F("e_long", "Data", length=1001)]),
        "setup_sql": [],
    },
    {
        "name": "e6_column_name",
        "doctype": PROBE_ERR,
        "fields": modify(E0, {}, add=[F("bad-name", "Data")]),
        "setup_sql": [],
    },
    {
        "name": "e7_int_unique_dup",
        "doctype": PROBE_ERR,
        "fields": modify(E0, {}, add=[F("e_intu", "Int", unique=1)]),
        "setup_sql": [],
    },
]


def schema_dump(table):
    cols = frappe.db.sql(
        """select column_name, ordinal_position, column_default, is_nullable, column_type, column_key, extra,
        is_generated, collation_name from information_schema.columns
        where table_schema = database() and table_name = %s order by ordinal_position""",
        (table,),
    )
    stats = frappe.db.sql(
        """select index_name, seq_in_index, column_name, non_unique, index_type from information_schema.statistics
        where table_schema = database() and table_name = %s order by index_name, seq_in_index""",
        (table,),
    )
    return {"columns": [list(r) for r in cols], "statistics": [list(r) for r in stats]}


def make_meta(phase):
    return FakeMeta(
        name=phase["doctype"],
        fields=phase["fields"],
        istable=0,
        issingle=0,
        is_virtual=0,
        track_seen=phase.get("track_seen", 0),
        sort_field=phase.get("sort_field", "creation"),
        autoname="hash",
    )


def run_phase(phase, ddl_log):
    meta = make_meta(phase)
    for q in phase.get("setup_sql", []):
        frappe.db.sql(q)
    frappe.db.commit()
    frappe.client_cache.delete_value("db_tables")
    frappe.local.message_log = []
    ddl_log.clear()
    result = {"name": phase["name"]}
    try:
        table = MariaDBTable(phase["doctype"], meta)
        table.validate()
        table.sync()
        frappe.db.commit()
        result["error"] = None
    except Exception as e:
        frappe.db.rollback()
        result["error"] = exc_info(e)
    result["ddl"] = list(ddl_log)
    result["messages"] = [json.loads(m) if isinstance(m, str) else m for m in frappe.local.message_log]
    frappe.local.message_log = []
    result["schema"] = schema_dump("tab" + phase["doctype"])
    return result


def ddl():
    out = {"generator": "oracle/scripts/gen_get_definition.py ddl", "frappe": frappe.__version__}
    ddl_log = []
    orig = frappe.db.sql_ddl

    def recording_sql_ddl(query, debug=False):
        ddl_log.append(query)
        return orig(query, debug=debug)

    frappe.db.sql_ddl = recording_sql_ddl
    for doctype in (PROBE, PROBE_ERR):
        orig("DROP TABLE IF EXISTS `tab%s`" % doctype)
    try:
        out["creates"] = {}
        for doctype, base in ((PROBE, []), (PROBE_ERR, [])):
            ddl_log.clear()
            frappe.client_cache.delete_value("db_tables")
            meta = make_meta({"doctype": doctype, "fields": base})
            MariaDBTable(doctype, meta).sync()
            frappe.db.commit()
            out["creates"][doctype] = {"ddl": list(ddl_log), "schema": schema_dump("tab" + doctype)}
        out["phases"] = [{**p, "result": run_phase(p, ddl_log)} for p in PHASES]
        out["err_phases"] = [{**p, "result": run_phase(p, ddl_log)} for p in ERR_PHASES]
    finally:
        frappe.db.sql_ddl = orig
        for doctype in (PROBE, PROBE_ERR):
            orig("DROP TABLE IF EXISTS `tab%s`" % doctype)
        frappe.client_cache.delete_value("db_tables")
    return out


try:
    result = unit() if MODE == "unit" else ddl()
    json.dump(result, OUT, indent=1, ensure_ascii=False, sort_keys=False, default=str)
    OUT.write("\n")
finally:
    frappe.db.rollback()
    frappe.destroy()
