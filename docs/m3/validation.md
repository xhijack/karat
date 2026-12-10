# M3 riset: validasi, koersi, default (FR-DOC-3, FR-DOC-4, FR-DOC-5, FR-DOC-10)

Upstream: frappe `v16.63.1` (`reference/frappe`, commit `042b589`). Oracle: `oracle.localhost:8020` (Python 3.14,
nh3 0.3.7 = ammonia 4.1.4 + html5ever 0.39.0, MariaDB 11.8). Diriset 8 Desember 2026 terhadap HEAD Karat saat itu.
Catatan ini melengkapi [lifecycle.md](lifecycle.md) (urutan hook, submit/cancel/amend/delete, Version) dan
[../m1/document.md](../m1/document.md) (insert/update KT Simple di M1). Yang sudah dijelaskan di sana hanya dirujuk.

Penanda verifikasi:

- **[O]** diverifikasi ke oracle lewat HTTP (curl, token atau sesi Administrator) dan dicek ke MariaDB.
- **[OC]** diverifikasi lewat `bench console` oracle di dalam transaksi yang di-rollback. Meta yang ditambal di
  memori proses console (mis. `fetch_from` sementara) ditandai "meta tambalan". Setelah tiap skrip, jumlah baris
  `research-val%` dan counter `tabSeries` dicek kembali seperti semula.
- **[S]** hanya dari membaca source.
- **[K]** diamati pada binary Karat HEAD (`target/debug/karat`, 8 Des 08:09) dengan DB pribadi `karat_m3val` (sudah
  dihapus).

**Catatan penutupan M3 (S16, 10 Desember 2026).** Temuan perilaku upstream di sini tetap berlaku; pernyataan [K] dan
status stub adalah keadaan 8 Desember dan sudah basi. Keadaan akhir butir bagian 4.1:

- W1 (ammonia, `_sanitize_content`) dan W2 (sanitasi Guest): S5/S10/S13; S-HTTP-15 (`1afb015`), S-DOC-05
  (`f2dd676`), S-HTTP-11 (`2d8d021`, K7 `spawn_blocking`) dihapus. Selisih nh3/ammonia: DEV-27, kedalaman JSON DEV-28.
- W3/W4 (permlevel tulis, mask, default `:DocType`/list): S9; S-DOC-02 dihapus (`85ec471`). Errata E-13.
- W5/W6 (`fetch_from`, Link ke Single, Link child, `CancelledLinkError`): S9 (`83ca1c9`).
- W7, W10–W13 (opsi Data, JSON/Read Only/list, urutan child, Password, repr non-ASCII): S10 (`f2dd676`) dan S17 (K13
  list/dict nyata, S-DOC-07 dihapus `b6e682e`). Password: errata E-14, DEV-21.
- W8 (docstatus `int()`, transisi): S6 (`fe9dad2`, M3-D6). W9 (error DB tulis 409/417): S7 (`c1670c8`, M3-D9).
- S-DOC-04 dihapus (`e641409`); bagian 4.2 menjadi: Phone → S-DOC-13 (M7, pengecualian biaya bernama ADR 0003), Code
  Python → S-DOC-14 (M6), data URL Text Editor → S-DOC-17 (M4), `get_datetime` non-ISO → S-DOC-15 (M5, pengecualian
  biaya bernama), Link ke DocType virtual → S-DOC-16 (M7, bukan M6 seperti usul bagian 4.2).

Registri berlaku: [docs/stubs.md](../stubs.md); antarmuka: [interfaces.md](interfaces.md).

## 0. Ringkasan temuan

1. **Sanitasi HTML berlaku untuk semua field string**, bukan hanya Text Editor: Data, Small Text, Long Text, HTML
   Editor, Markdown Editor, Color, Autocomplete, Read Only, Password juga. Pengecualian: `ignore_xss_filter`,
   Data/Small Text/Text ber-opsi Email, Attach, Attach Image, Barcode, Code, JSON, dokumen cancelled, dan field
   terkunci saat `update_after_submit` [O][OC]. Nilai yang JSON valid atau tanpa tag (`a < b > c`) tidak disentuh.
2. **nh3 adalah ammonia**: oracle memakai nh3 0.3.7 yang di-build dengan **ammonia 4.1.4 dan html5ever 0.39.0**
   (string versi diekstrak dari `nh3.abi3.so`). Pemetaan argumen nh3 ke `ammonia::Builder` dibaca dari source nh3
   v0.3.7. Paritas byte demi byte realistis bila Karat mematok versi yang sama dan memakai allowlist yang sama
   (168 tag, 161 atribut generik, 142 atribut SVG, 728 properti CSS dari `bleach_allowlist`, lisensi BSD).
3. **Urutan validasi membuat bug yang terlihat dari luar**: mandatory dicek **sebelum** sanitasi, jadi
   `title="<script>x</script>"` lolos mandatory lalu tersimpan `""` [OC]. Panjang dicek **sesudah** sanitasi, jadi
   `&` yang di-escape menjadi `&amp;` bisa memicu `CharacterLengthExceededError` [OC]. Password disanitasi sebelum
   dienkripsi ke `__Auth` [OC].
4. **`clean_html` dijalankan pada setiap `msgprint`** (termasuk pesan `throw`): `<script>` dan isinya dibuang, tag
   lain di luar daftar dibuang tanpa isinya, `&` menjadi `&amp;`, `\r\n` menjadi `\n`. Field `exception` tetap
   teks mentah [O]. Karat saat riset meng-escape `<script>` (S-HTTP-15) sehingga `_server_messages` berbeda [K]; sama
   dengan oracle sejak `1afb015` (DEV-27 untuk selisih nh3).
5. **FR-DOC-4 diam-diam**: field permlevel tanpa hak `write` dikembalikan ke nilai template (dokumen baru) atau ke
   nilai DB `FOR UPDATE` (update), tanpa error dan tanpa pesan [O]. Ini juga yang menjaga field yang tidak
   terbaca user dari tertimpa `NULL` oleh semantik overwrite savedocs.
6. **Link ke DocType Single hanya sah bila nilainya persis nama DocType**; nilai lain menghasilkan
   `MySQLdb.ProgrammingError (1146, "Table '<db>.tabKT Single' doesn't exist")` 500 [O]. Karat saat riset menerima
   nilai apa pun (bug di `save.rs:validate_links`); diperbaiki S9 (`83ca1c9`).
7. **Link yang gagal di-null-kan sebelum error dilempar**, dan Dynamic Link diproses setelah semua Link: Link
   `ref_doctype="Nope"` membuat Dynamic Link `ref_name` melempar `Ref DocType must be set first`, bukan
   `Could not find` [O].
8. **Duplikat**: nama ganda `DuplicateEntryError` **409** (msgprint "Duplicate Name", tanpa `raise_exception`),
   unique index lain `UniqueValidationError` **417** ("Title must be unique", msgprint polos). `exception` memuat
   repr tuple `('KT Parent', 'KTP-00013', IntegrityError(1062, "Duplicate entry ... for key 'title'"))` [O].
9. **Transisi docstatus** tanpa `_server_messages`: `DocstatusTransitionError` dan `ValidationError` dilempar
   langsung, bukan lewat `throw`. `docstatus=3` memberi `('Invalid docstatus', 3)`; `"abc"` memberi `ValueError`
   500 [O]. Karat saat riset menulis `Invalid docstatus` dan memakai `cint` (bug); diperbaiki S6 (`fe9dad2`, M3-D6).
10. **Default**: Select tanpa default memakai opsi pertama (bisa `""`), `Today` (persis, peka huruf), `now`/`Now`
    (Datetime/Time, tidak peka huruf), `__user`, `:DocType` (global default atau field parent), default user hanya
    untuk Link bukan ke User, default User Permission `is_default` menang [OC]. Template tidak dipakai untuk
    `title_field`.
11. **`fetch_from` terjadi di `_validate_links`**, termasuk nilai `None` saat Link tidak valid, dan menimpa nilai
    klien kecuali `fetch_if_empty` dengan nilai truthy. Sumber Text Editor ke target Data/Small Text/Text melewati
    `unescape_html(strip_html(v))` [OC]. **Fixture tidak punya satu pun field `fetch_from`**, `set_only_once`,
    `non_negative`, `precision`, `ignore_xss_filter`, default `Today/now/__user`: difftest FR-DOC-5 butuh fixture v3.
12. **Tidak ada pembulatan presisi saat simpan** di base `Document` (hanya `round_floats_in` controller). Presisi
    per field (Currency 2 dari `number_format`, Float/Percent 3 dari `float_precision`) hanya dipakai format
    Version/print [OC]. Koersi `get_valid_dict` tanpa presisi: `pct="50%"` jadi `0.0`, `count="12abc"` jadi `0`,
    `"2,5"` jadi `25.0` (koma selalu dibuang; `flt` [S], nilai in-memory `"2,5"` [OC]).
13. **Password**: `_save_passwords` menulis `__Auth` (Fernet, `encrypted=1`, upsert) dan mengganti nilai kolom
    dengan `*` sebanyak panjangnya; nilai kosong menghapus baris `__Auth` [OC]. Karat sudah punya dekripsi Fernet
    (`karat-auth/src/crypto.rs`); enkripsi tinggal sedikit.
14. **Efek samping Redis yang tidak terlihat di DB**: `notify_link_count` (sampel 10% request HTTP) menulis
    `_link_count` di Redis; flush ke kolom `idx` hanya lewat scheduler, dan scheduler oracle mati
    (`System Settings.enable_scheduler=0`, semua `last_execution` NULL) [O]. Aman ditunda.

---

## 1. Sumber upstream yang dibaca

Path relatif ke `reference/frappe/frappe/`. `model/base_document.py` di v16 hanya re-export; semua ada di
`model/document.py`.

