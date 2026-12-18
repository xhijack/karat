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
| Spec acceptance 4 dua proses `e2e/tests/desk-timeline-two.spec.ts`: tes 1 (A Administrator, B user_limited di proses kedua: comment A muncul di B tanpa reload, B mengetik `@Terbatas` -> `get_names_for_mentions` + daftar Quill mention + mention dipilih, comment B muncul di A, assign A ke B -> baris timeline dan event `notification` di B, ToDo Open, B menutup assignment dari sidebar `assign_to.close` -> ToDo Closed dan baris di A), tes 2 (lonceng B: `set_seen_value`, `trigger_indicator_hide`, `get_events`, item unread, "Mark all as read" -> hitungan hilang, Notification Log `read` 1; `requireRestoredRun()`): Karat dua proses 19319/19419 lulus 2/2 (dua kali, nol `Karat M1:`); oracle hidup tes 1 lulus, tes 2 dilewati di luar jendela (penjaga counter tidak bergeser), tes 2 terhadap oracle menunggu jendela G3 | selesai | 2d7b397 |
| Handoff bagian 1-3 (termasuk daftar dan prosedur jendela G3), Registri, Notice (markdown2 2.5.5 MIT, judul BeautifulSoup), Upstream map, Ukuran, Lingkungan; bagian docinfo S-DOC-10 `docs/stubs.md` (Comment tipe `Comment` dan Communication kini nyata, sisa D-4 `additional_timeline_content` dan judul link Single). Cek akhir pada HEAD `4482af0` di worktree `target/wt-s19`: `cargo fmt --all --check` 0, `cargo clippy --workspace --all-targets -- -D warnings` 0, `cargo deny check` ok, `karat-difftest --check` 0, `cargo test --workspace --no-fail-fast` 93 biner lulus dan 2 gagal yang tidak bisa diperbaiki di path S19: `karat-cli --test oracle_methods` (urutan register `karat_jobs::manifest`, bukan S19) dan `stub_registry` `registri_dan_kode_sinkron_dua_arah` (lokasi baru S19 di baris multi-tahap S-DOC-12/S-HTTP-02 dan S-DOC-15 menunggu G3, lihat Registri; sisanya milik tahap lain) | selesai | (commit ini) |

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
   **Status 18 Des 2026 (ORCH pra-G3): dirute K-M5-45 (a)** ([decisions.md](decisions.md); G3-fix dengan review G4,
   bersama kwargs `run_method_on` permintaan 4 handoff-s17); G3 memperlakukannya sebagai isu terbuka yang sudah dirute.
3. **Selesai di HEAD (S16 `feb95fa`; tidak muncul lagi di cek akhir S19).** S16/ORCH (temuan, bukan kerja S19): di HEAD `custom::customize_form::tests::tabel_properti_sesuai_upstream`
   gagal (panjang `DOCFIELD_PROPERTIES`), dan `stub_registry` gagal karena
   `crates/karat-doc/src/custom/customize_form.rs` memuat STUB S-DESK-08 tanpa Lokasi di `docs/stubs.md`.

## 1. Antarmuka nyata

S19 tidak mengunci antarmuka baru di [interfaces.md](interfaces.md); yang dipakai tahap lain atau gelombang 4:

