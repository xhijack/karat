"""Perekam urutan `Document.run_method` insert dan simpan User (M5 S17, syarat selesai plan bagian 3.2 S17).

Pola `oracle/scripts/record_hook_order.py` (M3 S6), tetapi dijalankan di oracle efemeral (OE) lewat
`oracle/scripts/record_hook_order_user.sh`, karena User tidak ditulis di oracle hidup (M5-D5 b), juga tidak dalam
transaksi yang di-rollback (`frappe.clear_cache(user=...)` membuang kunci Redis oracle). Semua tulisan berada dalam satu
transaksi yang di-rollback di blok `finally` sebelum hasil dicetak.

Setiap baris keluaran: `== <bagian>` atau `<DocType>.<event>` untuk setiap panggilan `run_method` pada dokumen apa pun
kecuali Version (`track_changes`, disaring seperti perekam M3). Dokumen internal yang dibuat User (DocShare
`share_with_self`, Notification Settings `create_notification_settings`) ikut tercatat. Dicetak dengan awalan `HO| `.
"""

import frappe
from frappe.model.document import Document

TRACE = []
SKIP = {"Version"}
_orig_run_method = Document.run_method


def _record(self, method, *args, **kwargs):
	if self.doctype not in SKIP:
		TRACE.append(f"{self.doctype}.{method}")
	return _orig_run_method(self, method, *args, **kwargs)


def section(name):
	TRACE.append(f"== {name}")


Document.run_method = _record
frappe.set_user("Administrator")
try:
	section("user_insert")
	user = frappe.get_doc(
		{
			"doctype": "User",
			"email": "research-m5-s17-hook@example.com",
			"first_name": "Research S17 Hook",
			"send_welcome_email": 0,
			"roles": [{"role": "KT User"}],
		}
	)
	user.insert()

	section("user_update_add_role")
	user.append("roles", {"role": "KT Custom Role"})
	user.save()

	section("user_update_disable")
	user.enabled = 0
	user.save()
finally:
	Document.run_method = _orig_run_method
	frappe.db.rollback()

for line in TRACE:
	print(f"HO| {line}")
print("HO| == end")
