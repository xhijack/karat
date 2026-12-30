//! DB tests of deleting and the back link check (M3 S12, the delete part of FR-DOC-1, FR-DOC-11; docs/m3/delete.md
//! 2.2-2.13, 6.7).
//!
//! `golden_oracle` runs the same 20 cases as the oracle recording in [`GOLDEN`] and compares the results: `exc_type`
//! and `str(e)`, `message_log` (after `clean_html`, without `__frappe_exc_id`), the `tabDeleted Document` rows
//! (including `data` = `frappe.as_json(doc.as_dict())`) and the `tabComment` `Deleted` feed (without `name`,
//! `creation`, `modified`), and the remaining rows. Hash names created by a case are replaced by `<S>`/`<R>`, the URL
//! host by `<HOST>`.
//!
//! The recording was made in `bench --site oracle.localhost console` (frappe v16.63.1), every case rolled back
//! (`frappe.db.rollback()`), with a script equivalent to the `case_*` functions below:
//! `frappe.delete_doc(dt, name, ignore_missing=False)`, `frappe.get_doc({...}).insert()`, `doc.submit()`,
//! `frappe.get_doc(dt, n).cancel()`, `frappe.set_user(u)`; before every case `frappe.local.message_log`,
//! `frappe.local.dynamic_link_map`, and `frappe.flags.link_fields` were cleared (equivalent to a new request). The case
//! `single_ok` uses `force=True` because the live oracle contains `e2e-` KT Types with a Dynamic Link to KT Single (not
//! seeded). The seed that is used is identical on the live oracle and in the snapshot (the same `modified` at recording
//! time, 9 Dec 2026).
//!
//! Other tests (without a recording): the `FOR UPDATE NOWAIT` lock from a second connection, series revert, attachments
//! D-4 before any effect, the job `delete_dynamic_links` through the queue after commit (M5-D9 a; Inline test queue),
//! and `delete_bulk` (commit per item).
//!
//! Needs a private DB with the snapshot (`scripts/karat-env.sh`), not `karat_dev`:
//!
//! ```sh
//! KARAT_TEST_SITES=$PWD/var/sites-karat_m3sNN cargo test -p karat-doc --test delete_db
//! ```
//!
//! All golden cases are rolled back. The job and `delete_bulk` tests commit the tests' own `e2e-s12-` documents and
//! then delete them again.

#![allow(clippy::unwrap_used, clippy::expect_used)]

use karat_core::after_commit::AfterCommit;
use karat_core::{Ctx, ExcType, FrappeResult, RequestHead, SystemClock, Value};
use karat_doc::delete::{self, DeleteOpts, Deleted, delete_doc};
use karat_doc::{DocState, lifecycle};
use serde_json::{Map, Value as Json, json};
use std::path::PathBuf;
use std::sync::Arc;