| Antarmuka | Path | Catatan |
| --- | --- | --- |
| `markdown(text: Option<&str>) -> Result<String, MarkdownError>`, `md_to_html(&str) -> Result<String, MarkdownError>`, `is_html(&str) -> bool`, `MARKDOWN_MARKER`, `MarkdownError::Unsupported` | `crates/karat-core/src/markdown/mod.rs` (+ `emphasis.rs`) | `frappe/utils/__init__.py:markdown`, `utils/data.py:md_to_html` (markdown2 2.5.5 + extras Frappe); pemanggil menjawab `Unsupported` sebagai D-4 S-DESK-09 |
| `soup::find_all_class(html, class) -> Vec<Vec<(String, String)>>`, `soup::extract_script_and_style_tags(html) -> Extracted` dan pengurai BeautifulSoup lain | `crates/karat-core/src/html/soup.rs` | dipindah dari `karat-desk/src/www/env.rs` (re-export di sana tetap); `find_all_class` untuk `extract_mentions` |
| `extract_mentions(ctx, txt) -> FrappeResult<Vec<String>>`, `notify_mentions(ctx, ref_doctype, ref_name, content, MentionSource { doctype, name }, previous_content)` | `crates/karat-doc/src/collab/mentions.rs` | `desk/notifications.py:extract_mentions`/`notify_mentions`; mention grup lewat User Group, grup yang tidak ada mencatat pesan "User Group <id> not found" |
| Controller Comment `Ported` penuh; `add_comment(ctx, reference_doctype, reference_name: &Value, comment_type, text, comment_email, comment_by) -> FrappeResult<DocState>`, `add_attachment_comment`, `update_comment_in_doc(ctx, &DocState)`, `get_comments_from_parent`, `update_comments_in_parent`, `trim_comments`, `notify_change_key` | `crates/karat-doc/src/comment.rs` | `core/doctype/comment/comment.py`; `add_comment` = `Document.add_comment` (konsumen ToDo/DocShare S14, Like) |
| `DocTags::new(dt)` dengan `get_tags`, `add`, `remove`, `update`; `update_tags(ctx, dt, dn, tags)`, `unique_nonempty`, `new_tag_set`; Tag dan Tag Link `Plain` | `crates/karat-doc/src/tags.rs` | `desk/doctype/tag/tag.py`; DocType tanpa kolom `_user_tags` (DDL `setup`) D-4 S-DOC-12 |
| `toggle_like(ctx, doctype, name, &LikeAdd) -> FrappeResult<()>`, `LikeAdd::{Str, Bool}` | `crates/karat-doc/src/like.rs` | `desk/like.py:_toggle_like` + `add_comment` Like; kolom `_liked_by` hilang D-4 S-DOC-12 |
| `Version.onload` no-op `Internal(Load)` | `crates/karat-doc/src/version.rs` (hunk) | `html_diffs` di luar no-op D-4 S-DOC-12 |
| `get_docinfo(ctx, &Document, &DocMeta) -> FrappeResult<Json>`, `get_communications_rows(ctx, doctype, name, start, limit)`, `get_document_comments`, `add_comments`, `log_key` | `crates/karat-desk/src/form/docinfo.rs` | `desk/form/load.py:get_docinfo`, `_get_communications`, `add_comments`; method `frappe.desk.form.load.{get_docinfo, get_communications}` |
| Method `frappe.desk.form.utils.{add_comment, update_comment, update_comment_publicity, get_next}` | `crates/karat-desk/src/timeline/form_utils.rs` | `desk/form/utils.py` |
| Method `frappe.desk.doctype.tag.tag.{add_tag, add_tags, remove_tag, get_tags, get_tagged_docs, get_documents_for_tag, get_tags_list_for_awesomebar}` | `crates/karat-desk/src/timeline/tag.rs` | DEV-50 untuk `get_tagged_docs`/`get_documents_for_tag` |
| Method `frappe.desk.like.toggle_like` | `crates/karat-desk/src/timeline/like.rs` | T-4 (`add` `true`) |
| Method `frappe.desk.search.get_names_for_mentions` | `crates/karat-desk/src/search/mentions.rs` | cache `users_for_mentions`/`user_groups` |
| Method `frappe.desk.doctype.notification_log.notification_log.{get_notification_logs, mark_as_read, mark_all_as_read, trigger_indicator_hide}`, `frappe.desk.doctype.notification_settings.notification_settings.set_seen_value`, `frappe.desk.doctype.event.event.get_events` | `crates/karat-desk/src/misc/notification_log.rs` | `get_events` (R0B-1) dengan resolusi Event berulang dan `http_cache` GET; `filters` tidak kosong D-4 S-HTTP-02, tanggal non-ISO D-4 S-DOC-15 |

