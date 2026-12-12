# Serah terima S13: Form dan docinfo (gelombang 2)

Tahap S13 (docs/m4/plan.md bagian 3.2, M4-D11; FR-DESK-3, acceptance 1 dan 2 bagian docinfo). Port 18313, DB
`karat_m4s13`.

## Progres

Sudah (commit):

- `955b8ee` hook izin Comment (`karat_perm::hooks::comment`): `comment.py:has_permission` dan
  `get_permission_query_conditions`.
- `0e4f059` `frappe.desk.form.load.get_docinfo` whitelisted, `add_comments` tipe non-`Comment`, S-DOC-10 dipecah,
  skenario `desk/docinfo_{shared,user_perm,attachment}`.
- `7860202` `frappe.desk.form.load.get_user_info_for_viewers` (`form/viewers.rs`), skenario `desk/viewers_info`.

Belum:

- `active_sessions` (form User "My Settings", G5).
- Skenario `desk/attach_sidebar` (bergantung S10).
