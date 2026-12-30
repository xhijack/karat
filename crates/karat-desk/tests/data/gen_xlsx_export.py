"""Excel files of the oracle's `reportview.export_query` and `query_report.export_query`, for `tests/m6s37_xlsx_db.rs`.

Run it in the OE (`scripts/oracle-sandbox.sh serve`), because its test data is written and then rolled back:

    scripts/oracle-sandbox.sh exec bash -c 'cd sites && ../env/bin/python -' \
      < gen_xlsx_export.py > xlsx_export.oracle.json

The Rust test runs the same `setup`, sends the same `form`, and then compares the XML.
"""

import io
import json
import zipfile

import frappe

# `row()` uses `frappe.db.escape` while SETUP is built at module level, so the connection is opened first.
frappe.init("oracle.localhost")
frappe.connect()
frappe.set_user("Administrator")

LIST = "frappe.desk.reportview.export_query"
REPORT = "frappe.desk.query_report.export_query"
TYPES = "`tabKT Types`"

HTML = (
    '<div class="ql-editor read-mode"><h2>Judul</h2><p>satu <strong>dua</strong><br>tiga</p>'
    '<ol><li data-list="bullet">a &amp; b</li><li data-list="bullet">c</li></ol></div>'
)


def row(name, **values):
    values = {
        "name": name,
        "creation": "2026-01-01 00:00:00",
        "modified": "2026-01-01 00:00:00",
        "owner": "Administrator",
        "modified_by": "Administrator",
        **values,
    }
    def lit(v):
        if isinstance(v, Raw):
            return v.sql
        if v is None:
            return "null"
        if isinstance(v, str):
            return frappe.db.escape(v)
        return repr(v)

    cells = ", ".join(lit(v) for v in values.values())
    return f"insert into {TYPES} ({', '.join(f'`{k}`' for k in values)}) values ({cells})"


class Raw:
    def __init__(self, sql):
        self.sql = sql


COLUMNS = [
    ("name", "Document", "Link", "KT Types", "200"),
    ("currency_code", "Currency", "Data", None, "0"),
    ("card", "Card", "Data", None, None),
    ("count", "Count", "Int", None, "80"),
    ("ratio", "Ratio", "Float", None, "95"),
    ("amount", "Amount", "Currency", "currency_code", "120"),
    ("hidden_amount", "Card Amount", "Currency", "Number Card:card:currency", None),
    ("ratio_amount", "Default Amount", "Currency", None, None),
    ("duration", "Duration", "Duration", None, None),
    ("posting_date", "Date", "Date", None, "100"),
    ("posting_dt", "Date and Time", "Datetime", None, None),
    ("start_time", "Time", "Time", None, None),
    ("elapsed", "Elapsed", "Data", None, None),
    ("flag", "Flag", "Check", None, None),
    ("remark", "Remark", "Data", None, None),
    ("indent", "Level", "Int", None, None),
]
QUERY = f"""select name, if(name = 'm6s37-c', null, if(name = 'm6s37-b', 'KRT', 'USD')) as currency_code,
    if(name = 'm6s37-b', 'm6s37-tidak-ada', 'm6s37-kartu') as card, count, ratio, amount, hidden_amount,
    ratio as ratio_amount, duration, posting_date, posting_dt, start_time, start_time as elapsed, flag,
    coalesce(text_editor, summary) as remark, if(name = 'm6s37-a', 0, 1) as indent
    from {TYPES} where name in ('m6s37-a', 'm6s37-b', 'm6s37-c') order by name"""


def report(name, query, columns=(), **extra):
    return {
        "doctype": "Report",
        "report_name": name,
        "ref_doctype": "KT Types",
        "report_type": "Query Report",
        "is_standard": "No",
        "query": query,
        "roles": [{"role": "KT User"}],
        "columns": [
            {"fieldname": f, "label": l, "fieldtype": t, "options": o, "width": w} for f, l, t, o, w in columns
        ],
        **extra,
    }