## 2. Cara uji

```sh
export PATH=$HOME/.cargo/bin:$PATH
cargo test -p karat-core --lib markdown          # korpus markdown2 348 kasus (markdown::corpus_tests) + unit
cargo test -p karat-core --lib html::soup        # golden bs4 4.13.5 (find_all_class, atribut ganda, \x1c..\x1f)
cargo test -p karat-doc --lib comment            # trim/_comments, notify_change_key
cargo test -p karat-doc --lib dispatch           # Comment Ported penuh, Version.onload Internal(Load)
cargo test -p karat-desk --lib timeline          # form_utils, tag, like
cargo test -p karat-desk --lib notification_log  # add_months, resolusi Event berulang
```

Skenario terhadap OE (prosedur [handoff-s02.md](handoff-s02.md) "Prosedur OE terbukti"): `serve` + `worker` +
`socketio`, DB pristine `karat_m5s19_pristine`, env `DIFFTEST_RESET=all`, `DIFFTEST_PRISTINE_DB`,
`DIFFTEST_KARAT_SITES`. Karat pribadi butuh `karat worker` di samping `karat serve` (job `make_notification_logs`
untuk mention dan assignment). Self-check: `karat-difftest --self-check --only write/timeline/<nama>` (OE); OE vs
Karat: tanpa `--self-check` dengan `DIFFTEST_KARAT_URL=http://127.0.0.1:19319`. Skenario realtime:
`karat-difftest --self-check-target karat --only-exact desk/realtime/timeline_comment_events` (Karat vs Karat; runner
belum membaca `DIFFTEST_ORACLE_SOCKETIO`, jadi sisi oracle hanya lewat nginx 8020 di jendela).

Noise lingkungan: dbdiff run OE vs Karat yang pertama sesudah self-check bisa beda di `tabUser.last_active`/`last_ip`
(self-check mengubah `tabUser` OE; `Session.update` di-throttle 600 detik). Pulihkan kedua DB lebih dulu
(`karat-difftest reset-db --target karat_m5s19_oe|karat_m5s19 --pristine karat_m5s19_pristine`) untuk run otoritatif;
tanpa itu ulangi sekali dan catat.

Spec (acceptance 4):

```sh
# Karat dua proses (19319 + 19419 + worker), DB pribadi:
cd e2e && TARGET=karat KARAT_URL=http://karat.localhost:19319 KARAT_URL_B=http://karat.localhost:19419 \
  E2E_KARAT_DB=karat_m5s19 scripts/res-lock.sh run playwright -- npx playwright test --project desk \
  tests/desk-timeline.spec.ts tests/desk-timeline-two.spec.ts
# Oracle hidup (penjaga counter aktif; tes lonceng dilewati di luar jendela):
scripts/res-lock.sh run playwright -- scripts/e2e-oracle-local.sh tests/desk-timeline.spec.ts \
  tests/desk-timeline-two.spec.ts --project desk
```

OE tidak bisa menjalankan kedua spec: desk OE memakai socket.io satu origin (gunicorn 404, `window.dev_server` mati),
padahal timeline dan lonceng hanya terisi lewat realtime.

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
| `e2e/tests/desk-timeline.spec.ts` | - | Karat 19319 1/1, oracle hidup 1/1 (counter tetap, tanpa sisa) | acceptance 4 a, b, c, like, hapus comment |
| `e2e/tests/desk-timeline-two.spec.ts` | - | Karat dua proses 2/2, oracle hidup tes 1 lulus + tes 2 dilewati | tes 2 (lonceng, `mark_all_as_read`) oracle: jendela G3 |

Semua skenario `write/` dan `desk/` S19 tidak pernah dijalankan ke oracle hidup (self-check hanya OE; skenario baca
`read/timeline/*` dijalankan ke oracle hidup dengan penjaga counter).

### Untuk jendela G3 (skenario dan spec S19)

