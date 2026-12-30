# Generator of the fixture `perm.oracle.json`: the oracle's permission decisions for Administrator, `user_limited`,
# `user_perm`, `user_website`, and Guest on snapshot v3 (FR-PERM-1..7, docs/m2/perm.md, stage M2 S8). `tests/perm_db.rs`
# compares it with `karat-perm` on a private DB restored from the same snapshot.
#
# Content per user: `frappe.get_roles`, `get_user_permissions`; per DocType `get_role_permissions` (not owner and
# owner), `has_permission` at doctype level for all standard rights (`print_logs=False`) and the log of
# `print_logs=True`, `only_has_select_perm`, `Engine.get_permission_type`, `get_permitted_fields` (default/select/read),
# `Engine._get_filterable_fields`, `Meta.get_permlevel_access`, `Meta.get_masked_fields` (session user),
# `share.get_shared`, `Engine.get_permission_conditions` (rendered by `render_criterion`), `check_doctype_permission`;
# per document `has_permission`, `get_doc_permissions`, log, `Document.check_permission`, `frappe.has_permission(
# throw=True)`; conditions for an aliased table, `reference_doctype`, `ignore_user_permissions`; document names of
# `get_list`; `defaults.get_user_default`, the 17 boot lists of `UserPermissions.build_permissions` (as sorted sets),
# `Document.apply_fieldlevel_read_permissions` (remaining fields, mask, child rows).
#
# No DB writes: `frappe.client_cache.set_value`, `frappe.cache.set_value`, and `frappe.cache.hset` are made no-ops (the
# caches `roles`, `user_permissions`, `masked_fields::` are not written to the oracle's Redis), and then a rollback.
# Only SELECT statements are run.
#
# Run it from the repo root:
#
#   docker compose -p karat-oracle cp crates/karat-perm/tests/data/gen_perm_oracle.py backend:/tmp/gen_perm_oracle.py
#   printf 'exec(open("/tmp/gen_perm_oracle.py").read(), {})\n' | docker compose -p karat-oracle exec -T \
#     backend bash -lc 'cd /home/frappe/frappe-bench && bench --site oracle.localhost console 2>&1' > /tmp/perm.out
#   docker compose -p karat-oracle exec -T -u root backend rm -f /tmp/gen_perm_oracle.py
#   grep -o '@@PERM@@.*' /tmp/perm.out | sed 's/^@@PERM@@//' | python3 -c 'import json, sys; print("[\n"
#     + ",\n".join(json.dumps(json.loads(l), ensure_ascii=False, separators=(",", ":")) for l in sys.stdin)
#     + "\n]")' > crates/karat-perm/tests/data/perm.oracle.json
import copy
import json

import frappe
import frappe.defaults
import frappe.permissions as P
import frappe.share
from frappe.core.doctype.user_permission.user_permission import get_user_permissions
from frappe.database.query import Engine
from frappe.model import get_permitted_fields
from frappe.query_builder.utils import render_criterion

frappe.client_cache.set_value = lambda *a, **k: None
frappe.cache.set_value = lambda *a, **k: None
frappe.cache.hset = lambda *a, **k: None

USERS = [
	"Administrator",
	"user_limited@example.com",
	"user_perm@example.com",
	"user_website@example.com",
	"Guest",
]

DOCTYPES = [
	"KT Simple",
	"KT Parent",
	"KT Child",
	"KT Series",
	"KT Single",
	"KT Submittable",
	"KT Types",
	"KT Types Tag",
	"KT Tree",
	"KT Owned",
	"KT Public",
	"User",
	"Role",
	"Has Role",
	"Module Def",
	"Kanban Board",
	"ToDo",
	"Note",
	"Notification Log",
	"Error Log",
	"DocShare",
	"Version",
	"DocType",
	"DocField",
	"Page",
	"Report",
	"Activity Log",
	"System Settings",
	"User Permission",
	"Custom DocPerm",
	"Comment",
]

# (child, parent): child table with a valid and an invalid parent.
CHILD = [
	("KT Child", "KT Parent"),
	("KT Child", "KT Simple"),
	("KT Types Tag", "KT Types"),
	("Has Role", "User"),
	("DocField", "DocType"),
]

RIGHTS = list(P.std_rights)
LOG_PTYPES = ["read", "select", "write", "submit", "import", "share"]
DOC_PTYPES = ["select", "read", "write", "create", "delete", "submit", "share", "print", "email"]

# `get_list` filters per DocType: only snapshot data (research/e2e data of the live oracle is left out).
ROW_FILTERS = {
	"KT Simple": [["name", "like", "kt-%"]],
	"KT Parent": [["name", "like", "KTP-%"]],
	"KT Series": [],
	"KT Submittable": [["name", "like", "KTS-%"]],
	"KT Types": [["name", "like", "ktt-%"]],
	"KT Tree": [["name", "like", "tree-%"]],
	"KT Owned": [["name", "like", "kto-%"]],
	"KT Public": [["name", "like", "ktpub-%"]],
	"User": [],
	"Role": [],
	"Module Def": [],
}


