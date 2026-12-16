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
| Controller Comment `Ported` penuh (`validate`, `after_insert` = `notify_mentions` + `notify_change("add")`, `on_update` = `update_comment_in_doc` + mention baru saja + `notify_change("update")`, `on_trash` = `remove_comment_from_cache` + `notify_change("delete")`; `_comments` 100 terakhir, lewati Single/virtual, kolom hilang ditelan, cache rute website), `extract_mentions`/`notify_mentions` (`karat-doc/src/collab/mentions.rs`, mention grup User Group), `DocTags` + Tag/Tag Link `Plain` (`karat-doc/src/tags.rs`), `toggle_like` (`karat-doc/src/like.rs`), `Version.onload` no-op `Internal(Load)` (`version.rs` hunk), docinfo: Comment lewat markdown, `communication_data`/`attachments`, metode `get_communications` (`karat-desk/src/form/docinfo.rs`), `mark_as_read`/`mark_all_as_read`/`trigger_indicator_hide`/`set_seen_value` (`karat-desk/src/misc/notification_log.rs`) | selesai (uji dispatch menunggu ORCH, lihat permintaan 1) | ca9e1a0 |
| Method whitelisted karat-desk: `timeline/form_utils.rs` (`add_comment`, `update_comment`, `update_comment_publicity`, `get_next` + `_sort_field_fallback`), `timeline/tag.rs` (`add_tag`, `add_tags`, `remove_tag`, `get_tags`, `get_tagged_docs`/`get_documents_for_tag` DEV-50, `get_tags_list_for_awesomebar`), `timeline/like.rs` (`toggle_like`), `search/mentions.rs` (`get_names_for_mentions`), `get_events` (R0B-1, resolusi event berulang, `http_cache` GET) di `misc/notification_log.rs` | selesai (uji DB/skenario menyusul) | df92c2e |
| Skenario baca `read/timeline/{docinfo_comments,communications,tags,get_next,mentions_search}` (56 langkah; self-check oracle hidup 5/5, oracle hidup vs Karat 5/5 dengan 2 langkah DEV-50, penjaga counter 95 entri tetap) dan baris DEV-50 `docs/deviations.md` | selesai | 77e7b88 |
| Hunk uji `crates/karat-doc/src/dispatch.rs` `tests::status_per_event_dari_manifest` (Comment `on_trash` dan `Version.onload` kini `Ok(Some(_))`; baris owners ORCH `dde5d6a`, permintaan 1 selesai) | selesai | abf13e7 |
| Skenario tulis `write/timeline/{comment,comment_delete,comment_mention,comment_image,like}` (64 langkah; self-check OE 5/5, OE vs Karat pribadi 5/5) dan dua perbaikan dari skenario: mention grup yang tidak ada mencatat pesan "User Group <id> not found" (`frappe.get_cached_doc` melempar lewat `frappe.throw` sebelum `except DoesNotExistError: pass`), `toggle_like` membaca `_liked_by` sebelum `frappe.get_meta` (DocType tanpa tabel 500 `ProgrammingError` seperti `database.py:get_values`) | selesai | b90992e |
| Skenario `write/timeline/tag` (reset, 22 langkah), `write/timeline/notification_read` (reset, 18 langkah, memuat `set_seen_value`), `desk/timeline_form` (14 langkah), `desk/realtime/timeline_comment_events` (11 langkah, pola G2C-2): self-check OE 3/3 dan OE vs Karat pribadi 3/3 untuk ketiga skenario non-realtime; skenario realtime self-check Karat vs Karat 11/11 (socket.io OE belum dibaca runner sampai G2-fix-c, jadi pembandingan oracle diserahkan ke jendela G3) | selesai | b7f6cf0 |
| Spec acceptance 4 `e2e/tests/desk-timeline.spec.ts` (Administrator satu browser: comment lewat Quill muncul di timeline lewat `docinfo_update`, edit, like dari sidebar, assign lewat dialog "Add to ToDo" dengan avatar, baris timeline, dan ToDo, tag seed `kt4-tag-a` di sidebar, sesudah reload, dan di kolom tag list view tetapi tidak di timeline (E-22), hapus comment dari menu): lulus `TARGET=karat` (19319, nol `Karat M1:`) dan `TARGET=oracle` oracle hidup lewat `scripts/e2e-oracle-local.sh` (penjaga counter 74 nilai tidak bergeser, tanpa sisa dokumen/ToDo/Tag Link) | selesai | 3bfafda |
| Spec acceptance 4 dua proses `e2e/tests/desk-timeline-two.spec.ts`: tes 1 (A Administrator, B user_limited di proses kedua: comment A muncul di B tanpa reload, B mengetik `@Terbatas` -> `get_names_for_mentions` + daftar Quill mention + mention dipilih, comment B muncul di A, assign A ke B -> baris timeline dan event `notification` di B, ToDo Open, B menutup assignment dari sidebar `assign_to.close` -> ToDo Closed dan baris di A), tes 2 (lonceng B: `set_seen_value`, `trigger_indicator_hide`, `get_events`, item unread, "Mark all as read" -> hitungan hilang, Notification Log `read` 1; `requireRestoredRun()`): Karat dua proses 19319/19419 lulus 2/2 (dua kali, nol `Karat M1:`); oracle hidup tes 1 lulus, tes 2 dilewati di luar jendela (penjaga counter tidak bergeser), tes 2 terhadap oracle menunggu jendela G3 | selesai | (commit ini) |

## Permintaan ke tahap lain dan ORCH