SETUP = {
    "sql": [
        row(
            "m6s37-a",
            title="=1+1",
            flag=1,
            count=5,
            ratio=1234.5678,
            pct=12.5,
            amount=1234567.891,
            hidden_amount=10,
            duration=93784,
            rating=0.8,
            posting_date="2026-01-02",
            posting_dt="2026-01-02 03:04:05.123456",
            start_time="08:30:00.5",
            ref_simple="kt-simple-seed-1",
            summary="baris\r\ndua ",
            text_editor=HTML,
            email="https://a.b/c d#x&y",
        ),
        row(
            "m6s37-b",
            title=" _x0041_ a < b",
            count=-1,
            ratio=0.0000001,
            amount=0,
            posting_date="1900-01-01",
            posting_dt="1900-02-28 23:59:59",
            start_time="-30:00:00",
            summary=Raw("concat('a', char(1), 'b', char(9), '-')"),
            email="mailto:a@b.c",
        ),
        row("m6s37-c"),
        "insert into `tabNumber Card` (`name`, `currency`) values ('m6s37-kartu', 'EUR')",
        "insert into `tabCurrency` (`name`, `symbol`, `symbol_on_right`) values ('KRT', 'kr\"t', 1)",
        "insert into `tabKT Parent` (`name`, `title`, `total`) values ('m6s37-p', 'Induk', 7.5)",
        "insert into `tabKT Child` (`name`, `parent`, `parenttype`, `parentfield`, `idx`, `item`, `qty`, `amount`) values "
        "('m6s37-1', 'm6s37-p', 'KT Parent', 'items', 1, 'satu', 1.5, 2), "
        "('m6s37-2', 'm6s37-p', 'KT Parent', 'items', 2, 'dua', 3, 0)",
    ],
    "docs": [
        report("m6s37-columns: [a/b] with a longish name", QUERY, COLUMNS, add_total_row=1),
        report(
            "m6s37-label",
            f"select name as `Document:Link/KT Types:150`, amount as `Amount:Currency:90`, posting_date as `Day:Date` "
            f"from {TYPES} where name in ('m6s37-a', 'm6s37-b', 'm6s37-c') order by name",
        ),
    ],
    "cleanup": [
        f"delete from {TYPES} where name like 'm6s37-%'",
        "delete from `tabNumber Card` where name like 'm6s37-%'",
        "delete from `tabCurrency` where name = 'KRT'",
        "delete from `tabKT Parent` where name like 'm6s37-%'",
        "delete from `tabKT Child` where name like 'm6s37-%'",
        "delete from `tabReport` where name like 'm6s37-%'",
        "delete from `tabHas Role` where parent like 'm6s37-%'",
        "delete from `tabReport Column` where parent like 'm6s37-%'",
        "delete from `tabVersion` where docname like 'm6s37-%'",
        "delete from `tabPermission Log` where for_document like 'm6s37-%'",
        "delete from `tabDefaultValue` where name like 'm6s37-%'",
        "update `tabLanguage` set number_format = null where name = 'en'",
    ],
}


def fields(doctype, names):
    return json.dumps([f"`tab{doctype}`.`{n}`" for n in names.split()])


ALL = (
    "name title flag count ratio pct amount duration rating posting_date posting_dt start_time ref_simple summary "
    "text_editor email"
)
OURS = json.dumps([["KT Types", "name", "like", "m6s37-%"]])
FULL = SETUP["docs"][0]["report_name"]
FILTERS = {"Kind": "A&B", "List": ["a", 2], "Empty": "", "=Formula": "<b>tebal</b>"}


