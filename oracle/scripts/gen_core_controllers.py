"""Generator of the frappe core controller manifest (ADR 0004 item 3, M3-D2).

Read only. The keys below come from the source parsed with `ast`; the keys `dir_*` (M5 S13) import the controller
module for the `dir()` of the class, so the generator runs in a throw-away sandbox container of the same oracle image,
not in the live oracle container (docs/m5/plan.md section 9 "Oracle"). The host Python (3.10) cannot parse the PEP 701
f-strings of upstream, so use the bench Python of the oracle:

    docker run --rm --network none -i --entrypoint /home/frappe/frappe-bench/env/bin/python \
      karat-oracle:v16.63.1 -I - /home/frappe/frappe-bench/apps/frappe \
      < oracle/scripts/gen_core_controllers.py > crates/karat-doc/data/core_controllers.v16.63.1.json

Content per DocType (sorted keys):

- `hooks`: lifecycle methods in the controller class whose body is not empty (a body with only `pass`/a docstring
  counts as empty), limited to the event names of `Document.run_method` (`karat_doc::controller::Event`).
- `overrides`: overrides of `Document` base methods that change storage or the lifecycle (`db_insert`, `db_update`,
  `load_from_db`, `insert`, `save`, `delete`, `as_dict`, ...).
- `bases`: the base classes of the controller class as they are (`ast.unparse`). For anything but `Document`, the
  dispatcher assumes that every event has a hook (fail-closed: hooks of base classes are not scanned).
- `whitelisted`: class methods with the decorator `frappe.whitelist`/`whitelist`.
- `module_functions`: module functions that frappe looks up (`has_permission`, `get_permission_query_conditions`,
  `on_doctype_update`, ...).
- `perm_log`: the class defines `get_permission_log_options` (`permission_log.make_perm_log` is active).
- `class_found`: the class `doctype.replace(" ", "").replace("-", "")` exists in the module.
- `istable`, `issingle`, `is_virtual`, `is_submittable`, `is_tree`, `module`, `path`.

Keys of variant D+ (ADR 0004 section "Varian D+" item 2, docs/m3/handoff-keputusan.md K5):

- `init`: `__init__`/`__setup__` in the class whose body is not trivial. Trivial = after the docstring only `pass` or
  `super().__init__(*args, **kwargs)`. `__setup__` is called by `Document.init_from_dict` and `load_from_db`
  (`model/document.py:477`, `:545`), so a DocType with a non-empty `init` is assumed to have a hook for every event
  (`CoreController::has_hook`).
- `class_attrs`: assignments in the class body outside an `if TYPE_CHECKING:` block, as name -> `ast.unparse(value)`,
  e.g. `"no_feed_on_delete": "True"` (`model/delete_doc.py:insert_feed` reads `getattr(doc, "no_feed_on_delete")`).
- `properties`: methods with the decorator `property` (also `cached_property`/`functools.cached_property`, descriptors
  that shadow a document attribute in the same way).
- `fingerprints`: `sha256(ast.dump(fn))[:16]` per function with the key `"<kind>:<name>"`; kinds `hook`, `override`,
  `whitelisted`, `init`, `method` (other class methods, e.g. the helper `Comment.notify_change` that decides whether a
  hook is a no-op), and `module` (all module-level functions, including `module_functions`). `ast.dump` has no position
  attributes, so moving lines does not change a fingerprint, but the format of `ast.dump` depends on the Python
  version: the key `generator` records the Python version that generated the manifest. The test
  `crates/karat-doc/tests/core_controllers.rs` pins the fingerprints of the logic that Karat ported, so a changed
  upstream function body after a tag upgrade fails the test.

Keys for the class attributes of `dir()` (M5 S13, `core/doctype/doctype/doctype.py:check_fieldname_conflicts`
2140-2150): upstream creates `doc = frappe.get_doc({"doctype": dt})`, then `property_list` = the names in `dir(doc)`
for which `is_a_property(getattr(type(doc), x, None))` holds (`property`/`functools.cached_property`) and `method_list`
= the other names with `callable(getattr(doc, x))`. The classification is computed at class level (`getattr(cls, x)`,
without a DB); instance attributes (valid meta columns with the value None, Table fields `[]`,
`doctype`/`name`/`flags`/`dont_update_if_missing`/`docstatus`/`idx` from `Document.__init__`, `init_from_dict`,
`init_valid_columns`) and the properties of virtual Table fields (`_update_computed_ct_props`) depend on the meta, so
Karat computes them (`karat_doc::doctype_validate`):

- `dir_base` (top level): `Document` (`frappe.model.document.Document`, the class of a custom non-tree DocType and of
  the fixture classes with `pass`) with full `properties` and `callables`, and `NestedSet` (`frappe.utils.nestedset`, a
  custom tree DocType) as a `delta` against `Document`.
- `dir_delta` per DocType: names whose classification in the controller class differs from `Document`: `"p"` property,
  `"c"` callable that is not a property, `"-"` neither (e.g. a `Document` method overridden by a plain attribute).
- `dir_init_attrs`: attributes `self.<name> = ...` in `__init__`/`__setup__` of the MRO classes outside `Document`/
  `BaseDocument` (instance attributes that shadow class methods).
- `dir_error`: the module cannot be imported, or the class is missing/not a subclass of `Document` (Karat fails closed).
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
	"""Body of `__init__`/`__setup__` without logic: docstring, `pass`, or `super().__init__(*args, **kwargs)`."""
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
	"""Assignments in the class body, also in other `if`/`try` blocks, except `if TYPE_CHECKING:` blocks (type
	hints)."""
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
	"""Names in `dir(cls)` -> "p" (property) or "c" (callable that is not a property), like `check_fieldname_conflicts`
	but at class level. A name whose `getattr` raises is recorded as "?" (Karat fails closed)."""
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
	"""`self.<name> = ...` in `__init__`/`__setup__` of the MRO classes outside Document/BaseDocument/object."""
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
	"""Fills the keys `dir_*` (see the module docstring); imports the controller modules without a DB connection."""
	import importlib

	import frappe
	from frappe.model.document import Document
	from frappe.utils.nestedset import NestedSet

	# Controller modules that read `frappe.conf` at import (e.g. `integrations/doctype/connected_app/ connected_app.py`:
	# `frappe.conf.developer_mode`) need `frappe.local.conf`; without a site an empty dict is enough (configuration values
	# do not affect the `dir()` of the class). Without this, Connected App is recorded as `dir_error` (S13).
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
			entry["dir_error"] = "class not found or not a subclass of Document"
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