/// Oracle recording, one case per line (JSON, sorted keys).
const GOLDEN: &str = r###"
{"case": "simple_ok", "deleted": [{"_assign": null, "_comments": null, "_liked_by": null, "_user_tags": null, "data": "{\n \"amount\": -0.5,\n \"creation\": \"2026-12-01 01:00:30.000030\",\n \"docstatus\": 0,\n \"doctype\": \"KT Simple\",\n \"idx\": 0,\n \"modified\": \"2026-12-01 01:00:30.000030\",\n \"modified_by\": \"Administrator\",\n \"name\": \"kt-m2-030\",\n \"notes\": \"<p>Catatan <b>tebal</b> &amp; <i>miring</i></p>\",\n \"owner\": \"Administrator\",\n \"posting_date\": \"2025-01-01\",\n \"qty\": 1,\n \"rate\": 99.99,\n \"secret_note\": \"rahasia-030\",\n \"status\": \"Open\",\n \"title\": \"Eta\",\n \"user\": \"Guest\"\n}", "deleted_doctype": "KT Simple", "deleted_name": "kt-m2-030", "docstatus": 0, "idx": 0, "modified_by": "Administrator", "new_name": null, "owner": "Administrator", "restored": 0}], "feed": [{"_assign": null, "_comments": null, "_liked_by": null, "_user_tags": null, "comment_by": null, "comment_email": "Administrator", "comment_type": "Deleted", "content": null, "docstatus": 0, "idx": 0, "ip_address": null, "modified_by": "Administrator", "owner": "Administrator", "published": 0, "reference_doctype": "KT Simple", "reference_name": null, "reference_owner": null, "seen": 0, "subject": "KT Simple kt-m2-030"}], "left": 0, "messages": [], "ok": true}
{"auth": 0, "case": "types_ok", "deleted": [{"_assign": null, "_comments": null, "_liked_by": null, "_user_tags": null, "data": "{\n \"amount\": 0.0,\n \"attach\": null,\n \"attach_image\": null,\n \"autocomplete\": null,\n \"barcode\": null,\n \"body\": null,\n \"code\": null,\n \"color\": null,\n \"count\": 0,\n \"creation\": \"2026-12-01 02:00:01.000001\",\n \"docstatus\": 0,\n \"doctype\": \"KT Types\",\n \"duration\": null,\n \"email\": null,\n \"end_dt\": null,\n \"flag\": 0,\n \"geolocation\": null,\n \"hidden_amount\": 0.0,\n \"html_editor\": null,\n \"icon\": null,\n \"idx\": 0,\n \"json_data\": null,\n \"kind\": null,\n \"markdown\": null,\n \"masked_note\": null,\n \"modified\": \"2026-12-01 02:00:01.000001\",\n \"modified_by\": \"Administrator\",\n \"name\": \"ktt-001\",\n \"owner\": \"Administrator\",\n \"password\": \"*********\",\n \"pct\": 0.0,\n \"phone\": null,\n \"posting_date\": null,\n \"posting_dt\": \"2024-02-29 00:00:00\",\n \"rating\": null,\n \"ratio\": 0.0,\n \"read_only_text\": null,\n \"ref_doctype\": null,\n \"ref_name\": null,\n \"ref_simple\": null,\n \"signature\": null,\n \"start_time\": null,\n \"summary\": null,\n \"tags\": [],\n \"text\": null,\n \"text_editor\": null,\n \"title\": \"Types 001\",\n \"tree_node\": null\n}", "deleted_doctype": "KT Types", "deleted_name": "ktt-001", "docstatus": 0, "idx": 0, "modified_by": "Administrator", "new_name": null, "owner": "Administrator", "restored": 0}], "feed": [{"_assign": null, "_comments": null, "_liked_by": null, "_user_tags": null, "comment_by": null, "comment_email": "Administrator", "comment_type": "Deleted", "content": null, "docstatus": 0, "idx": 0, "ip_address": null, "modified_by": "Administrator", "owner": "Administrator", "published": 0, "reference_doctype": "KT Types", "reference_name": null, "reference_owner": null, "seen": 0, "subject": "KT Types ktt-001"}], "messages": [], "ok": true, "tags": 0}
{"case": "types_tags_ok", "deleted": [{"_assign": null, "_comments": null, "_liked_by": null, "_user_tags": null, "data": "{\n \"amount\": 1234567.123456789,\n \"attach\": null,\n \"attach_image\": null,\n \"autocomplete\": \"Nilai bebas\",\n \"barcode\": null,\n \"body\": \"panjang panjang panjang panjang panjang panjang panjang panjang panjang panjang panjang panjang panjang panjang panjang panjang panjang panjang panjang panjang panjang panjang panjang panjang panjang panjang panjang panjang panjang panjang panjang panjang panjang panjang panjang panjang panjang panjang panjang panjang panjang panjang panjang panjang panjang panjang panjang panjang panjang panjang panjang panjang panjang panjang panjang panjang panjang panjang panjang panjang panjang panjang panjang panjang panjang panjang panjang panjang panjang panjang panjang panjang panjang panjang panjang panjang panjang panjang panjang panjang panjang panjang panjang panjang panjang panjang panjang panjang panjang panjang panjang panjang panjang panjang panjang panjang panjang panjang panjang panjang panjang panjang panjang panjang panjang panjang panjang panjang panjang panjang panjang panjang panjang panjang panjang panjang panjang panjang panjang panjang panjang panjang panjang panjang panjang panjang panjang panjang panjang panjang panjang panjang panjang panjang panjang panjang panjang panjang panjang panjang panjang panjang panjang panjang panjang panjang panjang panjang panjang panjang panjang panjang panjang panjang panjang panjang panjang panjang panjang panjang panjang panjang panjang panjang panjang panjang panjang panjang panjang panjang panjang panjang panjang panjang panjang panjang panjang panjang panjang panjang panjang panjang panjang panjang panjang panjang panjang panjang panjang panjang panjang panjang panjang panjang panjang panjang panjang panjang panjang panjang \",\n \"code\": \"def f(x):\\n    return x * 2\\n\",\n \"color\": \"#00FF00\",\n \"count\": 2147483647,\n \"creation\": \"2026-12-01 02:00:05.000005\",\n \"docstatus\": 0,\n \"doctype\": \"KT Types\",\n \"duration\": 90061.0,\n \"email\": \"user_limited@example.com\",\n \"end_dt\": \"2026-12-31 23:59:59\",\n \"flag\": 0,\n \"geolocation\": null,\n \"hidden_amount\": 500.25,\n \"html_editor\": null,\n \"icon\": null,\n \"idx\": 0,\n \"json_data\": \"[]\",\n \"kind\": \"Gamma\",\n \"markdown\": null,\n \"masked_note\": \"catatan rahasia\",\n \"modified\": \"2026-12-01 02:00:05.000005\",\n \"modified_by\": \"Administrator\",\n \"name\": \"ktt-005\",\n \"owner\": \"Administrator\",\n \"password\": null,\n \"pct\": 33.333333333,\n \"phone\": \"+62 21 2992 4000\",\n \"posting_date\": \"2025-01-01\",\n \"posting_dt\": \"2099-12-31 23:59:59\",\n \"rating\": 0.6,\n \"ratio\": 3.0,\n \"read_only_text\": null,\n \"ref_doctype\": \"DocType\",\n \"ref_name\": \"KT Simple\",\n \"ref_simple\": \"kt-m2-001\",\n \"signature\": null,\n \"start_time\": \"8:00:0.5\",\n \"summary\": \"\",\n \"tags\": [\n  {\n   \"creation\": \"2026-12-01 02:00:05.000005\",\n   \"docstatus\": 0,\n   \"doctype\": \"KT Types Tag\",\n   \"idx\": 1,\n   \"modified\": \"2026-12-01 02:00:05.000005\",\n   \"modified_by\": \"Administrator\",\n   \"name\": \"t678tbfi95\",\n   \"owner\": \"Administrator\",\n   \"parent\": \"ktt-005\",\n   \"parentfield\": \"tags\",\n   \"parenttype\": \"KT Types\",\n   \"simple\": \"kt-simple-seed-1\"\n  },\n  {\n   \"creation\": \"2026-12-01 02:00:05.000005\",\n   \"docstatus\": 0,\n   \"doctype\": \"KT Types Tag\",\n   \"idx\": 2,\n   \"modified\": \"2026-12-01 02:00:05.000005\",\n   \"modified_by\": \"Administrator\",\n   \"name\": \"t67omsd896\",\n   \"owner\": \"Administrator\",\n   \"parent\": \"ktt-005\",\n   \"parentfield\": \"tags\",\n   \"parenttype\": \"KT Types\",\n   \"simple\": \"kt-simple-seed-3\"\n  },\n  {\n   \"creation\": \"2026-12-01 02:00:05.000005\",\n   \"docstatus\": 0,\n   \"doctype\": \"KT Types Tag\",\n   \"idx\": 3,\n   \"modified\": \"2026-12-01 02:00:05.000005\",\n   \"modified_by\": \"Administrator\",\n   \"name\": \"t67vqg04sk\",\n   \"owner\": \"Administrator\",\n   \"parent\": \"ktt-005\",\n   \"parentfield\": \"tags\",\n   \"parenttype\": \"KT Types\",\n   \"simple\": \"kt-m2-004\"\n  }\n ],\n \"text\": null,\n \"text_editor\": null,\n \"title\": \"Types 005\",\n \"tree_node\": \"tree-b-2\"\n}", "deleted_doctype": "KT Types", "deleted_name": "ktt-005", "docstatus": 0, "idx": 0, "modified_by": "Administrator", "new_name": null, "owner": "Administrator", "restored": 0}], "feed": [{"_assign": null, "_comments": null, "_liked_by": null, "_user_tags": null, "comment_by": null, "comment_email": "Administrator", "comment_type": "Deleted", "content": null, "docstatus": 0, "idx": 0, "ip_address": null, "modified_by": "Administrator", "owner": "Administrator", "published": 0, "reference_doctype": "KT Types", "reference_name": null, "reference_owner": null, "seen": 0, "subject": "KT Types ktt-005"}], "messages": [], "ok": true, "tags": 0}
{"case": "parent_ok", "children": 0, "deleted": [{"_assign": null, "_comments": null, "_liked_by": null, "_user_tags": null, "data": "{\n \"creation\": \"2026-12-01 03:00:09.000009\",\n \"docstatus\": 0,\n \"doctype\": \"KT Parent\",\n \"idx\": 0,\n \"items\": [\n  {\n   \"amount\": 0.0,\n   \"creation\": \"2026-12-01 03:00:09.000009\",\n   \"docstatus\": 0,\n   \"doctype\": \"KT Child\",\n   \"idx\": 1,\n   \"item\": \"item-09-1\",\n   \"modified\": \"2026-12-01 03:00:09.000009\",\n   \"modified_by\": \"Administrator\",\n   \"name\": \"t6d138qsgk\",\n   \"owner\": \"Administrator\",\n   \"parent\": \"KTP-00009\",\n   \"parentfield\": \"items\",\n   \"parenttype\": \"KT Parent\",\n   \"qty\": 1e-09,\n   \"rate\": 0.0\n  },\n  {\n   \"amount\": -5.0,\n   \"creation\": \"2026-12-01 03:00:09.000009\",\n   \"docstatus\": 0,\n   \"doctype\": \"KT Child\",\n   \"idx\": 2,\n   \"item\": \"item-09-2\",\n   \"modified\": \"2026-12-01 03:00:09.000009\",\n   \"modified_by\": \"Administrator\",\n   \"name\": \"t6d5crj5gp\",\n   \"owner\": \"Administrator\",\n   \"parent\": \"KTP-00009\",\n   \"parentfield\": \"items\",\n   \"parenttype\": \"KT Parent\",\n   \"qty\": -2.0,\n   \"rate\": 2.5\n  },\n  {\n   \"amount\": -3.0,\n   \"creation\": \"2026-12-01 03:00:09.000009\",\n   \"docstatus\": 0,\n   \"doctype\": \"KT Child\",\n   \"idx\": 3,\n   \"item\": \"item-09-3\",\n   \"modified\": \"2026-12-01 03:00:09.000009\",\n   \"modified_by\": \"Administrator\",\n   \"name\": \"t6d9ejnr9g\",\n   \"owner\": \"Administrator\",\n   \"parent\": \"KTP-00009\",\n   \"parentfield\": \"items\",\n   \"parenttype\": \"KT Parent\",\n   \"qty\": 3.0,\n   \"rate\": -1.0\n  }\n ],\n \"modified\": \"2026-12-01 03:00:09.000009\",\n \"modified_by\": \"Administrator\",\n \"name\": \"KTP-00009\",\n \"owner\": \"Administrator\",\n \"simple\": null,\n \"title\": \"KT Parent 09\",\n \"total\": -8.0\n}", "deleted_doctype": "KT Parent", "deleted_name": "KTP-00009", "docstatus": 0, "idx": 0, "modified_by": "Administrator", "new_name": null, "owner": "Administrator", "restored": 0}], "feed": [{"_assign": null, "_comments": null, "_liked_by": null, "_user_tags": null, "comment_by": null, "comment_email": "Administrator", "comment_type": "Deleted", "content": null, "docstatus": 0, "idx": 0, "ip_address": null, "modified_by": "Administrator", "owner": "Administrator", "published": 0, "reference_doctype": "KT Parent", "reference_name": null, "reference_owner": null, "seen": 0, "subject": "KT Parent KTP-00009"}], "messages": [], "ok": true}
{"case": "single_ok", "deleted": [{"_assign": null, "_comments": null, "_liked_by": null, "_user_tags": null, "data": "{\n \"company_name\": \"PT Karat Fixture\",\n \"creation\": null,\n \"docstatus\": 0,\n \"doctype\": \"KT Single\",\n \"enabled\": 1,\n \"idx\": \"0\",\n \"max_items\": 25,\n \"modified\": \"2026-12-01 05:00:30.000030\",\n \"modified_by\": \"Administrator\",\n \"name\": \"KT Single\",\n \"owner\": \"Administrator\",\n \"rate\": 1234.5,\n \"start_date\": \"2026-01-01\"\n}", "deleted_doctype": "KT Single", "deleted_name": "KT Single", "docstatus": 0, "idx": 0, "modified_by": "Administrator", "new_name": null, "owner": "Administrator", "restored": 0}], "feed": [{"_assign": null, "_comments": null, "_liked_by": null, "_user_tags": null, "comment_by": null, "comment_email": "Administrator", "comment_type": "Deleted", "content": null, "docstatus": 0, "idx": 0, "ip_address": null, "modified_by": "Administrator", "owner": "Administrator", "published": 0, "reference_doctype": "KT Single", "reference_name": null, "reference_owner": null, "seen": 0, "subject": "KT Single KT Single"}], "messages": [], "ok": true, "singles": 0}
{"case": "submitted", "exc": "ValidationError", "messages": [{"as_table": false, "indicator": "red", "message": "KT Submittable KTS-00004: Submitted Record cannot be deleted. You must <a href=\"https://docs.frappe.io/erpnext/user/manual/en/delete-submitted-document\" rel=\"noopener noreferrer\"> Cancel </a> it first.", "raise_exception": 1, "title": "Message"}], "msg": "KT Submittable KTS-00004: Submitted Record cannot be deleted. You must <a href='https://docs.frappe.io/erpnext/user/manual/en/delete-submitted-document' target='_blank'> Cancel </a> it first."}
{"case": "missing", "exc": "DoesNotExistError", "ignored": false, "messages": [], "msg": ""}
{"case": "missing_doctype", "exc": "DoesNotExistError", "messages": [{"as_table": false, "indicator": "red", "message": "DocType KT Tidak Ada not found", "raise_exception": 1, "title": "Message"}], "msg": "DocType KT Tidak Ada not found"}
{"case": "cancelled_amended_linked", "exc": "LinkExistsError", "messages": [{"as_table": false, "indicator": "red", "message": "Cannot delete or cancel because KT Submittable <a href=\"<HOST>/desk/kt-submittable/KTS-00007\" rel=\"noopener noreferrer\">KTS-00007</a> is linked with KT Submittable <a href=\"<HOST>/desk/kt-submittable/KTS-00007-1\" rel=\"noopener noreferrer\">KTS-00007-1</a> ", "raise_exception": 1, "title": "Message"}], "msg": "Cannot delete or cancel because KT Submittable <a href=\"<HOST>/desk/kt-submittable/KTS-00007\">KTS-00007</a> is linked with KT Submittable <a href=\"<HOST>/desk/kt-submittable/KTS-00007-1\">KTS-00007-1</a> "}
{"case": "link_static", "exc": "LinkExistsError", "messages": [{"as_table": false, "indicator": "red", "message": "Cannot delete or cancel because KT Simple <a href=\"<HOST>/desk/kt-simple/<S>\" rel=\"noopener noreferrer\"><S></a> is linked with KT Types <a href=\"<HOST>/desk/kt-types/e2e-s12-golden-t1\" rel=\"noopener noreferrer\">e2e-s12-golden-t1</a> ", "raise_exception": 1, "title": "Message"}], "msg": "Cannot delete or cancel because KT Simple <a href=\"<HOST>/desk/kt-simple/<S>\"><S></a> is linked with KT Types <a href=\"<HOST>/desk/kt-types/e2e-s12-golden-t1\">e2e-s12-golden-t1</a> "}
{"case": "link_static_child", "exc": "LinkExistsError", "messages": [{"as_table": false, "indicator": "red", "message": "Cannot delete or cancel because KT Simple <a href=\"<HOST>/desk/kt-simple/<S>\" rel=\"noopener noreferrer\"><S></a> is linked with KT Types <a href=\"<HOST>/desk/kt-types/e2e-s12-golden-t2\" rel=\"noopener noreferrer\">e2e-s12-golden-t2</a> ", "raise_exception": 1, "title": "Message"}], "msg": "Cannot delete or cancel because KT Simple <a href=\"<HOST>/desk/kt-simple/<S>\"><S></a> is linked with KT Types <a href=\"<HOST>/desk/kt-types/e2e-s12-golden-t2\">e2e-s12-golden-t2</a> "}
{"case": "link_dynamic", "exc": "LinkExistsError", "messages": [{"as_table": false, "indicator": "red", "message": "Cannot delete or cancel because KT Simple <a href=\"<HOST>/desk/kt-simple/<S>\" rel=\"noopener noreferrer\"><S></a> is linked with KT Types <a href=\"<HOST>/desk/kt-types/e2e-s12-golden-t3\" rel=\"noopener noreferrer\">e2e-s12-golden-t3</a> ", "raise_exception": 1, "title": "Message"}], "msg": "Cannot delete or cancel because KT Simple <a href=\"<HOST>/desk/kt-simple/<S>\"><S></a> is linked with KT Types <a href=\"<HOST>/desk/kt-types/e2e-s12-golden-t3\">e2e-s12-golden-t3</a> "}
{"case": "link_disable", "exc": "LinkExistsError", "messages": [{"as_table": false, "indicator": "red", "message": "Cannot delete or cancel because KT Disable <a href=\"<HOST>/desk/kt-disable/kt-disable-2\" rel=\"noopener noreferrer\">kt-disable-2</a> is linked with KT Ref Doc <a href=\"<HOST>/desk/kt-ref-doc/<R>\" rel=\"noopener noreferrer\"><R></a> ", "raise_exception": 1, "title": "Message"}, {"as_table": false, "indicator": "red", "message": "You can disable this KT Disable instead of deleting it.", "raise_exception": 1, "title": "Message"}], "msg": "You can disable this KT Disable instead of deleting it."}
{"case": "link_force", "deleted": [{"_assign": null, "_comments": null, "_liked_by": null, "_user_tags": null, "data": "{\n \"amount\": 0.0,\n \"creation\": \"2026-12-09 08:16:01.336087\",\n \"docstatus\": 0,\n \"doctype\": \"KT Simple\",\n \"idx\": 0,\n \"modified\": \"2026-12-09 08:16:01.336087\",\n \"modified_by\": \"Administrator\",\n \"name\": \"<S>\",\n \"notes\": null,\n \"owner\": \"Administrator\",\n \"posting_date\": null,\n \"qty\": 0,\n \"rate\": 0.0,\n \"secret_note\": null,\n \"status\": \"Open\",\n \"title\": \"e2e-s12-golden-s\",\n \"user\": null\n}", "deleted_doctype": "KT Simple", "deleted_name": "<S>", "docstatus": 0, "idx": 0, "modified_by": "Administrator", "new_name": null, "owner": "Administrator", "restored": 0}], "feed": [{"_assign": null, "_comments": null, "_liked_by": null, "_user_tags": null, "comment_by": null, "comment_email": "Administrator", "comment_type": "Deleted", "content": null, "docstatus": 0, "idx": 0, "ip_address": null, "modified_by": "Administrator", "owner": "Administrator", "published": 0, "reference_doctype": "KT Simple", "reference_name": null, "reference_owner": null, "seen": 0, "subject": "KT Simple <S>"}], "messages": [], "ok": true}
{"case": "cancel_linked", "exc": "LinkExistsError", "messages": [{"as_table": false, "indicator": "red", "message": "Cannot delete or cancel because KT Submittable <a href=\"<HOST>/desk/kt-submittable/KTS-00005\" rel=\"noopener noreferrer\">KTS-00005</a> is linked with KT Ref Doc <a href=\"<HOST>/desk/kt-ref-doc/<R>\" rel=\"noopener noreferrer\"><R></a> ", "raise_exception": 1, "title": "Message"}], "msg": "Cannot delete or cancel because KT Submittable <a href=\"<HOST>/desk/kt-submittable/KTS-00005\">KTS-00005</a> is linked with KT Ref Doc <a href=\"<HOST>/desk/kt-ref-doc/<R>\"><R></a> "}
{"case": "cancel_linked_child", "exc": "LinkExistsError", "messages": [{"as_table": false, "indicator": "red", "message": "Cannot delete or cancel because KT Submittable <a href=\"<HOST>/desk/kt-submittable/KTS-00006\" rel=\"noopener noreferrer\">KTS-00006</a> is linked with KT Ref Doc <a href=\"<HOST>/desk/kt-ref-doc/<R>\" rel=\"noopener noreferrer\"><R></a> ", "raise_exception": 1, "title": "Message"}], "msg": "Cannot delete or cancel because KT Submittable <a href=\"<HOST>/desk/kt-submittable/KTS-00006\">KTS-00006</a> is linked with KT Ref Doc <a href=\"<HOST>/desk/kt-ref-doc/<R>\"><R></a> "}
{"case": "cancel_draft_linker", "docstatus": 2, "messages": [], "ok": true}
{"case": "perm_limited", "deleted": [{"_assign": null, "_comments": null, "_liked_by": null, "_user_tags": null, "data": "{\n \"amount\": 2.0,\n \"creation\": \"2026-12-01 01:00:31.000031\",\n \"docstatus\": 0,\n \"doctype\": \"KT Simple\",\n \"idx\": 0,\n \"modified\": \"2026-12-01 01:00:31.000031\",\n \"modified_by\": \"Administrator\",\n \"name\": \"kt-m2-031\",\n \"notes\": \"\",\n \"owner\": \"Administrator\",\n \"posting_date\": \"2099-12-31\",\n \"qty\": 2147483647,\n \"rate\": 1000.5,\n \"secret_note\": null,\n \"status\": \"Closed\",\n \"title\": \"Theta\",\n \"user\": \"user_limited@example.com\"\n}", "deleted_doctype": "KT Simple", "deleted_name": "kt-m2-031", "docstatus": 0, "idx": 0, "modified_by": "user_limited@example.com", "new_name": null, "owner": "user_limited@example.com", "restored": 0}], "feed": [{"_assign": null, "_comments": null, "_liked_by": null, "_user_tags": null, "comment_by": null, "comment_email": "user_limited@example.com", "comment_type": "Deleted", "content": null, "docstatus": 0, "idx": 0, "ip_address": null, "modified_by": "user_limited@example.com", "owner": "user_limited@example.com", "published": 0, "reference_doctype": "KT Simple", "reference_name": null, "reference_owner": null, "seen": 0, "subject": "KT Simple kt-m2-031"}], "messages": [], "ok": true}
{"case": "perm_limited_types", "exc": "PermissionError", "messages": [{"as_table": false, "message": "User <strong>user_limited@example.com</strong> does not have doctype access via role permission for document <strong>KT Types</strong>", "title": "Message"}], "msg": ""}
{"case": "perm_user_perm", "exc": "PermissionError", "messages": [{"as_table": false, "message": "Not allowed for KT Simple: kt-m2-031", "title": "Message"}], "msg": ""}
"###;