| Path | Fungsi / simbol | Baris |
| --- | --- | --- |
| `model/document.py` | `insert` (posisi tiap validasi) | 677-766 |
| `model/document.py` | `_save` (posisi tiap validasi) | 798-857 |
| `model/document.py` | `get_latest` | 630-634 |
| `model/document.py` | `_validate` (urutan parent lalu child) | 1072-1102 |
| `model/document.py` | `_validate_non_negative`, `_fix_rating_value` | 1104-1134 |
| `model/document.py` | `validate_set_only_once`, `is_child_table_same` | 1147-1204 |
| `model/document.py` | `apply_fieldlevel_read_permissions`, `copy_with_fieldlevel_read_permissions` | 1206-1246 |
| `model/document.py` | `_restore_masked_fields_from_db` | 1262-1292 |
| `model/document.py` | `validate_higher_perm_levels`, `get_permlevel_access`, `get_permissions` | 1294-1342 |
| `model/document.py` | `_set_defaults` | 1344-1359 |
| `model/document.py` | `check_if_latest`, `check_docstatus_transition`, `_check_transition_permission` | 1361-1437 |
| `model/document.py` | `validate_update_after_submit` | 1451-1463 |
| `model/document.py` | `_validate_mandatory` | 1465-1486 |
| `model/document.py` | `_validate_links`, `_prefetch_link_values`, `_get_link_names_to_prefetch` | 1488-1542 |
| `model/document.py` | `run_before_save_methods` | 1712-1742 |
| `model/document.py` | `update_if_missing` | 2402-2414 |
| `model/document.py` | `get_valid_dict` | 2603-2688 |
| `model/document.py` | `docstatus` property (`DocStatus(value or 0)`) | 2737-2751 |
| `model/document.py` | `db_insert` (PK vs unique), `_handle_hash_conflict` | 2822-2918 |
| `model/document.py` | `db_update` (`is_data_too_long`, unique) | 2920-2963 |
| `model/document.py` | `show_unique_validation_message`, `get_field_name_by_key_name`, `get_label_from_fieldname` | 2973-3029 |
| `model/document.py` | `_fix_numeric_types` | 3040-3053 |
| `model/document.py` | `_get_missing_mandatory_fields` | 3055-3099 |
| `model/document.py` | `get_invalid_links` | 3101-3150 |
| `model/document.py` | `_get_link_doctype`, `_get_link_values_to_fetch`, `_get_link_values`, `set_fetch_from_value` | 3152-3222 |
| `model/document.py` | `_validate_selects` | 3224-3252 |
| `model/document.py` | `_validate_data_fields` | 3254-3298 |
| `model/document.py` | `_validate_constants` (**tidak dipanggil di mana pun**, kode mati) | 3300-3322 |
| `model/document.py` | `_validate_length`, `throw_length_exceeded_error` | 3324-3394 |
| `model/document.py` | `_validate_code_fields`, `_sync_autoname_field` | 3359-3379 |
| `model/document.py` | `_validate_update_after_submit` | 3396-3431 |
| `model/document.py` | `_sanitize_content` | 3433-3473 |
| `model/document.py` | `_save_passwords`, `is_dummy_password` | 3475-3506 |
| `model/document.py` | `precision` | 3508-3535 |
| `model/document.py` | `reset_values_if_no_permlevel_access`, `get_value`, `cast` | 3610-3663 |
| `model/document.py` | `_extract_images_from_text_editor` | 3665-3670 |
| `model/document.py` | `max_positive_value` | 79 |
| `model/__init__.py` | `data_fieldtypes`, `float_like_fields`, `datetime_fields`, `display_fieldtypes`, `numeric_fieldtypes`, `optional_fields`, `table_fields` | 8-103 |
| `model/meta.py` | `get_link_fields`, `get_data_fields`, `get_phone_fields`, `get_masked_fields`, `get_select_fields`, `get_code_fields`, `get_set_only_once_fields` | 183-242 |
| `model/meta.py` | `get_fields_to_fetch`, `_fields_to_fetch_by_link`, `_link_fields_to_validate` | 338-363 |
| `model/meta.py` | `get_high_permlevel_fields` | 680-686 |
| `model/meta.py` | `get_field_precision`, `get_precision_from_currency_format`, `get_default_df` | 940-980 |
| `model/create_new.py` | `get_new_doc`, `make_new_doc`, `set_user_and_static_default_values`, `get_user_default_value`, `get_static_default_value`, `validate_value_via_user_permissions`, `set_dynamic_default_values`, `user_permissions_exist`, `get_default_based_on_another_field` | 18-182 |
| `model/utils/link_count.py` | `notify_link_count`, `flush_local_link_count`, `update_link_count` | 1-87 |
| `defaults.py` | `get_user_default`, `not_in_user_permission`, `get_defaults`, `get_global_default`, `set_default` | 19-175 |
| `core/doctype/session_default_settings/session_default_settings.py` | `get_session_default_values`, `set_session_default_values`, `clear_session_defaults` | 28-61 |
| `utils/html_utils.py` | `clean_html`, `clean_email_html`, `has_html_tags`, `sanitize_html`, `sanitize_svg`, `is_json`, `unescape_html`, allowlist `acceptable_elements`/`mathml_elements`/`svg_elements`/`acceptable_attributes`/`svg_attributes` | 1-776 |
| `utils/messages.py` | `msgprint` (`clean_html` per pesan) | 11-120 |
| `utils/__init__.py` | pola `PHONE_NUMBER_PATTERN`, `PERSON_NAME_PATTERN`, `EMAIL_MATCH_PATTERN`, `MULTI_EMAIL_STRING_PATTERN` | 42-54 |
| `utils/__init__.py` | `validate_phone_number_with_country_code`, `validate_phone_number`, `validate_name`, `validate_email_address`, `split_emails`, `validate_url`, `validate_iban`, `is_valid_iban` | 185-365 |
| `utils/data.py` | `get_datetime`, `nowdate`, `nowtime`, `flt`, `cint`, `rounded`, `_bankers_rounding*`, `_round_away_from_zero`, `cast_fieldtype`, `get_currency_precision`, `validate_python_code`, `strip_html` | 111-2860 |
| `utils/defaults.py` | `get_not_null_defaults` | 4 |
| `utils/password.py` | `set_encrypted_password`, `remove_encrypted_password`, `delete_all_passwords_for`, `encrypt`, `decrypt`, `get_encryption_key` | 51-252 |
| `utils/formatters.py` | `format_value` (presisi Currency/Float/Percent) | 26-152 |
| `client.py` | `set_value`, `insert`, `save`, `insert_doc` | 183-257, 538-555 |
| `__init__.py` | `is_whitelisted` (sanitasi `form_dict` Guest) | 485-503 |
| `exceptions.py` | `ValidationError` 417, `NameError` 409, `DuplicateEntryError(NameError)`, `MandatoryError`, `NonNegativeError`, `CannotChangeConstantError`, `CharacterLengthExceededError`, `UpdateAfterSubmitError`, `LinkValidationError`, `CancelledLinkError`, `DocstatusTransitionError`, `TimestampMismatchError`, `InvalidEmailAddressError`, `InvalidNameError`, `InvalidPhoneNumberError`, `UniqueValidationError` | 24-200 |
| `database/mariadb/database.py` | `is_duplicate_entry`, `is_data_too_long`, `is_primary_key_violation`, `is_unique_key_violation`, `type_map` | 55-218 |
| `hooks.py` | `scheduler_events` (`update_link_count` tiap 15 menit) | 279-298 |
| nh3 v0.3.7 `src/lib.rs` (GitHub, bukan repo ini) | `build_ammonia_from_config`, default `link_rel="noopener noreferrer"`, `strip_comments=True` | 239-380 |

---

## 2. Perilaku presisi

### 2.1 Posisi validasi dalam insert dan save

Diringkas dari `insert` (677-766) dan `_save` (798-857); urutan hook lengkap di [lifecycle.md](lifecycle.md) 2.3-2.5.

| # | Insert | Save (update) |
| --- | --- | --- |
| 1 | `_set_defaults` (template `new_doc`, `update_if_missing`) | `check_if_locked`, `_set_defaults` (hanya child baru) |
| 2 | `set_user_and_timestamp`, `set_docstatus` (**`DocStatus(value or 0)`**) | `_restore_masked_fields_from_db` |
| 3 | `check_permission("create")` | `check_permission("write", "save")` |
| 4 | `check_if_latest` → `check_docstatus_transition(0)` | `set_user_and_timestamp`, `set_docstatus`, `check_if_latest` (`FOR UPDATE`, `TimestampMismatchError`, transisi) |
| 5 | `_validate_links` (**termasuk `fetch_from`**) | `set_parent_in_children`, `set_name_in_children` |
| 6 | `before_insert`, `set_new_name`, `set_parent_in_children` | `validate_higher_perm_levels` |
| 7 | `validate_higher_perm_levels` | `_validate_links` (**termasuk `fetch_from`**) |
| 8 | `run_before_save_methods` (`validate` dkk., `set_title_field`) | `run_before_save_methods` |
| 9 | `_validate` | `_validate` bila `_action != "cancel"` |
| 10 | `db_insert` (PK → `DuplicateEntryError`, unique → `UniqueValidationError`) | `validate_update_after_submit` bila `_action == "update_after_submit"` |
| 11 |  | `db_update` (data too long → "Value Too Long", unique) |

Akibat urutan [S]: pada insert, `fetch_from` ke field permlevel tinggi dijalankan lalu di-reset; pada update, reset
dulu lalu `fetch_from` menimpanya. Nama dokumen sudah ada saat `_validate`, jadi pesan validasi memuat nama hash atau
nama seri baru (counter seri ikut di-rollback bila gagal) [O].

`_validate` (1072-1102), urutan persis:

1. Parent: `_validate_mandatory` (parent **dan semua child sekaligus**), `_validate_data_fields`,
   `_validate_selects`, `_validate_non_negative`, `_fix_rating_value`, `_validate_code_fields`,
   `_sync_autoname_field`, `_extract_images_from_text_editor`, `_sanitize_content`, `_save_passwords`,
   `validate_workflow`, `_validate_length`.
2. Per child (urutan `get_all_children`): `_validate_data_fields`, `_validate_selects`, `_validate_non_negative`,
   `_fix_rating_value`, `_validate_code_fields`, `_sync_autoname_field`, `_extract_images_from_text_editor`,
   `_sanitize_content(parent._action)`, `_save_passwords`, `_validate_length`.
3. Baru: `_user_tags`, `_assign`, `_liked_by`, `_seen` di-set `None`. Lama: `validate_set_only_once`.

Error panjang parent mendahului error panjang child [OC: KT Parent title 141 + item 141 → error Title]; menurut
urutan di atas, error Select child juga baru terjangkau setelah semua validasi parent lolos [S].

### 2.2 Mandatory (`_validate_mandatory`, `_get_missing_mandatory_fields`)

Sudah di-port M1 (document.md 2.11; `validate.rs:validate_mandatory`). Tambahan M3:

- Dilewati bila `flags.ignore_mandatory`. Tiap field `reqd=1` hilang bila nilai `None` atau `[]`, atau tidak punya
  konten: `strip_html(cstr(v)).strip()` kosong; Text Editor dan Code ber-opsi HTML dianggap berisi bila ada teks atau
  `<img`; Check selalu berisi.
- Child table: pesan `Error: <strong>KT Child</strong> Row #1: Value missing for: Item` per baris; DocType `istable`
  juga mewajibkan `parent` dan `parenttype` (label = nama field). Field Table `reqd` kosong: `Error: Data missing in
  table {label}`.
- Semua pesan di-`msgprint` tanpa indicator, lalu `MandatoryError("[{doctype}, {name}]: {fieldname, ...}")`. Fieldname
  bisa berulang: `[KT Parent, KTP-00018]: item, item` [OC].
- Contoh [OC]: Text Editor `<p><br></p>` hilang, `<p><img src='x'></p>` berisi; dua field wajib kosong → dua
  pesan dan `[KT Simple, 16uqi1l1og]: title, posting_date`.
- Bug yang harus ditiru: konten dicek pada nilai **sebelum** sanitasi. `title="<script>x</script>"` lolos lalu
  tersimpan `""`; `title="<script></script>"` gagal mandatory [OC].

### 2.3 Field Data ber-opsi dan Phone (`_validate_data_fields`)

Urutan: semua field fieldtype **Phone** dulu, lalu field **Data** dalam urutan meta. Field Data dilewati bila nilai
falsy atau `oldfieldtype` ada dan bukan `Data`.

| Validator | Aturan [S] | Pesan dan kelas [OC] |
| --- | --- | --- |
| Phone (fieldtype) | `phonenumbers.is_valid_number(parse(v))` tanpa region default. `NumberParseException.INVALID_COUNTRY_CODE` → pesan country code | `Please select a country code for field <strong>Phone</strong>.` (title `Country Code Required`) untuk `08123456789`, `+999123`, `62812345678`; `Phone Number <strong>abc</strong> set in field <strong>Phone</strong> is not valid.` (title `Invalid Phone Number`) untuk `abc`, `+62 812`; `InvalidPhoneNumberError` |
| Email | Lewati bila `owner in ("Administrator","Guest")` dan nilai juga salah satunya. `split_emails` (ganti `\t\n\r` dengan spasi, pecah di koma/newline di luar kutip), tiap bagian `validate_email_address(throw=True)`: `strip`, ganti `\n`/`\r` dengan koma, `email.utils.getaddresses` (strict, Python 3.14), alamat kosong → pesan dengan `escape_html(name or email_str)`, lalu `EMAIL_MATCH_PATTERN.match` (berlabuh di awal saja) | `not-an-email is not a valid Email Address` (`InvalidEmailAddressError`); lolos: `a@b.co`, `A <a@b.co>`, `a@b.co, c@d.co`, `"Doe, J" <j@x.co>`, `a@b.co,,`; gagal: `a@b`, `a@b.co;c@d.co`, `a..b@x.co`, `x@y.z\nw@v.u` (pesan `x@y.z w@v.u ...`), `<b>a</b>@x.com` (pesan `&lt;b&gt;a&lt;/b&gt;@x.com ...`), `Administrator` bila owner bukan standard user |
| Name | `PERSON_NAME_PATTERN = ^[\w][\w\'\-]*( \w[\w\'\-]*)*$` pada `strip()` | `John  Smith is not a valid Name` (`InvalidNameError`); lolos `John O'Brien`, `J0hn`, `Ann-Marie`, `" lead"` |
| Phone (opsi Data) | `PHONE_NUMBER_PATTERN.match(strip(v))`, `([0-9\ \+\_\-\,\.\*\#\(\)]){1,20}$` | `abc is not a valid Phone Number` (`InvalidPhoneNumberError`), juga 21 digit; lolos `+62 812-3456`, `(021) 555` |
| URL | `urlparse`: sah bila `scheme and (netloc or path)` atau diawali `/` | `'<strong>example.com</strong>' is not a valid URL` (`ValidationError`); gagal `ftp:`, `http://`; lolos `https://x`, `/path`, `mailto:x` |
| IBAN | buang spasi, upper, pindah 4 karakter depan, huruf → angka, `% 97 == 1` | `'<strong>DE00 0000</strong>' is not a valid IBAN` (`ValidationError`) |

Semua lewat `frappe.throw` (indicator merah, `raise_exception`). Validator tidak mengubah nilai.

### 2.4 Select (`_validate_selects`)

Sudah di-port M1. Ringkas: dilewati saat `in_import`, untuk `naming_series`, nilai falsy, atau opsi kosong; nilai
`cstr(v).strip()` **disimpan kembali** (`" Beta "` → `Beta` [OC]); pesan
`'{prefix} {label} cannot be "{v}". It should be one of "{opsi}"'` dengan `prefix` kosong (spasi depan) untuk parent,
`Row #N:` untuk child. Select dicek sebelum sanitasi, jadi nilai ber-HTML ditolak dan pesannya melewati `clean_html`
[O]. Opsi diterjemahkan `_()` (bahasa `en`, identitas).

### 2.5 Non-negative, Rating, Code