Daftar: `write/timeline/{comment,comment_delete,comment_mention,comment_image,like}` (shared, menulis Comment/File/
Notification Log `e2e-`), `write/timeline/{tag,notification_read}` (`isolation: reset`), `desk/timeline_form` (menulis
`_seen`/Comment/Tag Link/DocShare atas seed `kt5-timeline-*`), `desk/realtime/timeline_comment_events` (sisi oracle belum
pernah di-self-check), dan tes 2 `desk-timeline-two.spec.ts` (lonceng, butuh `KARAT_ORACLE_WINDOW`). Perkiraan: skenario
non-realtime self-check + oracle vs Karat ±4 menit (tiap skenario < 15 detik di OE, reset 2 kali per skenario `reset`);
realtime self-check oracle + oracle vs Karat ±2 menit; spec ±1 menit; total ±7 menit di luar pemulihan oracle gerbang.

```sh
source scripts/harness.sh
oracle_window_begin G3-wave3            # atau ambil alih jendela gerbang yang sedang berjalan
export KARAT_ORACLE_WINDOW="$(oracle_window_token)"
S19="--only write/timeline/comment --only write/timeline/comment_delete --only write/timeline/comment_mention \
  --only write/timeline/comment_image --only write/timeline/like --only write/timeline/tag \
  --only write/timeline/notification_read --only desk/timeline_form --only desk/realtime/timeline_comment_events"
# 1. Self-check oracle (realtime lewat nginx 8020, satu origin oracle.localhost; worker oracle wajib hidup):
DIFFTEST_RESET=all karat-difftest --self-check $S19
# 2. Oracle vs Karat gerbang (+ `karat worker`, KARAT_JOBS_BACKEND=redis):
DIFFTEST_RESET=all karat-difftest $S19
# 3. Tes lonceng di run berpemulihan (TARGET=oracle, token jendela aktif):
scripts/e2e-oracle-local.sh tests/desk-timeline-two.spec.ts --project desk
# 4. Pemulihan oracle (Notification Settings `seen` user_limited, `_seen`/Tag Link seed, Comment/File e2e-):
#    restore_oracle + verify-v5 + counters --compare, lalu oracle_dirty_clear dan oracle_window_end.
```

Yang diharapkan di skenario realtime: `docinfo_update` `comments` `add`/`update`/`delete` dan `like_logs` dengan `match`
nama dokumen; mention user_limited: `docinfo_update` plus `notification` (event tanpa nama dokumen, langkah tanpa
`match`, `require` keduanya) sesudah worker menjalankan `make_notification_logs`; mention user_perm (tanpa akses baca)
`forbid` `notification`; tag tanpa event; `trigger_indicator_hide` mengirim `indicator_hide` ke user sesi. Bila
self-check oracle gagal karena selisih nyata, skenario diperbaiki lewat `-s S19` atau G3, bukan dilonggarkan.

## Registri

Untuk agen gerbang G3 (baris multi-tahap M5-D19 b, M5-D22 a); baris milik S19 sendiri (S-DESK-09 `c703cc8`, DEV-50
`77e7b88`, bagian docinfo S-DOC-10) sudah di-commit S19:

- **S-DOC-12**: Comment keluar dari daftar `Unported` (controller `Ported` penuh, `ca9e1a0`); Tag dan Tag Link `Plain`
  (`tags::register`). Lokasi baru: `crates/karat-doc/src/like.rs` (`_toggle_like` untuk DocType tanpa kolom
  `_liked_by`: DDL `add_column(doctype, "_liked_by", "Text")` lalu ulang, atau `_liked_by` berisi teks yang bukan JSON
  list), `crates/karat-doc/src/tags.rs`
  (`DocTags.setup()` = DDL `add_column(dt, "_user_tags", "Data")` untuk DocType tanpa kolom), dan
  `crates/karat-doc/src/version.rs` (`Version.onload` yang membuat `html_diffs` lewat `difflib.HtmlDiff.make_table`
  atau gagal di Python karena bentuk `data` di luar dict/list). Lokasi `comment.rs` (`_comments` berisi JSON sah bukan list dict) sudah ada; nama
  lokasinya kini `crates/karat-doc/src/comment.rs:get_comments_from_parent` (komentar `STUB S-DOC-12`). Saat ini
  `stub_registry` gagal di `registri_dan_kode_sinkron_dua_arah` untuk ketiga lokasi baru ini.
