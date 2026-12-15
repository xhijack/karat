"""Pembangkit manifest controller inti frappe (ADR 0004 butir 3, M3-D2).

Hanya baca. Kunci di bawah berasal dari source yang di-parse dengan `ast`; kunci `dir_*` (M5 S13) meng-import modul
controller untuk `dir()` kelas, jadi generator dijalankan di container sandbox sekali pakai dari image oracle yang
sama, bukan di container oracle hidup (docs/m5/plan.md bagian 9 "Oracle"). Python host (3.10) tidak bisa mem-parse
f-string PEP 701 upstream, jadi pakai Python bench oracle:

    docker run --rm --network none -i --entrypoint /home/frappe/frappe-bench/env/bin/python \
      karat-oracle:v16.63.1 -I - /home/frappe/frappe-bench/apps/frappe \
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

Kunci varian D+ (ADR 0004 bagian "Varian D+" butir 2, docs/m3/handoff-keputusan.md K5):

- `init`: `__init__`/`__setup__` di kelas yang badannya tidak trivial. Trivial = setelah docstring hanya `pass` atau
  `super().__init__(*args, **kwargs)`. `__setup__` dipanggil `Document.init_from_dict` dan `load_from_db`
  (`model/document.py:477`, `:545`), jadi DocType dengan `init` tidak kosong dianggap punya hook di semua event
  (`CoreController::has_hook`).
- `class_attrs`: penugasan di badan kelas di luar blok `if TYPE_CHECKING:` sebagai nama -> `ast.unparse(nilai)`, mis.
  `"no_feed_on_delete": "True"` (`model/delete_doc.py:insert_feed` membaca `getattr(doc, "no_feed_on_delete")`).
- `properties`: method berdekorator `property` (juga `cached_property`/`functools.cached_property`, descriptor yang
  sama-sama menutupi atribut dokumen).
- `fingerprints`: `sha256(ast.dump(fn))[:16]` per fungsi dengan kunci `"<jenis>:<nama>"`; jenis `hook`, `override`,
  `whitelisted`, `init`, `method` (method kelas lain, mis. helper `Comment.notify_change` yang menentukan syarat
  no-op hook), dan `module` (semua fungsi tingkat modul, termasuk `module_functions`). `ast.dump` tanpa atribut
  posisi, jadi memindah baris tidak mengubah sidik jari, tetapi format `ast.dump` bergantung versi Python: kunci
  `generator` mencatat versi Python yang membangkitkan manifest. Uji `crates/karat-doc/tests/core_controllers.rs`
  mem-pin sidik jari logika yang di-port Karat, jadi perubahan badan fungsi upstream saat naik tag menggagalkan uji.

Kunci atribut kelas `dir()` (M5 S13, `core/doctype/doctype/doctype.py:check_fieldname_conflicts` 2140-2150): upstream
membuat `doc = frappe.get_doc({"doctype": dt})`, lalu `property_list` = nama di `dir(doc)` yang
`is_a_property(getattr(type(doc), x, None))` (`property`/`functools.cached_property`) dan `method_list` = nama lain
yang `callable(getattr(doc, x))`. Klasifikasi dihitung di tingkat kelas (`getattr(kelas, x)`, tanpa DB); atribut
instans (kolom valid meta bernilai None, field Table `[]`, `doctype`/`name`/`flags`/`dont_update_if_missing`/
`docstatus`/`idx` dari `Document.__init__`, `init_from_dict`, `init_valid_columns`) dan property field Table virtual
(`_update_computed_ct_props`) bergantung meta, jadi dihitung Karat (`karat_doc::doctype_validate`):

- `dir_base` (tingkat atas): `Document` (`frappe.model.document.Document`, kelas DocType kustom non-tree dan kelas
  fixture `pass`) dengan `properties` dan `callables` lengkap, serta `NestedSet` (`frappe.utils.nestedset`, DocType
  kustom tree) sebagai `delta` terhadap `Document`.
- `dir_delta` per DocType: nama yang klasifikasinya di kelas controller beda dari `Document`: `"p"` property, `"c"`
  callable bukan property, `"-"` bukan keduanya (mis. method `Document` yang ditimpa atribut biasa).
- `dir_init_attrs`: atribut `self.<nama> = ...` di `__init__`/`__setup__` kelas-kelas MRO di luar `Document`/
  `BaseDocument` (atribut instans yang menutupi method kelas).
- `dir_error`: modul tidak bisa di-import atau kelas tidak ditemukan/bukan subclass `Document` (Karat fail-closed).
"""