- `_validate_non_negative`: field `non_negative=1` bertipe Int/Float/Currency/Percent dengan `flt(v) < 0` →
  `NonNegativeError` `Value cannot be negative for KT Simple: <strong>Rate</strong>`, title `Negative Value` [OC meta
  tambalan]. Child: `<strong>{doctype}</strong> Row #{idx}: Value cannot be negative for <strong>{label}</strong>`.
- `_fix_rating_value`: `max(0, min(flt(v), 1))`. Hasil int `0`/`1` bila batas yang menang (`None` → `0` int, `7` → `1`,
  `-2` → `0`, `"0.55"` → `0.55`) [OC]. Kolom `decimal(3,2)`.
- `_validate_code_fields`: Code ber-opsi `Python` (`is_expression=False`) atau `PythonExpression` →
  `codeop.compile_command`. `SyntaxError` → `throw` title `Syntax Error`, pesan
  `Code: Invalid python code on line N<br><pre>{baris}</pre><pre>{spasi offset}^</pre>`; di `_server_messages` tag
  `<pre>` dibuang `clean_html` (`Code: Invalid python code on line 1<br>def f(:      ^`). Input tidak lengkap
  (`if x:`) **lolos** (compile_command mengembalikan `None`). Exception lain → msgprint oranye tanpa raise [OC][S].

### 2.6 Sanitasi HTML (`_sanitize_content`, `sanitize_html`, `clean_html`)

**Kapan dijalankan** (3433-3473) [S, dibuktikan O/OC]:

1. Dilewati saat `frappe.flags.in_install`.
2. Untuk tiap `(fieldname, value)` dari `get_valid_dict(ignore_virtual=True)` (jadi sudah dikoersi, termasuk kolom
   standar): lewati bila bukan `str` atau kosong; lewati bila tidak ada `<` dan `>`; lewati bila memuat
   `<!-- markdown -->` dan tidak punya tag HTML.
3. Lewati bila field: `ignore_xss_filter`; Data/Small Text/Text ber-opsi Email; Attach, Attach Image, Barcode, Code,
   JSON; dokumen `docstatus` 2; atau `action == "update_after_submit"` dan field tidak `allow_on_submit` dan dokumen
   tidak baru. Kolom standar (tanpa `df`) **tetap** disanitasi.
4. `sanitize_html(value, linkify=...)`; argumen `linkify` diabaikan di v16 (nh3 tidak me-linkify) [OC]. Hasil
   di-`set` kembali ke dokumen (respons dan DB memakai nilai bersih).

**`sanitize_html`** (156-201): bukan `str` → apa adanya; `is_json(text)` (Python `json.loads`, menerima `NaN`,
`Infinity`, angka, string berkutip) → apa adanya; tanpa tag (`<[a-zA-Z][^>]*>`) → apa adanya. Selain itu
`nh3.clean(html, tags=acceptable_elements ∪ svg_elements ∪ mathml_elements ∪ {html, head, meta, link, body, o:p},
attributes={"*": acceptable_attributes, "svg": svg_attributes}, generic_attribute_prefixes={"data-"},
strip_comments=False, filter_style_properties=all_styles ∪ {gap, row-gap}, url_schemes=ALLOWED_URL_SCHEMES ∪ {cid})`,
dengan default nh3 `link_rel="noopener noreferrer"` dan `clean_content_tags` bawaan ammonia (`script`, `style`).

Pemetaan nh3 ke ammonia (nh3 v0.3.7 `build_ammonia_from_config`): `tags` → `Builder::tags`; `attributes` tanpa
`"*"` → `tag_attributes` (**mengganti** default ammonia), `attributes["*"]` → `generic_attributes`;
`generic_attribute_prefixes`, `strip_comments`, `link_rel`, `url_schemes`, `filter_style_properties` langsung.
`clean_content_tags` `None` berarti default ammonia.

Contoh keluaran oracle [OC] (semua akan menjadi corpus golden):

| Masukan | Keluaran |
| --- | --- |
| `<script>alert(1)</script><b>x</b>` | `<b>x</b>` |
| `<a href="javascript:alert(1)">x</a>` | `<a rel="noopener noreferrer">x</a>` |
| `<a href="https://example.com" target="_blank">x</a>` | `<a href="https://example.com" target="_blank" rel="noopener noreferrer">x</a>` |
| `<a href="https://ex.com" rel="nofollow">x</a>` | `rel` diganti `noopener noreferrer` |
| `<img src=x onerror=alert(1)>` | `<img src="x">` |
| `<img src="data:image/png;base64,AAAA">` | `<img>` (skema `data` tidak diizinkan) |
| `<p style="color: red; position: fixed; background-image: url(javascript:1)">x</p>` | `<p style="color:red;position:fixed;background-image:url(javascript:1)">x</p>` |
| `<p style="font-size:12px;behavior:url(x);display:flex;gap:4px">x</p>` | `behavior` dibuang |
| `<div data-foo="1" data-bar=2 onclick="x()">d</div>` | `<div data-foo="1" data-bar="2">d</div>` |
| `<svg><circle r="5" onload="x()"></circle></svg>` | `<svg><circle></circle></svg>` |
| `<table><tr><td>1</td></tr></table>` | `<table><tbody><tr><td>1</td></tr></tbody></table>` |
| `<td colspan="2">x</td>` (di luar tabel) | `x` |
| `<b>unclosed` | `<b>unclosed</b>` |
| `x &amp; y <i>z</i> &nbsp; & < >` | `x &amp; y <i>z</i> &nbsp; &amp; &lt; &gt;` |
| `<<b>>` | `&lt;<b>&gt;</b>` |
| `<!-- c --><b>k</b>` | tidak berubah (komentar dipertahankan) |
| `<noscript><b>n</b></noscript>` | `&lt;b&gt;n&lt;/b&gt;` |
| `<template><b>t</b></template>`, `<iframe src=...></iframe>` | `""` |
| `<html><head><meta charset="utf-8"></head><body><b>x</b></body></html>` | `<meta charset="utf-8"><b>x</b>` |
| `<link rel="stylesheet" href="x"><b>y</b>` | `<link href="x"><b>y</b>` |
| `<form action="x"><button>b</button></form>`, `<input type="text" value="x">` | tidak berubah |
| `<P CLASS="A">Upper</P>` | `<p class="A">Upper</p>` |
| `<p>tab\there\r\nnewline</p>` | `\r\n` menjadi `\n` |
| `<div>\x00null</div>` | `<div>null</div>` |
| `a < b > c`, `1 <2`, `["<b>x</b>"]`, `"<b>x</b>"` | tidak berubah (tanpa tag / JSON valid) |

Per fieldtype pada insert KT Types [OC]: Small Text, Long Text, HTML Editor, Markdown Editor, Text Editor, Color,
Autocomplete, Data (non-Email) disanitasi; Attach (`/files/<b>x</b>.png`) dan JSON tidak; Data opsi Email ditolak
validator email lebih dulu. Password `"<script>p</script>Rahasia#9"` tersimpan terenkripsi sebagai `Rahasia#9`.

**`clean_html` untuk `msgprint`** (`messages.py:70-76`, `html_utils.py:29-55`): setiap `msg` (dan sel
`as_list`/`as_table`) kecuali `allow_dangerous_html`. `nh3.clean(html, tags={div, p, br, ul, ol, li, strong, b, em,
i, u, table, thead, tbody, td, tr, a}, clean_content_tags={script, style}, strip_comments=True)` tanpa
`attributes`, jadi **atribut default ammonia untuk tag itu tetap** (`a href`, `td colspan`, `ol start`) dan
`link_rel` ditambahkan. Tidak ada jalan pintas `is_json`/`has_html_tags`: `a & b` → `a &amp; b`, `1 < 2` →
`1 &lt; 2`, `x\r\ny` → `x\ny` [OC]. Contoh HTTP [O]: Link `user="<script>x</script><i>nobody</i>"` →
`_server_messages` `Could not find User: <i>nobody</i>`, sedangkan `exception` memuat teks mentah.

**Guest** (`__init__.py:is_whitelisted` 485-503): bila sesi Guest dan method tidak `xss_safe`, setiap nilai `str` di
`form_dict` diganti `sanitize_html(value)` sebelum handler dipanggil (S-HTTP-11).

**Text Editor dengan gambar data URL**: `_extract_images_from_text_editor` (sebelum sanitasi) membuat dokumen File
dan mengganti `src`; sanitasi kemudian membuang `src="data:..."` yang tersisa (skema `data` tidak diizinkan) [S][OC].

### 2.7 Password (`_save_passwords`) dan FR-AUTH-6 di M3

[OC] pada KT Types (`password`, Admin):

1. Dilewati bila `flags.ignore_save_passwords is True`; nama field di list `ignore_save_passwords` dilewati per field.
2. Nilai falsy → `remove_encrypted_password`: `DELETE FROM __Auth WHERE doctype=%s AND name=%s AND fieldname=%s`
   (dijalankan juga saat insert tanpa password; no-op).
3. Nilai truthy dan bukan "dummy" (`"".join(set(pwd)) == "*"`) → `set_encrypted_password`:
   `INSERT INTO __Auth (doctype, name, fieldname, password, encrypted) VALUES (..., encrypt(pwd), 1) ON DUPLICATE KEY
   UPDATE password=VALUES(password)` (kolom `encrypted` tidak diperbarui pada duplikat), lalu nilai field diganti
   `"*" * len(pwd)`.
4. Hasil: kolom `tabKT Types.password = "*********"`, `__Auth` satu baris `encrypted=1` panjang 100,
   `get_decrypted_password` → `Rahasia#9`. Simpan ulang dengan `*********` tidak menyentuh `__Auth`; password `""`
   menghapus baris dan kolom jadi `""`; password baru `abc` → kolom `***`.
5. `encrypt` memakai `encryption_key` site config; bila tidak ada, upstream membangkitkan key baru dan menulis
   `site_config.json` (DEV-21: Karat tidak pernah menulis key).
6. `_save_passwords` berjalan sebelum `_validate_length` dan sebelum `db_insert`; error sesudahnya me-rollback
   `__Auth` dalam transaksi yang sama [S]. Data too long `__Auth` → `Most probably your password is too long.`

SPEC menempatkan FR-AUTH-6 di M5, tetapi langkah ini bagian dari `_validate` (FR-DOC-1) untuk setiap DocType
ber-Password. Dekripsi sudah nyata sejak M2 (`karat-auth/src/crypto.rs:fernet_decrypt`, `get_decrypted_password`).
Usulan di bagian 4.

### 2.8 Panjang (`_validate_length`) dan batas kolom DB

Sudah di-port M1 (`validate.rs:validate_length`). Ringkas: dilewati saat `in_install` dan untuk Single; untuk tiap
nilai `get_valid_dict(ignore_virtual=True)` dengan `df` bukan Check: `type_map[fieldtype]` varchar →
`len(cstr(v)) > (cint(df.length) or 140)`; int/bigint → `abs(cint(v)) > max_positive_value` (`int` 2^31-1, `bigint`
bila `length > 11`). Pesan `{doctype} {name}: '<strong>{label}</strong>' ({value}) will get truncated, as max
characters allowed is {max}`, title `Value too big`, `CharacterLengthExceededError`; child `{doctype}, Row {idx}: ...`.

Tambahan M3:

- `-2147483648` juga ditolak (`abs`), walau muat di `int(11)` [O]. Bug, tiru.
- Teks `text` (Small Text, Text, Password, Attach) tidak dicek di sini. Lewat batas 65.535 byte: insert →
  `MySQLdb.DataError: (1406, "Data too long for column 'summary' at row 1")` 500 mentah; update → `ValidationError`
  `The value of the field <strong>Summary</strong> is too long in the <strong>KT Types</strong> document. To resolve
  this issue, please reduce the value length or change the <strong>Summary</strong> field Type to Long Text using
  customize form, and then try again.` title `Value Too Long` (`db_update` 2939-2958) [OC].
- Error DB lain dari nilai klien yang lolos koersi Python [OC][O]: Date `08-12-2026`/`2026-13-45` dan Datetime ber-`Z`
  → `OperationalError (1292, "Incorrect date value: '08-12-2026' for column `<db>`.`tabKT Simple`.`posting_date` at row
  1")` 500; Duration `"abc"` → `(1366, "Incorrect decimal value ...")`; JSON bukan JSON → `(4025, 'CONSTRAINT
  `tabKT Types.json_data` failed for `<db>`.`tabKT Types`')`; Time `25:99` → 1292. Pesan memuat **nama database**.
- Nilai Int di luar i64 (`"99999999999999999999"` atau angka JSON besar) tetap `int` Python tak terbatas di pesan
  [S]; Karat `cint` men-saturasi ke `i64::MAX`, jadi teks pesan berbeda (lihat Jebakan 11).

### 2.9 Link, Dynamic Link, dan `fetch_from` (FR-DOC-3, FR-DOC-5)

`_validate_links` (1488-1507), dilewati bila `flags.ignore_links` atau `_action == "cancel"`:

