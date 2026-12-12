# Serah terima S6b: Boot II-b (layer, dock, shell, boot diganti)

Tahap S6b gelombang 2 rencana M4 ([plan.md](plan.md) bagian 3.2). FR-DESK-1/2/6. Port 18306 (proses kedua 18406), DB
`karat_m4s06`. Dasar: S6a ([handoff-s06a.md](handoff-s06a.md)), S5a, G1 ([handoff-wave1.md](handoff-wave1.md) bagian
10).

## Progres

| Butir | Status | Commit |
| --- | --- | --- |
| N4: `nav/layers.rs` (jalur baca Custom Sidebar termasuk mode anchor), `keys.rs` mode anchor, `nav/dock.rs`, `nav/apps.rs`; uji DB korpus v4 empat user; temuan review G1 D-3 | selesai | `a136fd1` |
| N5: boot diganti (`boot/mod.rs:load_desktop_data`), S-BOOT-01..13 dihapus, guard S-BOOT-14/16 dipersempit per key, guard keluar dari jalur cache, `record-boot.sh` menyusut; Letter Head/Web Form request untuk semua user (perlu untuk `desk/boot_user_*`); Desktop Icons dipasang | selesai | `7ac5474` |
| N6: bagian M4 S-BOOT-22 (home page Page, Notification Settings, Custom Icon, `get_link_settings`, Letter Head/Web Form) | belum | |
| N8: skenario `desk/boot_fixture_v4_*`, `desk-perm-nav.spec.ts` | belum | |

## Temuan review G1

- **D-3** (CONFIRMED, minor): diperbaiki di commit N4. `sidebar_db.rs:module_sidebars_sama_dengan_korpus` kini
  membandingkan `code_only_module_heirs` lebih dulu, lalu `module_sidebars`, `entity_module`, `canonical_shell`,
  `home_shell`, `app_rail_host`, `dock`, `app_data`, dan `studio_apps` secara penuh untuk keempat user (Administrator,
  user_limited, user_perm, user_perm2). Cabang `continue` D-4 dihapus, dan pencacah `compared` wajib sama dengan
  jumlah user. Catatan: di fixture v4 ketiga user lama terkena lapisan situs `kt4-layer-3` (user_limited juga lapisan
  user `kt4-layer-2`), jadi sebelum N4 tidak satu pun dibandingkan; sejak N4 semuanya dibandingkan penuh
  (`--nocapture` mencetak "dibandingkan penuh", bukan lagi "D-4 sampai S6b N4").
