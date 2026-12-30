# Generator of the golden `m6s10_touched.json` for `karat_db::TouchedTables` (M6 S10, FR-CLI-3).
#
# The pattern and the statement kinds are taken from the source of `frappe/database/database.py` and `database/utils.py`
# (not copied here), string values are escaped with `MySQLdb.escape_string` (mysqlclient) like `cursor.mogrify`, and
# then `Database.log_touched_tables` runs as it is on the resulting text.
#
#   docker run --rm --network none -i \
#     --entrypoint /home/frappe/frappe-bench/env/bin/python \
#     -v "$PWD/reference/frappe/frappe:/frappe:ro" -v "$PWD/crates/karat-db/tests:/t:ro" \
#     karat-oracle:v16.63.1 -I /t/m6s10_gen_touched.py /frappe > crates/karat-db/tests/m6s10_touched.json
import ast
import json
import pathlib
import random
import re
import sys
import types

from MySQLdb._mysql import escape_string

NAMES = {"SINGLE_WORD_PATTERN", "MULTI_WORD_PATTERN", "QUERY_TYPES_FOR_LOG_TOUCHED_TABLES"}

# (statement with `?`, string values).
CASES = [
	["insert into `tabToDo` (`name`) values (?)", ["x"]],
	["insert into `tabPatch Log` (`name`) values (?)", ["x"]],
	["update `tabWorkspace Sidebar Item` set `x` = ?", [""]],
	["update tabSingles set value = ? where doctype = ?", ["1", "System Settings"]],
	['update "tabPatch Log" set x = 1', []],
	["UPDATE `tabToDo` a inner join `tabUser Role` b on a.x = b.y set a.z = 1", []],
	["  \n\tDelete from `tabError Log`", []],
	["alter table `tabKT Simple` add column `x` varchar(140)", []],
	["ALTER TABLE `tabKT Simple` ENGINE=InnoDB", []],
	["drop table if exists `tabKT Simple`", []],
	["rename table `tabKT Lama` to `tabKT Baru`", []],
	["create table `tabKT Simple` (name varchar(140))", []],
	["truncate `tabToDo`", []],
	["select * from `tabToDo`", []],
	["insert into `__global_search` values (?)", ["tabToDo"]],
	["/* x */ update `tabToDo` set x = 1", []],
	["update `tabToDo` set x = ?", ["lihat tabNote di sini"]],
	["update `tabToDo` set x = ?", ["lihat `tabNote` di sini"]],
	["update `tabToDo` set x = ?", ["lihat `tabPatch Log` di sini"]],
	["update `tabToDo` set x = ?", ['lihat "tabNote" di sini']],
	["update `tabToDo` set x = ?", ['lihat "tabPatch Log" di sini']],
	["update `tabToDo` set x = ?", ['"tabPatch Log"']],
	["update `tabToDo` set x = ?", ["'tabPatch Log'"]],
	["update `tabToDo` set x = ?", ["tabPatch\nLog `tabUser\nRole`"]],
	["update `tabToDo` set x = ?", ["`tabPatch \\Log`"]],
	["update `tabToDo` set x = ?", ["tab tabx tabX tabXY StabFoo tabFootabBar"]],
	["update `tabToDo` set x = ?, y = ?", ["`tabUser", "Role`"]],
	["update `tabToDo` set x = ?", ["`tabUser Role x` `tabUser R` `tabUser Role1`"]],
	["update `tabToDo` set x = ?", ["tabÉcole `tabKé Élan` `tabKé Elan`"]],
	["update `tabToDo` set x = ?", ["`tabUser  Role` `tabUser Role ` ` tabUser Role`"]],
	["update `tabToDo` set x = ?", ['{"options": "tabUser Role", "q": "select `tabNote Tag`"}']],
	["update `tabToDo` set x = ?", ['"tabUser Role`tabNote Tag"tabFile Item`']],
	["insertinto `tabToDo`", []],
	["", []],
]

# Pieces for random text with a fixed seed: dense around the edges of the pattern.
PIECES = ["tab", "tabU", "tabUser", "tabNote", " ", " ", "Role", " Role", "R", "x", "é", "`", '"', "'", "\\", "\n", "_", "1"]


def load(frappe):
	database = (frappe / "database" / "database.py").read_text()
	utils = (frappe / "database" / "utils.py").read_text()
	scope = {"re": re, "frappe": types.SimpleNamespace(local=types.SimpleNamespace(flags=None))}
	for node in ast.walk(ast.parse(database)):
		if isinstance(node, ast.Assign) and getattr(node.targets[0], "id", None) in NAMES:
			exec(compile(ast.Module([node], []), "database.py", "exec"), scope)
		if isinstance(node, ast.FunctionDef) and node.name == "log_touched_tables":
			exec(compile(ast.Module([node], []), "database.py", "exec"), scope)
	for node in ast.parse(utils).body:
		if (isinstance(node, ast.Assign) and getattr(node.targets[0], "id", None) == "QUERY_TYPE_PATTERN") or (
			isinstance(node, ast.FunctionDef) and node.name == "get_query_type"
		):
			exec(compile(ast.Module([node], []), "utils.py", "exec"), scope)
	return scope


def mogrify(query, params):
	parts = query.split("?")
	assert len(parts) == len(params) + 1, query
	out = parts[0]
	for value, part in zip(params, parts[1:], strict=True):
		out += "'" + escape_string(value.encode()).decode() + "'" + part
	return out


def main():
	scope = load(pathlib.Path(sys.argv[1]))
	flags = scope["frappe"].local
	rng = random.Random(16631)
	cases = list(CASES)
	for _ in range(400):
		text = "".join(rng.choices(PIECES, k=rng.randint(3, 14)))
		cases.append(["update `tabToDo` set x = ?", [text]])
	for _ in range(200):
		text = "".join(p for p in rng.choices(PIECES, k=rng.randint(3, 14)) if p != "?")
		cases.append([f"update {text}", []])
	out = []
	for query, params in cases:
		flags.flags = types.SimpleNamespace(touched_tables=set())
		text = mogrify(query, params)
		scope["log_touched_tables"](None, text, scope["get_query_type"](text.strip()))
		out.append([query, params, sorted(flags.flags.touched_tables)])
	print("[")
	print(",\n".join(json.dumps(c, ensure_ascii=True) for c in out))
	print("]")


main()