1. `_prefetch_link_values`: untuk Link (bukan Dynamic) bernilai `str` ke DocType non-Single non-virtual, nama
   dikelompokkan per `(doctype, kolom)`; kelompok berisi ≥2 nama diambil sekaligus `get_values(doctype,
   {"name": ("in", batch)}, kolom)`. Hanya beda SQL, tidak terlihat dari luar [S].
2. `get_invalid_links` parent lalu tiap child (`is_submittable` parent diteruskan). Per field di
   `_link_fields_to_validate` = **semua Link (options != `[Select]`) dalam urutan meta, lalu semua Dynamic Link**:
   - nilai falsy → lewati (field `fetch_from` **tidak** dikosongkan);
   - `assert isinstance(docname, str | int)` (bool lolos) → `AssertionError: Unexpected value for field f: 1.5` 500;
   - doctype target: Link `df.options` (kosong → `Options not set for link field {f}`), Dynamic Link
     `self.get(df.options)` (falsy → `{label} must be set first`, ValidationError via throw);
   - `notify_link_count(doctype, docname)` bila target bukan child table (lihat 2.15);
   - nilai diambil `frappe.db.get_value(doctype, docname, ("name", *fetch_cols[, "docstatus"]), as_dict=True,
     cache=True)`; Single: `get_value` hanya benar bila `docname == doctype` (lalu `values.name = doctype`), nilai lain
     menjalankan SELECT ke `tab<Single>` → **1146 ProgrammingError 500** [O];
   - bila field tidak `is_virtual`: `setattr(self, f, values.name)`, yaitu nama kanonis dari DB
     (`KT-SIMPLE-SEED-1` → `kt-simple-seed-1`, `"kt-simple-seed-1 "` → tanpa spasi karena kolasi PAD SPACE,
     `user` → `User` untuk Link ke DocType) **atau `None` bila tidak ada** [OC];
   - `fetch_from` (lihat bawah) dijalankan untuk dokumen baru, bukan submitted, atau field `allow_on_submit`;
   - tidak ada → `invalid_links`; ada dan kedua sisi submittable dan target `docstatus` 2 dan field bukan
     `amended_from` → `cancelled_links`.
3. Pesan: `Could not find {daftar}` (`LinkValidationError`) dengan entri `{label}: {nilai}` (child:
   `Row #{idx}: {label}: {nilai}`) dipisah `, `, lalu `Cannot link cancelled document: {daftar}`
   (`CancelledLinkError`). Contoh [O]: `Could not find Ref Simple: nope2, Tree Node: nope3, Ref Name: nope`;
   child [OC]: `Could not find Row #1: KT Simple: nope, Row #3: KT Simple: nope2`.
4. Karena Link diproses sebelum Dynamic Link dan nilainya di-null-kan: `ref_doctype="Nope", ref_name="x"` →
   `Ref DocType must be set first`, bukan `Could not find` [O].
5. Nilai tampil di pesan memakai `str()` Python: `True` (bool), `5` (int) [OC].

**`fetch_from`** (`_get_link_values_to_fetch` 3165-3178, `set_fetch_from_value` 3201-3222) [OC meta tambalan]:

- `fields_to_fetch` = field dengan `fetch_from` berawalan `"{link}."`, kecuali `fetch_if_empty` dan nilai sekarang
  truthy (0 dan `""` dianggap kosong).
- Nilai sumber `values[sumber]`; bila target Data/Small Text/Text: cari df sumber (`get_default_df` untuk kolom standar:
  `creation`/`modified` Datetime, `idx`/`docstatus` Int, lainnya Data; selain itu meta target), tidak ada →
  `Please check the value of "Fetch From" set for field <strong>{label}</strong>` (title `Wrong Fetch From value`);
  sumber Text Editor bernilai → `unescape_html(strip_html(v))`. Target lain menerima nilai mentah.
- Hasil: `summary` (Small Text ← `title`) `research-val-a1b`; `text` (Text ← Text Editor `<p>n <img src="x"></p>`)
  `"n "`; `body` (Long Text ← Text Editor) HTML mentah; `read_only_text` (Read Only ← Int) `7` (int, nanti `cstr`
  oleh `get_valid_dict`); Data ← `modified` berupa objek `datetime`; Data ← `ref_doctype.module` dari DocType
  `Karat Fixtures`.
- Nilai klien ditimpa (`summary="keep"` → nilai sumber) kecuali `fetch_if_empty` + truthy.
- Link tidak valid: semua field fetch di-set `None` lalu error dilempar.
- Kolom sumber tidak ada di tabel → `OperationalError (1054, "Unknown column 'nonexistent' in 'SELECT'")` sebelum
  pesan "Please check" (pesan itu hanya terjangkau untuk kolom yang ada di tabel tetapi bukan field meta, mis.
  `_user_tags`).

### 2.10 Unique dan nama ganda

`db_insert` (2822-2918) [O]:

- `is_primary_key_violation` (errno 1062, `PRIMARY` di pesan, `IntegrityError`): autoname `hash` → ulang nama
  (maks 5); lainnya → `msgprint("{doctype} <strong>{name}</strong> already exists", title="Duplicate Name",
  indicator="red")` lalu `raise DuplicateEntryError(doctype, name, e)` → **409**. Body:
  `exception = "frappe.exceptions.DuplicateEntryError: ('KT Types', 'ktt-001', IntegrityError(1062, \"Duplicate
  entry 'ktt-001' for key 'PRIMARY'\"))"`; `_server_messages` tanpa `raise_exception`/`__frappe_exc_id`.
- `is_unique_key_violation` → `show_unique_validation_message`: key name = `str(e).split("'")[-2]`, kolom dari
  `SHOW INDEX FROM tab{dt} WHERE key_name=%s AND Non_unique=0` (baris pertama; `IndexError` → pakai key name), label
  dari meta (`None` bila tidak ada field) → `msgprint("{label or fieldname} must be unique")` (polos, tanpa
  indicator) → `raise UniqueValidationError(doctype, name, e)` → **417**. Body KT Parent:
  `exception = "frappe.exceptions.UniqueValidationError: ('KT Parent', 'KTP-00013', IntegrityError(1062, \"Duplicate
  entry 'KT Parent 01' for key 'title'\"))"`, `_server_messages` `Title must be unique`.
- `db_update` memanggil `show_unique_validation_message` juga (417).
- Field `unique` dengan string kosong/spasi dikoersi `None` di `get_valid_dict` (kolom NULL tidak bentrok); untuk
  field `reqd` sekaligus, mandatory menolak lebih dulu [OC].
- Repr Python string mengikuti aturan kutip (`"` bila ada `'`) dan escape non-printable/non-ASCII tertentu.

### 2.11 `set_only_once` dan konstanta

`validate_set_only_once` (1147-1175) hanya untuk dokumen lama dengan `_doc_before_save`. Field: `set_only_once=1`
ditambah `standard_set_once_fields` (`creation` Datetime, `owner` Data). Table → `is_child_table_same` (jumlah baris
sama dan `as_dict(convert_dates_to_str=True)` per baris sama tanpa `modified`, `modified_by`, `creation`); Datetime
dengan kedua nilai truthy → `get_datetime` dibandingkan; Date/Datetime/Time lain → `str(v) != str(orig)`; lainnya
`!=`. Pesan `Value cannot be changed for <strong>{label}</strong>` (`CannotChangeConstantError`, throw).
[OC]: `qty` (meta tambalan) `Qty`; `owner` diubah → `Created By`; `creation` sama tetapi ditulis
`...11.444672000` → lolos. `_validate_constants` (3300-3322) **tidak pernah dipanggil** di v16, jangan di-port.

### 2.12 Transisi docstatus dan update setelah submit

Detail transisi dan izin `_check_transition_permission` ada di [lifecycle.md](lifecycle.md) 2.11. Bagian yang
terlihat dari validasi [O][OC]:

| Keadaan DB → nilai baru | Hasil |
| --- | --- |
| baru → 2 | `DocstatusTransitionError: Cannot change docstatus from 0 (Draft) to 2 (Cancelled)`, 417, **tanpa** `_server_messages` |
| 1 → 0 | `DocstatusTransitionError: Cannot change docstatus from 1 (Submitted) to 0 (Draft)` |
| 2 → apa pun | `ValidationError: Cannot edit cancelled document` |
| baru/lama → 3 atau -1 | `ValidationError: ('Invalid docstatus', 3)` (repr tuple, tanpa `_server_messages`) |
| `"abc"`, `"1.5"` | `ValueError: invalid literal for int() with base 10: 'abc'` 500 (`DocStatus(value or 0)` = `int()`) |
| `"1"`, `1.7`, `true` | 1 (`int("1")`, `int(1.7)`, `int(True)`); dokumen **non-submittable** pun diterima sebagai submit bila user punya izin `submit` (Administrator) |
| 1 → 1, field tanpa `allow_on_submit` berubah | `UpdateAfterSubmitError` ` Not allowed to change <strong>Title</strong> after submission from <strong>research-val-sub1</strong> to <strong>research-val-sub1-x</strong>`, title `Cannot Update After Submit` (spasi depan; child `Row #N:`) |

`_validate_update_after_submit` (3396-3431): `db_values = frappe.get_doc(dt, name).as_dict()`; untuk tiap key
`self.as_dict()` yang punya df, tidak `allow_on_submit`, tidak virtual, dan `self.get(key) or db_value` truthy:
Table dibandingkan panjangnya; lainnya `self.get_value(key)` (`cast_fieldtype`: Currency → `flt`, Data → `cstr`,
Date → `getdate`) vs nilai DB. Nilai di pesan `frappe.bold(v)` = `str()` Python (`10.0`, `None`, `2026-12-08`).

### 2.13 Permlevel jalur tulis (FR-DOC-4)

`validate_higher_perm_levels` (1294-1317) [O untuk KT Simple]:

1. Dilewati bila `flags.ignore_permissions`, `in_install`, atau user `Administrator`.
2. `has_access_to = get_permlevel_access("write")`: permlevel dari baris `meta.permissions` (DocPerm atau Custom
   DocPerm; child memakai permission parent) yang role-nya dimiliki user dan `write` truthy. `if_owner` tidak
   dilihat.
3. `reset_values_if_no_permlevel_access(has_access_to, meta.get_high_permlevel_fields())` (field `permlevel > 0`):
   field yang permlevel-nya tidak di `has_access_to`, bukan `display_fieldtypes`, dan tidak di
   `flags.ignore_permlevel_for_fields` di-set ke nilai referensi. Referensi: dokumen baru →
   `frappe.new_doc(doctype)` (template default, 2.14); lama → `get_latest()` = `_doc_before_save` (dimuat
   `FOR UPDATE` oleh `check_if_latest`); child lama → baris bernama sama di `parent_doc.get_latest()` (tidak ada →
   tidak di-reset). `mask_fields` tidak diteruskan dari sini.
4. Dokumen baru: child tidak di-reset. Dokumen lama: tiap baris tiap Table dengan field permlevel tinggi di meta
   child di-reset dengan `has_access_to` parent; baris baru (`is_new`) memakai template child, baris lama memakai
   baris bernama sama di `parent_doc.get_latest()` dan dilewati bila tidak ada [S].

Bukti [O]: `user_limited` (KT User: permlevel 0 r/w, permlevel 1 read) insert KT Simple dengan
`secret_note="rahasia-limited"` → respons dan DB `secret_note: null`. Update `ujavado0c6` (milik Administrator,
`secret_note="s1"`) lewat `frappe.client.set_value` `{"secret_note":"hack","title":"research-val-a1b"}` → 200,
`secret_note` tetap `s1`, `modified_by` user_limited, Version hanya `["title", ...]`. Tidak ada error atau pesan.

`_restore_masked_fields_from_db` (1262-1292), sebelum `check_permission("write")` pada save: bukan Administrator,
bukan baru, bukan `in_install`; `meta.get_masked_fields()` (field `mask` yang permlevel-nya tidak punya hak `mask`
untuk user; di-cache Redis `masked_fields::{dt}::{parenttype}::{user}`) dan versi child; nilai diambil dari
`frappe.get_doc(dt, name)` (load biasa, bukan `FOR UPDATE`) dan di-set ke dokumen, child per `name` (baris baru
dilewati). Akibatnya user tanpa hak mask tidak pernah bisa mengubah field ber-mask, dan placeholder `XXXXXXXX` dari
klien tidak tersimpan [S]. Fixture: `KT Types.masked_note` ber-mask, tetapi KT User tidak punya `write` di KT Types,
jadi jalur ini tidak bisa di-difftest tanpa fixture v3.

Respons `frappe.client.insert/save/set_value` dan REST memakai `copy_with_fieldlevel_read_permissions().as_dict()`:
field yang tidak terbaca dihapus, field mask diganti placeholder (jalur baca M2).

### 2.14 Default dokumen baru (FR-DOC-5)

`_set_defaults` (1344-1359): dilewati saat `in_import`; dokumen baru → `update_if_missing(frappe.new_doc(dt,
as_dict=True))` yang hanya mengisi key bernilai `None` di dokumen dengan nilai template bukan `None` (`""` dari klien
tidak ditimpa); child baru tiap Table → `new_doc(child, parent_doc=self, parentfield=...)`.

