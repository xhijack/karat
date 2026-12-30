# Generator of the fixture `model_constants.oracle.json`: the constants of `frappe.model` and its relatives from the
# oracle (FR-META-2, docs/m2/meta.md 1.1, 7.6). Read only: it only imports modules and touches neither the DB nor
# Redis.
#
# Run it from the repo root:
#
#   docker compose -p karat-oracle cp crates/karat-core/tests/data/gen_model_constants.py \
#     backend:/tmp/gen_model_constants.py
#   printf 'exec(open("/tmp/gen_model_constants.py").read(), {})\n' | docker compose -p karat-oracle exec -T \
#     backend bash -lc 'cd /home/frappe/frappe-bench && bench --site oracle.localhost console 2>&1'
#
# then copy the content of the line `@@MODEL@@<json>` to crates/karat-core/tests/data/model_constants.oracle.json and
# delete /tmp/gen_model_constants.py in the container.
#
# Python sets (`set`/`frozenset`) are exported sorted (`sorted`) with a key that starts with `set:`; the Rust test
# compares them as sets. Tuples/lists are exported in source order.
import json

import frappe
import frappe.model as model
from frappe.database import query as db_query
from frappe.model import document
from frappe.model import meta as model_meta


def as_set(v):
	return sorted(v)


out = {
	"data_fieldtypes": list(model.data_fieldtypes),
	"set:float_like_fields": as_set(model.float_like_fields),
	"set:datetime_fields": as_set(model.datetime_fields),
	"attachment_fieldtypes": list(model.attachment_fieldtypes),
	"no_value_fields": list(model.no_value_fields),
	"display_fieldtypes": list(model.display_fieldtypes),
	"numeric_fieldtypes": list(model.numeric_fieldtypes),
	"data_field_options": list(model.data_field_options),
	"default_fields": list(model.default_fields),
	"child_table_fields": list(model.child_table_fields),
	"optional_fields": list(model.optional_fields),
	"table_fields": list(model.table_fields),
	"core_doctypes_list": list(model.core_doctypes_list),
	"log_types": list(model.log_types),
	"std_fields": [dict(d) for d in model.std_fields],
	"DEFAULT_FIELD_LABELS": {k: str(v) for k, v in model_meta.DEFAULT_FIELD_LABELS.items()},
	"meta_default_fields": list(model_meta.Meta.default_fields),
	"set:special_doctypes": as_set(model_meta.Meta.special_doctypes),
	"DOCTYPE_TABLE_FIELDS": [[d.fieldname, d.options] for d in document.DOCTYPE_TABLE_FIELDS],
	"set:DOCTYPES_FOR_DOCTYPE": as_set(document.DOCTYPES_FOR_DOCTYPE),
	"set:RESERVED_KEYWORDS": as_set(document.RESERVED_KEYWORDS),
	"set:query_CORE_DOCTYPES": as_set(db_query.CORE_DOCTYPES),
}
print("@@MODEL@@" + json.dumps(out, sort_keys=True))
