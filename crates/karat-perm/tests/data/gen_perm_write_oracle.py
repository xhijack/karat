# Pembangkit fixture `perm_write.oracle.json`: keputusan permission jalur tulis oracle (FR-PERM jalur tulis, M3 S9)
# untuk Administrator, `user_limited`, `user_perm`, `user_website`, `user_disabled`, dan Guest atas data snapshot v3.
# Dibandingkan `tests/perm_write_db.rs` dengan `karat-perm` atas DB pribadi yang dipulihkan dari snapshot yang sama,
# masing-masing dengan cache Redis dingin, hangat, dan `cache::bypass` (M3-D14).
#
# Isi per user: `frappe.get_roles`, `get_user_permissions`; untuk dokumen baru (`frappe.new_doc` sebagai user itu lalu
# `doc.update(values)`, termasuk Link ke dokumen di luar User Permission dan baris child) dan dokumen snapshot (dimuat
# Administrator, termasuk DocShare `write` terbatas dan baris child): `frappe.permissions.has_permission(doctype,
# ptype, doc, user, print_logs=False)`, `Document.check_permission(ptype)` (exception, `message_log`,
# `flags.error_message`, `flags.disable_traceback`), dan `Document.get_permlevel_access("write")`.
#
# Nol tulis DB: `frappe.client_cache.set_value`, `frappe.cache.set_value`, dan `frappe.cache.hset` dijadikan no-op
# (cache `roles`, `user_permissions`, `masked_fields::`, `defaults::` tidak ditulis ke Redis oracle), lalu rollback.
# Hanya SELECT yang dijalankan.
#
# Jalankan dari root repo (stdin ke Python env bench, tanpa menyalin file ke container):
#
#   { printf 'import frappe\nfrappe.init(site="oracle.localhost", sites_path="/home/frappe/frappe-bench/sites")\n'
#     printf 'frappe.connect()\n'; cat crates/karat-perm/tests/data/gen_perm_write_oracle.py; } \
#     | docker compose -p karat-oracle exec -T backend bash -c \
#       'cd /home/frappe/frappe-bench/sites && /home/frappe/frappe-bench/env/bin/python -' > /tmp/pw.out
#   grep -o '@@PW@@.*' /tmp/pw.out | sed 's/^@@PW@@//' | python3 -c 'import json, sys; print("[\n"
#     + ",\n".join(json.dumps(json.loads(l), ensure_ascii=False, separators=(",", ":")) for l in sys.stdin)
#     + "\n]")' > crates/karat-perm/tests/data/perm_write.oracle.json
import json

import frappe
import frappe.permissions as P
from frappe.core.doctype.user_permission.user_permission import get_user_permissions

frappe.client_cache.set_value = lambda *a, **k: None
frappe.cache.set_value = lambda *a, **k: None
frappe.cache.hset = lambda *a, **k: None
frappe.set_user("Administrator")

USERS = [
	"Administrator",
	"user_limited@example.com",
	"user_perm@example.com",
	"user_website@example.com",
	"user_disabled@example.com",
	"Guest",
]

NEW_PTYPES = ["create", "write"]
DOC_PTYPES = ["write", "create", "submit", "cancel", "delete", "amend"]

# Dokumen baru: (DocType, nilai di atas template `frappe.new_doc`).
NEW_CASES = [
	("KT Simple", {}),
	("KT Simple", {"user": "user_perm@example.com"}),
	("KT Parent", {}),
	("KT Parent", {"simple": "kt-simple-seed-1"}),
	("KT Parent", {"simple": "kt-simple-seed-2"}),
	("KT Parent", {"simple": "kt-simple-seed-3"}),
	("KT Parent", {"simple": "kt-m2-002"}),
	("KT Validate", {}),
	("KT Validate", {"kt_simple": "kt-simple-seed-1"}),
	("KT Validate", {"kt_simple": "kt-simple-seed-2"}),
	("KT Validate", {"kt_simple": "kt-simple-seed-1", "items": [{"item": "x", "simple": "kt-simple-seed-2"}]}),
	("KT Validate", {"kt_simple": "kt-simple-seed-1", "items": [{"item": "x", "simple": "kt-simple-seed-1"}]}),
	("KT Types", {}),
	("KT Types", {"ref_simple": "kt-simple-seed-1"}),
	("KT Types", {"ref_simple": "kt-simple-seed-2"}),
	("KT Types", {"tree_node": "tree-a-1"}),
	("KT Types", {"tree_node": "tree-b"}),
	("KT Tree", {}),
	("KT Tree", {"parent_kt_tree": "tree-a"}),
	("KT Tree", {"parent_kt_tree": "tree-b"}),
	("KT Owned", {}),
	("KT Public", {}),
	("KT Submittable", {}),
	("KT Ref Doc", {}),
	("KT Ref Doc", {"ref_sub": "KTS-00004"}),
	("KT Series", {}),
	("KT Single", {}),
	("KT Disable", {}),
	("KT Titled", {}),
	("KT AutoInc", {}),
	("KT UUID", {}),
	("KT Format", {}),
	("KT Rule", {}),
]