- **S-HTTP-02**: lokasi baru `crates/karat-desk/src/misc/notification_log.rs:get_events` (`filters` tidak kosong =
  `get_filters_cond("Event", filters, [])`, cabang kondisi bebas pengurai Python). Method yang kini ada (sapuan):
  `frappe.desk.form.utils.{add_comment, update_comment, update_comment_publicity, get_next}`,
  `frappe.desk.doctype.tag.tag.{add_tag, add_tags, remove_tag, get_tags, get_tagged_docs, get_documents_for_tag,
  get_tags_list_for_awesomebar}`, `frappe.desk.like.toggle_like`, `frappe.desk.search.get_names_for_mentions`,
  `frappe.desk.doctype.notification_log.notification_log.{mark_as_read, mark_all_as_read, trigger_indicator_hide}`,
  `frappe.desk.doctype.notification_settings.notification_settings.set_seen_value`,
  `frappe.desk.doctype.event.event.get_events`, `frappe.desk.form.load.get_communications`.
- **S-DOC-15** (bukan path S19): lokasi baru `crates/karat-desk/src/misc/notification_log.rs:getdate_arg` (`getdate`
  argumen `start`/`end` `get_events` berupa teks tanggal non-ISO, `dateutil.parser.parse`); `stub_registry` gagal untuk
  lokasi ini sampai baris diperbarui.
- **S-HTTP-21 (a)**: tidak berubah; `Document.add_comment` lewat `run_doc_method` tetap D-4 di `ops.rs:run_method_on`
  (permintaan 2). Hunk `rest/mod.rs:doc_attr` milik S19 tidak perlu diubah (sudah menjawab `Whitelisted`).
- **S-DOC-10** (catatan untuk gerbang M5): sisa D-4 baris ini (`additional_timeline_content` terdaftar, judul link Single,
  `_seen` bukan list, `view_log.deferred_insert()` maintenance mode) masih bertanda "Dihapus di" M5; di gerbang
  `KARAT_STUB_GATE=M5` baris ini perlu diputuskan (port atau pindah milestone lewat keputusan, M5-D19 d), bukan oleh S19.
- **DEV-14** (bukan ID S19, temuan): teksnya menyebut oracle tidak punya baris `tabNotification Log`; sejak
  `write/timeline/notification_read` (fixture v5 dan skenario S19) ada baris yang dibandingkan dengan `unordered_keys`
  `body.message.notification_logs[*]`. Teks DEV-14 perlu disegarkan pemiliknya.

## Notice

Untuk `THIRD_PARTY_NOTICES.md` (diterapkan G3, M5-D22 a):

1. Ganti judul dan kalimat pembuka bagian BeautifulSoup4: port pindah ke `crates/karat-core/src/html/soup.rs`
   (`b77768f`; `crates/karat-desk/src/www/env.rs` kini hanya memakainya) dan juga dipakai
   `crates/karat-doc/src/collab/mentions.rs` (`soup.find_all(class_="mention")`). Teks lisensi tidak berubah.
2. Bagian baru (butir "markdown2 2.5.5 (MIT)" di inventaris "Pustaka yang perilakunya ditiru" lalu dicoret dari daftar
   "bagian ditambahkan tahap"):

````markdown
## markdown2 2.5.5 (`crates/karat-core/src/markdown/`)