async fn ctx() -> Option<Ctx> {
    let sites = std::env::var("KARAT_TEST_SITES").ok()?;
    let sites = karat_db::Sites::new(PathBuf::from(sites));
    let site = sites.get("karat.localhost").await.unwrap();
    let ss = karat_db::singles::get_detached(&site, "System Settings")
        .await
        .unwrap();
    let mut ctx = Ctx::new(
        site,
        RequestHead::for_test("POST", "/api/method/x", &[]),
        Arc::new(SystemClock),
        ss,
    );
    ctx.set_user("Administrator", Some("System User".into()));
    // M5 S10 (M5-D9 a): `delete_doc` enqueues `delete_dynamic_links` through `ctx.enqueue`; the Inline test queue
    // contains the karat-doc jobs (without an installed queue the enqueue fails with a typed error).
    let mut jobs = karat_http::Registry::default();
    karat_doc::delete::register_jobs(&mut jobs);
    karat_jobs::testing::install(&mut ctx, &jobs);
    Some(ctx)
}

fn strict() -> DeleteOpts {
    DeleteOpts {
        ignore_missing: false,
        ..DeleteOpts::default()
    }
}

async fn insert(ctx: &mut Ctx, v: Json) -> FrappeResult<DocState> {
    let Json::Object(m) = v else {
        panic!("not an object")
    };
    let mut st = DocState::from_dict(ctx, m).await?;
    lifecycle::insert(ctx, &mut st).await?;
    Ok(st)
}

