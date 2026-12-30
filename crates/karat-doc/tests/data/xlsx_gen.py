"""XML parts of the xlsxwriter output for the tests of `crates/karat-doc/src/xlsx.rs`.

Run it with the oracle's bench Python (xlsxwriter 3.2.9), then save its output as `xlsx.oracle.json`:
    docker exec -i -w /tmp karat-oracle-backend-1 /home/frappe/frappe-bench/env/bin/python - < xlsx_gen.py
"""

import datetime
import io
import json
import sys
import warnings
import zipfile

import xlsxwriter

warnings.simplefilter("ignore")
NOW = datetime.datetime(2026, 12, 26, 11, 25, 16)


def parts(name, build):
    out = io.BytesIO()
    wb = xlsxwriter.Workbook(out, {"constant_memory": True})
    wb.set_properties({"created": NOW})
    build(wb, wb.add_worksheet(name))
    wb.close()
    with zipfile.ZipFile(out) as z:
        return {n: z.read(n).decode() for n in z.namelist()}


def full(wb, ws):
    d, dt, td = datetime.date, datetime.datetime, datetime.timedelta
    bold = wb.add_format({"bold": True, "align": "right"})
    day = wb.add_format({"num_format": "dd-mm-yyyy", "align": "right"})
    money = wb.add_format({"num_format": '"€ "#,##0.00;"€ "-#,##0.00', "align": "left", "indent": 4})
    ws.set_column(0, 0, 12.0)
    ws.set_column(1, 1, cell_format=day)
    for c in range(4, 7):
        ws.set_column(c, c, 0.5)
    ws.set_column(7, 7, -1.0)
    ws.set_column(8, 8, 15.3)
    ws.set_row(0, cell_format=bold)
    ws.set_row(3, cell_format=bold)
    for row, col, value, fmt in [
        (0, 0, "Sr", None),
        (0, 1, "a", bold),
        (0, 2, "", None),
        (1, 0, 1, None),
        (1, 1, d(2026, 1, 2), None),
        (1, 2, " x\r_x0041_ <b>", None),
        (1, 3, "https://a.b/c d#e f&g", None),
        (1, 4, "mailto:a@b", None),
        (1, 5, "http://a.b/%20 c", bold),
        (1, 6, 1.5e-7, None),
        (1, 7, 123456789012345678, money),
        (1, 8, None, money),
        (1, 9, None, None),
        (4, 0, "é" * 32768, None),
        (4, 1, "https://a.b/" + "x" * 2079, None),
        (4, 3, "ftps://a.b", None),
        (5, 0, dt(1900, 1, 1, 12), day),
        (5, 1, dt(1900, 3, 1), None),
        (5, 2, d(1900, 1, 1), None),
        (5, 3, d(1900, 2, 28), None),
        (5, 4, dt(2026, 12, 26, 13, 14, 15, 123456), None),
        (5, 5, td(hours=-1), None),
        (5, 6, td(microseconds=93784000001), None),
        (5, 26, "tab\tbaris\n", None),
        (5, 16384, 1, None),
        (1048576, 0, 1, None),
    ]:
        ws.write(row, col, value, fmt)


def first_row_empty(wb, ws):
    bold = wb.add_format({"bold": True})
    ws.set_column(3, 3, cell_format=bold)
    ws.set_row(0, cell_format=bold)
    ws.set_row(2, cell_format=bold)
    ws.write(4, 3, 0)


SHEET = "xl/worksheets/sheet1.xml"
long = "é" * 32767
json.dump(
    {
        "full": {n: x.replace(long, "<32767 x é>") for n, x in parts("KT & Simple", full).items()},
        "empty": parts("", lambda wb, ws: None)[SHEET],
        "first_row_empty": parts("a", first_row_empty)[SHEET],
    },
    sys.stdout,
    ensure_ascii=False,
    indent=1,
)
print()