Subset konversi Markdown di `crates/karat-core/src/markdown/` (paragraf, hard break, judul ATX dengan `header-ids`,
daftar rapat, code span, escape `&`, dan emphasis `GFMItalicAndBoldProcessor`) diterjemahkan dari `markdown2.py`
2.5.5 dengan extras yang dipakai `frappe/utils/data.py:md_to_html`, versi yang terpasang di interpreter oracle;
korpus emas `crates/karat-core/tests/data/markdown2_corpus.jsonl` adalah keluaran markdown2 itu atas masukan uji
(`oracle/scripts/gen_markdown2_corpus.py`). Tidak ada berkas sumber markdown2 yang disalin. Teks lisensi, disalin
dari `markdown2-2.5.5.dist-info/LICENSE.txt` di interpreter oracle (bagian yang berlaku untuk paket sumber):

```text
This implementation of Markdown is licensed under the MIT License:

    The MIT License

    Copyright (c) 2012 Trent Mick
    Copyright (c) 2010 ActiveState Software Inc.

    Permission is hereby granted, free of charge, to any person obtaining a
    copy of this software and associated documentation files (the
    "Software"), to deal in the Software without restriction, including
    without limitation the rights to use, copy, modify, merge, publish,
    distribute, sublicense, and/or sell copies of the Software, and to permit
    persons to whom the Software is furnished to do so, subject to the
    following conditions:

    The above copyright notice and this permission notice shall be included
    in all copies or substantial portions of the Software.

    THE SOFTWARE IS PROVIDED "AS IS", WITHOUT WARRANTY OF ANY KIND, EXPRESS
    OR IMPLIED, INCLUDING BUT NOT LIMITED TO THE WARRANTIES OF
    MERCHANTABILITY, FITNESS FOR A PARTICULAR PURPOSE AND NONINFRINGEMENT. IN
    NO EVENT SHALL THE AUTHORS OR COPYRIGHT HOLDERS BE LIABLE FOR ANY CLAIM,
    DAMAGES OR OTHER LIABILITY, WHETHER IN AN ACTION OF CONTRACT, TORT OR
    OTHERWISE, ARISING FROM, OUT OF OR IN CONNECTION WITH THE SOFTWARE OR THE
    USE OR OTHER DEALINGS IN THE SOFTWARE.
```
````

Sisa berkas `LICENSE.txt` hanya menyebut berkas repositori subversion markdown2 (perf/test) yang tidak ada di paket
sumber dan tidak dipakai Karat. Tidak ada dependency Cargo baru.

## Upstream map

| Upstream | Karat |
| --- | --- |
| `frappe/core/doctype/comment/comment.py` (`Comment.validate`, `after_insert`, `on_update`, `on_trash`, `notify_change`, `remove_comment_from_cache`, `update_comment_in_doc`, `get_comments_from_parent`, `update_comments_in_parent`, `get_document_comments`) | `crates/karat-doc/src/comment.rs`, `crates/karat-desk/src/form/docinfo.rs` |
| `frappe/desk/notifications.py:extract_mentions`, `notify_mentions` | `crates/karat-doc/src/collab/mentions.rs` |
| `frappe/desk/doctype/tag/tag.py` (`DocTags`, `add_tag`, `add_tags`, `remove_tag`, `get_tags`, `get_tagged_docs`, `get_documents_for_tag`, `get_tags_list_for_awesomebar`, `update_tags`, `delete_tags_for_document`) | `crates/karat-doc/src/tags.rs`, `crates/karat-desk/src/timeline/tag.rs` |
| `frappe/desk/like.py` (`toggle_like`, `_toggle_like`, `add_comment`) | `crates/karat-doc/src/like.rs`, `crates/karat-desk/src/timeline/like.rs` |
| `frappe/desk/form/utils.py` (`add_comment`, `update_comment`, `update_comment_publicity`, `get_next`, `_sort_field_fallback`) | `crates/karat-desk/src/timeline/form_utils.rs` |
| `frappe/desk/form/load.py` (`get_docinfo` bagian Comment/Communication, `add_comments`, `_get_communications`, `get_communications`, `get_communication_data`) | `crates/karat-desk/src/form/docinfo.rs` |
| `frappe/desk/search.py:get_names_for_mentions`, `get_users_for_mentions`, `get_user_groups` | `crates/karat-desk/src/search/mentions.rs` |
| `frappe/desk/doctype/notification_log/notification_log.py` (`mark_as_read`, `mark_all_as_read`, `trigger_indicator_hide`), `notification_settings.py:set_seen_value`, `frappe/desk/doctype/event/event.py:get_events` (resolusi Event berulang) | `crates/karat-desk/src/misc/notification_log.rs` |
| `frappe/core/doctype/version/version.py:Version.onload` | `crates/karat-doc/src/version.rs` |
| `frappe/utils/__init__.py:markdown`, `frappe/utils/data.py:md_to_html`, markdown2 2.5.5 (`Markdown.convert`, `_do_headers`, `_do_lists`, `_do_code_spans`, `GFMItalicAndBoldProcessor`) | `crates/karat-core/src/markdown/` |
| BeautifulSoup 4.13.5 `html.parser` (`find_all(class_=...)`) | `crates/karat-core/src/html/soup.rs` |