def docs_list():
	out = [("KT Simple", n) for n in ("kt-simple-seed-1", "kt-simple-seed-2", "kt-simple-seed-3")]
	out += [("KT Simple", f"kt-m2-{i:03d}") for i in (1, 2, 3)]
	out += [("KT Parent", f"KTP-{i:05d}") for i in range(1, 13)]
	out += [
		("KT Child", r.name)
		for r in frappe.get_all("KT Child", fields=["name"], order_by="parent asc, idx asc", limit=6)
	]
	out += [("KT Types Tag", r.name) for r in frappe.get_all("KT Types Tag", fields=["name"], order_by="name asc", limit=2)]
	out += [("KT Owned", n) for n in frappe.get_all("KT Owned", pluck="name", order_by="name asc")]
	out += [("KT Public", f"ktpub-{i}") for i in (1, 2, 3)]
	out += [("KT Tree", n) for n in ("tree-root", "tree-a", "tree-a-1", "tree-b", "tree-b-1", "tree-c", "tree-c-1")]
	out += [("KT Types", f"ktt-{i:03d}") for i in range(1, 16)]
	out += [("KT Series", "KT-SER-2026-00001"), ("KT Single", "KT Single")]
	out += [("KT Submittable", "KTS-00001"), ("KT Submittable", "KTS-00004")]
	out += [("User", n) for n in USERS + ["user_disabled@example.com"]]
	out += [("Role", "KT User"), ("Module Def", "Core")]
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


def engine(user, doctype, reference_doctype=None, ignore_user_permissions=False):
	e = Engine()
	e.user = user
	e.doctype = doctype
	e.table = frappe.qb.DocType(doctype)
	e.reference_doctype = reference_doctype
	e.ignore_user_permissions = ignore_user_permissions
	e.apply_permissions = True
	e.permitted_fields_cache = {}
	e.link_table_aliases = {}
	e.link_table_counts = {}
	e.query = frappe.qb.from_(e.table)
	return e


def cond(user, doctype, alias=None, reference_doctype=None, ignore_user_permissions=False):
	def run():
		e = engine(user, doctype, reference_doctype, ignore_user_permissions)
		table = frappe.qb.DocType(doctype).as_(alias) if alias else frappe.qb.DocType(doctype)
		c = e.get_permission_conditions(doctype, table)
		return None if c is None else render_criterion(c)

	r = as_user(user, run)
	return {"sql": r["value"], "err": r["err"]}


def doctype_info(user, dt):
	meta = frappe.get_meta(dt)
	e = engine(user, dt)
	info = {
		"role_perms": copy.deepcopy(dict(P.get_role_permissions(meta, user=user, is_owner=False))),
		"role_perms_owner": copy.deepcopy(dict(P.get_role_permissions(meta, user=user, is_owner=True))),
		"has": {pt: P.has_permission(dt, pt, user=user, print_logs=False) for pt in RIGHTS},
		"logs": {
			pt: as_user(user, lambda pt=pt: P.has_permission(dt, pt))["messages"] for pt in LOG_PTYPES
		},
		"only_select": bool(frappe.only_has_select_perm(dt, user=user)),
		"ptype": e.get_permission_type(dt),
		"permitted": safe(lambda: get_permitted_fields(dt, user=user, ignore_virtual=True)),
		"permitted_select": safe(
			lambda: get_permitted_fields(dt, user=user, permission_type="select", ignore_virtual=True)
		),
		"permitted_read": safe(
			lambda: get_permitted_fields(dt, user=user, permission_type="read", ignore_virtual=True)
		),
		"filterable": safe(lambda: sorted(e._get_filterable_fields(dt, None, None))),
		"permlevel": {
			pt: meta.get_permlevel_access(pt, user=user) for pt in ("read", "write", "select", "mask")
		},
		"masked": as_user(user, lambda: [df.fieldname for df in meta.get_masked_fields()])["value"],
		"shared": sorted(frappe.share.get_shared(dt, user)),
		"cond": cond(user, dt),
		"check_doctype": as_user(user, lambda: P.check_doctype_permission(dt)),
	}
	return info


def child_info(user, child, parent):
	e = engine(user, child)
	return {
		"doctype": child,
		"parent": parent,
		"has": {
			pt: P.has_permission(child, pt, user=user, parent_doctype=parent, print_logs=False) for pt in RIGHTS
		},
		"logs": as_user(user, lambda: P.has_permission(child, "read", parent_doctype=parent))["messages"],
		"ptype": e.get_permission_type(child, parent),
		"permitted": safe(lambda: get_permitted_fields(child, parent, user=user, ignore_virtual=True)),
		"filterable": safe(lambda: sorted(e._get_filterable_fields(child, parent, None))),
		"masked": as_user(user, lambda: [df.fieldname for df in frappe.get_meta(child).get_masked_fields(parent)])[
			"value"
		],
		"permlevel": {
			pt: frappe.get_meta(child).get_permlevel_access(pt, parent, user=user) for pt in ("read", "mask")
		},
	}


