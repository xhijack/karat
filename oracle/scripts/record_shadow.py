"""Recorder of the first-call order of `Document` methods for `crates/karat-doc/src/shadow.rs` (finding DOC-9, M3 S6).

Run through `oracle/scripts/record_shadow.sh` in the oracle's `bench console` (frappe v16.63.1). All writes happen in
one transaction that is rolled back before the result is printed. DocType: KT Ref Doc (hash autoname, submittable,
empty controller) without child rows, like the M2 recording (KT Simple): child rows add calls that are specific to
tables (`extend`, `append`, `_init_child`, `update_child_table`) and do not happen on a document without a table. User
Administrator, titles `research-S6-shadow-*`.

Recording method (the same as the M2 recording of the Save path): every function defined in the classes `Document` and
`BaseDocument` (except dunders) is wrapped by a recorder that notes its name at the first call while `savedocs` runs;
`run_method` also notes the event name passed to it (`before_submit`, `on_submit`, ...), because a client key with the
name of an event is called too (`method in self.__dict__`). Recorded paths:

- `submit_insert`: savedocs `Submit` of a new document (`__islocal`): `submit` -> `_submit` -> `save` -> `insert`.
- `submit`: savedocs `Submit` of an existing draft: `submit` -> `_submit` -> `save` -> `_save`.
- `update_after_submit`: savedocs `Update` of a submitted document (also the upstream `doc.submit()`) -> `_save` with
  the action `update_after_submit`.
- `cancel`: savedocs `Cancel`: the document from the client dict is only built and then replaced by
  `frappe.get_doc(doctype, name)` from the DB, so a client key can only shadow the construction methods.

After that every name in the submit/UAS paths is tested separately: the client dict gets that key with the value `1`,
then savedocs runs in a savepoint; the result (exception type and message) is printed. Only names that give `TypeError:
'int' object is not callable` go into the table in `shadow.rs`.

Output with the prefix `SH| `: `== <path>`, one name per line, then `?? <name> <exc_type> <message>` for the test per
name.
"""

import inspect
import json

import frappe
from frappe.desk.form.save import savedocs
from frappe.model.base_document import BaseDocument
from frappe.model.document import Document

OUT = []
ORDER = []
SEEN = set()
STATE = {"active": False, "doc": None}


def is_target(obj):
	"""Only the client document instance: the first KT Ref Doc instance that calls a method while savedocs is active
	(built by `frappe.get_doc(json.loads(doc))`). Other instances (doc_before_save, Version, child rows, the document
	that the Cancel path loads again) are not recorded because the client key is not in their `__dict__`."""
	if not STATE["active"] or not isinstance(obj, BaseDocument):
		return False
	if STATE["doc"] is None and obj.__dict__.get("doctype") == "KT Ref Doc":
		STATE["doc"] = obj
	return obj is STATE["doc"]


def note(obj, name):
	if is_target(obj) and name not in SEEN:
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
	wrapper.__wrapped__ = fn
	for attr in ("whitelisted", "is_whitelisted"):
		if hasattr(fn, attr):
			setattr(wrapper, attr, getattr(fn, attr))
	return wrapper


ORIGINALS = []
for cls in (BaseDocument, Document):
	for name, value in list(vars(cls).items()):
		if name.startswith("__") or not inspect.isfunction(value):
			continue
		ORIGINALS.append((cls, name, value))
		setattr(cls, name, make_wrapper(name, value))


def record(label, doc_dict, action):
	ORDER.clear()
	SEEN.clear()
	STATE["doc"] = None
	frappe.local.response = frappe._dict(docs=[])
	frappe.local.message_log = []
	STATE["active"] = True
	try:
		savedocs(json.dumps(doc_dict, default=str), action)
	finally:
		STATE["active"] = False
	OUT.append(f"== {label}")
	OUT.extend(ORDER)
	return list(ORDER)


def client_dict(doc):
	return json.loads(frappe.as_json(doc.as_dict()))


def new_dict(title):
	return {
		"doctype": "KT Ref Doc",
		"name": "new-kt-ref-doc-s6shadow",
		"__islocal": 1,
		"__unsaved": 1,
		"docstatus": 0,
		"title": title,
		"items": [],
	}


def probe(name, doc_dict, action):
	"""savedocs with the client key `name` = 1 in a savepoint; result (exc_type, message)."""
	d = dict(doc_dict)
	d[name] = 1
	frappe.db.savepoint("s6shadow")
	frappe.local.response = frappe._dict(docs=[])
	frappe.local.message_log = []
	try:
		savedocs(json.dumps(d, default=str), action)
		result = ("OK", "")
	except Exception as e:
		result = (type(e).__name__, str(e)[:120])
	frappe.db.rollback(save_point="s6shadow")
	frappe.local.message_log = []
	return result


frappe.set_user("Administrator")
try:
	paths = {}
	paths["submit_insert"] = record("submit_insert", new_dict("research-S6-shadow-1"), "Submit")

	draft = frappe.get_doc({"doctype": "KT Ref Doc", "title": "research-S6-shadow-2"})
	draft.insert()
	draft_dict = client_dict(draft)
	paths["submit"] = record("submit", draft_dict, "Submit")

	submitted = frappe.get_doc("KT Ref Doc", draft.name)
	submitted_dict = client_dict(submitted)
	paths["update_after_submit"] = record("update_after_submit", submitted_dict, "Update")

	submitted = frappe.get_doc("KT Ref Doc", draft.name)
	cancel_dict = client_dict(submitted)
	paths["cancel"] = record("cancel", cancel_dict, "Cancel")

	# Test per name: new names in the submit/UAS paths. New draft and submitted documents for every path.
	base = frappe.get_doc({"doctype": "KT Ref Doc", "title": "research-S6-shadow-3"})
	base.insert()
	base_draft = client_dict(base)
	sub = frappe.get_doc({"doctype": "KT Ref Doc", "title": "research-S6-shadow-4"})
	sub.insert()
	sub.submit()
	sub_dict = client_dict(frappe.get_doc("KT Ref Doc", sub.name))
	probes = [
		("submit_insert", new_dict("research-S6-shadow-5"), "Submit"),
		("submit", base_draft, "Submit"),
		("update_after_submit", sub_dict, "Update"),
	]
	for label, d, action in probes:
		for name in paths[label]:
			exc, msg = probe(name, d, action)
			OUT.append(f"?? {label} {name} {exc} {msg}")
finally:
	for cls, name, value in ORIGINALS:
		setattr(cls, name, value)
	frappe.db.rollback()

for line in OUT:
	print(f"SH| {line}")
print("SH| == end")