import ast
import hashlib
import json
import os
import platform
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


INIT_METHODS = ["__init__", "__setup__"]
PROPERTY_DECORATORS = ("property", "cached_property", "functools.cached_property")
TRIVIAL_INIT = "super().__init__(*args, **kwargs)"


def trivial_init(body):
	"""Badan `__init__`/`__setup__` tanpa logika: docstring, `pass`, atau `super().__init__(*args, **kwargs)`."""
	for stmt in body:
		if isinstance(stmt, ast.Pass):
			continue
		if isinstance(stmt, ast.Expr) and isinstance(getattr(stmt, "value", None), ast.Constant):
			continue
		if ast.unparse(stmt) == TRIVIAL_INIT:
			continue
		return False
	return True


def is_type_checking(node):
	return isinstance(node, ast.If) and ast.unparse(node.test) in ("TYPE_CHECKING", "typing.TYPE_CHECKING")


def class_assignments(body):
	"""Penugasan di badan kelas, termasuk di blok `if`/`try` lain, kecuali blok `if TYPE_CHECKING:` (anotasi tipe)."""
	for stmt in body:
		if isinstance(stmt, ast.Assign):
			for target in stmt.targets:
				yield ast.unparse(target), ast.unparse(stmt.value)
		elif isinstance(stmt, ast.AnnAssign) and stmt.value is not None:
			yield ast.unparse(stmt.target), ast.unparse(stmt.value)
		elif isinstance(stmt, ast.If) and not is_type_checking(stmt):
			yield from class_assignments(stmt.body)
			yield from class_assignments(stmt.orelse)
		elif isinstance(stmt, ast.Try):
			yield from class_assignments(stmt.body)
			for handler in stmt.handlers:
				yield from class_assignments(handler.body)
			yield from class_assignments(stmt.orelse)
			yield from class_assignments(stmt.finalbody)


def is_property(fn):
	for dec in fn.decorator_list:
		if ast.unparse(dec) in PROPERTY_DECORATORS:
			return True
	return False


def fingerprint(fn):
	return hashlib.sha256(ast.dump(fn).encode("utf-8")).hexdigest()[:16]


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
			"init": [],
			"class_attrs": {},
			"properties": [],
			"fingerprints": {},
		}
		if os.path.exists(py):
			tree = ast.parse(open(py).read())
			classname = re.sub(r"[ -]", "", dt)
			fingerprints = {}
			class_attrs = {}
			for node in tree.body:
				if isinstance(node, (ast.FunctionDef, ast.AsyncFunctionDef)):
					fingerprints["module:" + node.name] = fingerprint(node)
					if node.name in MODULE_FUNCTIONS:
						entry["module_functions"].append(node.name)
				if isinstance(node, ast.ClassDef) and node.name == classname:
					entry["class_found"] = True
					entry["bases"] = [ast.unparse(b) for b in node.bases]
					for attr, value in class_assignments(node.body):
						class_attrs[attr] = value
					for item in node.body:
						if not isinstance(item, (ast.FunctionDef, ast.AsyncFunctionDef)):
							continue
						kinds = []
						if item.name in EVENTS and not trivial(item.body):
							entry["hooks"].append(item.name)
							kinds.append("hook")
						if item.name in OVERRIDES and not trivial(item.body):
							entry["overrides"].append(item.name)
							kinds.append("override")
						if item.name in INIT_METHODS and not trivial_init(item.body):
							entry["init"].append(item.name)
							kinds.append("init")
						if is_property(item):
							entry["properties"].append(item.name)
						if is_whitelisted(item):
							entry["whitelisted"].append(item.name)
							kinds.append("whitelisted")
						for kind in kinds or ["method"]:
							fingerprints[kind + ":" + item.name] = fingerprint(item)
						if item.name == "get_permission_log_options":
							entry["perm_log"] = True
			entry["class_attrs"] = dict(sorted(class_attrs.items()))
			entry["fingerprints"] = dict(sorted(fingerprints.items()))
		for key in ("hooks", "overrides", "whitelisted", "module_functions", "init", "properties"):
			entry[key] = sorted(set(entry[key]))
		out[dt] = entry
	return dict(sorted(out.items()))


def version(root):
	init = open(os.path.join(root, "frappe", "__init__.py")).read()
	m = re.search(r'^__version__\s*=\s*"([^"]+)"', init, re.M)
	return "v" + m.group(1) if m else None