1. **Selesai (`dde5d6a` baris owners ORCH, hunk di-commit S19).** ORCH, `crates/karat-doc/src/dispatch.rs`: uji `tests::status_per_event_dari_manifest`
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

2. **ORCH, `crates/karat-doc/src/ops.rs:run_method_on` (bukan milik S19; plan menyebut hunk `doc_attr`, tetapi
   `rest/mod.rs:doc_attr` sudah menjawab `Whitelisted` untuk `add_comment`, jalannya ada di `run_method_on`)**:
   `Document.add_comment` lewat `run_doc_method` (S-HTTP-21 a) masih D-4. Usulan: sebelum STUB S-HTTP-21 di
   `run_method_on`, cabang `method == "add_comment"` tanpa controller method: kwargs hanya `comment_type`
   (bawaan `"Comment"`), `text`, `comment_email`, `comment_by` (key lain `TypeError: Document.add_comment() got an
   unexpected keyword argument '<k>'`), lalu `karat_doc::comment::add_comment(ctx, &doctype, &name, comment_type,
   text, comment_email, comment_by)` (`model/document.py:Document.add_comment` 2065-2087) dan
   `RunResult::Value(as_dict(no_nulls) Comment)`; handler `doc_events` dan Notification `Method` tetap seperti cabang
   lain. Desk tidak memanggil jalur ini (kotak komentar memakai `frappe.desk.form.utils.add_comment`), jadi
   acceptance 4 tidak bergantung padanya.
3. **S16/ORCH (temuan, bukan kerja S19)**: di HEAD `custom::customize_form::tests::tabel_properti_sesuai_upstream`
   gagal (panjang `DOCFIELD_PROPERTIES`), dan `stub_registry` gagal karena
   `crates/karat-doc/src/custom/customize_form.rs` memuat STUB S-DESK-08 tanpa Lokasi di `docs/stubs.md`.

## 1. Antarmuka nyata

Diisi selama tahap.

## 2. Cara uji

Diisi selama tahap.

## 3. Skenario

| Skenario | Self-check | Oracle vs Karat | Catatan |
| --- | --- | --- | --- |
| `read/timeline/docinfo_comments` | oracle hidup 5/5 | oracle hidup 5/5 | Comment markdown (`kt5-cmt-markdown`) dan HTML Quill, user_limited/user_perm |
| `read/timeline/communications` | oracle hidup 8/8 | oracle hidup 8/8 | `attachments`, `start`/`limit` cint, 404, Guest 403, TypeError |
| `read/timeline/tags` | oracle hidup 15/15 | oracle hidup 13/13 + 2 DEV-50 | langkah user_perm `get_tagged_docs`/`get_documents_for_tag` ber-`deviation: DEV-50` |
| `read/timeline/get_next` | oracle hidup 17/17 | oracle hidup 17/17 | arah `prev`, fallback IFNULL, filter, izin user_perm, T-17 |
| `read/timeline/mentions_search` | oracle hidup 11/11 | oracle hidup 11/11 | User Group `kt5-group`, `page_length` 1..20 |
| `write/timeline/comment` | OE 19/19 | OE vs Karat 20/20 (dbdiff) | HTML Quill, sanitasi, markdown apa adanya, PUT, update pemilik/Administrator/bukan pemilik 403, publicity, GET 403, 500 tanpa content, 404, user_perm 403 |
| `write/timeline/comment_delete` | OE 12/12 | OE vs Karat 12/12 (dbdiff hanya `tabUser.last_active` lingkungan, lihat Cara uji) | user_limited 403 (client.delete dan REST), user_sysmgr dan Administrator menghapus, `_comments`, Deleted Document |
| `write/timeline/comment_mention` | OE 9/9 | OE vs Karat 10/10 | mention user dan diri sendiri, mention baru saja di update, grup `kt5-group` dan grup tidak ada, penerima tanpa log, tanpa `data-id` 500, U5 K8 |
| `write/timeline/comment_image` | OE 8/8 | OE vs Karat 9/9 | data URL -> File privat (`filename=`), content_hash sama, update_comment, base64 rusak, data URL kosong |
| `write/timeline/like` | OE 14/14 | OE vs Karat 15/15 | Yes/Yes/No/No, `add=1` dan `true` (T-4), user_perm 403, 404, DocType tanpa tabel 500 |
| `write/timeline/tag` (reset) | OE 22/22 | OE vs Karat 22/22 | tag seed, tag baru (master Tag), beda huruf, remove lower, `add_tags` form dan JSON, get_tags/get_tagged_docs/get_documents_for_tag, user_perm no-op tanpa cek izin dan 403 + rollback, `<` 409, koma 417 (pesan bergantung urutan `set` Python, hanya `exc_type`) |
| `write/timeline/notification_read` (reset) | OE 18/18 | OE vs Karat 18/18 | `get_notification_logs` (`unordered_keys`, DEV-14), `set_seen_value` (argumen `user` diabaikan, 417, tanpa user), `mark_as_read` (kosong, log user lain), `trigger_indicator_hide`, `mark_all_as_read` POST/GET |
| `desk/timeline_form` | OE 14/14 | OE vs Karat 14/14 | getdoc `kt5-timeline-1/-2` Administrator/user_limited, get_docinfo QUERY, savedocs + komentar + like + tag seed + share, getdoc user_perm lewat share |
| `desk/realtime/timeline_comment_events` | Karat vs Karat 11/11 (`--self-check-target karat`) | jendela G3 | docinfo_update comments add/update/delete dan like_logs add/delete dengan `match`, mention: docinfo_update + notification tanpa `match` (`require` keduanya), mention user_perm `forbid` notification, tag tanpa event, `indicator_hide` |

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
