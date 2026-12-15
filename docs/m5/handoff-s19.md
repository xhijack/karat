# Serah terima M5 tahap S19 (gelombang 3): Timeline II (Comment penuh, mention, markdown2, docinfo, Tag, Like)

S19 mengerjakan Timeline II M5 ([plan.md](plan.md) bagian 3.2 S19, M5-D13, M5-D2 butir 4, K-M5-8 R0B-1, A3, U5 K2
DEV-50, U5 K8 tiru, U8 a, E-22, K-M5-35, FR-DESK-7): controller Comment `Ported` penuh
(`frappe/core/doctype/comment/comment.py`), `extract_mentions` di atas port BeautifulSoup yang dipindah ke
`karat_core::html::soup`, subset markdown2 2.5.5 (`karat-core/src/markdown/`, S-DESK-09), docinfo (S-DOC-10 bagian
gelombang 3), Tag (`frappe/desk/doctype/tag/tag.py`, DEV-50), Like (`frappe/desk/like.py`), `get_next`, baca
notifikasi (`mark_as_read`, `mark_all_as_read`, `trigger_indicator_hide`, `set_seen_value`),
`get_names_for_mentions`, `get_events` (R0B-1), serta spec acceptance 4 `e2e/tests/desk-timeline.spec.ts` dan
`desk-timeline-two.spec.ts`. Port 19319 (proses kedua 19419), DB `karat_m5s19` (OE `karat_m5s19_oe`), OE
19719/19819/19919.

## Progres

| Butir | Status | Commit |
| --- | --- | --- |
| Kerangka handoff (bagian Progres) | selesai | 070181e |
| Subset markdown2 2.5.5 dan `frappe.utils.markdown` (`crates/karat-core/src/markdown/`: paragraf, hard break, judul ATX + `header-ids`, daftar rapat, code span, `&`, emphasis GFM port penuh `GFMItalicAndBoldProcessor`; di luar subset `MarkdownError::Unsupported` -> D-4 S-DESK-09), generator `oracle/scripts/gen_markdown2_corpus.py` (container sekali pakai image oracle), korpus 348 kasus `crates/karat-core/tests/data/markdown2_corpus.jsonl`: `md_to_html` cocok 249, `frappe.utils.markdown` atas isi tersimpan cocok 270, 0 beda, sisanya D-4 (uji `markdown::corpus_tests`) | selesai | f600e7d |
| Baris registri S-DESK-09 (`docs/stubs.md`) | selesai | c703cc8 |
| Port BeautifulSoup dipindah dari `karat-desk/src/www/env.rs` ke `karat_core::html::soup` (golden ikut pindah), API baru `find_all_class` untuk `extract_mentions` (golden bs4 4.13.5 oracle: token `\S+` termasuk `\x1c`/NBSP, atribut ganda nilai terakhir), perbaikan pemecah atribut multi-nilai ke `str.isspace` Python (`\x1c`..`\x1f`, kasus golden baru) | selesai | b77768f |
| Controller Comment `Ported` penuh (`validate`, `after_insert` = `notify_mentions` + `notify_change("add")`, `on_update` = `update_comment_in_doc` + mention baru saja + `notify_change("update")`, `on_trash` = `remove_comment_from_cache` + `notify_change("delete")`; `_comments` 100 terakhir, lewati Single/virtual, kolom hilang ditelan, cache rute website), `extract_mentions`/`notify_mentions` (`karat-doc/src/collab/mentions.rs`, mention grup User Group), `DocTags` + Tag/Tag Link `Plain` (`karat-doc/src/tags.rs`), `toggle_like` (`karat-doc/src/like.rs`), `Version.onload` no-op `Internal(Load)` (`version.rs` hunk), docinfo: Comment lewat markdown, `communication_data`/`attachments`, metode `get_communications` (`karat-desk/src/form/docinfo.rs`), `mark_as_read`/`mark_all_as_read`/`trigger_indicator_hide`/`set_seen_value` (`karat-desk/src/misc/notification_log.rs`) | selesai (uji dispatch menunggu ORCH, lihat permintaan 1) | (commit ini) |

## Permintaan ke tahap lain dan ORCH

1. **ORCH, `crates/karat-doc/src/dispatch.rs` (bukan milik S19)**: uji `tests::status_per_event_dari_manifest`
   mengunci status lama (Comment `on_trash` D-4, `Version.onload` D-4). Sejak commit Comment `Ported` dan
   `Version.onload` `Internal(Load)` uji ini gagal di HEAD sampai patch berikut diterapkan (sudah ada di working tree,
   tidak di-commit S19 karena di luar kepemilikan):

   ```diff
   @@ -317,7 +317,11 @@ mod tests {
                    .unwrap_or_else(|| panic!("Comment.{} tanpa controller sempit", ev.as_str()));
                assert!(c.events().contains(&ev));
            }
   -        assert!(controller_for(&reg, &comment, Event::OnTrash).is_err());
   +        // M5 S19: Comment `Ported` penuh, `on_trash` ikut diklaim.
   +        assert!(matches!(
   +            controller_for(&reg, &comment, Event::OnTrash),
   +            Ok(Some(_))
   +        ));
            assert!(matches!(
                controller_for(&reg, &comment, Event::BeforeSave),
                Ok(None)
   @@ -349,7 +353,11 @@ mod tests {
                controller_for(&reg, &version, Event::OnUpdate),
                Ok(None)
            ));
   -        assert!(controller_for(&reg, &version, Event::Onload).is_err());
   +        // M5 S19: `Version.onload` controller sempit `Internal(Load)`.
   +        assert!(matches!(
   +            controller_for(&reg, &version, Event::Onload),
   +            Ok(Some(_))
   +        ));
   ```

2. **S16/ORCH (temuan, bukan kerja S19)**: di HEAD `custom::customize_form::tests::tabel_properti_sesuai_upstream`
   gagal (panjang `DOCFIELD_PROPERTIES`), dan `stub_registry` gagal karena
   `crates/karat-doc/src/custom/customize_form.rs` memuat STUB S-DESK-08 tanpa Lokasi di `docs/stubs.md`.

## 1. Antarmuka nyata

Diisi selama tahap.

## 2. Cara uji

Diisi selama tahap.

## 3. Skenario

Diisi selama tahap.

## Registri

Diisi selama tahap.

## Notice

Diisi selama tahap.

## Upstream map

Diisi selama tahap.

## Ukuran

Diisi selama tahap.

## Lingkungan

Diisi selama tahap.