async fn loaded(ctx: &mut Ctx, doctype: &str, name: &str) -> FrappeResult<DocState> {
    let l = karat_doc::get_doc(ctx, doctype, name, false)
        .await?
        .expect("the document exists");
    Ok(DocState::from_loaded(l.doc, l.metas))
}

fn name_of(st: &DocState) -> String {
    st.doc.get("name").unwrap().as_str().unwrap().to_owned()
}

/// `select * ... order by idx, name` without `name`/`creation`/`modified`, sorted keys, values like Python `str()`.
async fn rows(ctx: &mut Ctx, table: &str, cond: &str, params: &[Value]) -> Json {
    let sql = format!("SELECT * FROM `{table}` WHERE {cond} ORDER BY `idx`, `name`");
    let out: Vec<Json> = karat_db::sql(&mut ctx.db, &sql, params)
        .await
        .unwrap()
        .into_iter()
        .map(|r| {
            let mut m: Vec<(String, Json)> = r
                .into_iter()
                .filter(|(k, _)| !matches!(k.as_str(), "name" | "creation" | "modified"))
                .map(|(k, v)| (k, v.to_json()))
                .collect();
            m.sort_by(|a, b| a.0.cmp(&b.0));
            Json::Object(m.into_iter().collect())
        })
        .collect();
    Json::Array(out)
}

async fn count(ctx: &mut Ctx, table: &str, cond: &str, params: &[Value]) -> i64 {
    let sql = format!("SELECT COUNT(*) AS `n` FROM `{table}` WHERE {cond}");
    let rows = karat_db::sql(&mut ctx.db, &sql, params).await.unwrap();
    match rows[0].get("n") {
        Some(Value::Int(n)) => *n,
        other => panic!("count {other:?}"),
    }
}