## Ukuran

Produksi S19 (tanpa modul uji) sekitar 4.000 baris di luar port BeautifulSoup yang dipindah (±915 baris, dengan
`find_all_class` dan perbaikan pemecah atribut ±70 baris baru): `karat-core/src/markdown` ±900, `karat-doc`
comment/tags/like/mentions ±1.100 (comment ±500, sebagian besar baru sejak `Ported` penuh), `karat-desk`
form_utils/tag/like/mentions/notification_log/docinfo ±1.990 (docinfo ±610 termasuk bagian lama gelombang 1).
Plan bagian 8: 1.950-2.300, jadi ±1,7 kali batas atas (±2,1 kali batas bawah), di bawah ambang 3 kali CLAUDE.md dan
ambang pemantauan 2 kali batas atas (plan, tabel risiko "Ukuran melebihi perkiraan"). Penyebabnya: `get_events` dengan resolusi Event
berulang (R0B-1, tidak ada di perkiraan awal), `get_next` dengan `_sort_field_fallback`, dan emphasis markdown2 port
penuh (subset paling kecil yang lulus korpus). Uji: korpus 348 kasus, uji unit ±800 baris (termasuk golden soup yang ikut pindah ±230), 14 skenario ±2.000 baris
YAML, 2 spec ±470 baris.

## Lingkungan

- Worktree `target/wt-s19` dengan `CARGO_TARGET_DIR=target/wt-s19-target`, dimajukan ke HEAD `main` per putaran build
  (skrip sinkron di scratch: `checkout --detach <SHA main>` lalu salin path S19; `checkout --detach HEAD` di worktree
  memakai HEAD worktree sendiri, sehingga binary sempat basi dan `add_comment` 501 sampai diperbaiki).
- Karat pribadi 19319 + 19419 + `karat worker` (DB `karat_m5s19` dari snapshot v5, `KARAT_DB_MAX_CONNECTIONS=4`).
  OE `karat-m5-s19-oe-*` 19719/19819/19919 (DB `karat_m5s19_oe`, pristine `karat_m5s19_pristine`, slot `oe` lewat
  `res-lock.sh hold`, heartbeat latar) dengan worker dan socket.io (socket.io OE tidak dipakai runner, lihat Cara uji).
- G2-fix-c (runner membaca `DIFFTEST_ORACLE_SOCKETIO`) belum masuk selama tahap (`51bf546` adalah G2-fix lain), jadi
  pembandingan realtime ke oracle diserahkan ke jendela G3.
- Oracle hidup hanya dibaca skenario `read/timeline/*` dan spec acceptance 4 lewat `scripts/e2e-oracle-local.sh`
  (penjaga counter 74 nilai tetap); satu probe `research-m5-s19-probe` di OE (bukan oracle hidup) untuk memastikan
  perilaku `add_tag` user_perm. Sisa di oracle hidup sesudah spec hanya baris `tabDeleted Document` untuk dokumen KT
  Simple `e2e-` dan Comment-nya yang dihapus (M5-D5 b; dipulihkan di jendela gerbang).
- Disk root ±9,2 GB bebas di akhir tahap (scratch binary di root).
