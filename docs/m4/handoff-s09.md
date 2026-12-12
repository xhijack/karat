# Serah terima S9: list, Report Builder, aksi massal (gelombang 3)

Lingkup: plan.md bagian 3.2 "S9" (MENGIKAT), handoff-wave2.md bagian 9 butir S9, M4-D8, M4-D10, K-1, K-2, K-4,
K-6. FR-DESK-3/4. Port pribadi 18309, DB `karat_m4s09`.

## Progres

| Butir | Status | Commit |
| --- | --- | --- |
| W14 sisa S-QUERY-03/S-QUERY-09 (tabel kata kunci `sql_metadata`, doctype/field/DocType filter bukan str, `_assign`, `pluck` float, `parenttype`, key `update` bukan str) | selesai | `23e644e` |
| W10 `delete_items` > 10 (job sinkron, DEV-29), `progress`/`list_update`/msgprint realtime `delete_bulk`, tepi <= 10 item; S-DESK-01 dihapus, S-DESK-06 baru | selesai | `b605267` |
| W9 `submit_cancel_or_update_docs` (< 20 sinkron, 20..500 job sinkron DEV-29, > 500 ValidationError, `publish_progress`) | selesai | `db9dc96` |
| K-2 Error Log internal (DEV-37) | selesai (skenario `write/bulk/submit_error_log` menunggu G3 dan port `clear_doctype_notifications` Error Log, lihat Permintaan) | `db9dc96` |
| W5 `get_group_by_count` (termasuk `assigned_to`), `get_sidebar_stats`/`get_stats` (`scrub_user_tags`) | selesai | `40dccee` |
| W6 `set_list_settings` (List View Settings `Plain`) | selesai | `40dccee` |
| W13 hook Contact/Address (`hooks/contact.rs`) | selesai | `bbb7a96` |
| S-HTTP-21 bagian `as_csv` (penulis CSV `export.rs`, S-DESK-03 baru untuk `_csv.Error`) | selesai (diuji unit; belum terjangkau HTTP) | `77b43bf` |
| W7 `export_query` CSV + Access Log; S-DESK-03 (Excel) | belum | |
| W8 `save_report`/`delete_report` (controller Report sempit, K-1) | belum | |

Kepemilikan tambahan: `crates/karat-desk/data/sql_metadata_*` (ORCH `eca21a8`, dengan pengecualian G2-fix).

## Catatan sementara

- Dbdiff skenario token `user_limited` di oracle hidup gagal karena `tabUser.last_known_versions` user_limited di
  oracle diisi agen lain (kunjungan `/desk`), Karat null; skenario M3 `write/perm/permlevel` gagal dengan cara yang
  sama. Di CI berpemulihan bersih.
- `read/perm/if_owner`, `up_user_permissions`, `website_rest` gagal terhadap biner S9 yang dibangun dari working tree
  bersama (D-4 `child table virtual User.active_sessions`), bukan dari perubahan S9 (jalur `getdoc User`).