async fn after_delete(ctx: &mut Ctx, res: &mut Map<String, Json>, dt: &str, name: &str) {
    let deleted = rows(
        ctx,
        "tabDeleted Document",
        "`deleted_doctype`=? AND `deleted_name`=?",
        &[Value::from(dt), Value::from(name)],
    )
    .await;
    res.insert("deleted".into(), deleted);
    let feed = rows(
        ctx,
        "tabComment",
        "`comment_type`='Deleted' AND `reference_doctype`=? AND `subject`=?",
        &[Value::from(dt), Value::from(format!("{dt} {name}"))],
    )
    .await;
    res.insert("feed".into(), feed);
}

fn set_count(res: &mut Map<String, Json>, key: &str, n: i64) {
    res.insert(key.into(), Json::from(n));
}

async fn new_simple(
    ctx: &mut Ctx,
    names: &mut Vec<(String, String)>,
    key: &str,
) -> FrappeResult<String> {
    let st = insert(
        ctx,
        json!({"doctype": "KT Simple", "title": "e2e-s12-golden-s"}),
    )
    .await?;
    let name = name_of(&st);
    names.push((key.to_owned(), name.clone()));
    Ok(name)
}

async fn del(ctx: &mut Ctx, dt: &str, name: &str) -> FrappeResult<Deleted> {
    delete_doc(ctx, dt, &Value::from(name), &strict()).await
}

/// One recorded case (`record_delete.py` of the oracle); the Python function name = `case`.
async fn run_case(
    ctx: &mut Ctx,
    case: &str,
    res: &mut Map<String, Json>,
    names: &mut Vec<(String, String)>,
) -> FrappeResult<()> {
    match case {
        "simple_ok" => {
            del(ctx, "KT Simple", "kt-m2-030").await?;
            after_delete(ctx, res, "KT Simple", "kt-m2-030").await;
            let n = count(ctx, "tabKT Simple", "`name`=?", &[Value::from("kt-m2-030")]).await;
            set_count(res, "left", n);
        }
        "types_ok" => {
            del(ctx, "KT Types", "ktt-001").await?;
            after_delete(ctx, res, "KT Types", "ktt-001").await;
            let p = [Value::from("KT Types"), Value::from("ktt-001")];
            let n = count(ctx, "__Auth", "`doctype`=? AND `name`=?", &p).await;
            set_count(res, "auth", n);
            let n = count(ctx, "tabKT Types Tag", "`parent`=?", &p[1..]).await;
            set_count(res, "tags", n);
        }
        "types_tags_ok" => {
            del(ctx, "KT Types", "ktt-005").await?;
            after_delete(ctx, res, "KT Types", "ktt-005").await;
            let n = count(
                ctx,
                "tabKT Types Tag",
                "`parent`=?",
                &[Value::from("ktt-005")],
            )
            .await;
            set_count(res, "tags", n);
        }
        "parent_ok" => {
            del(ctx, "KT Parent", "KTP-00009").await?;
            after_delete(ctx, res, "KT Parent", "KTP-00009").await;
            let n = count(
                ctx,
                "tabKT Child",
                "`parent`=?",
                &[Value::from("KTP-00009")],
            )
            .await;
            set_count(res, "children", n);
        }
        "single_ok" => {
            let opts = DeleteOpts {
                force: true,
                ..strict()
            };
            delete_doc(ctx, "KT Single", &Value::from("KT Single"), &opts).await?;
            after_delete(ctx, res, "KT Single", "KT Single").await;
            let n = count(
                ctx,
                "tabSingles",
                "`doctype`=?",
                &[Value::from("KT Single")],
            )
            .await;
            set_count(res, "singles", n);
        }
        "submitted" => {
            del(ctx, "KT Submittable", "KTS-00004").await?;
        }
        "missing" => {
            let r = delete_doc(
                ctx,
                "KT Simple",
                &Value::from("e2e-s12-tidak-ada"),
                &DeleteOpts::default(),
            )
            .await?;
            res.insert("ignored".into(), Json::Bool(r != Deleted::Missing));
            del(ctx, "KT Simple", "e2e-s12-tidak-ada").await?;
        }
        "missing_doctype" => {
            del(ctx, "KT Tidak Ada", "x").await?;
        }
        "cancelled_amended_linked" => {
            del(ctx, "KT Submittable", "KTS-00007").await?;
        }
        "link_static" => {
            let s = new_simple(ctx, names, "<S>").await?;
            insert(
                ctx,
                json!({"doctype": "KT Types", "name": "e2e-s12-golden-t1", "title": "t1", "ref_simple": s}),
            )
            .await?;
            del(ctx, "KT Simple", &s).await?;
        }
        "link_static_child" => {
            let s = new_simple(ctx, names, "<S>").await?;
            insert(
                ctx,
                json!({"doctype": "KT Types", "name": "e2e-s12-golden-t2", "title": "t2", "tags": [{"simple": s}]}),
            )
            .await?;
            del(ctx, "KT Simple", &s).await?;
        }
        "link_dynamic" => {
            let s = new_simple(ctx, names, "<S>").await?;
            insert(
                ctx,
                json!({"doctype": "KT Types", "name": "e2e-s12-golden-t3", "title": "t3",
                       "ref_doctype": "KT Simple", "ref_name": s}),
            )
            .await?;
            del(ctx, "KT Simple", &s).await?;
        }
        "link_disable" => {
            let r = insert(
                ctx,
                json!({"doctype": "KT Ref Doc", "title": "e2e-s12-golden-r", "ref_disable": "kt-disable-2"}),
            )
            .await?;
            names.push(("<R>".into(), name_of(&r)));
            del(ctx, "KT Disable", "kt-disable-2").await?;
        }
        "link_force" => {
            let s = new_simple(ctx, names, "<S>").await?;
            insert(
                ctx,
                json!({"doctype": "KT Types", "name": "e2e-s12-golden-t4", "title": "t4", "ref_simple": s}),
            )
            .await?;
            let opts = DeleteOpts {
                force: true,
                ..strict()
            };
            delete_doc(ctx, "KT Simple", &Value::from(s.as_str()), &opts).await?;
            after_delete(ctx, res, "KT Simple", &s).await;
        }
        "cancel_linked" | "cancel_linked_child" => {
            let (title, sub) = if case == "cancel_linked" {
                ("e2e-s12-golden-c1", "KTS-00005")
            } else {
                ("e2e-s12-golden-c2", "KTS-00006")
            };
            let doc = if case == "cancel_linked" {
                json!({"doctype": "KT Ref Doc", "title": title, "ref_sub": sub})
            } else {
                json!({"doctype": "KT Ref Doc", "title": title, "items": [{"sub": sub}]})
            };
            let mut r = insert(ctx, doc).await?;
            names.push(("<R>".into(), name_of(&r)));
            lifecycle::submit(ctx, &mut r).await?;
            let mut target = loaded(ctx, "KT Submittable", sub).await?;
            lifecycle::cancel(ctx, &mut target).await?;
        }
        "cancel_draft_linker" => {
            let r = insert(
                ctx,
                json!({"doctype": "KT Ref Doc", "title": "e2e-s12-golden-c3", "ref_sub": "KTS-00006"}),
            )
            .await?;
            names.push(("<R>".into(), name_of(&r)));
            let mut target = loaded(ctx, "KT Submittable", "KTS-00006").await?;
            lifecycle::cancel(ctx, &mut target).await?;
            let rows = karat_db::sql(
                &mut ctx.db,
                "SELECT `docstatus` FROM `tabKT Submittable` WHERE `name`=?",
                &[Value::from("KTS-00006")],
            )
            .await?;
            res.insert(
                "docstatus".into(),
                rows[0].get("docstatus").unwrap().to_json(),
            );
        }
        "perm_limited" => {
            ctx.set_user("user_limited@example.com", Some("System User".into()));
            del(ctx, "KT Simple", "kt-m2-031").await?;
            after_delete(ctx, res, "KT Simple", "kt-m2-031").await;
        }
        "perm_limited_types" => {
            ctx.set_user("user_limited@example.com", Some("System User".into()));
            del(ctx, "KT Types", "ktt-005").await?;
        }
        "perm_user_perm" => {
            ctx.set_user("user_perm@example.com", Some("System User".into()));
            del(ctx, "KT Simple", "kt-m2-031").await?;
        }
        other => panic!("unknown case: {other}"),
    }
    Ok(())
}