Template (`create_new.py`), di-cache per request (`frappe.local.new_doc_templates`) lalu di-deepcopy [OC]:

1. `get_doc({"doctype", "__islocal": 1, "owner": user, "docstatus": 0})`.
2. `set_user_and_static_default_values`, per field `data_fieldtypes` dalam urutan meta:
   - `user_permissions.get(df.options, [])` dan `filter_allowed_docs_for_doctype(..., df.parent,
     with_default_doc=True)` (`default_doc` = entri `is_default`, atau satu-satunya entri);
   - **default user** (`get_user_default_value`): hanya Link yang bukan ke `User`. `default_doc` User Permission
     menang bila field tidak `ignore_user_permissions`; selain itu `defaults[df.fieldname]` (DefaultValue global
     `__default` ditimpa parent=user, termasuk yang ditulis **Session Default** `set_session_default_values` dengan
     key `scrub(ref_doctype)`) bila diizinkan User Permission. Link → dipakai hanya bila `frappe.db.exists`;
   - selain itu, bila bukan `title_field`, **default statis** (`get_static_default_value`): `default == "__user"` →
     user sesi; `default == "Today"` (persis) → `nowdate()` (`YYYY-MM-DD` zona sistem); `default` tidak diawali `:` →
     teks default bila bukan Link, Link ke User, atau diizinkan User Permission; tanpa default dan Select ber-opsi
     (bukan `[Select]`/`Loading...`) → **opsi pertama** (`"\nAlpha..."` → `""`).
3. `_fix_numeric_types`: Check → `cint`; Int/Float/Currency/Percent non-`None` → `cint`/`flt` (`"5"` → 5,
   `"1.5"` → 1.5); Int tanpa default tetap `None` di template.
4. `get_valid_dict(sanitize=False)` + `doctype`, `__islocal: 1`, `__unsaved: 1` (bukan Single).
5. Dinamis (`set_dynamic_default_values`, tidak di-cache): default diawali `:` →
   `get_default_based_on_another_field` (`ref = default[1:]`; nama referensi dari `parent_doc.get(scrub(ref))` atau
   `frappe.db.get_default(scrub(ref))`; nilai `frappe.db.get_value(ref, nama, df.fieldname)`; dipakai bila bukan
   `None`, diizinkan User Permission, dan field template kosong); Datetime `default.lower() == "now"` →
   `now_datetime()` (objek datetime); Time `"now"` → `nowtime()` (`HH:MM:SS.ffffff`).

Hasil [OC]: KT Simple `status: "Open"`, `qty/rate/amount: None`; KT Types `kind: ""`, `flag: 0`; KT Series
`naming_series: "KT-SER-.YYYY.-"`; KT Single `enabled: 0`. Meta tambalan KT Types: `posting_date` `Today` →
`"2026-12-08"`; `posting_dt` `now` dan `end_dt` `NOW` → datetime; `start_time` `Now` → `"09:09:38.785674"`;
`email` `__user` → `Administrator`; `title` `__user` → `None` (title_field); `count` `"5"` → 5; `ref_simple`
statis → `kt-simple-seed-2`. `user_perm` (User Permission KT Simple `kt-m2-002` `is_default`): KT Parent `simple` dan
KT Types `ref_simple` → `kt-m2-002`, juga bila ada default user lain. Administrator dengan default user
`simple=kt-simple-seed-1` → dipakai; default user untuk Data (`title`) dan Select (`kind`) diabaikan. `:User` dan
`:KT Simple` tanpa global default → `None`; dengan `parent_doc.kt_simple="kt-simple-seed-2"` → `Beta`.

`frappe.defaults.get_defaults()` di-cache Redis per user di upstream; Karat membaca `tabDefaultValue` tiap kali
(`defaults.rs`), jadi tulisan Session Default langsung terlihat.

### 2.15 Koersi `get_valid_dict`, `flt`/`cint`/`rounded`, presisi (FR-DOC-10)

Aturan `get_valid_dict` (2603-2688; tabel lengkap di document.md 2.2) dengan bukti M3 [OC] pada insert KT Types:

| Field | Kirim | Respons `as_dict` | DB |
| --- | --- | --- | --- |
| Check `flag` | `"abc"` / `"1"` / `2` / `true` | `0` / `1` / `1` / `1` | sama |
| Int `count` | `"12abc"` / `3.9` / `"1e3"` / `true` | `0` / `3` / `1000` / **`true`** (bool lolos `isinstance(int)`) | `0` / `3` / `1000` / `1` |
| Float `ratio` | `"1,234.5678"` / `"abc"` / `null` | `1234.5678` / `0.0` / `0.0` | `1234.567800000` dst. |
| Percent `pct` | `"50%"` | `0.0` | `0.0` |
| Currency `amount` | `1.23456789012` | `1.23456789012` (tanpa pembulatan) | `1.234567890` (`decimal(21,9)`) |
| Duration `duration` | `"3600.7"` | `"3600.7"` (**tidak dikoersi**) | `3600.700000000` |
| Rating `rating` | `7` / `"0.55"` / `null` | `1` / `0.55` / `0` | `1.00` / `0.55` / `0.00` |
| Read Only | `5` / `{"a":1}` | `"5"` / `"{'a': 1}"` (repr Python) | sama |
| JSON | `{"b":1,"a":"é","c":[1,2]}` | `"{\"b\":1,\"a\":\"\\u00e9\",\"c\":[1,2]}"` (`json.dumps` ringkas, `ensure_ascii`, urutan sisip) | sama |
| JSON | `[1,2]` | `ValidationError: Value for JSON Data cannot be a list` | |
| Datetime/Time | `""` | `null` | NULL |
| Geolocation | dict | `TypeError: dict can not be used as parameter` 500 saat INSERT | |
| child Float `qty` | `"2,5"` | in-memory `"2,5"` [OC]; `as_dict` `25.0` [S] | `25.0` [S] |

`flt(s, precision, rounding_method)` dan `rounded` sudah di-port (`karat-doc/src/num.rs`, uji dari
`test_utils.py`). Nilai oracle (`rounding_method = "Banker's Rounding"`) [OC]: `flt(2.675,2)` 2.68 (Banker's dan
Commercial), `flt(2.665,2)` 2.66, `flt(0.125,2)` Banker's 0.12, Commercial 0.13, legacy 0.13; `flt(1.0005,3)` 1.0;
`flt("1,234.565",2)` 1234.56.

Presisi per field (`meta.get_field_precision`, `Document.precision`) [OC]: `df.precision` bila diisi (tambalan `"5"`
→ 5); Currency → `currency_precision` System Settings (oracle `""` = tidak diset) lalu presisi `number_format`
(`#.###,##` → 2); Float/Percent → `cint(float_precision) or 3` = 3; Int → `None`. **Base `Document` tidak
membulatkan saat simpan**; presisi hanya dipakai `round_floats_in` (controller) dan `format_value` (Version diff,
print: Float `1.000000` diformat presisi 0 bila tanpa `options`; Percent `f"{flt(v, 2)}%"` tetap 2).

### 2.16 Efek samping per jalur validasi

| Jalur | Tabel/Redis | Catatan |
| --- | --- | --- |
| Validasi gagal (semua jenis) | tidak ada | transaksi request di-rollback, termasuk `tabSeries` yang sudah dinaikkan dan `__Auth` [O] |
| Sanitasi, koersi, fetch, default | baris `tab<DT>` yang ditulis | nilai bersih yang tersimpan [O] |
| Password | `__Auth` (INSERT ... ON DUPLICATE KEY UPDATE / DELETE) | 2.7 |
| Permlevel reset | tidak ada baris tambahan | Version tidak memuat field yang di-reset [O] |
| Insert sukses | tidak ada `tabVersion`, `tabActivity Log`, `tabComment` | [O] untuk KT Simple; Version saat update (lifecycle.md 2.16) |
| `notify_link_count` | Redis `_link_count` (oracle), kolom `idx` target lewat scheduler | sampel `random() < 0.1`, hanya bila ada `frappe.request`, target bukan child table dan bukan DocType di `ignore_doctypes` (termasuk User, DocType, Version, ToDo) [S]; scheduler oracle mati [O] |
| `get_masked_fields` | Redis `masked_fields::...` | cache baca |
| Delete dokumen riset | `tabDeleted Document` +1, Version **tidak** dihapus | [O] (lifecycle.md 2.10) |

`_user_tags`, `_assign`, `_liked_by`, `_seen` selalu `NULL` pada insert (klien diabaikan) [O]; `tabToDo` tidak
tersentuh validasi.

### 2.17 Bentuk respons error

| Kelas | Status | `_server_messages` | Contoh `exception` |
| --- | --- | --- | --- |
| `MandatoryError` | 417 | ya, per field, tanpa indicator | `[KT Simple, uofudp1bvi]: title` |
| `ValidationError` lewat throw (Select, Dynamic Link, URL, IBAN, JSON list, Code) | 417 | ya, merah, `raise_exception` | ` Status cannot be "Foo". ...` |
| `LinkValidationError`, `CancelledLinkError` | 417 | ya | `Could not find User: nobody@example.com` |
| `CharacterLengthExceededError` | 417 | ya, title `Value too big` | `KT Simple ur1k1klp8n: '<strong>Qty</strong>' (2147483648) ...` |
| `NonNegativeError` | 417 | ya, title `Negative Value` | |
| `InvalidEmailAddressError`, `InvalidNameError`, `InvalidPhoneNumberError` | 417 | ya | `bukan-email is not a valid Email Address` |
| `CannotChangeConstantError` | 417 | ya | `Value cannot be changed for <strong>Created By</strong>` |
| `UpdateAfterSubmitError` | 417 | ya, title `Cannot Update After Submit` | |
| `UniqueValidationError` | 417 | ya, polos | repr tuple + `IntegrityError(...)` |
| `DuplicateEntryError` | **409** | ya, `Duplicate Name`, merah, tanpa `raise_exception` | repr tuple + `IntegrityError(...)` |
| `DocstatusTransitionError`, `ValidationError("Cannot edit cancelled document")`, `('Invalid docstatus', N)` | 417 | **tidak ada** | |
| `TimestampMismatchError` | 417 | ya | document.md 2.11 |
| `PermissionError` (create/write) | 403 | ya, polos | lihat 3.6 |
| `ValueError`, `AssertionError`, `TypeError`, `MySQLdb.*Error` | 500 | tidak | `MySQLdb.OperationalError: (1292, "...")` |

REST v2 (`/api/v2/document/...`): `{"errors":[{"type","exception","message","as_table","title","indicator"}]}`
tanpa `raise_exception`/`__frappe_exc_id`; `exception` berisi traceback penuh (DEV-1) [O].

---

## 3. Contoh nyata dari oracle (8 Des 2026)

Semua lewat `http://127.0.0.1:8020` dengan `Host: oracle.localhost`, `Accept: application/json`. Administrator memakai
cookie `sid=<SID>` dan `X-Frappe-CSRF-Token: <CSRF>`; user terbatas memakai `Authorization: token
ktlimitedkey001:<secret>`. `exc` (traceback) dan `__frappe_exc_id` disamarkan. `_server_messages` ditampilkan sudah
di-decode dua lapis.

### 3.1 Insert Administrator: sanitasi, strip Select, koersi, kanonisasi Link [O]

```bash
curl -s -X POST -b 'sid=<SID>' -H 'X-Frappe-CSRF-Token: <CSRF>' -H 'Host: oracle.localhost' \
  http://127.0.0.1:8020/api/method/frappe.client.insert --data-urlencode \
  'doc={"doctype":"KT Simple","title":"research-val-a1 <script>x</script><b>b</b>","notes":"<p onclick=\"x\">n <img src=x onerror=y></p>","status":" Closed ","qty":"7.9","rate":"1,234.5","amount":3,"user":"administrator","secret_note":"s1","posting_date":"2026-12-8"}'
```

```json
{"message":{"name":"ujavado0c6","owner":"Administrator","creation":"2026-12-08 09:05:11.444672",
 "modified":"2026-12-08 09:05:11.444672","modified_by":"Administrator","docstatus":0,"idx":0,
 "title":"research-val-a1 <b>b</b>","qty":7,"rate":1234.5,"amount":3.0,"status":"Closed",
 "posting_date":"2026-12-8","user":"Administrator","notes":"<p>n <img src=\"x\"></p>","secret_note":"s1",
 "doctype":"KT Simple"}}
```

Baris DB: `title='research-val-a1 <b>b</b>' qty=7 rate=1234.500000000 amount=3.000000000 status='Closed'
posting_date=2026-12-08 user='Administrator' notes='<p>n <img src="x"></p>' secret_note='s1' _user_tags/_assign/
_comments/_liked_by=NULL idx=0`. `tabVersion`, `tabActivity Log`, `tabComment` untuk dokumen ini: 0 baris.
Perhatikan `posting_date` di respons tetap teks klien `2026-12-8`.

