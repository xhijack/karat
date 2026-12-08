"""Pembangkit manifest controller inti frappe (ADR 0004 butir 3, M3-D2).

Hanya baca: source di-parse dengan `ast` tanpa meng-import modul controller, jadi aman dijalankan di container
oracle hidup. Python host (3.10) tidak bisa mem-parse f-string PEP 701 upstream, jadi pakai Python bench oracle:

    docker compose -p karat-oracle exec -T backend \
      /home/frappe/frappe-bench/env/bin/python -I - /home/frappe/frappe-bench/apps/frappe \
      < oracle/scripts/gen_core_controllers.py > crates/karat-doc/data/core_controllers.v16.63.1.json

Isi per DocType (kunci terurut):

- `hooks`: method lifecycle di kelas controller yang badannya tidak kosong (badan hanya `pass`/docstring dianggap
  kosong), dibatasi nama event `Document.run_method` (`karat_doc::controller::Event`).
- `overrides`: override method dasar `Document` yang mengubah penyimpanan atau lifecycle (`db_insert`, `db_update`,
  `load_from_db`, `insert`, `save`, `delete`, `as_dict`, ...).
- `bases`: kelas dasar kelas controller apa adanya (`ast.unparse`). Selain `Document`, dispatcher menganggap semua
  event punya hook (fail-closed: hook kelas dasar tidak dipindai).
- `whitelisted`: method kelas berdekorator `frappe.whitelist`/`whitelist`.
- `module_functions`: fungsi modul yang dicari frappe (`has_permission`, `get_permission_query_conditions`,
  `on_doctype_update`, ...).
- `perm_log`: kelas mendefinisikan `get_permission_log_options` (`permission_log.make_perm_log` aktif).
- `class_found`: kelas `doctype.replace(" ", "").replace("-", "")` ada di modul.
- `istable`, `issingle`, `is_virtual`, `is_submittable`, `is_tree`, `module`, `path`.
"""

import ast
import json
import os
import re
import sys

EVENTS = [
	"before_insert", "before_naming", "autoname", "before_validate", "validate", "before_save",
	"before_submit", "before_cancel", "before_update_after_submit", "after_insert", "on_update",
	"on_submit", "on_cancel", "on_update_after_submit", "on_change", "on_trash", "after_delete",
	"before_discard", "on_discard", "before_change", "before_rename", "after_rename", "onload",
]
OVERRIDES = [
	"db_insert", "db_update", "load_from_db", "insert", "save", "_save", "delete", "as_dict",
	"get_valid_dict", "run_method", "run_before_save_methods", "run_post_save_methods", "set_new_name",
	"check_permission", "has_permission", "get_list", "get_count", "get_stats", "validate_update_after_submit",
	"submit", "cancel", "discard", "db_set", "notify_update", "save_version", "update_children",
	"check_if_latest", "set_user_and_timestamp", "_validate", "get_doc_before_save",
]
MODULE_FUNCTIONS = [
	"has_permission", "get_permission_query_conditions", "on_doctype_update", "get_list", "get_count",
	"get_timeline_data", "get_list_context",
]


def trivial(body):
	return len(body) == 1 and (
		isinstance(body[0], ast.Pass)
		or (isinstance(body[0], ast.Expr) and isinstance(getattr(body[0], "value", None), ast.Constant))
	)


def is_whitelisted(fn):
	for dec in fn.decorator_list:
		target = dec.func if isinstance(dec, ast.Call) else dec
		text = ast.unparse(target)
		if text in ("frappe.whitelist", "whitelist"):
			return True
	return False


def scan(root):
	out = {}
	for dirpath, dirnames, filenames in os.walk(root):
		dirnames.sort()
		parts = dirpath.split(os.sep)
		if "doctype" not in parts:
			continue
		name = os.path.basename(dirpath)
		js = os.path.join(dirpath, name + ".json")
		if not os.path.exists(js):
			continue
		try:
			meta = json.load(open(js))
		except Exception:
			continue
		if meta.get("doctype") != "DocType":
			continue
		dt = meta["name"]
		py = os.path.join(dirpath, name + ".py")
		entry = {
			"module": meta.get("module"),
			"path": os.path.relpath(py, os.path.dirname(root)),
			"istable": int(meta.get("istable") or 0),
			"issingle": int(meta.get("issingle") or 0),
			"is_virtual": int(meta.get("is_virtual") or 0),
			"is_submittable": int(meta.get("is_submittable") or 0),
			"is_tree": int(meta.get("is_tree") or 0),
			"class_found": False,
			"bases": [],
			"hooks": [],
			"overrides": [],
			"whitelisted": [],
			"module_functions": [],
			"perm_log": False,
		}
		if os.path.exists(py):
			tree = ast.parse(open(py).read())
			classname = re.sub(r"[ -]", "", dt)
			for node in tree.body:
				if isinstance(node, (ast.FunctionDef, ast.AsyncFunctionDef)) and node.name in MODULE_FUNCTIONS:
					entry["module_functions"].append(node.name)
				if isinstance(node, ast.ClassDef) and node.name == classname:
					entry["class_found"] = True
					entry["bases"] = [ast.unparse(b) for b in node.bases]
					for item in node.body:
						if not isinstance(item, (ast.FunctionDef, ast.AsyncFunctionDef)):
							continue
						if item.name in EVENTS and not trivial(item.body):
							entry["hooks"].append(item.name)
						if item.name in OVERRIDES and not trivial(item.body):
							entry["overrides"].append(item.name)
						if is_whitelisted(item):
							entry["whitelisted"].append(item.name)
						if item.name == "get_permission_log_options":
							entry["perm_log"] = True
		for key in ("hooks", "overrides", "whitelisted", "module_functions"):
			entry[key] = sorted(set(entry[key]))
		out[dt] = entry
	return dict(sorted(out.items()))


def version(root):
	init = open(os.path.join(root, "frappe", "__init__.py")).read()
	m = re.search(r'^__version__\s*=\s*"([^"]+)"', init, re.M)
	return "v" + m.group(1) if m else None


def main():
	root = sys.argv[1]
	data = {
		"upstream": version(root),
		"generator": "oracle/scripts/gen_core_controllers.py",
		"doctypes": scan(os.path.join(root, "frappe")),
	}
	json.dump(data, sys.stdout, indent=1, ensure_ascii=False)
	sys.stdout.write("\n")


main()