/// Result of one case in the shape of the oracle recording.
async fn karat_result(ctx: &mut Ctx, case: &str) -> Json {
    ctx.set_user("Administrator", Some("System User".into()));
    ctx.message_log.clear();
    let mut res = Map::new();
    res.insert("case".into(), Json::String(case.to_owned()));
    let mut names = Vec::new();
    let outcome = run_case(ctx, case, &mut res, &mut names).await;
    let mut messages = std::mem::take(&mut ctx.message_log);
    match outcome {
        Ok(()) => {
            res.insert("ok".into(), Json::Bool(true));
        }
        Err(e) => {
            messages.extend(e.pending_message.as_deref().cloned());
            res.insert("exc".into(), Json::String(e.exc.name().to_owned()));
            res.insert("msg".into(), Json::String(e.message.clone()));
        }
    }
    let messages: Vec<Json> = messages
        .iter()
        .map(|m| {
            let mut j = m.to_json();
            if let Json::Object(o) = &mut j {
                o.remove("__frappe_exc_id");
            }
            j
        })
        .collect();
    res.insert("messages".into(), Json::Array(messages));
    ctx.db.rollback_and_chain().await.unwrap();
    ctx.set_user("Administrator", Some("System User".into()));
    let host = karat_core::urls::get_url(ctx, None);
    let mut text = serde_json::to_string(&Json::Object(res)).unwrap();
    for (key, name) in &names {
        text = text.replace(name.as_str(), key);
    }
    text = text.replace(&host, "<HOST>");
    serde_json::from_str(&text).unwrap()
}

/// The key `data` (JSON string) is parsed so that differences are easy to read; `link_force` creates a new document, so
/// `creation`/ `modified` in `data` are replaced by a marker.
fn normalize(case: &str, mut v: Json) -> Json {
    for key in ["deleted"] {
        if let Some(Json::Array(rows)) = v.get_mut(key) {
            for row in rows {
                if let Some(Json::String(data)) = row.get("data").cloned() {
                    let mut parsed: Json = serde_json::from_str(&data).unwrap();
                    if case == "link_force" {
                        for k in ["creation", "modified"] {
                            parsed[k] = Json::String("<TS>".into());
                        }
                    }
                    row["data_raw_len"] = Json::from(data.len());
                    row["data"] = parsed;
                }
            }
        }
    }
    v
}

/// Golden part: 20 oracle cases, and the `data` of Deleted Document is compared as text (indent 1, `sort_keys`,
/// `ensure_ascii`, float `repr`).
async fn golden_oracle(ctx: &mut Ctx) {
    let mut failed = Vec::new();
    for line in GOLDEN.lines().filter(|l| !l.trim().is_empty()) {
        let want: Json = serde_json::from_str(line).unwrap();
        let case = want["case"].as_str().unwrap().to_owned();
        let got = karat_result(ctx, &case).await;
        if case != "link_force" && got["deleted"][0]["data"] != want["deleted"][0]["data"] {
            failed.push(format!(
                "== {case}: the data text of Deleted Document differs"
            ));
        }
        let (want, got) = (normalize(&case, want), normalize(&case, got));
        if want != got {
            failed.push(format!(
                "== {case}\noracle: {}\nkarat:  {}",
                serde_json::to_string_pretty(&want).unwrap(),
                serde_json::to_string_pretty(&got).unwrap()
            ));
        }
    }
    assert!(
        failed.is_empty(),
        "{} cases differ:\n{}",
        failed.len(),
        failed.join("\n")
    );
}

/// `FOR UPDATE NOWAIT` lock (delete_doc.py 166-176): a row locked by another connection -> `QueryTimeoutError` with
/// the message "This document can not be deleted right now ..." in `message_log`, without effects.
async fn lock_nowait(ctx: &mut Ctx) {
    let mut other = super_ctx().await;
    karat_db::sql(
        &mut other.db,
        "SELECT `name` FROM `tabKT Simple` WHERE `name`=? FOR UPDATE",
        &[Value::from("kt-m2-032")],
    )
    .await
    .unwrap();
    ctx.message_log.clear();
    let e = del(ctx, "KT Simple", "kt-m2-032").await.unwrap_err();
    assert_eq!(e.exc, ExcType::QueryTimeoutError);
    assert_eq!(e.message, delete::LOCKED_MESSAGE);
    let logged: Vec<Json> = ctx.message_log.drain(..).map(|m| m.message).collect();
    assert_eq!(logged, vec![Json::String(delete::LOCKED_MESSAGE.into())]);
    other.db.rollback_and_chain().await.unwrap();
    ctx.db.rollback_and_chain().await.unwrap();
}

async fn series(ctx: &mut Ctx, key: &str) -> i64 {
    let rows = karat_db::sql(
        &mut ctx.db,
        "SELECT `current` FROM `tabSeries` WHERE `name`=?",
        &[Value::from(key)],
    )
    .await
    .unwrap();
    match rows[0].get("current") {
        Some(Value::Int(n)) => *n,
        other => panic!("current {other:?}"),
    }
}

/// `update_naming_series` (delete_doc.py 287-293) through `naming::revert_series_if_last` (delete.md 2.6): only the
/// last number steps the counter back; `format:` and amendment names never do.
async fn series_revert(ctx: &mut Ctx) {
    assert_eq!(series(ctx, "KT-").await, 2);
    del(ctx, "KT Series", "KT-0001").await.unwrap();
    assert_eq!(series(ctx, "KT-").await, 2, "not the last number");
    del(ctx, "KT Series", "KT-0002").await.unwrap();
    assert_eq!(series(ctx, "KT-").await, 1, "the last number");
    del(ctx, "KT Series", "KT-SER-2026-00003").await.unwrap();
    assert_eq!(
        series(ctx, "KT-SER-2026-").await,
        2,
        ".YYYY. is cut from the name"
    );
    del(ctx, "KT Submittable", "KTS-00007-1").await.unwrap();
    assert_eq!(
        series(ctx, "KTS-").await,
        7,
        "amendment: cint('00007-1') = 0"
    );
    del(ctx, "KT Submittable", "KTS-00007").await.unwrap();
    assert_eq!(series(ctx, "KTS-").await, 6, "KTS-00007 = current");
    del(ctx, "KT Parent", "KTP-00012").await.unwrap();
    assert_eq!(series(ctx, "").await, 12, "format: never reverts");
    ctx.db.rollback_and_chain().await.unwrap();
}

/// `tabFile` attachments (`remove_all(dt, dn, from_delete=True)`, delete_doc.py 208-209, S10): attached Files are
/// deleted too through the File controller (one Deleted Document per File); the files on disk are only deleted after
/// commit (here a rollback, so there are none).
async fn attachments_removed(ctx: &mut Ctx) {
    let p = [Value::from("ktt-002")];
    let attached = "`attached_to_doctype`='KT Types' AND `attached_to_name`=?";
    let files = count(ctx, "tabFile", attached, &p).await;
    assert!(files > 0, "snapshot: ktt-002 has attachments");
    del(ctx, "KT Types", "ktt-002").await.unwrap();
    assert_eq!(count(ctx, "tabKT Types", "`name`=?", &p).await, 0);
    assert_eq!(count(ctx, "tabFile", attached, &p).await, 0);
    assert_eq!(
        count(ctx, "tabDeleted Document", "`deleted_name`=?", &p).await,
        1
    );
    let deleted_files = count(
        ctx,
        "tabDeleted Document",
        "`deleted_doctype`='File' AND `data` LIKE '%\"attached_to_name\": \"ktt-002\"%'",
        &[],
    )
    .await;
    assert_eq!(deleted_files, files);
    ctx.db.rollback_and_chain().await.unwrap();
}

