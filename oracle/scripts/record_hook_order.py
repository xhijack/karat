"""Perekam urutan `Document.run_method` oracle (M3 S6, docs/m3/lifecycle.md 6.5).

Dijalankan lewat `oracle/scripts/record_hook_order.sh` di `bench console` oracle (frappe v16.63.1). Semua tulisan
terjadi dalam satu transaksi yang di-rollback di blok `finally` sebelum hasil dicetak: tidak ada dokumen, seri, atau
Version yang tersimpan. DocType yang dipakai hanya fixture ber-autoname hash (KT Simple, KT Ref Doc + KT Ref Doc
Item), jadi counter seri tidak disentuh. KT Single sengaja tidak direkam (data Single bersama oracle tidak boleh
disentuh, juga dalam transaksi); urutannya sama dengan `_save` biasa menurut source.

Setiap baris keluaran: `== <bagian>` atau `<DocType>.<event>` untuk setiap panggilan `run_method` pada DocType
berawalan `KT ` (induk dan baris child). Insert internal lain (Version untuk `track_changes`) disaring karena bukan
bagian dari dokumen yang diuji. Bagian hapus (M3 S12, K6) juga mencatat `Comment` dan `Deleted Document`: feed
`Deleted` (`delete_doc.py:insert_feed`) memakai `insert()` penuh, Deleted Document hanya `db_insert()` (tanpa
`run_method`). Dicetak dengan awalan `HO| ` supaya mudah dipisahkan dari keluaran IPython.
"""

import frappe
from frappe.model.document import Document

TRACE = []
EXTRA = set()
_orig_run_method = Document.run_method


def _record(self, method, *args, **kwargs):
	if self.doctype.startswith("KT ") or self.doctype in EXTRA:
		TRACE.append(f"{self.doctype}.{method}")
	return _orig_run_method(self, method, *args, **kwargs)


def section(name):
	TRACE.append(f"== {name}")


Document.run_method = _record
frappe.set_user("Administrator")
try:
	section("kt_simple_insert")
	simple = frappe.get_doc({"doctype": "KT Simple", "title": "research-S6-hook-1"})
	simple.insert()

	section("kt_simple_update")
	simple.title = "research-S6-hook-1b"
	simple.save()

	section("kt_ref_doc_insert")
	ref = frappe.get_doc(
		{"doctype": "KT Ref Doc", "title": "research-S6-hook-2", "items": [{"note": "a"}, {"note": "b"}]}
	)
	ref.insert()

	section("kt_ref_doc_update_add_row")
	ref.append("items", {"note": "c"})
	ref.save()

	section("kt_ref_doc_submit")
	ref.submit()

	section("kt_ref_doc_update_after_submit")
	ref.save()

	section("kt_ref_doc_cancel")
	ref.cancel()

	section("kt_ref_doc_draft_insert")
	draft = frappe.get_doc({"doctype": "KT Ref Doc", "title": "research-S6-hook-3"})
	draft.insert()

	section("kt_ref_doc_discard")
	draft.discard()

	EXTRA.update(("Comment", "Deleted Document"))

	section("kt_simple_delete")
	frappe.delete_doc("KT Simple", simple.name, ignore_missing=False)

	section("kt_ref_doc_delete_cancelled")
	frappe.delete_doc("KT Ref Doc", ref.name, ignore_missing=False)
finally:
	Document.run_method = _orig_run_method
	frappe.db.rollback()

for line in TRACE:
	print(f"HO| {line}")
print("HO| == end")
