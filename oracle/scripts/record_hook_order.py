"""Recorder of the oracle's `Document.run_method` order (M3 S6, docs/m3/lifecycle.md 6.5).

Run through `oracle/scripts/record_hook_order.sh` in the oracle's `bench console` (frappe v16.63.1). All writes happen
in one transaction that is rolled back in the `finally` block before the result is printed: no document, series or
Version is saved. The DocTypes used are only fixtures with a hash autoname (KT Simple, KT Ref Doc + KT Ref Doc Item),
so no series counter is touched. KT Single is left out on purpose (the shared Single data of the oracle must not be
touched, not even in a transaction); its order is the same as a plain `_save` according to the source.

Each output line: `== <section>` or `<DocType>.<event>` for every `run_method` call on a DocType that starts with `KT `
(parent and child rows). Other internal inserts (Version for `track_changes`) are filtered out because they are not part
of the document under test. The delete section (M3 S12, K6) also records `Comment` and `Deleted Document`: the feed
`Deleted` (`delete_doc.py:insert_feed`) uses a full `insert()`, Deleted Document only `db_insert()` (without
`run_method`). Printed with the prefix `HO| ` so that it is easy to separate from the IPython output.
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