/// The reference rows per table of `delete_dynamic_links` (delete_doc.py 542-558), seeded with SQL.
const SEEDED: [(&str, &str, &str); 13] = [
    ("tabSubmission Queue", "ref_doctype", "ref_docname"),
    ("tabToDo", "reference_type", "reference_name"),
    (
        "tabEmail Unsubscribe",
        "reference_doctype",
        "reference_name",
    ),
    ("tabDocShare", "share_doctype", "share_name"),
    ("tabVersion", "ref_doctype", "docname"),
    ("tabComment", "reference_doctype", "reference_name"),
    ("tabView Log", "reference_doctype", "reference_name"),
    ("tabDocument Follow", "ref_doctype", "ref_docname"),
    ("tabNotification Log", "document_type", "document_name"),
    ("tabCommunication Link", "link_doctype", "link_name"),
    ("tabCommunication", "reference_doctype", "reference_name"),
    ("tabActivity Log", "reference_doctype", "reference_name"),
    ("tabActivity Log", "timeline_doctype", "timeline_name"),
];

/// Job `delete_dynamic_links`: `enqueue_after_commit` (Inline test queue: one after-commit item in the name of the user
/// who enqueues it, ready after commit), then it deletes the reference rows (10 tables) and sets the references of
/// Communication/Activity Log to NULL.
async fn dynamic_links_job(ctx: &mut Ctx) {
    seed_cleanup(ctx).await;
    let st = insert(ctx, json!({"doctype": "KT Simple", "title": "e2e-s12-job"}))
        .await
        .unwrap();
    let name = name_of(&st);
    for (i, (table, dt_col, dn_col)) in SEEDED.iter().enumerate() {
        let sql =
            format!("INSERT INTO `{table}` (`name`, `{dt_col}`, `{dn_col}`) VALUES (?, ?, ?)");
        karat_db::execute(
            &mut ctx.db,
            &sql,
            &[
                Value::from(format!("e2e-s12-job-{i}")),
                Value::from("KT Simple"),
                Value::from(name.as_str()),
            ],
        )
        .await
        .unwrap();
    }
    ctx.db.commit_and_chain().await.unwrap();
    // There are no feed comments from other inserts; delete, then commit: the job is only ready after the commit.
    del(ctx, "KT Simple", &name).await.unwrap();
    assert!(ctx.db.after_commit_queue().pending_len() >= 1);
    ctx.db.commit_and_chain().await.unwrap();
    let jobs: Vec<karat_core::after_commit::Job> = ctx
        .db
        .take_ready()
        .into_iter()
        .filter_map(|i| match i {
            AfterCommit::Job(j) => Some(j),
            _ => None,
        })
        .collect();
    assert_eq!(jobs.len(), 1);
    assert_eq!(jobs[0].method(), delete::DELETE_DYNAMIC_LINKS);
    assert_eq!(jobs[0].user(), "Administrator");
    // Before the job: the references are still there (oracle: the RQ worker after the response).
    let p = [Value::from("KT Simple"), Value::from(name.as_str())];
    assert_eq!(
        count(
            ctx,
            "tabToDo",
            "`reference_type`=? AND `reference_name`=?",
            &p
        )
        .await,
        1
    );
    let mut jctx = super_ctx().await;
    let job = jobs.into_iter().next().unwrap();
    (job.into_run())(&mut jctx).await.unwrap();
    jctx.db.commit_and_chain().await.unwrap();
    // A new read snapshot (REPEATABLE READ) so that the job's committed result is visible.
    ctx.db.commit_and_chain().await.unwrap();
    for (table, dt_col, dn_col) in SEEDED {
        let cond = format!("`{dt_col}`=? AND `{dn_col}`=?");
        assert_eq!(count(ctx, table, &cond, &p).await, 0, "{table}.{dn_col}");
    }
    // Communication and Activity Log stay with a NULL reference.
    for (i, table) in [(10, "tabCommunication"), (11, "tabActivity Log")] {
        let id = [Value::from(format!("e2e-s12-job-{i}"))];
        assert_eq!(count(ctx, table, "`name`=?", &id).await, 1, "{table}");
    }
    // Clean up the test rows (including Deleted Document and the feed).
    seed_cleanup(ctx).await;
    cleanup_deleted(ctx, "KT Simple", &[name.as_str()]).await;
}

/// Delete `e2e-s12-job-*` rows left by an earlier interrupted run.
async fn seed_cleanup(ctx: &mut Ctx) {
    for (table, _, _) in SEEDED {
        let sql = format!("DELETE FROM `{table}` WHERE `name` LIKE 'e2e-s12-job-%'");
        karat_db::execute(&mut ctx.db, &sql, &[]).await.unwrap();
    }
    ctx.db.commit_and_chain().await.unwrap();
}

async fn cleanup_deleted(ctx: &mut Ctx, dt: &str, names: &[&str]) {
    for n in names {
        karat_db::execute(
            &mut ctx.db,
            "DELETE FROM `tabDeleted Document` WHERE `deleted_doctype`=? AND `deleted_name`=?",
            &[Value::from(dt), Value::from(*n)],
        )
        .await
        .unwrap();
        karat_db::execute(
            &mut ctx.db,
            "DELETE FROM `tabComment` WHERE `comment_type`='Deleted' AND `subject`=?",
            &[Value::from(format!("{dt} {n}"))],
        )
        .await
        .unwrap();
    }
    ctx.db.commit_and_chain().await.unwrap();
    let _ = ctx.db.take_ready();
}

/// `delete_bulk` (reportview.py 822-861): a commit per successful item, linked items fail and are retried once
/// after `clear_messages`, the result is the list of failed items; only the messages of the last attempt are left.
async fn bulk(ctx: &mut Ctx) {
    let mut names = Vec::new();
    for t in ["a", "b", "c"] {
        let st = insert(
            ctx,
            json!({"doctype": "KT Simple", "title": format!("e2e-s12-bulk-{t}")}),
        )
        .await
        .unwrap();
        names.push(name_of(&st));
    }
    insert(
        ctx,
        json!({"doctype": "KT Types", "name": "e2e-s12-bulk-t", "title": "bulk", "ref_simple": names[1]}),
    )
    .await
    .unwrap();
    ctx.db.commit_and_chain().await.unwrap();
    ctx.message_log.clear();
    let mut items = names.clone();
    items.sort_by(|a, b| b.cmp(a));
    let failed = delete::delete_bulk(ctx, "KT Simple", items).await.unwrap();
    assert_eq!(failed, vec![names[1].clone()]);
    assert_eq!(
        ctx.message_log.len(),
        1,
        "messages are cleared before the recursion"
    );
    ctx.message_log.clear();
    ctx.db.rollback_and_chain().await.unwrap();
    for (i, n) in names.iter().enumerate() {
        let left = count(ctx, "tabKT Simple", "`name`=?", &[Value::from(n.as_str())]).await;
        assert_eq!(left, i64::from(i == 1), "{n}");
    }
    // Clean up: KT Types, then KT Simple b.
    del(ctx, "KT Types", "e2e-s12-bulk-t").await.unwrap();
    del(ctx, "KT Simple", &names[1]).await.unwrap();
    ctx.db.commit_and_chain().await.unwrap();
    let refs: Vec<&str> = names.iter().map(String::as_str).collect();
    cleanup_deleted(ctx, "KT Simple", &refs).await;
    cleanup_deleted(ctx, "KT Types", &["e2e-s12-bulk-t"]).await;
}

async fn super_ctx() -> Ctx {
    ctx().await.expect("KARAT_TEST_SITES")
}