def doc_info(user, dt, name):
	def docperms():
		doc = frappe.get_lazy_doc(dt, name)
		return copy.deepcopy(dict(P.get_doc_permissions(doc, user=user, ptype="read")))

	def check():
		frappe.get_lazy_doc(dt, name).check_permission("read")
		return True

	return {
		"doctype": dt,
		"name": name,
		"has": {
			pt: safe(lambda pt=pt: P.has_permission(dt, pt, doc=name, user=user, print_logs=False))
			for pt in DOC_PTYPES
		},
		"docperms": as_user(user, docperms),
		"logs_read": as_user(user, lambda: P.has_permission(dt, "read", doc=name)),
		"logs_write": as_user(user, lambda: P.has_permission(dt, "write", doc=name)),
		"check": as_user(user, check),
		"throw": as_user(user, lambda: frappe.has_permission(dt, "write", doc=name, throw=True)),
	}


def rows(user):
	out = {}
	for dt, filters in ROW_FILTERS.items():
		r = as_user(
			user,
			lambda dt=dt, filters=filters: frappe.get_list(
				dt, filters=filters, pluck="name", limit_page_length=0, order_by="name asc"
			),
		)
		out[dt] = r["value"] if r["err"] is None else r["err"]
	return out


def extra_conds(user):
	out = []
	for dt, alias, ref, ign in [
		("KT Simple", None, "KT Parent", False),
		("KT Simple", None, None, True),
		("KT Simple", "tab_KT Simple_1", None, False),
		("User", "tab_User_1", None, False),
		("KT Tree", "tab_KT Tree_1", None, False),
		("KT Owned", "tab_KT Owned_1", None, False),
	]:
		out.append(
			{
				"doctype": dt,
				"alias": alias,
				"reference_doctype": ref,
				"ignore_user_permissions": ign,
				**cond(user, dt, alias, ref, ign),
			}
		)
	return out


BOOT_LISTS = [
	"can_select",
	"can_create",
	"can_write",
	"can_read",
	"can_submit",
	"can_cancel",
	"can_delete",
	"can_get_report",
	"allow_modules",
	"all_read",
	"can_search",
	"in_create",
	"can_export",
	"can_import",
	"can_print",
	"can_email",
	"permitted_modules",
]


def boot_lists(user):
	from frappe.utils.user import UserPermissions

	def run():
		up = UserPermissions(user)
		up.build_permissions()
		return {k: sorted(set(getattr(up, k))) for k in BOOT_LISTS}

	return as_user(user, run)["value"]


FIELDLEVEL_DOCS = [
	("KT Types", "ktt-001"),
	("KT Types", "ktt-002"),
	("KT Types", "ktt-011"),
	("KT Simple", "kt-m2-001"),
	("KT Parent", "KTP-00001"),
	("KT Public", "ktpub-1"),
]


def fieldlevel(user):
	"""`Document.apply_fieldlevel_read_permissions()` as the session user (without a permission check of the
	document)."""

	def one(dt, name):
		def run():
			doc = frappe.get_doc(dt, name)
			doc.apply_fieldlevel_read_permissions()
			meta = frappe.get_meta(dt)
			present = [df.fieldname for df in meta.fields if df.fieldname in doc.__dict__]
			masked = sorted(getattr(doc.flags, "masked_fieldnames", None) or [])
			children = {}
			for tf in meta.get_table_fields(include_computed=True):
				cmeta = frappe.get_meta(tf.options)
				children[tf.fieldname] = [
					[df.fieldname for df in cmeta.fields if df.fieldname in row.__dict__]
					for row in doc.get(tf.fieldname) or []
				]
			return {
				"present": present,
				"masked": masked,
				"masked_values": {f: doc.get(f) for f in masked},
				"children": children,
			}

		return as_user(user, run)

	return [{"doctype": dt, "name": n, **one(dt, n)} for dt, n in FIELDLEVEL_DOCS]


def user_defaults(user):
	out = {}
	for key in ("KT Simple", "kt_simple", "KT Tree", "Company", "company", "time_zone", "x:KT Simple"):
		r = as_user(user, lambda key=key: frappe.defaults.get_user_default(key, user))
		out[key] = r["value"] if r["err"] is None else r["err"]
	return out


for user in USERS:
	reset_local()
	frappe.local.role_permissions = {}
	data = {
		"user": user,
		"roles": P.get_roles(user),
		"user_permissions": json.loads(json.dumps(get_user_permissions(user), default=str)),
		"doctypes": {dt: doctype_info(user, dt) for dt in DOCTYPES},
		"child": [child_info(user, c, p) for c, p in CHILD],
		"docs": [doc_info(user, dt, n) for dt, n in docs_list()],
		"conds_extra": extra_conds(user),
		"rows": rows(user),
		"user_default": user_defaults(user),
		"boot": boot_lists(user),
		"fieldlevel": fieldlevel(user),
	}
	print("@@PERM@@" + json.dumps(data, default=str, sort_keys=False))

frappe.db.rollback()