### 3.2 Insert user terbatas dengan field permlevel 1 [O]

```bash
curl -s -X POST -H 'Authorization: token ktlimitedkey001:<secret>' -H 'Host: oracle.localhost' \
  http://127.0.0.1:8020/api/method/frappe.client.insert \
  --data-urlencode 'doc={"doctype":"KT Simple","title":"research-val-a2","secret_note":"rahasia-limited","qty":2}'
# 200 {"message":{"name":"ul9j8qd0r8","owner":"user_limited@example.com",...,"title":"research-val-a2","qty":2,
#  "rate":0.0,"amount":0.0,"status":"Open","posting_date":null,"user":null,"notes":null,"secret_note":null,
#  "doctype":"KT Simple"}}
```

### 3.3 Update user terbatas: reset ke nilai DB [O]

```bash
curl -s -X POST -H 'Authorization: token ktlimitedkey001:<secret>' -H 'Host: oracle.localhost' \
  http://127.0.0.1:8020/api/method/frappe.client.set_value --data-urlencode 'doctype=KT Simple' \
  --data-urlencode 'name=ujavado0c6' --data-urlencode 'fieldname={"secret_note":"hack","title":"research-val-a1b"}'
# 200 ... "modified_by":"user_limited@example.com", "title":"research-val-a1b", "secret_note":"s1" ...
```

DB: `secret_note='s1'`. `tabVersion umv75k0a0b` (owner user_limited):
`{"added":[],"changed":[["title","research-val-a1 <b>b</b>","research-val-a1b"]],"data_import":null,"removed":[],"row_changed":[],"updater_reference":null}`.

### 3.4 Jalur error validasi [O]

`frappe.client.insert` sebagai Administrator kecuali disebut lain; tidak ada yang tertulis (dicek `count(*)`).

```text
doc={"doctype":"KT Simple","title":"  <p> </p> "}
417 {"exception":"frappe.exceptions.MandatoryError: [KT Simple, uofudp1bvi]: title","exc_type":"MandatoryError",
     "_server_messages":[{"message":"Error: Value missing for KT Simple: Title","as_table":false,"title":"Message"}]}

POST /api/v2/document/KT Simple {"title":"research-val-v2","status":"Foo"}
417 {"errors":[{"type":"ValidationError","exception":"<traceback> ... frappe.exceptions.ValidationError:  Status cannot be \"Foo\". It should be one of \"Open\", \"Closed\"",
     "message":" Status cannot be \"Foo\". It should be one of \"Open\", \"Closed\"","as_table":false,"title":"Message","indicator":"red"}]}

doc={"doctype":"KT Simple","title":"research-val-h6","user":"<script>x</script><i>nobody</i>","status":"<b>Foo</b>"}
417 exception "frappe.exceptions.LinkValidationError: Could not find User: <script>x</script><i>nobody</i>"
    _server_messages[0].message "Could not find User: <i>nobody</i>"   (raise_exception 1, indicator red)

doc={"doctype":"KT Simple","title":"research-val-h7","status":"<b>Foo</b> <em>x</em> <table><tr><td>1</td></tr></table><img src=x>"}
417 _server_messages[0].message " Status cannot be \"<b>Foo</b> <em>x</em> <table><tbody><tr><td>1</td></tr></tbody></table>\". It should be one of \"Open\", \"Closed\""

doc={"doctype":"KT Simple","title":"research-x","qty":-2147483648}
417 CharacterLengthExceededError "KT Simple ur1e3ga68n: '<strong>Qty</strong>' (-2147483648) will get truncated, as max characters allowed is 2147483647" (title "Value too big")

doc={"doctype":"KT Types","name":"research-val-t0","title":"t","ref_doctype":"Nope","ref_name":"x"}
417 ValidationError "Ref DocType must be set first"

doc={"doctype":"KT Types","name":"research-val-t0","title":"t","ref_doctype":"KT Simple","ref_name":"nope","ref_simple":"nope2","tree_node":"nope3"}
417 LinkValidationError "Could not find Ref Simple: nope2, Tree Node: nope3, Ref Name: nope"

doc={"doctype":"KT Types","name":"research-val-h1","title":"t","ref_doctype":"KT Single","ref_name":"x"}
500 {"exception":"MySQLdb.ProgrammingError: (1146, \"Table '_3e181f3821d6dfc2.tabKT Single' doesn't exist\")","exc_type":"ProgrammingError"}

doc={"doctype":"KT Simple","title":"research-val-h2","posting_date":"08-12-2026"}
500 {"exception":"MySQLdb.OperationalError: (1292, \"Incorrect date value: '08-12-2026' for column `_3e181f3821d6dfc2`.`tabKT Simple`.`posting_date` at row 1\")","exc_type":"OperationalError"}

doc={"doctype":"KT Types","name":"research-val-h3","title":"t","email":"bukan-email"}
417 InvalidEmailAddressError "bukan-email is not a valid Email Address"

doc={"doctype":"KT Parent","title":"KT Parent 01"}
417 {"exception":"frappe.exceptions.UniqueValidationError: ('KT Parent', 'KTP-00013', IntegrityError(1062, \"Duplicate entry 'KT Parent 01' for key 'title'\"))",
     "exc_type":"UniqueValidationError","_server_messages":[{"message":"Title must be unique","as_table":false,"title":"Message"}]}

doc={"doctype":"KT Types","name":"ktt-001","title":"dup"}   (juga POST /api/resource/KT Types)
409 {"exception":"frappe.exceptions.DuplicateEntryError: ('KT Types', 'ktt-001', IntegrityError(1062, \"Duplicate entry 'ktt-001' for key 'PRIMARY'\"))",
     "exc_type":"DuplicateEntryError","_server_messages":[{"message":"KT Types <strong>ktt-001</strong> already exists","as_table":false,"title":"Duplicate Name","indicator":"red"}]}

doc={"doctype":"KT Submittable","title":"research-x","docstatus":2}
417 {"exception":"frappe.exceptions.DocstatusTransitionError: Cannot change docstatus from 0 (Draft) to 2 (Cancelled)","exc_type":"DocstatusTransitionError","exc":"..."}

doc={... "docstatus":3}   417 {"exception":"frappe.exceptions.ValidationError: ('Invalid docstatus', 3)","exc_type":"ValidationError",...}
doc={... "docstatus":-1}  417 "('Invalid docstatus', -1)"
doc={"doctype":"KT Simple",...,"docstatus":"abc"}  500 {"exception":"ValueError: invalid literal for int() with base 10: 'abc'","exc_type":"ValueError"}
```

Konflik `modified` sudah direkam M1 (document.md 2.11); diulang [OC] pada `kt-simple-seed-3` dengan `modified` basi:
`TimestampMismatchError`, pesan `Error: kt-simple-seed-3 (KT Simple) has been modified after you have opened it.
Please refresh to get the latest document.`, indicator merah, `raise_exception` 1.

### 3.5 Transisi setelah submit dan update after submit [OC]

Dokumen `KTS-00008` dibuat, di-submit, di-cancel di dalam transaksi lalu di-rollback (counter `KTS-` tetap 7):
lihat tabel 2.12. Pesan `UpdateAfterSubmitError` untuk Currency: ` Not allowed to change <strong>Amount</strong>
after submission from <strong>10.0</strong> to <strong>11.0</strong>`.

### 3.6 Permission ditolak [O][OC]

```text
user_limited  frappe.client.insert KT Types
403 {"exc_type":"PermissionError","_server_messages":[{"message":"User <strong>user_limited@example.com</strong> does not have doctype access via role permission for document <strong>KT Types</strong>","as_table":false,"title":"Message"}],
     "_error_message":"No permission for KT Types"}            (tanpa key "exception")

user_perm  frappe.client.insert KT Parent {"title":"research-val-h5","simple":"kt-simple-seed-2"}
403 {"exception":"frappe.exceptions.PermissionError","exc_type":"PermissionError",
     "_server_messages":[{"message":"You are not allowed to access this KT Parent record because it is linked to KT Simple 'kt-simple-seed-2' in field KT Simple","as_table":false,"title":"Message"}],
     "_error_message":"You need the 'create' permission on <strong>KT Parent</strong>  to perform this action."}   (dua spasi)

[OC] user_limited save ktt-002: pesan sama dengan insert; user_perm save kt-simple-seed-2: "Not allowed for KT Simple: kt-simple-seed-2"
```

### 3.7 Karat HEAD saat riset (8 Desember) [K]

Keadaan ini sudah basi: semua 501 di bawah hilang di M3 (lihat catatan penutupan di awal dokumen).

Lewat `savedocs` (Karat belum punya `frappe.client.insert`: 501 `Karat M1: method frappe.client.insert`):
`title` ber-`<b>` → 501 `sanitasi HTML field title` (S-DOC-05); KT Parent → 501 `autoname format:KTP-{#####}`
(S-DOC-03); KT Types → 501 `simpan KT Types (global search atau field Attach)` (S-DOC-08, karena field Attach);
user_limited KT Simple → 501 `validate_higher_perm_levels` (S-DOC-02); Link ber-`<script>` → 417 benar tetapi
`_server_messages` `Could not find User: &lt;script&gt;x&lt;/script&gt;<i>nobody</i>` (S-HTTP-15, oracle membuang
`<script>x</script>`).

---

## 4. Kebutuhan M3

### 4.1 Wajib nyata

| # | Isi | Menghapus | Alasan |
| --- | --- | --- | --- |
| W1 | Port `sanitize_html`, `clean_html`, `clean_email_html` (dan `sanitize_svg` sekalian) di atas ammonia 4.1.4 dengan allowlist upstream; `_sanitize_content` nyata untuk parent dan child (argumen `action` parent) | S-DOC-05, S-HTTP-15 | Acceptance write/ membandingkan DB; Desk mengirim HTML Text Editor |
| W2 | Sanitasi `form_dict` Guest untuk method `allow_guest` non-`xss_safe` | S-HTTP-11 | Satu baris setelah W1 |
| W3 | `validate_higher_perm_levels` + `reset_values_if_no_permlevel_access` (parent, child lama) dan `_restore_masked_fields_from_db` | S-DOC-02 (bagian simpan) | FR-DOC-4, FR-PERM jalur tulis; acceptance "permission ditolak" dan semua write user terbatas |
| W4 | Default `:DocType` (`get_default_based_on_another_field`, termasuk `parent_doc` untuk child) dan default user berupa list | S-DOC-02 (bagian template) | FR-DOC-5 |
| W5 | `fetch_from` (`fetch_if_empty`, Text Editor → `unescape_html(strip_html)`, kolom standar, `None` saat Link gagal, aturan submitted/`allow_on_submit`) | S-DOC-04 (fetch_from) | FR-DOC-5 |
| W6 | Perbaiki Link ke Single (nilai ≠ nama DocType → 1146 500), validasi Link child (`Row #N:`), `CancelledLinkError` | - | Bug [O]; FR-DOC-3 |
| W7 | `_validate_data_fields`: Email (port `split_emails` + `email.utils.getaddresses` strict Python 3.14 + `EMAIL_MATCH_PATTERN`), Name, Phone opsi Data, URL (`urllib.parse.urlparse` bagian scheme/netloc/path), IBAN | S-DOC-04 (opsi Data) | Field Email ada di KT Types dan banyak DocType inti (M5) |
| W8 | Docstatus: `DocStatus(value or 0)` dengan semantik `int()` (`ValueError`), pesan `('Invalid docstatus', N)`, `_check_transition_permission`, `validate_update_after_submit` (parent + child, aturan baris baru `allow_on_submit`) | S-DOC-04 (transisi), S-DOC-11 (bersama lifecycle) | Acceptance "transisi docstatus ilegal" |
| W9 | Pemetaan error DB tulis: PK → `DuplicateEntryError` 409 + msgprint; unique → `UniqueValidationError` 417 (`SHOW INDEX`, label); update data too long → "Value Too Long"; teks `exception` repr tuple `IntegrityError(...)` | S-DOC-07 (nama ganda) | Acceptance "duplikat" |
| W10 | `get_valid_dict`: JSON dict (`json.dumps` ringkas, `ensure_ascii`, urutan sisip), Read Only dict (`repr` Python), list → error | S-DOC-07 (JSON/Read Only) | Koersi FR-DOC-10 |
| W11 | Urutan validasi child di `_validate` (2.1 langkah 2), mandatory child, `set_only_once` Table (`is_child_table_same`) | S-DOC-04 (set_only_once child) | Bersama FR-DOC-6 |
| W12 | `_save_passwords` nyata: Fernet encrypt (`karat-auth::crypto`), upsert/delete `__Auth`, mask `*` | S-DOC-04 (simpan Password) | Tanpa ini setiap DocType ber-Password (KT Types) tidak bisa disimpan; lihat pertanyaan Q-V2 |
| W13 | `repr` str Python lengkap (`str.isprintable` Unicode) untuk pesan yang memuat repr (`AssertionError` Link, `IntegrityError`, `Read Only` dict) | S-DOC-04 (repr non-ASCII) | Teks Tier A ADR 0002 |

