"""Perekam urutan panggilan pertama method `Document` untuk `crates/karat-doc/src/shadow.rs` (temuan DOC-9, M3 S6).

Dijalankan lewat `oracle/scripts/record_shadow.sh` di `bench console` oracle (frappe v16.63.1). Semua tulisan terjadi
dalam satu transaksi yang di-rollback sebelum hasil dicetak. DocType: KT Ref Doc (autoname hash, submittable,
controller kosong) tanpa baris child, seperti rekaman M2 (KT Simple): baris child menambah panggilan khusus tabel
(`extend`, `append`, `_init_child`, `update_child_table`) yang tidak terjadi pada dokumen tanpa tabel. User
Administrator, judul `research-S6-shadow-*`.

Cara rekam (sama dengan rekaman M2 jalur Save): setiap fungsi yang didefinisikan di kelas `Document` dan
`BaseDocument` (kecuali dunder) dibungkus pencatat yang mencatat namanya pada panggilan pertama selama `savedocs`
berjalan; `run_method` juga mencatat nama event yang diteruskan (`before_submit`, `on_submit`, ...), karena key klien
bernama event itu ikut dipanggil (`method in self.__dict__`). Jalur yang direkam:

- `submit_insert`: savedocs `Submit` dokumen baru (`__islocal`): `submit` -> `_submit` -> `save` -> `insert`.
- `submit`: savedocs `Submit` draft yang sudah ada: `submit` -> `_submit` -> `save` -> `_save`.
- `update_after_submit`: savedocs `Update` dokumen submitted (juga `doc.submit()` upstream) -> `_save` aksi
  `update_after_submit`.
- `cancel`: savedocs `Cancel`: dokumen dari dict klien hanya dibangun lalu diganti `frappe.get_doc(doctype, name)`
  dari DB, jadi key klien hanya bisa menutupi method konstruksi.

Setelah itu setiap nama di jalur submit/UAS diuji terpisah: dict klien diberi key itu bernilai `1` lalu savedocs
dijalankan di savepoint; hasilnya (tipe exception dan pesan) dicetak. Hanya nama yang menghasilkan
`TypeError: 'int' object is not callable` yang masuk tabel `shadow.rs`.

Keluaran berawalan `SH| `: `== <jalur>`, satu nama per baris, lalu `?? <nama> <exc_type> <pesan>` untuk uji per nama.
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
	"""Hanya instance dokumen klien: instance KT Ref Doc pertama yang memanggil method selama savedocs aktif
	(dibangun `frappe.get_doc(json.loads(doc))`). Instance lain (doc_before_save, Version, baris child, dokumen
	yang dimuat ulang jalur Cancel) tidak dicatat karena key klien tidak ada di `__dict__`-nya."""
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
	"""savedocs dengan key klien `name` = 1 di savepoint; hasil (exc_type, pesan)."""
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

	# Uji per nama: nama baru di jalur submit/UAS. Dokumen draft dan submitted baru untuk setiap jalur.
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