/// Names of the DEV-46 test: MariaDB compares `1-dev46-a`/`1dev46b` with `1` and `dev46-x` with `0` numerically
/// (no letter `e` after the number, which would be read as an exponent).
const DEV46_NAMES: [&str; 3] = ["1-dev46-a", "1dev46b", "dev46-x"];

async fn dev46_cleanup(ctx: &mut Ctx) {
    for n in DEV46_NAMES {
        karat_db::execute(
            &mut ctx.db,
            "DELETE FROM `tabKT Simple` WHERE `name`=?",
            &[Value::from(n)],
        )
        .await
        .unwrap();
    }
    karat_db::execute(
        &mut ctx.db,
        "DELETE FROM `__Auth` WHERE `doctype`='KT Types' AND `name` IN ('1', '1-dev46-t')",
        &[],
    )
    .await
    .unwrap();
    ctx.db.commit_and_chain().await.unwrap();
}

async fn dev46_left(ctx: &mut Ctx) -> i64 {
    count(
        ctx,
        "tabKT Simple",
        "`name` IN ('1-dev46-a', '1dev46b', 'dev46-x', 'kt-simple-seed-1')",
        &[],
    )
    .await
}

/// DEV-46 (U5 K1, K-GATE2-10): a name that is not a `str` on a DocType with a text `name` is treated as a document that
/// does not exist, without a query; upstream (`model/delete_doc.py:delete_doc` through `frappe/client.py:delete` and
/// `desk/reportview.py:delete_items`/`delete_bulk`) mass deletes all rows that are numerically equal. Also, `__Auth`
/// (`utils/password.py:remove_encrypted_password`) binds text, and an autoincrement DocType still accepts an int name
/// (exactly one row).
#[tokio::test]
async fn dev46_non_str_name() {
    let Some(mut ctx) = ctx().await else {
        eprintln!("KARAT_TEST_SITES is not set, skipped");
        return;
    };
    let ctx = &mut ctx;
    dev46_cleanup(ctx).await;
    for n in DEV46_NAMES {
        karat_db::execute(
            &mut ctx.db,
            "INSERT INTO `tabKT Simple` (`name`, `title`, `creation`, `modified`, `owner`, `modified_by`, \
             `docstatus`, `idx`) VALUES (?, ?, NOW(6), NOW(6), 'Administrator', 'Administrator', 0, 0)",
            &[Value::from(n), Value::from(n)],
        )
        .await
        .unwrap();
    }
    ctx.db.commit_and_chain().await.unwrap();
    assert_eq!(dev46_left(ctx).await, 4);

    // frappe.client.delete (ignore_missing=False): DoesNotExistError without a message, without a query. Proof that
    // there is no query: the row `1-dev46-a` is locked by another connection, but there is no `LOCKED_MESSAGE` (the
    // `NOWAIT` lock is not attempted).
    let mut other = super_ctx().await;
    karat_db::sql(
        &mut other.db,
        "SELECT `name` FROM `tabKT Simple` WHERE `name`='1-dev46-a' FOR UPDATE",
        &[],
    )
    .await
    .unwrap();
    for name in [
        Value::Int(1),
        Value::Int(0),
        Value::Float(1.0),
        Value::Json(json!(true)),
    ] {
        ctx.message_log.clear();
        let e = delete_doc(ctx, "KT Simple", &name, &strict())
            .await
            .unwrap_err();
        assert_eq!(e.exc, ExcType::DoesNotExistError, "{name:?}");
        assert_eq!(e.message, "");
        assert!(ctx.message_log.is_empty(), "{name:?}");
        assert_eq!(
            delete_doc(ctx, "KT Simple", &name, &DeleteOpts::default())
                .await
                .unwrap(),
            Deleted::Missing,
            "{name:?}"
        );
    }
    other.db.rollback_and_chain().await.unwrap();
    ctx.db.rollback_and_chain().await.unwrap();
    assert_eq!(dev46_left(ctx).await, 4);

    // delete_items/job delete_bulk (`delete_bulk_items` -> `delete_doc_json`): the items true, 0, false, [0], [true]
    // succeed without deleting anything (commit per item), result `[]`.
    let items: Vec<(Json, delete::BulkTarget)> = [
        json!(true),
        json!(0),
        json!(false),
        json!([0]),
        json!([true, false]),
    ]
    .into_iter()
    .map(|d| {
        let target = delete::BulkTarget::Doc {
            doctype: "KT Simple".into(),
            name: d.clone(),
        };
        (d, target)
    })
    .collect();
    let failed = delete::delete_bulk_items(ctx, "KT Simple", items)
        .await
        .unwrap();
    assert_eq!(failed, Vec::<Json>::new());
    ctx.db.commit_and_chain().await.unwrap();
    let _ = ctx.db.take_ready();
    assert_eq!(dev46_left(ctx).await, 4);
    let deleted = count(
        ctx,
        "tabDeleted Document",
        "`deleted_doctype`='KT Simple' AND `deleted_name` IN ('1-dev46-a', '1dev46b', 'dev46-x')",
        &[],
    )
    .await;
    assert_eq!(deleted, 0);

    // `__Auth`: an empty password for the document with int name 1 only deletes the row named exactly '1'.
    for n in ["1", "1-dev46-t"] {
        karat_db::execute(
            &mut ctx.db,
            "INSERT INTO `__Auth` (`doctype`, `name`, `fieldname`, `password`, `encrypted`) \
             VALUES ('KT Types', ?, 'password', 'x', 1)",
            &[Value::from(n)],
        )
        .await
        .unwrap();
    }
    let Json::Object(m) = json!({"doctype": "KT Types", "title": "dev46"}) else {
        unreachable!()
    };
    let mut st = DocState::from_dict(ctx, m).await.unwrap();
    st.doc.set("name", Value::Int(1));
    st.doc.set("password", Value::Null);
    karat_doc::validate::save_passwords(ctx, &mut st)
        .await
        .unwrap();
    let left = count(
        ctx,
        "__Auth",
        "`doctype`='KT Types' AND `name` IN ('1', '1-dev46-t')",
        &[],
    )
    .await;
    assert_eq!(left, 1, "only '1' is deleted");
    let kept = count(
        ctx,
        "__Auth",
        "`doctype`='KT Types' AND `name`='1-dev46-t'",
        &[],
    )
    .await;
    assert_eq!(kept, 1);
    ctx.db.rollback_and_chain().await.unwrap();

    // Autoincrement DocType (bigint column): an int name is still valid, exactly one row (rolled back).
    let st = insert(
        ctx,
        json!({"doctype": "KT AutoInc", "title": "e2e-dev46-auto"}),
    )
    .await
    .unwrap();
    let Some(Value::Int(n)) = st.doc.get("name").cloned() else {
        panic!("autoincrement name is not an int: {:?}", st.doc.get("name"))
    };
    assert_eq!(
        delete_doc(ctx, "KT AutoInc", &Value::Int(n), &strict())
            .await
            .unwrap(),
        Deleted::Done
    );
    let left = count(ctx, "tabKT AutoInc", "`name`=?", &[Value::Int(n)]).await;
    assert_eq!(left, 0);
    ctx.db.rollback_and_chain().await.unwrap();
    let _ = ctx.db.take_ready();
    dev46_cleanup(ctx).await;
}

/// One sequential test: the golden cases use a seed that other parts also lock/delete.
#[tokio::test]
async fn delete_and_check_links() {
    let Some(mut ctx) = ctx().await else {
        eprintln!("KARAT_TEST_SITES is not set, skipped");
        return;
    };
    let ctx = &mut ctx;
    golden_oracle(ctx).await;
    lock_nowait(ctx).await;
    series_revert(ctx).await;
    attachments_removed(ctx).await;
    dynamic_links_job(ctx).await;
    bulk(ctx).await;
}