### 4.2 Boleh ditunda

| Isi | Usulan milestone | Alasan |
| --- | --- | --- |
| Fieldtype **Phone** (`phonenumbers`): tetap D-4 bila terisi | M7 | Validitas bergantung metadata libphonenumber versi Python; crate Rust `phonenumber` memakai metadata lain, jadi paritas tidak terjamin. Fixture hanya `KT Types.phone` |
| Code `Python`/`PythonExpression` (`compile_command`): tetap D-4 bila terisi | M6 (SDK) atau deviasi permanen | Butuh parser Python dengan posisi error CPython 3.14. Seed `ktt-002` punya `code`, jadi update dokumen itu tetap D-4 |
| `_extract_images_from_text_editor` (data URL → File) | M4 (FR-API-7) | Butuh controller File |
| `notify_link_count` / `update_link_count` | M5 (FR-JOB) | Hanya Redis selama scheduler mati; tidak terlihat di DB oracle |
| `get_datetime` teks non-ISO (`dateutil`) | M7 | Desk dan API resmi mengirim ISO |
| Link ke DocType virtual | M6 | Butuh controller virtual |
| `in_import`, `ignore_validate`, `print_messages` | sesuai Data Import (M7) | Tidak terjangkau HTTP M3 |

Bila butir tunda tetap memakai D-4, baris S-DOC-04 harus dipecah menjadi baris baru ber-milestone M4/M6/M7 agar
acceptance M3 ("13 baris M3 terhapus") terpenuhi. Itu penjadwalan ulang yang perlu persetujuan user (Q-V1).

### 4.3 Stub yang terhapus oleh topik ini

S-HTTP-11, S-HTTP-15, S-DOC-05 (seluruhnya); S-DOC-02 (seluruhnya bila W3 dan W4 selesai); bagian S-DOC-04
(fetch_from, opsi Data, Password, transisi, set_only_once child, repr non-ASCII) dan S-DOC-07 (JSON/Read Only dict,
nama ganda). Sisa S-DOC-04/07 milik topik lifecycle, child table, dan naming.

---

## 5. Jebakan dan kasus tepi

1. **Mandatory sebelum sanitasi**: field `reqd` bisa tersimpan `""` (`<script>x</script>`). Tiru [OC].
2. **Panjang sesudah sanitasi**: `&` → `&amp;` menambah 4 karakter per kemunculan; teks yang tagnya dibuang bisa
   lolos walau aslinya > 140 [OC].
3. **Password disanitasi** sebelum dienkripsi; `<script>` di password hilang diam-diam [OC].
4. **`is_json` Python** menerima `NaN`, `Infinity`, `-Infinity` dan kedalaman sampai batas rekursi Python;
   `serde_json` menolak `NaN` dan berhenti di kedalaman 128. Masukan `[NaN, "<b>x</b>"]` tidak disanitasi upstream.
   Butuh pemeriksa JSON gaya Python, bukan `serde_json::from_str` apa adanya.
5. **`clean_html` tanpa jalan pintas**: semua `_server_messages` dengan `&`, `<`, `>`, atau `\r\n` berubah. Termasuk
   pesan Karat yang sekarang dianggap aman.
6. **Atribut default ammonia** tetap berlaku untuk `clean_html` (tanpa `attributes`), tetapi **diganti** untuk
   `sanitize_html` (dengan `attributes`). Salah pasang berarti `href` hilang atau `colspan` lolos.
7. **html5ever menulis ulang struktur**: `<tbody>` disisipkan, `<td>` di luar tabel dibuang, `<html>/<head>/<body>`
   dilepas, `<noscript>` di-escape, `\r\n` → `\n`, NUL dibuang. Versi html5ever harus sama (0.39.0).
8. **Link di-null-kan saat gagal** dan Dynamic Link sesudah Link: pesan error tergantung urutan (2.9 butir 4).
9. **Link ke Single**: hanya nilai persis nama DocType yang sah; huruf beda pun 1146 [OC].
10. **Kolasi PAD SPACE**: `"kt-simple-seed-1 "` valid dan dikanonisasi tanpa spasi; `KT-SIMPLE-SEED-1` dikanonisasi
    huruf kecil [OC].
11. **Int besar**: Python `int` tak terbatas; pesan panjang menampilkan angka asli. `serde_json` membaca angka di
    luar i64/u64 sebagai f64 dan `cint` Karat men-saturasi. Perlu `Value` bigint atau D-4 untuk angka di luar i64.
12. **`docstatus` = `int()` Python**: `" 1 "` → 1, `"1.0"` → `ValueError`, `1.9` → 1, `true` → 1, `-1`/`3` →
    `('Invalid docstatus', N)`. `cint` Karat salah untuk teks non-angka.
13. **Non-submittable dengan `docstatus=1`** diterima upstream (aksi `submit`, butuh izin submit) [O]. Jangan
    "diperbaiki".
14. **Error transisi tanpa msgprint**: jangan lewat `ctx.throw`.
15. **Duplikat**: 409 vs 417 tergantung `PRIMARY` di pesan MariaDB; pesan unique berasal dari `SHOW INDEX` (index
    komposit: kolom pertama); label `None` bila field tidak ada di meta → pakai nama key.
16. **Nama database di pesan MariaDB** (1146, 1292, 4025): difftest butuh normalisasi nama DB (atau hanya
    membandingkan `exc_type` dan awal `exception`, seperti `desk/savedocs_db_errors`).
17. **Fernet acak** (IV dan timestamp): db_check `__Auth` harus mendekripsi atau menyamarkan kolom `password`.
18. **`get_valid_dict` tidak mengoersi Duration**: respons memantulkan teks klien, DB membulatkan; nilai bukan angka
    → MariaDB 1366 500.
19. **Bool di Int**: respons `true`, DB `1` [OC]. Check bool → `1`.
20. **Koma selalu dibuang** oleh `flt` tanpa melihat `number_format` (`"1,234.5678"` → 1234.5678 [OC], jadi
    `"2,5"` → 25.0 [S]); pengguna locale `#.###,##` yang mengetik desimal dengan koma lewat API mendapat angka x10.
21. **Rating** menghasilkan int `0`/`1` di batas dan float di tengah; JSON respons `0`, bukan `0.0`.
22. **Select default `""`** untuk opsi berawalan newline tersimpan `""`, bukan NULL [OC].
23. **`Today` peka huruf**, `now` tidak; `__user` tidak berlaku untuk `title_field`; default user hanya untuk Link.
24. **FR-DOC-4 urutan beda insert vs save** terhadap `fetch_from` (2.1).
25. **FR-DOC-4 menjaga field tak terbaca**: savedocs overwrite penuh; tanpa reset, user tanpa read permlevel 1 akan
    menulis NULL ke field itu. Jangan menyederhanakan menjadi "abaikan key yang tidak dikirim".
26. **`frappe.client.set_value` vs savedocs**: `set_value` memuat dokumen lalu `update(values)`, savedocs memakai
    dokumen klien utuh. Reset permlevel berlaku sama.
27. **`exception` 403 kadang tidak ada** (insert user_limited KT Types) [O]; aturan `disable_traceback` ada di
    `karat-perm::errors` (topik permission).
28. **`email` "Administrator"** hanya lolos bila owner standard user (insert oleh Administrator) [OC].
29. **`validate_python_code`**: input tidak lengkap lolos; error syntax memakai offset CPython. Jangan meniru dengan
    heuristik.
30. **Seed ber-`code`** (`ktt-002` dst.) tidak bisa di-update di Karat selama Code Python D-4.
31. **`notify_link_count`** memakai `random()`; jangan direplikasi secara deterministik ke DB.
32. **`_validate_constants` kode mati**; jangan di-port.

---

## 6. Usulan desain Rust

### 6.1 Dependency dan letak

- `ammonia = "=4.1.4"` (default features) dan pin `html5ever = "=0.39.0"` lewat `Cargo.lock` (ammonia 4.1.4 meminta
  `html5ever ^0.39`, `cssparser ^0.37`, `url ^2`, `maplit`). Entri `docs/deps.md`: alasan paritas byte dengan nh3
  0.3.7 oracle, lisensi MIT/Apache-2.0, transitif baru (`html5ever`, `markup5ever`, `tendril`, `string_cache`,
  `phf*`, `cssparser`, `url`, `idna`, ...), dampak waktu build (NFR-6). Naik versi hanya bersama naik tag upstream.
- Letak: `karat-core::html` (karena `msgprint` di `karat-core::messages` butuh `clean_html`). Bila waktu build
  `karat-core` jadi masalah, alternatifnya feature `html` di `karat-core`, bukan crate ke-15 (SPEC menetapkan 14).
- Allowlist sebagai data statis yang dibangkitkan dari oracle: `crates/karat-core/src/html/allowlist.rs` (tag,
  atribut, atribut SVG, style, skema URL) dari skrip `crates/karat-core/tests/gen_html_oracle.py`, dengan uji jumlah
  (168/161/142/728/26). Teks lisensi `bleach_allowlist` (BSD) ke `THIRD_PARTY_NOTICES.md`.

```rust
// karat_core::html
pub fn has_html_tags(s: &str) -> bool;                 // <[a-zA-Z][^>]*>
pub fn strip_html(s: &str) -> String;                  // pindah dari karat_doc::validate
pub fn unescape_html(s: &str) -> String;               // html.unescape Python (tabel entitas HTML5 + aturan legacy)
pub fn is_json_py(s: &str) -> bool;                    // json.loads Python: NaN/Infinity, kedalaman, bilangan besar
pub fn sanitize_html(s: &str) -> String;               // nh3 config 2.6; is_json/has_html_tags lebih dulu
pub fn sanitize_html_with(s: &str, o: SanitizeOpts) -> String; // always_sanitize, disallowed_tags
pub fn clean_html(s: &str) -> String;                  // msgprint (ganti S-HTTP-15)
pub fn clean_email_html(s: &str) -> String;
pub fn sanitize_svg(s: &str) -> String;
// karat_core::pyrepr
pub fn py_repr_str(s: &str) -> String;                 // kutip, escape, isprintable (tabel dari Python 3.14)
pub fn py_repr_args(args: &[PyArg]) -> String;         // "('KT Parent', 'KTP-00013', IntegrityError(1062, \"...\"))"
```

`ammonia::Builder` dibuat sekali per konfigurasi (`LazyLock<Builder<'static>>`), karena allowlist statis.

### 6.2 `karat-doc`

Struktur di atas modul yang ada (`validate.rs`, `save.rs`, `defaults.rs`, `serialize.rs`, `db.rs`):

- `validate.rs`
  - `sanitize_content(st, action: Option<&str>) -> FrappeResult<()>` nyata: menulis nilai bersih ke `st.doc`;
    dipanggil untuk parent dan tiap child.
  - `validate_data_fields` nyata via modul baru `validators.rs`: `split_emails`, `validate_email_address`
    (port `email/_parseaddr.py` `AddressList` + pemeriksaan strict `email/utils.py:getaddresses` Python 3.14),
    `validate_name` (regex `\w` Unicode; uji karakter Nl/No), `validate_phone_number`, `validate_url` (subset
    `urlsplit`), `is_valid_iban`. Phone fieldtype dan Code Python tetap D-4 dengan ID stub baru (4.2).
  - `save_passwords(ctx, st)` async: `karat_auth::crypto::fernet_encrypt(token, key)` (baru, pasangan
    `fernet_decrypt`; IV dari `getrandom`, timestamp dari `ctx.now`), SQL upsert/delete `__Auth` persis 2.7.
  - `validate_update_after_submit(ctx, st)` (parent + child).
  - `validate_set_only_once` cabang Table (`is_child_table_same` memakai `as_dict(convert_dates_to_str)`).
  - `run_validate` (di `save.rs`) memanggil urutan 2.1 termasuk loop child.
- `links.rs` (dipisah dari `save.rs:validate_links`): `get_invalid_links(ctx, doc, meta, is_submittable)` untuk parent
  dan child, Single sesuai 2.9 (SELECT ke tabel bila nilai ≠ nama DocType, sehingga error 1146 datang dari MariaDB
  dengan teks asli), `set_fetch_from_value` memakai `DocMeta::fields_to_fetch` dan `get_default_df`.
  `notify_link_count` = no-op ber-stub (M5).
- `perm_write.rs`: `validate_higher_perm_levels(ctx, st)` memakai `karat_perm::fields::permlevel_access(ctx, meta,
  "write", parenttype, user)` dan `DocMeta::high_permlevel_fields`; referensi `defaults::new_doc_template` atau
  `st.doc_before_save`; `restore_masked_fields_from_db(ctx, st)` memakai `karat_perm::fields::masked_fields` dan
  `load::get_doc` (tanpa `FOR UPDATE`).
- `defaults.rs`: `:DocType` default, default user list, `set_defaults` untuk child baru (`parent_doc`, `parentfield`).
- `serialize.rs:cast_valid`: JSON dict → `karat_core::json::py_json_dumps_compact` (separators `,`/`:`,
  `ensure_ascii`), Read Only dict → `repr` Python dict.
