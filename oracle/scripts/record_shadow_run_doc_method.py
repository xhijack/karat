"""Recorder of the first-call order of `Document` methods in the `run_doc_method` path (M6 S6, S-HTTP-21 b) for
`crates/karat-doc/src/shadow.rs`.

Run through `oracle/scripts/record_shadow_run_doc_method.sh` in the console of an ephemeral oracle; all writes are
rolled back per path. The recording method is that of `record_shadow.py` (every function of the classes
`Document`/`BaseDocument` except dunders is wrapped by a recorder; only the client document instance is recorded;
`run_method` also notes the event name), only the entry points are `frappe.handler.run_doc_method(method, docs=...)`
(v1) and `frappe.api.v2.run_doc_method(method, document)` (v2, POST). After the method is done, the documents in
`frappe.response.docs` are serialized as in `utils/response.py:as_json`.

DocType KT Ref Doc (submittable, one Table field). Paths `<version>_<method>_<shape>`; shape: `new` (`__islocal`, not
in the DB yet), `draft`, `submitted`, `rows` (a draft with one Table row).

After that every name in every path is tested separately (client key with the value `1`, savepoint): only names that
give `TypeError: 'int' object is not callable` go into the table. Output has the prefix `SH| ` as in
`record_shadow.py`.
"""

import inspect
import json

import frappe
from frappe.model.base_document import BaseDocument
from frappe.model.document import Document
from frappe.utils.response import json_handler

DOCTYPE = "KT Ref Doc"
OUT = []
ORDER = []
SEEN = set()
STATE = {"active": False, "doc": None}


def is_target(obj):
	if not STATE["active"] or not isinstance(obj, BaseDocument):
		return False
	if STATE["doc"] is None and obj.__dict__.get("doctype") == DOCTYPE:
		STATE["doc"] = obj
	return obj is STATE["doc"]


def note(obj, name):
	if isinstance(name, str) and is_target(obj) and name not in SEEN:
		SEEN.add(name)
		ORDER.append(name)


def make_wrapper(name, fn):
	if name == "run_method":

		def wrapper(self, method, *args, **kwargs):
			note(self, "run_method")
			note(self, method)
			return fn(self, method, *args, **kwargs)

	else:

		def wrapper(*args, **kwargs):
			if args:
				note(args[0], name)
			return fn(*args, **kwargs)

	wrapper.__name__ = fn.__name__
	wrapper.__qualname__ = fn.__qualname__
	wrapper.__module__ = fn.__module__
	wrapper.__wrapped__ = fn
	if fn in frappe.whitelisted:
		frappe.whitelisted.add(wrapper)
		frappe.allowed_http_methods_for_whitelisted_func[wrapper] = (
			frappe.allowed_http_methods_for_whitelisted_func[fn]
		)
	return wrapper


ORIGINALS = []
for cls in (BaseDocument, Document):
	for name, value in list(vars(cls).items()):
		if name.startswith("__") or not inspect.isfunction(value):
			continue
		ORIGINALS.append((cls, name, value))
		setattr(cls, name, make_wrapper(name, value))


def call(version, method, doc_dict, kwargs):
	from frappe import handler
	from frappe.api import v2

	frappe.local.request = frappe._dict(method="POST")
	frappe.local.response = frappe._dict(docs=[])
	frappe.local.message_log = []
	text = json.dumps(doc_dict, default=str)
	if version == "v1":
		handler.run_doc_method(method, docs=text, args=json.dumps(kwargs) if kwargs else None)
	else:
		v2.run_doc_method(method, text, kwargs)
	json.dumps(frappe.local.response, default=json_handler)


def record(label, version, method, doc_dict, kwargs):
	ORDER.clear()
	SEEN.clear()
	STATE["doc"] = None
	frappe.db.savepoint("s6rdm")
	STATE["active"] = True
	error = None
	try:
		call(version, method, doc_dict, kwargs)
	except Exception as e:
		error = f"{type(e).__name__} {str(e)[:120]}"
	finally:
		STATE["active"] = False
	frappe.db.rollback(save_point="s6rdm")
	OUT.append(f"== {label}")
	if error:
		OUT.append(f"!! {error}")
	OUT.extend(ORDER)
	return list(ORDER)


def probe(version, method, doc_dict, kwargs, name):
	d = dict(doc_dict)
	d[name] = 1
	frappe.db.savepoint("s6rdm")
	try:
		call(version, method, d, kwargs)
		result = ("OK", "")
	except Exception as e:
		result = (type(e).__name__, str(e)[:160])
	frappe.db.rollback(save_point="s6rdm")
	return result


def client_dict(doc):
	return json.loads(frappe.as_json(doc.as_dict()))


def new_dict(title):
	return {
		"doctype": DOCTYPE,
		"name": "new-kt-ref-doc-m6s06",
		"__islocal": 1,
		"__unsaved": 1,
		"docstatus": 0,
		"title": title,
	}


def saved(title, submit=False, rows=0):
	doc = frappe.get_doc({"doctype": DOCTYPE, "title": title})
	for i in range(rows):
		doc.append("items", {"idx": i + 1})
	doc.insert()
	if submit:
		doc.submit()
	return client_dict(frappe.get_doc(DOCTYPE, doc.name))


COMMENT = {"text": "m6s06"}
frappe.set_user("Administrator")
try:
	new = new_dict("research-m6-s06-new")
	draft = saved("research-m6-s06-draft")
	submitted = saved("research-m6-s06-submitted", submit=True)
	try:
		rows = saved("research-m6-s06-rows", rows=1)
	except Exception as e:
		OUT.append(f"-- rows {type(e).__name__} {e}")
		rows = None
	cases = [
		("submit_new", "submit", new, {}),
		("submit_draft", "submit", draft, {}),
		("submit_submitted", "submit", submitted, {}),
		("cancel_submitted", "cancel", submitted, {}),
		("cancel_draft", "cancel", draft, {}),
		("discard_draft", "discard", draft, {}),
		("comment_new", "add_comment", new, COMMENT),
		("comment_draft", "add_comment", draft, COMMENT),
	]
	if rows:
		cases.append(("submit_rows", "submit", rows, {}))
		cases.append(("comment_rows", "add_comment", rows, COMMENT))
	paths = {}
	for version in ("v1", "v2"):
		for label, method, d, kwargs in cases:
			key = f"{version}_{label}"
			paths[key] = record(key, version, method, d, kwargs)
	for version in ("v1", "v2"):
		for label, method, d, kwargs in cases:
			key = f"{version}_{label}"
			for name in paths[key]:
				exc, msg = probe(version, method, d, kwargs, name)
				OUT.append(f"?? {key} {name} {exc} {msg}")
finally:
	for cls, name, value in ORIGINALS:
		setattr(cls, name, value)
	frappe.db.rollback()

for line in OUT:
	print(f"SH| {line}")
print("SH| == end")