# Dokumen snapshot (bukan data e2e/riset oracle hidup).
EXISTING = [
	("KT Simple", "kt-simple-seed-1"),
	("KT Simple", "kt-simple-seed-2"),
	("KT Simple", "kt-simple-seed-3"),
	("KT Simple", "kt-m2-002"),
	("KT Parent", "KTP-00001"),
	("KT Parent", "KTP-00003"),
	("KT Parent", "KTP-00004"),
	("KT Parent", "KTP-00006"),
	("KT Types", "ktt-001"),
	("KT Types", "ktt-003"),
	("KT Types", "ktt-004"),
	("KT Types", "ktt-shared-1"),
	("KT Tree", "tree-a-1"),
	("KT Tree", "tree-b"),
	("KT Submittable", "KTS-00001"),
	("KT Submittable", "KTS-00004"),
	("KT Submittable", "KTS-00007"),
	("KT Validate", "ktv-seed-1"),
	("KT Validate", "ktv-seed-2"),
	("KT Single", "KT Single"),
	("KT Public", "ktpub-1"),
	("KT Disable", "kt-disable-1"),
	("KT Titled", "kt-titled-1"),
]


def existing_list():
	out = list(EXISTING)
	out += [("KT Owned", n) for n in frappe.get_all("KT Owned", pluck="name", filters=[["name", "like", "kto-%"]], order_by="name asc")]
	return out


def child_list():
	# Baris child snapshot: `check_permission` child memakai `parenttype`.
	out = []
	for parent_dt, parent, child_dt in (
		("KT Parent", "KTP-00001", "KT Child"),
		("KT Validate", "ktv-seed-1", "KT Validate Row"),
		("KT Validate", "ktv-seed-2", "KT Validate Row"),
	):
		for r in frappe.get_all(
			child_dt, filters={"parent": parent, "parenttype": parent_dt}, pluck="name", order_by="idx asc"
		):
			out.append((child_dt, r))
	return out


def msgs():
	out = []
	for m in frappe.local.message_log:
		d = dict(json.loads(m) if isinstance(m, str) else m)
		d.pop("__frappe_exc_id", None)
		out.append(d)
	return out


def reset_local():
	frappe.local.message_log = []
	frappe.flags.pop("error_message", None)
	frappe.flags.pop("disable_traceback", None)
	frappe.flags.pop("has_permission_check_logs", None)
	frappe.local.role_permissions = {}


def exc(e):
	return {"exc": type(e).__name__, "message": str(e)}


def as_user(user, fn):
	frappe.set_user(user)
	reset_local()
	try:
		value = fn()
		err = None
	except Exception as e:
		value = None
		err = exc(e)
	out = {
		"value": value,
		"err": err,
		"messages": msgs(),
		"error_message": frappe.flags.get("error_message"),
		"disable_traceback": bool(frappe.flags.get("disable_traceback")),
	}
	frappe.set_user("Administrator")
	reset_local()
	return out


def safe(fn):
	try:
		return fn()
	except Exception as e:
		return exc(e)


def plain(doc):
	return json.loads(json.dumps(doc.as_dict(), default=str))


def checks(user, doc, ptypes):
	return {
		"has": {
			pt: safe(lambda pt=pt: P.has_permission(doc.doctype, pt, doc=doc, user=user, print_logs=False))
			for pt in ptypes
		},
		"check": {pt: as_user(user, lambda pt=pt: doc.check_permission(pt)) for pt in ptypes},
		"permlevel_write": as_user(user, lambda: doc.get_permlevel_access("write"))["value"],
	}


def new_doc(user, dt, values):
	def run():
		doc = frappe.new_doc(dt)
		doc.update(values)
		return doc

	frappe.set_user(user)
	reset_local()
	try:
		return run()
	finally:
		frappe.set_user("Administrator")
		reset_local()


DOCS = {}
for dt, name in existing_list() + child_list():
	DOCS[(dt, name)] = frappe.get_doc(dt, name)

print(
	"@@PW@@"
	+ json.dumps(
		{"docs": [{"doctype": dt, "name": n, "doc": plain(d)} for (dt, n), d in DOCS.items()]},
		default=str,
	)
)

for user in USERS:
	reset_local()
	new_out = []
	for dt, values in NEW_CASES:
		doc = new_doc(user, dt, values)
		new_out.append({"doctype": dt, "values": values, "doc": plain(doc), **checks(user, doc, NEW_PTYPES)})
	data = {
		"user": user,
		"roles": P.get_roles(user),
		"user_permissions": json.loads(json.dumps(get_user_permissions(user), default=str)),
		"new": new_out,
		"existing": [
			{"doctype": dt, "name": n, **checks(user, d, DOC_PTYPES)} for (dt, n), d in DOCS.items()
		],
	}
	print("@@PW@@" + json.dumps(data, default=str))

frappe.db.rollback()
