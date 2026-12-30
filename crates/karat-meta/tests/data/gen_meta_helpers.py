# Generator of the fixture `meta_helpers.oracle.json`: output of the helpers of `frappe.model.meta.Meta` for reference
# DocTypes (FR-META-1/2, docs/m2/meta.md 2.3 and 7.6). `tests/meta_helpers_oracle.rs` compares it with the pure helpers
# of `karat_core::DocMeta` on the meta that Karat loads from the test DB (the same snapshot).
#
# No writes: `frappe.client_cache.set_value`, `frappe.cache.set_value`, and `frappe.cache.hset` are made no-ops before
# the meta is loaded (the meta cache, `db_tables`, `table_columns::`, `roles` are not written to the oracle's Redis),
# and then the transaction is rolled back. Only SELECT statements are run.
#
# Run it from the repo root:
#
#   docker compose -p karat-oracle cp crates/karat-meta/tests/data/gen_meta_helpers.py backend:/tmp/gen_meta_helpers.py
#   printf 'exec(open("/tmp/gen_meta_helpers.py").read(), {})\n' | docker compose -p karat-oracle exec -T \
#     backend bash -lc 'cd /home/frappe/frappe-bench && bench --site oracle.localhost console 2>&1'
#   docker compose -p karat-oracle exec -T -u root backend rm -f /tmp/gen_meta_helpers.py
#
# then combine the lines `@@META@@<json>` into crates/karat-meta/tests/data/meta_helpers.oracle.json
# (`{"roles": ..., "doctypes": [...]}`, see the collecting script in the test section of docs/m2/interfaces.md).
import json

import frappe
from frappe.model import meta as model_meta

frappe.client_cache.set_value = lambda *a, **k: None
frappe.cache.set_value = lambda *a, **k: None
frappe.cache.hset = lambda *a, **k: None

DOCTYPES = [
	"User",
	"Role",
	"Has Role",
	"DocType",
	"DocField",
	"DocPerm",
	"DocType Action",
	"DocType Link",
	"DocType State",
	"Custom Field",
	"Property Setter",
	"File",
	"Version",
	"KT Simple",
	"KT Parent",
	"KT Child",
	"KT Single",
	"KT Submittable",
	"KT Series",
	"KT Types",
	"KT Types Tag",
	"KT Tree",
	"KT Owned",
	"KT Public",
	# Fixture v3 (docs/m3/plan.md M3-D16).
	"KT Validate",
	"KT Validate Row",
	"KT Validate Tag",
	"KT Titled",
	"KT Disable",
	"KT Ref Doc",
	"KT Ref Doc Item",
	"KT AutoInc",
	"KT UUID",
	"KT Format",
	"KT Rule",
	"System Settings",
	"RQ Job",
	"Recorder Query",
	"Module Def",
	"Error Log",
	"ToDo",
	"Note",
	"Contact",
	"Communication",
	"Kanban Board",
	"Country",
]
USERS = ["Administrator", "user_limited@example.com", "user_perm@example.com", "Guest"]
PTYPES = ["read", "select", "write", "mask", "create"]
DEFAULT_DF_NAMES = [
	"doctype",
	"name",
	"owner",
	"creation",
	"modified",
	"modified_by",
	"docstatus",
	"idx",
	"parent",
	"parentfield",
	"parenttype",
	"_user_tags",
	"title",
]


def names(rows):
	return [d.fieldname for d in rows]


roles = {u: frappe.get_roles(u) for u in USERS}
print("@@ROLES@@" + json.dumps(roles))

for dt in DOCTYPES:
	m = frappe.get_meta(dt)
	parent = model_meta.get_parent_dt(dt) or None
	parents = [None] + ([parent] if parent else [])
	field_names = [d.fieldname for d in m.fields]
	label_names = field_names + list(model_meta.DEFAULT_FIELD_LABELS) + ["zzz", "parent"]
	permlevel_access = {}
	for u in USERS:
		for p in PTYPES:
			for pt in parents:
				key = f"{u}|{p}|{pt or ''}"
				permlevel_access[key] = m.get_permlevel_access(p, pt, user=u)
	out = {
		"doctype": dt,
		"name": m.name,
		"parent_dt": parent,
		"field_names": field_names,
		"valid_columns": m.get_valid_columns(),
		"valid_fields": m.get_valid_fields(),
		"table_fields": names(m.get_table_fields()),
		"table_fields_computed": names(m.get_table_fields(include_computed=True)),
		"link_fields": names(m.get_link_fields()),
		"dynamic_link_fields": names(m.get_dynamic_link_fields()),
		"data_fields": names(m.get_data_fields()),
		"phone_fields": names(m.get_phone_fields()),
		"select_fields": names(m.get_select_fields()),
		"image_fields": names(m.get_image_fields()),
		"code_fields": names(m.get_code_fields()),
		"custom_fields": names(m.get_custom_fields()),
		"search_fields": m.get_search_fields(),
		"select_fieldnames": m.get_select_fieldnames(),
		"select_fieldnames_no_virtual": m.get_select_fieldnames(with_virtual_fields=False),
		"title_field": m.get_title_field(),
		"list_fields": m.get_list_fields(),
		"global_search_fields": [[d.fieldname, d.fieldtype, d.get("label")] for d in m.get_global_search_fields()],
		"high_permlevel_fields": names(m.get_high_permlevel_fields()),
		"fieldnames_with_value": m.get_fieldnames_with_value(),
		"fieldnames_with_value_virtual": m.get_fieldnames_with_value(with_virtual_fields=True),
		"set_only_once_fields": names(m.get_set_only_once_fields()),
		"fields_to_fetch": names(m.get_fields_to_fetch()),
		"fields_to_fetch_by_link": {k: names(v) for k, v in m._fields_to_fetch_by_link.items()},
		"labels": {f: m.get_label(f) for f in label_names},
		"naming_series_options": m.get_naming_series_options(),
		"is_nested_set": m.is_nested_set(),
		"permissions": [p.name for p in m.get_permissions()],
		"permissions_parent": [p.name for p in m.get_permissions(parent)] if parent else None,
		"permlevel_access": permlevel_access,
		"default_df": {f: model_meta.get_default_df(f) for f in DEFAULT_DF_NAMES},
	}
	print("@@META@@" + json.dumps(out, default=str))

frappe.db.rollback()