def hide_symbol(label, parent):
    """`hide_currency_symbol` in the global defaults or the user defaults."""
    return {
        "name": f"currency symbol with the {label}",
        "method": REPORT,
        "sql": "insert into `tabDefaultValue` (`name`, `creation`, `parent`, `parenttype`, `parentfield`, `defkey`, "
        f"`defvalue`) values ('m6s37-symbol', '2026-01-01 00:00:00', '{parent}', '__default', 'system_defaults', "
        "'hide_currency_symbol', 'Yes')",
        "undo": "delete from `tabDefaultValue` where name = 'm6s37-symbol'",
        "form": {"report_name": "m6s37-label"},
    }


CASES = [
    {
        "name": "list with all column types and a total row",
        "method": LIST,
        "form": {
            "doctype": "KT Types",
            "title": "KT Types",
            "fields": fields("KT Types", ALL),
            "filters": OURS,
            "order_by": f"{TYPES}.`name` asc",
            "add_totals_row": "1",
        },
    },
    {
        "name": "empty list with a total row",
        "method": LIST,
        "form": {
            "doctype": "KT Types",
            "fields": fields("KT Types", "name amount"),
            "filters": json.dumps([["KT Types", "name", "=", "tidak ada"]]),
            "add_totals_row": "1",
        },
    },
    {
        "name": "list with child table columns and the number format of the language",
        "method": LIST,
        "sql": "update `tabLanguage` set number_format = '#.########' where name = 'en'",
        "undo": "update `tabLanguage` set number_format = null where name = 'en'",
        "form": {
            "doctype": "KT Parent",
            "title": "Parent/Child",
            "fields": json.dumps(
                ["`tabKT Parent`.`name`", "`tabKT Parent`.`total`", "`tabKT Child`.`item`", "`tabKT Child`.`qty`"]
                + ["`tabKT Child`.`amount`"]
            ),
            "filters": json.dumps([["KT Parent", "name", "=", "m6s37-p"]]),
            "order_by": "`tabKT Child`.`idx` asc",
        },
    },
    {
        "name": "full report",
        "method": REPORT,
        "form": {"report_name": FULL, "filters": "{}", "include_filters": "0", "include_indentation": "0"},
    },
    {
        "name": "report with filters, indentation, and the row order of the client",
        "method": REPORT,
        "form": {
            "report_name": FULL,
            "filters": json.dumps({"kind": "A", "yes": "Yes"}),
            "applied_filters": json.dumps(FILTERS),
            "include_filters": "1",
            "include_indentation": "1",
            "visible_idx": "[2, 0, 1]",
        },
    },
    {
        "name": "report with filters that are all empty",
        "method": REPORT,
        "form": {
            "report_name": "m6s37-label",
            "applied_filters": json.dumps({"Empty": ""}),
            "include_filters": "1",
        },
    },
    {
        "name": "report without matching rows",
        "method": REPORT,
        "form": {"report_name": FULL, "visible_idx": "[99]", "include_hidden_columns": "1"},
    },
    hide_symbol("global default", "__default"),
    hide_symbol("user default", "Administrator"),
]


def export(case):
    if sql := case.get("sql"):
        frappe.db.sql(sql.replace("%", "%%"))
        frappe.clear_cache()
    frappe.local.form_dict = frappe._dict(case["form"], file_format_type="Excel")
    frappe.local.response = frappe._dict()
    frappe.local.message_log = []
    frappe.get_attr(case["method"])()
    if undo := case.get("undo"):
        frappe.db.sql(undo.replace("%", "%%"))
        frappe.clear_cache()
    with zipfile.ZipFile(io.BytesIO(frappe.response.filecontent)) as z:
        parts = {n: z.read(n).decode() for n in z.namelist() if "theme" not in n and "core.xml" not in n}
    return {**case, "filename": frappe.response.filename, "parts": parts}


for sql in SETUP["sql"]:
    frappe.db.sql(sql.replace("%", "%%"))
for doc in SETUP["docs"]:
    frappe.get_doc(doc).insert()
cases = [export(case) for case in CASES]
frappe.db.rollback()
frappe.destroy()
print(json.dumps({"setup": SETUP, "cases": cases}, ensure_ascii=False, indent=1))
