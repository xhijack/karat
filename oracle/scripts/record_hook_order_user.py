"""Recorder of the `Document.run_method` order of a User insert and save (M5 S17, completion condition of plan section
3.2 S17).

The method of `oracle/scripts/record_hook_order.py` (M3 S6), but run on the ephemeral oracle (OE) through
`oracle/scripts/record_hook_order_user.sh`, because no User is written on the live oracle (M5-D5 b), not even in a
transaction that is rolled back (`frappe.clear_cache(user=...)` drops Redis keys of the oracle). All writes are in one
transaction that is rolled back in the `finally` block before the result is printed.

Each output line: `== <section>` or `<DocType>.<event>` for every `run_method` call on any document except Version
(`track_changes`, filtered out as in the M3 recorder). Internal documents that User creates (DocShare `share_with_self`,
Notification Settings `create_notification_settings`) are recorded too. Printed with the prefix `HO| `.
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