def classify(cls):
	"""Nama `dir(cls)` -> "p" (property) atau "c" (callable bukan property), seperti `check_fieldname_conflicts`
	tetapi di tingkat kelas. Nama yang `getattr`-nya melempar dicatat "?" (Karat fail-closed)."""
	from frappe.utils import is_a_property

	out = {}
	for x in dir(cls):
		if not isinstance(x, str):
			continue
		try:
			if is_a_property(getattr(cls, x, None)):
				out[x] = "p"
			elif callable(getattr(cls, x)):
				out[x] = "c"
		except Exception:
			out[x] = "?"
	return out


def delta(base, cls_map):
	out = {}
	for name in sorted(set(base) | set(cls_map)):
		a, b = base.get(name), cls_map.get(name)
		if a != b:
			out[name] = b or "-"
	return out


SELF_ATTR_METHODS = ("__init__", "__setup__")


def init_attrs(cls):
	"""`self.<nama> = ...` di `__init__`/`__setup__` kelas MRO di luar Document/BaseDocument/object."""
	import inspect
	import textwrap

	from frappe.model.base_document import BaseDocument
	from frappe.model.document import Document

	skip = {Document, BaseDocument, object}
	skip.update(Document.__mro__)
	names = set()
	for klass in cls.__mro__:
		if klass in skip:
			continue
		for meth in SELF_ATTR_METHODS:
			fn = klass.__dict__.get(meth)
			if fn is None:
				continue
			tree = ast.parse(textwrap.dedent(inspect.getsource(fn)))
			for node in ast.walk(tree):
				targets = []
				if isinstance(node, ast.Assign):
					targets = node.targets
				elif isinstance(node, (ast.AugAssign, ast.AnnAssign)):
					targets = [node.target]
				stack = list(targets)
				while stack:
					t = stack.pop()
					if isinstance(t, (ast.Tuple, ast.List)):
						stack.extend(t.elts)
					elif isinstance(t, ast.Attribute) and isinstance(t.value, ast.Name) and t.value.id == "self":
						names.add(t.attr)
	return sorted(names)


def scan_dir(doctypes):
	"""Isi kunci `dir_*` (lihat docstring modul); import modul controller tanpa koneksi DB."""
	import importlib

	import frappe
	from frappe.model.document import Document
	from frappe.utils.nestedset import NestedSet

	# Modul controller yang membaca `frappe.conf` saat di-import (mis. `integrations/doctype/connected_app/
	# connected_app.py`: `frappe.conf.developer_mode`) butuh `frappe.local.conf`; tanpa site cukup dict kosong (nilai
	# konfigurasi tidak memengaruhi `dir()` kelas). Tanpa ini Connected App tercatat `dir_error` (S13).
	frappe.local.conf = frappe._dict()

	base = classify(Document)
	for dt, entry in doctypes.items():
		entry["dir_delta"] = {}
		entry["dir_init_attrs"] = []
		entry["dir_error"] = None
		module_name = entry["path"][: -len(".py")].replace("/", ".")
		classname = re.sub(r"[ -]", "", dt)
		try:
			module = importlib.import_module(module_name)
		except Exception as e:
			entry["dir_error"] = "import: " + type(e).__name__
			continue
		cls = getattr(module, classname, None)
		if cls is None or not isinstance(cls, type) or not issubclass(cls, Document):
			entry["dir_error"] = "kelas tidak ditemukan atau bukan subclass Document"
			continue
		entry["dir_delta"] = delta(base, classify(cls))
		entry["dir_init_attrs"] = init_attrs(cls)
	return {
		"Document": {
			"properties": sorted(k for k, v in base.items() if v == "p"),
			"callables": sorted(k for k, v in base.items() if v == "c"),
			"unknown": sorted(k for k, v in base.items() if v == "?"),
		},
		"NestedSet": {"delta": delta(base, classify(NestedSet)), "init_attrs": init_attrs(NestedSet)},
	}


def main():
	root = sys.argv[1]
	doctypes = scan(os.path.join(root, "frappe"))
	sys.path.insert(0, root)
	dir_base = scan_dir(doctypes)
	data = {
		"upstream": version(root),
		"generator": "oracle/scripts/gen_core_controllers.py (Python " + platform.python_version() + ")",
		"dir_base": dir_base,
		"doctypes": doctypes,
	}
	json.dump(data, sys.stdout, indent=1, ensure_ascii=False)
	sys.stdout.write("\n")


main()