- `db.rs`: klasifikasi error `insert_row`/`db_update`: PK (1062 + `PRIMARY`), unique (1062 + `Duplicate`), data too
  long (1406, hanya pesan khusus di update); builder pesan memakai `py_repr_args`.
- `docstatus.rs`: `fn docstatus_from_value(v: &Value) -> FrappeResult<i64>` dengan semantik `int()` (spasi Unicode,
  `_`, tanda; float dipotong; bool; teks lain `ValueError`), dipakai `set_docstatus` dan `check_docstatus_transition`.

### 6.3 `karat-http`, `karat-desk`, `karat-difftest`

- `karat-http/src/pipeline.rs:is_whitelisted`: sanitasi `form_dict` Guest (W2).
- `karat-desk/src/client.rs`: `frappe.client.insert/save/set_value/insert_many` (topik API) memanggil
  `karat_doc::save` lalu `copy_with_fieldlevel_read_permissions`.
- `karat-difftest`: normalizer nama DB di pesan MariaDB (`` `<db>`. `` dan `'<db>.` → `<DB>`), normalizer Fernet
  (`gAAAAA...` → `<FERNET:{plaintext}>` dengan `encryption_key` site, sama di kedua sisi).

### 6.4 Skenario difftest `write/` yang diusulkan

Semua sebagai `milestone: M3`, judul berawalan `e2e-` atau `research-` (aturan data oracle), `expect_same` minimal
`[status, body]` kecuali disebut.

| File | Isi | `db_check` |
| --- | --- | --- |
| `write/validate_mandatory.yaml` | REST v1, v2, `frappe.client.insert`, savedocs: title kosong/spasi/`<p> </p>`, Admin dan user_limited; KT Parent dengan baris child tanpa `item` (dua pesan) | `tabKT Simple` (tanpa baris baru), `tabSeries` |
| `write/validate_select_link.yaml` | Select di luar opsi, Select ber-spasi, Select ber-HTML (`clean_html`), Link tidak ada, Link huruf besar dan spasi belakang (kanonisasi), Link int/bool/float/list, Link ber-`<script>` | `tabKT Simple` |
| `write/validate_dynamic_link.yaml` | KT Types (Admin): `must be set first`, Link gagal lalu Dynamic Link, Link ke DocType huruf kecil, Dynamic ke Single persis dan tidak persis (500, `exception` dinormalisasi DB), child `tags` Link gagal `Row #N` | `tabKT Types`, `tabKT Types Tag` |
| `write/validate_length.yaml` | Data 141, Int ±2^31, `&` × 30 + tag (panjang setelah sanitasi), Small Text > 64 KB insert (1406 500) dan update ("Value Too Long") | `tabKT Simple`, `tabKT Types` |
| `write/validate_unique_duplicate.yaml` | KT Parent `title` ganda (417), KT Types nama ganda lewat `frappe.client.insert` dan REST v1 (409), counter seri tidak naik | `tabKT Parent`, `tabSeries`, `tabKT Types` |
| `write/validate_docstatus.yaml` | KT Submittable: insert docstatus 2/3/-1/"abc"; insert, submit, save docstatus 0 (transisi), ubah title setelah submit (UpdateAfterSubmitError), cancel lalu save; KT Simple docstatus 1 sebagai Administrator | `tabKT Submittable`, `tabVersion` (where docname), `tabSeries` |
| `write/validate_permlevel.yaml` | user_limited: insert KT Simple dengan `secret_note` (reset None), `set_value` dan savedocs update `secret_note` (reset ke DB), savedocs update tanpa key `secret_note` (tetap); Administrator mengubah `secret_note` (berhasil) | `tabKT Simple` (`columns: [name, title, secret_note, modified_by]`), `tabVersion` |
| `write/validate_sanitize.yaml` | KT Simple title/notes dengan script, onerror, `javascript:`, style, `data-`, `<!-- markdown -->`, JSON valid, `a < b`, CRLF, `<script>x</script>` pada title (tersimpan `""`); KT Types per fieldtype (Small Text, Long Text, HTML Editor, Markdown, Color, Autocomplete, Read Only, Attach tidak, JSON tidak) | `tabKT Simple`, `tabKT Types` |
| `write/validate_coercion.yaml` | KT Simple qty `"7.9"`/`"12abc"`/`true`, rate `"1,234.5"`, amount presisi tinggi; KT Types Check/Int/Float/Percent/Rating/Duration/Read Only/JSON dict/JSON list; tanggal tidak sah (1292) | `tabKT Simple`, `tabKT Types` |
| `write/validate_defaults.yaml` | KT Simple tanpa status (Open), status `""`; KT Types tanpa `kind` (`""`), KT Series tanpa `naming_series`; user_perm insert KT Parent tanpa `simple` (`kt-m2-002`); user_perm dengan `simple` di luar izin (403) | `tabKT Simple`, `tabKT Types`, `tabKT Parent`, `tabKT Series` |
| `write/validate_password.yaml` | KT Types dengan password (respons `*********`), `frappe.client.get_password`, simpan ulang dummy, kosongkan | `__Auth` (where `doctype='KT Types' and name like 'e2e-%'`, Fernet dinormalisasi), `tabKT Types` (`password`) |
| `write/validate_email.yaml` | KT Types email sah/tidak sah (tabel 2.3), `Administrator` oleh Administrator | `tabKT Types` |
| `write/validate_set_only_once.yaml` | update dengan `owner` berbeda, `creation` berbeda, `creation` sama dengan teks lain (lolos) | `tabKT Simple` |
| `write/validate_guest_sanitize.yaml` | Guest memanggil method `allow_guest` yang memantulkan argumen (cari method upstream yang cocok; bila tidak ada, cukup unit test) | - |

Skenario yang **butuh fixture v3** (Q-V3): `fetch_from` dan `fetch_if_empty`, `set_only_once` kustom, `non_negative`,
Data opsi Name/URL/IBAN/Phone, default `Today`/`now`/`__user`/`:DocType`, field `precision`, `ignore_xss_filter`,
permlevel tanpa read untuk KT User, field mask yang bisa ditulis KT User, child dengan permlevel dan `allow_on_submit`,
Link bernama `kt_simple` (Session Default), Long Int dan Int `length > 11`. Usulan: DocType `KT Validate`
(+ child `KT Validate Row`, submittable) di `karat_fixtures`, ditambahkan lewat patch seperti `seed_v2`.

Semua skenario yang memakai KT Types bergantung pada penghapusan pagar `Attach` di `guard.rs` (S-DOC-08) dan
naming `Prompt` (S-DOC-03).

### 6.5 Unit test

- `karat-core::html`: corpus golden dari oracle (`tests/data/html.oracle.json`, ±200 masukan untuk `sanitize_html`,
  `clean_html`, `clean_email_html`, termasuk tabel 2.6, SVG, MathML, entitas, komentar, CRLF, NUL), pembangkit
  `gen_html_oracle.py` dijalankan lewat `bench console`; `is_json_py` (NaN, Infinity, kedalaman 200, angka 1e400,
  string berkutip); `unescape_html` (corpus `html.unescape`); jumlah allowlist.
- `karat-core::pyrepr`: corpus `repr(str)` dari Python 3.14 (kutip, `\x`, `\u`, karakter tidak printable, emoji).
- `karat-doc::validators`: corpus email (getaddresses strict), URL (`urlparse`), nama (Unicode), telepon, IBAN.
- `karat-doc::perm_write`: meta in-memory: baru → template, lama → `doc_before_save`, `display_fieldtypes`
  dilewati, Administrator/`ignore_permissions` dilewati, child lama tanpa pasangan tidak di-reset, mask restore.
- `karat-doc::links`: urutan Link lalu Dynamic, null-kan saat gagal, `fetch_if_empty` truthiness, target
  Data/Small Text/Text dari Text Editor, kolom standar, submitted + `allow_on_submit`, Single persis/tidak persis.
- `karat-doc::defaults`: `Today`, `now`/`NOW` (Datetime/Time), `__user`, `:DocType` dengan/tanpa `parent_doc`,
  Select opsi pertama `""`, title_field, default user list.
- `karat-doc::docstatus`: tabel 2.12 dan `int()` (`" 1 "`, `"1.0"`, `"١"`, `1.9`, `true`, `-1`, `3`).
- `karat-doc::serialize`: JSON dict (`é` → `\u00e9`, float repr Python, urutan sisip), Read Only dict repr, Duration
  tidak dikoersi, Rating batas int.
- `karat-doc::db`: pesan `DuplicateEntryError`/`UniqueValidationError` dari teks error MariaDB (kutip dalam nilai,
  key tidak ditemukan), "Value Too Long".
- `karat-auth::crypto`: `fernet_encrypt` lalu `fernet_decrypt` dan dekripsi oleh Python oracle (token dari Karat
  didekripsi `frappe.utils.password.decrypt` di console).

---

## 7. Perkiraan ukuran dan urutan kerja

H = 5,7 jam kerja agen (definisi laporan M2).

| Urutan | Pekerjaan | Perkiraan |
| --- | --- | --- |
| 1 | `karat-core::html` + ammonia + allowlist + corpus golden; `clean_html` msgprint (S-HTTP-15), Guest (S-HTTP-11) | 1,0-1,5 H |
| 2 | `_sanitize_content` parent/child (S-DOC-05) + skenario sanitize | 0,3 H |
| 3 | `docstatus_from_value`, pesan transisi, `validate_update_after_submit` (bersama lifecycle) | 0,4 H |
| 4 | Pemetaan error DB (Duplicate/Unique/too long) + `py_repr` | 0,5 H |
| 5 | FR-DOC-4: `validate_higher_perm_levels`, restore mask (S-DOC-02) | 0,6 H |
| 6 | Default `:` dan list, `fetch_from`, perbaikan Link Single, Link child | 0,8 H |
| 7 | Validator Data (email strict, URL, nama, telepon, IBAN) | 0,8 H |
| 8 | Password (`fernet_encrypt`, `__Auth`) + normalizer difftest | 0,4 H |
| 9 | JSON/Read Only koersi, loop validasi child, `set_only_once` Table | 0,4 H |
| 10 | 13 skenario `write/` + self-check, uji unit | 1,5 H |
| 11 | Fixture v3 (bila disetujui) + snapshot ulang + skenario FR-DOC-5 tambahan | 1,0 H |

Total topik ini ±7,7-9,0 H, sebagian tumpang tindih dengan topik lifecycle (transisi), API (`frappe.client` tulis),
dan child table. Risiko rentang atas: port `getaddresses` strict dan corpus sanitasi yang memunculkan selisih
html5ever/ammonia (mitigasi: pin versi persis).

### Pertanyaan terbuka

- **Q-V1**: Phone fieldtype dan Code Python tetap D-4 di M3 sebagai baris stub baru (M7/M6), sehingga S-DOC-04 bisa
  dihapus? Atau dianggap deviasi permanen?
- **Q-V2**: `_save_passwords` (enkripsi `__Auth`) dikerjakan di M3 sebagai bagian FR-DOC-1, mendahului FR-AUTH-6
  (M5)? Rekomendasi: ya, karena dekripsi sudah ada dan tanpa itu KT Types tidak bisa disimpan sama sekali.
- **Q-V3**: Boleh menambah fixture v3 (`KT Validate`) dan membangkitkan ulang snapshot? Tanpa itu FR-DOC-5
  (`fetch_from`, default dinamis) dan sebagian FR-DOC-3/4 hanya teruji di unit test, bukan difftest.
- **Q-V4**: `ammonia` dan `html5ever` dipatok persis ke versi nh3 oracle (4.1.4 / 0.39.0), walau ada 4.1.10 dan
  4.2.x yang lebih baru?

## Lampiran: data riset di oracle

- Dibuat lewat HTTP lalu dihapus lewat `DELETE /api/resource/KT Simple/<name>` (202): `ujavado0c6`
  (`research-val-a1`), `ul9j8qd0r8` (`research-val-a2`). Yang tersisa: `tabVersion umv75k0a0b` (update ujavado0c6)
  dan `tabDeleted Document` `1ls8e4h52c`, `1lsa6r1pjp`. Seed tidak berubah (dicek `modified` seed KT Simple dan
  `ktt-002`).
- Semua percobaan `bench console` di-rollback; dicek: tidak ada `KT Submittable`/`KT Types`/`KT Parent` berjudul
  `research-val%`, counter `KTS-` tetap 7, counter seri `''` tetap 12, `__Auth` tanpa baris `research-val%`.
- Percobaan error HTTP tidak menulis apa pun. Request HTTP bisa menambah kunci Redis `_link_count` oracle (sampel
  10%); tidak pernah di-flush karena scheduler mati.
- DB Karat pribadi `karat_m3val` dan `var/sites-karat_m3val` sudah dihapus, kunci Redis `karat_m3val|*` dikosongkan,
  proses Karat port 18177 dimatikan.
