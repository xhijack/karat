# Riset M3: penamaan dan child table (FR-DOC-6, FR-DOC-7, FR-DOC-8)

Tanggal: 8 Desember 2026. Upstream: frappe `v16.63.1` (`042b5897`). Oracle: `oracle.localhost:8020`, MariaDB 11.8.9,
`REPEATABLE-READ`, `innodb_snapshot_isolation=1`, gunicorn `--workers=2 --threads=4 --worker-class=gthread`.

Penanda sumber di dokumen ini:

- **[O]** diverifikasi lewat HTTP ke oracle (data `research-…`, sudah dibersihkan, lihat 3.9).
- **[K]** diverifikasi di `bench console` oracle dalam transaksi yang di-rollback (SQL direkam dengan membungkus
  `frappe.db.execute_query`).
- **[S]** hanya dari membaca source upstream.

## 1. Sumber upstream yang dibaca

Path relatif ke `reference/frappe/frappe/`.

| File | Fungsi (baris) |
| --- | --- |
| `model/naming.py` | `NamingSeries` (47–138: `__init__`, `validate`, `generate_next_name`, `get_prefix`, `get_preview`, `update_counter`, `get_current_value`), `set_new_name` (141–198), `is_autoincremented` (201–207), `set_name_from_naming_options` (210–233), `set_naming_from_document_naming_rule` (236–257), `set_name_by_naming_series` (260–268), `make_autoname` (271–293), `_get_timestamp_prefix` (296–307), `_generate_random_string` (310–323), `parse_naming_series` (326–387), `has_custom_parser` (390–392), `determine_consecutive_week_number` (395–405), `getseries` (408–432), `revert_series_if_last` (435–487), `get_default_naming_series` (490–498), `validate_name` (501–528), `append_number_if_name_exists` (531–558), `_set_amended_name` (561–578), `_field_autoname` (581–587), `_prompt_autoname` (590–597), `_format_autoname` (600–618) |
| `model/document.py` | `Document.__init__` (434–467), `load_children_from_db`/`_load_child_table_from_db` (577–624), `insert` (677–766), `_save` (798–857), `validate_amended_from` (859–864), `update_children` (887–894), `update_child_table` (896–928), `reset_computed_child_tables` (930–934), `Document.set_new_name` (970–994), `set_user_and_timestamp` (1037–1063), `set_docstatus` (1065–1070), `_validate` (1072–1102), `_set_defaults` (1344–1359), `set_parent_in_children` (1439–1443), `set_name_in_children` (1445–1449), `_validate_mandatory` (1465–1486), `_validate_links` (1488–1507), `get_all_children` (1544–1560), `update` (2373–2400), `update_if_missing` (2402–2415), `set` (2441–2454), `append` (2460–2495), `extend` (2513–2520), `remove` (2522–2531), `_init_child` (2533–2560), `init_child_tables` (2690–2703), `init_valid_columns` (2705–2716), `as_dict` (2753–2804), `_handle_hash_conflict` (2822–2828), `db_insert` (2830–2918), `db_update` (2920–2963), `show_unique_validation_message` (2973–2989), `get_field_name_by_key_name` (2991–3017), `_get_missing_mandatory_fields` (3055–3099), `_validate_selects` (3224–3252), `_sync_autoname_field` (3370–3379) |
| `model/create_new.py` | `get_new_doc` (18–31), `make_new_doc` (34–47) |
| `model/delete_doc.py` | `delete_doc` (166–250, cabang dokumen biasa), `add_to_deleted_document` (252–261), `update_naming_series` (264–270), `insert_feed` (595–614) |
| `model/__init__.py` | `optional_fields` (100), `table_fields = ("Table", "Table MultiSelect")` (103), `log_types` (127–) |
| `database/sequence.py` | `create_sequence` (28–111), `get_next_val` (113–127), `set_next_val` (130–162) |
| `database/mariadb/schema.py` | `create` (43–52: kolom `name bigint` untuk autoincrement, `name uuid` untuk UUID) |
| `database/schema.py` | Link ke DocType UUID → kolom `uuid` (425–434) |
| `database/database.py` | `sql` (270–310: 1213/1020 → `QueryDeadlockError`), `get_next_sequence_val`/`set_next_sequence_val` (1605–1615) |
| `database/mariadb/mysqlclient.py` | `is_deadlocked` (30–32: `ER.LOCK_DEADLOCK`, `ER.CHECKREAD`) |
| `app.py` | `handle_exception` (380–395) |
| `core/doctype/document_naming_rule/document_naming_rule.py` | `DocumentNamingRule.apply` (90–104), `validate_duplicate` |
| `cache_manager.py` | `get_doctype_map_key` (15–16), `get_doctype_map` (215–219), `clear_doctype_map` (222–223) |
| `desk/form/save.py` | `savedocs` (16–53), `send_updated_docs` (94–103), `set_local_name` (106–118) |
| `api/v1.py` | `create_doc` (42–45), `update_doc` (48–63), `delete_doc` (66–70) |
| `api/v2.py` | `create_doc` (174–181), `update_doc` (197–211), `delete_doc` (214–217) |
| `client.py` | `insert` (221–228), `insert_many` (231–242), `save` (245–256), `insert_doc` (538–554), `delete_doc` (557–) |
| `auth.py` | `validate_api_key_secret` (740–752: `frappe.db.get_value("User", {"api_key": …})`) |

Fixture (`oracle/apps/karat_fixtures/.../doctype/*.json`), mode `autoname` per DocType uji:

| DocType | `autoname` | `naming_rule` | Catatan |
| --- | --- | --- | --- |
| KT Simple, KT Owned, KT Public | `hash` | Random | |
| KT Child, KT Types Tag | `hash` | (kosong) | child table (`istable=1`) |
| KT Series | `naming_series:` | By "Naming Series" field | field `naming_series` Select `KT-SER-.YYYY.-\nKT-.####` default `KT-SER-.YYYY.-` reqd; KT User hanya read (Custom DocPerm) |
| KT Parent | `format:KTP-{#####}` | Expression | `title` unique, `items` Table KT Child, `track_changes=1`; KT User create/write |
| KT Submittable | `KTS-.#####` | Expression (old style) | `is_submittable`, `amended_from`, `track_changes=1`; KT User create..amend |
| KT Tree | `field:node_name` | By fieldname | `node_name` unique; KT User read saja |
| KT Types | `Prompt` | Set by user | `tags` Table MultiSelect KT Types Tag; KT User read saja |
| KT Single | (kosong) | | Single |

Tidak ada DocType uji untuk `autoincrement`, `UUID`, Document Naming Rule, atau `format:` dengan `{field}`/`{YYYY}`.
DocType inti v16 dengan `autoincrement`: `Web Form List Column` (child) dan `Flow Knowledge Chunk`; sequence
`web_form_list_column_id_seq` dan `flow_knowledge_chunk_id_seq` ada di snapshot (`CREATE SEQUENCE … nocache nocycle`
lalu `DO SETVAL(…, 1, 0)`). Tidak ada DocType inti dengan `UUID`. Snapshot `tabSeries`: `('',12)`, `('KT-',2)`,
`('KT-SER-2026-',3)`, `('KTS-',7)`; `tabDocument Naming Rule` kosong; `Document Naming Settings.default_amend_naming =
"Amend Counter"`, `Amended Document Naming Settings` kosong [O].

## 2. Perilaku presisi

### 2.1 Di mana penamaan terjadi dalam lifecycle

`Document.insert` [S, urutan diverifikasi M1]: `_set_defaults` → `set_user_and_timestamp` → `set_docstatus` →
`check_permission("create")` → `check_if_latest` → `_validate_links` (induk dan child) → `run_method("before_insert")` →
**`Document.set_new_name(set_name, set_child_names=True)`** → `set_parent_in_children` → `validate_higher_perm_levels` →
`run_before_save_methods` → `_validate` → `set_docstatus` → `db_insert` induk (atau `update_single`) → **`d.db_insert()`
untuk setiap child** (kecuali DocType virtual) → `reset_computed_child_tables` → `after_insert` → `validate_amended_from`
dan `copy_attachments_from_amended_from` bila `amended_from` → `relink_mismatched_files` → `run_post_save_methods` →
hapus `__islocal`/`__unsaved` induk → `_follow_document`.

Akibatnya:

- Permission ditolak (403) terjadi **sebelum** penamaan: counter tidak disentuh [O: 50×403 KT Series oleh
  `user_limited`, `tabSeries` tetap].
- Error validasi (mandatory, select, unique, link child) terjadi **sesudah** penamaan: pesan memuat nama yang baru
  dibuat (mis. `[KT Parent, KTP-00016]: item, item`), lalu seluruh transaksi di-rollback sehingga increment
  `tabSeries` ikut batal; insert sukses berikutnya memakai nomor yang sama [O: `''` tetap 15 setelah 6 error, lalu
  `user_limited` mendapat `KTP-00016`].
- Validasi `amended_from` (`validate_amended_from`) terjadi setelah `db_insert`: nama amendment sudah dihitung dan
  ditulis sebelum error [K: `KTS-00008-3` lalu `ValidationError … cannot be amended because it is not cancelled`].

`Document._save` (update): `check_if_locked` → `_set_defaults` (hanya child baru) → `_restore_masked_fields_from_db` →
`check_permission("write")` → `set_user_and_timestamp` → `set_docstatus` → `check_if_latest` (muat induk + child
`FOR UPDATE`) → **`set_parent_in_children`** → **`set_name_in_children`** (child tanpa `name` diberi nama) →
`validate_higher_perm_levels` → `_validate_links` → `run_before_save_methods` → `_validate` (kecuali cancel) → … →
`db_update` induk → **`update_children`** → `reset_computed_child_tables` → `run_post_save_methods`.

### 2.2 `Document.set_new_name(force=False, set_name=None, set_child_names=True)` (document.py 970–994) [S]

1. `flags.name_set` dan bukan `force` → return. **REST v2 `create_doc` men-set `flags.name_set=True` bila body punya
   `name` str/int** (v2.py 180–181): seluruh penamaan (termasuk `validate_name` dan penamaan child) dilewati [O].
2. `autoname.lower() == "prompt"` dan `self.get("__newname")` truthy → `self.name = validate_name(doctype, __newname)`,
   `flags.name_set=True`, **return tanpa menamai child** (child dinamai belakangan di `db_insert`: `if not self.name:
   set_new_name(self)`).
3. `set_name` → `validate_name(doctype, set_name)`; selain itu `naming.set_new_name(self)`.
4. `set_child_names` → `naming.set_new_name(d)` untuk setiap child (nama klien child **ditimpa**, kecuali jalur 1 dan 2).
5. `flags.name_set = True`.

### 2.3 `naming.set_new_name(doc)` (naming.py 141–198) [S, cabang dikonfirmasi K/O]

Urutan persis:

1. `doc.run_method("before_naming")` (controller + `doc_events`).
2. `autoname = meta.autoname or ""`. Bila `autoname.lower()` bukan `prompt`/`uuid` dan bukan `frappe.flags.in_import`:
   `doc.name = None` (nama klien dibuang; v1 `{"name": "research-ignored"}` ke KT Series → `KT-0003` [O]).
3. `is_autoincremented` (bukan Single dan `meta.autoname == "autoincrement"`, peka huruf) →
   `doc.name = frappe.db.get_next_sequence_val(doctype)` = `SELECT nextval(\`<scrub(doctype)>_id_seq\`)` (int),
   **return tanpa `validate_name`**. Sequence MariaDB non-transaksional: rollback tidak mengembalikan nilai (celah).
4. `meta.autoname == "UUID"` (peka huruf): name kosong → `str(uuid7())`; objek `UUID` → `str`; str → `UUID(name)` harus
   valid, kalau tidak `InvalidUUIDValue` "Invalid value specified for UUID: {name}" (417); nama str valid **disimpan apa
   adanya** (huruf besar, kurung kurawal tidak dinormalkan) [K]. Return tanpa `validate_name`. Kolom `name uuid`.
5. `getattr(doc, "amended_from", None)` truthy → `_set_amended_name(doc)`; bila menghasilkan nama → return **tanpa
   `validate_name`**. Ini berlaku untuk DocType apa pun yang dict-nya membawa key `amended_from`, termasuk yang tidak
   punya kolom itu: KT Simple + `amended_from` → `SELECT amended_from FROM tabKT Simple …` → 500
   `OperationalError (1054, "Unknown column 'amended_from' in 'SELECT'")` [K].
6. Selain itu, Single → `doc.name = doctype`.
7. `not doc.name` → `set_naming_from_document_naming_rule(doc)`: dilewati untuk `log_types`, `DOCTYPES_FOR_DOCTYPE`,
   `DefaultValue`, `Patch Log`; aturan dibaca dari **`frappe.client_cache` kunci `document_naming_rule_map::<doctype>`**
   (generator `frappe.get_all("Document Naming Rule", filters={"document_type": dt, "disabled": 0}, order_by="priority
   desc")`), lalu `frappe.get_cached_doc("Document Naming Rule", name).apply(doc)` sampai satu memberi nama. Berlaku juga
   untuk child DocType.
8. `not doc.name` → `doc.run_method("autoname")` (controller, "By script").
9. `not doc.name and autoname` → `set_name_from_naming_options(autoname, doc)` (2.4).
10. `not doc.name` → `make_autoname("hash")` (sudah di-port M1).
11. `doc.name = validate_name(doctype, doc.name)` (2.9).

### 2.4 `set_name_from_naming_options(autoname, doc)` [S, K]

Dicek dengan `autoname.lower()`, urutan:

| Cabang | Perilaku |
| --- | --- |
| `startswith("field:")` | `doc.name = cstr(doc.get(autoname[6:])).strip()`; kosong → `frappe.throw("{label} is required")` (417 ValidationError, mis. "Node Name is required" [O]). Nilai int → `"12345"` [K] |
| `startswith("naming_series:")` | `set_name_by_naming_series`: `naming_series` kosong → `get_default_naming_series` (opsi pertama yang truthy dari `options.split("\n")`); masih kosong → "Naming Series mandatory"; lalu `make_autoname(naming_series + ".#####", "", doc)` |
| `startswith("prompt")` | `_prompt_autoname`: name kosong → `frappe.throw("Please set the document name")` (417 [O]) |
| `startswith("format:")` | `_format_autoname` (2.6) |
| `"#" in autoname` | `make_autoname(autoname, doc=doc)` (2.5), mis. `KTS-.#####` |
| lainnya | tidak ada nama → fallback hash (mis. `autoname` `role_profile` tanpa controller) |

`_sync_autoname_field` (di `_validate`, setiap insert dan save): untuk `field:<f>` dengan `self.name`, `cast(name, df)`
dibandingkan dengan `self.<f>`; bila beda, field **di-set ulang ke `name`**. Insert `node_name=" research-tree-2 "` →
name dan `node_name` keduanya `research-tree-2` [O]. Pada dokumen lama yang `node_name`-nya diubah,
`_sync_autoname_field()` mengembalikannya ke `name` (`tree-a` [K], dipanggil langsung); karena method itu jalan di
`_validate`, save lewat HTTP akan diam-diam mengabaikan perubahan `node_name` [S].

### 2.5 `NamingSeries` dan `parse_naming_series` [S, K]

`NamingSeries(series)`: bila tidak ada `#`, tambahkan `.#####`. `validate()` (dipanggil `generate_next_name` kecuali
`ignore_validate`):

1. Tidak ada `.` → `InvalidNamingSeriesError` "Invalid naming series {bold}: dot (.) missing" (417).
2. Tidak cocok `NAMING_SERIES_PATTERN = ^[\w\- \/.#{}]+$` (`re.UNICODE`, `re.match`; `$` Python juga cocok sebelum
   `\n` terakhir) → "Special Characters except '-', '#', '.', '/', '{{' and '}}' not allowed in naming series {bold}"
   (pesan sesudah `.format` berisi `{` dan `}` tunggal [K]).
3. Ada `#` tapi tidak ada `.#` → "Invalid naming series {bold}: dot (.) missing before the numeric placeholders. Kindly use
   a format like <b>ABCD.#####</b>." Catatan: `"ABC#"` gagal di langkah 1 dulu ("dot (.) missing") [K].

`parse_naming_series(parts, doc, number_generator=getseries)`: `parts` dipecah `.`; `today = now_datetime()` (zona waktu
site) sekali; untuk tiap `e` yang tidak kosong:

| `e` | `part` |
| --- | --- |
| diawali `#` | hanya `#` **pertama**: `number_generator(name_sejauh_ini, len(e))`; `#` berikutnya → `""` (`RES-.##.-.FOO.-.####` → `RES-01-FOO-` [K]) |
| hook `naming_series_variables[e]` | `frappe.get_attr(hook)(doc, e)` (tidak ada app yang memakainya di oracle) |
| `YY`/`MM`/`DD`/`YYYY`/`JJJ` | `strftime` `%y`/`%m`/`%d`/`%Y`/`%j` |
| `WW` | `%V` ISO, Januari dengan minggu ≥52 → `"00"`, Desember dengan minggu ≤1 → `"53"` |
| `timestamp` | `str(today)` (`2026-12-08 09:05:49.520371`; tanpa `.ffffff` bila mikrodetik 0) |
| `doc` ada dan (`e` diawali `{` atau `e` ada di `doc.__dict__`) | kurung dibuang, `doc.get(e)` |
| lainnya | `e` literal |

Penggabungan: `str` ditambahkan **apa adanya** (tanpa strip); `int`, `datetime`, `date`, `time`, `timedelta` →
`cstr(part).strip()`; tipe lain (**`float`, `Decimal`, `None`**) dibuang diam-diam; `bool` adalah `int` → `"True"`.
Contoh [K, `doc` KT Series `title="research-T"`, `naming_series="KT-.####"`, atribut `posting=date(2025,3,4)`]:

| Kunci | Hasil | Kunci `tabSeries` |
| --- | --- | --- |
| `RES-.YY.-.MM.-.DD.-.####` | `RES-26-12-08-0001` | `RES-26-12-08-` |
| `RES-.YYYY.-.JJJ.-.WW.-.##` | `RES-2026-342-50-01` | `RES-2026-342-50-` |
| `RES-.title.-.###` dan `RES-.{title}.-.###` | `RES-research-T-001` | `RES-research-T-` |
| `RES-.{naming_series}.-.##` | `RES-KT-.####-01` | `RES-KT-.####-` |
| `RES-.unknownfield.-.##` | `RES-unknownfield-01` (literal) | |
| `RES-.{unknownbrace}.-.##` | `RES--01` (None dibuang) | |
| `RES-.posting.-.##` | `RES-2025-03-04-01` | |
| `RES-.idx.-.##`, `RES-.docstatus.-.##` | `RES-0-01` (atribut bawaan ikut cocok) | |
| `RES.#.#` | `RES1` | `RES` |
| `.####` | `0013` (kunci `''`) | `''` |
| `#####` | `InvalidNamingSeriesError` dot missing | |

`naming_series:` [K]: `""` → default `KT-SER-.YYYY.-` → `KT-SER-2026-00155`; nilai di luar opsi (`RES-X-`) **diterima**
(`_validate_selects` melewati field `naming_series`, document.py 3229) → `RES-X-00001`, baris `tabSeries` baru;
`RES-.##` → `RES-01`; `RES##` → `RES##00001` (`.#####` ditambahkan lalu lolos validasi); `RES$` → 417
InvalidNamingSeriesError; `naming_series=5` (int) → 500 `TypeError: unsupported operand type(s) for +: 'int' and 'str'`.

### 2.6 `_format_autoname` [S, K]

`autoname[autoname.find(":")+1:]`, lalu setiap cocokan `BRACED_PARAMS_PATTERN = (\{[\w | #]+\})` diganti
`parse_naming_series([param[1:-1]], doc=doc)`. **Setiap parameter diurai sendiri dengan `name=""`, jadi `{#####}`
selalu memakai kunci `tabSeries` `''`** (bug upstream, terlihat dari luar): KT Parent, Auto Repeat (`AUT-AR-{#####}`),
Automation Flow (`AUTO-{#####}`), dan semua `format:` lain berbagi satu counter `''`. Snapshot `''=12` = 12 seed
KT Parent [O]. Dua parameter `#` → dua increment (`format:RES-{#}-{##}` → `RES-13-14` [K]). Isi kurung yang bukan field
tetap literal (`{nofield}` → `nofield`, `{ti tle}` → `ti tle`); field None → kosong. `Format:` (huruf besar) tetap
dikenali karena dicek dengan `lower()`. Tidak ada `NamingSeries.validate`.

### 2.7 `getseries(key, digits)` (naming.py 408–432) dan locking FR-DOC-8 [K, O]

SQL persis untuk MariaDB (di transaksi request, tanpa commit/savepoint sendiri):

```sql
SELECT `current` FROM `tabSeries` WHERE `name`=%(param1)s FOR UPDATE      -- pypika, param dict
-- ada baris dan current bukan NULL:
UPDATE `tabSeries` SET `current` = `current` + 1 WHERE `name`=%s           -- hasil = current + 1
-- tidak ada baris:
INSERT INTO `tabSeries` (`name`, `current`) VALUES (%s, 1)                -- hasil = 1
```

Hasil `("%0" + str(digits) + "d") % current` (lebih panjang dari `digits` bila melewati; negatif `-001`). Tidak ada
`INSERT … ON DUPLICATE KEY` di MariaDB (itu cabang sqlite). Satu insert KT Series oleh Administrator di console hanya
menjalankan 6 query: `SELECT module,custom,is_tree FROM tabDocType` (cache controller dingin), tiga query di atas,
`INSERT INTO tabKT Series …` [K].

Locking: baris `tabSeries` dikunci `FOR UPDATE` sampai commit request, jadi insert ke kunci yang sama berjalan serial.
Dua bahaya konkuren dari setelan MariaDB oracle:

1. **`innodb_snapshot_isolation=1` → ER_CHECKREAD 1020**: bila transaksi sudah punya read view (ada *consistent read*
   sebelumnya di transaksi itu) dan baris `tabSeries` diubah transaksi lain yang commit setelah read view dibuat,
   `SELECT … FOR UPDATE` gagal "Record has changed since last read in table 'tabSeries'; try restarting transaction".
   `is_deadlocked` menganggap 1020 dan 1213 deadlock → `QueryDeadlockError(e)` → respons JSON 500 (cabang 508 di
   `app.py` hanya untuk respons non-JSON dan `InternalError` db). Upstream **tidak** retry. Rollback membatalkan
   increment, jadi tidak ada celah nomor dan tidak ada nama ganda.
2. **Kunci baru (gap lock) → ER_LOCK_DEADLOCK 1213**: `FOR UPDATE` pada kunci yang belum ada mengambil gap lock yang
   kompatibel antar transaksi; dua `INSERT` berikutnya saling tunggu. Tidak teramati di oracle (30 paralel, kunci baru,
   semua 200) karena worker Python oracle hanya 8 thread dan jeda SELECT→INSERT sangat pendek [O]; Karat yang benar-benar
   paralel bisa mengalaminya.

Hasil pengukuran [O] (curl paralel `xargs -P N`, `POST /api/resource/<DocType>` body `{"title": "research-par-…"}`):

| Run | DocType, kunci | Auth | N | 2xx | Gagal | Nama unik / berurutan | Waktu dinding |
| --- | --- | --- | --- | --- | --- | --- | --- |
| adm50 | KT Series, `KT-SER-2026-` (ada) | sesi Administrator + CSRF | 50 | 50 | 0 | ya, 00005–00054 | 0,32 s |
| adm100 | KT Series, `KT-SER-2026-` | sesi Administrator | 100 | 100 | 0 | ya, 00055–00154 | 0,55 s |
| newkey | KT Series, `naming_series="research-par-.####"` (kunci baru) | sesi Administrator | 30 | 30 | 0 | ya, 0001–0030 | 0,21 s |
| ktser50 | KT Series, `KT-.####` | sesi Administrator | 50 | 50 | 0 | ya, KT-0004–0053 | 0,30 s |
| lim50 | KT Series | token `user_limited` | 50 | 0 | 50×403 PermissionError | – | 0,25 s |
| limsub | KT Submittable, `KTS-` | **token** `user_limited` | 50 | 14 | **36×500 QueryDeadlockError (1020)** | ya, 00008–00021 | 0,33 s |
| admsub | KT Submittable, `KTS-` | sesi Administrator | 50 | 50 | 0 | ya, 00022–00071 | 0,29 s |
| limsess | KT Submittable, `KTS-` | sesi `user_limited` | 50 | 50 | 0 | ya, 00072–00121 | 0,31 s |

Kesimpulan: tidak ada nama ganda di semua run; `tabSeries.current` = awal + jumlah sukses. Kegagalan 1020 hanya muncul
bila transaksi sudah membaca DB sebelum `getseries`: jalur token membaca `tabUser` di `validate_api_key_secret`. Jalur
sesi (sesi, role, meta, default, controller semuanya dari cache Redis/proses) tidak melakukan consistent read sebelum
`getseries`, sehingga `FOR UPDATE` adalah pembacaan pertama dan tidak terkena cek snapshot. DocType dengan field Link
yang terisi juga akan membaca DB lebih dulu (`_validate_links` sebelum penamaan) [S].

### 2.8 `_set_amended_name` (naming.py 561–578) [K]

1. `action = frappe.db.get_value("Amended Document Naming Settings", {"document_type": dt}, "action", cache=True)`;
   kosong → `frappe.get_single_value("Document Naming Settings", "default_amend_naming")` (oracle: `Amend Counter`).
2. `"Default Naming"` → return tanpa nama (penamaan biasa jalan; `KTS-00008` di-amend → `KTS-00009` [K]).
3. Selain itu `am_id=1`, `am_prefix=amended_from`; bila `frappe.db.get_value(dt, amended_from, "amended_from")` truthy
   (dokumen asal sendiri amendment): `am_id = cint(amended_from.split("-")[-1]) + 1`, `am_prefix = "-".join(split[:-1])`.
4. `name = am_prefix + "-" + str(am_id)`.

Rantai [K]: `KTS-00008` → `KTS-00008-1` → `KTS-00008-2`; dari `KTS-X-Y` (tanpa `amended_from`) → `KTS-X-Y-1`. Amend dari
dokumen yang tidak ada → `LinkValidationError "Could not find Amended From: KTS-NOPE"` (link dicek sebelum naming).

### 2.9 `validate_name(doctype, name)` (naming.py 501–528) [O, K]

1. Falsy (None, `""`, `0`) → ValidationError "No Name Specified for {doctype}" (417).
2. `int`: DocType autoincrement → `set_next_sequence_val(doctype, name, is_val_used=True)` = `SELECT SETVAL(\`seq\`,
   name, true)` lalu return int; selain itu NameError "Invalid name type (integer) for varchar name column" (409 [O]).
3. `startswith("New " + doctype)` (sebelum strip) → NameError "There were some errors setting the name, please contact
   the administrator" (409 [O]).
4. `strip()`; bukan Single dan `name == doctype` dan bukan `"DocType"` → NameError "Name of {dt} cannot be {name}" (409).
5. Ada `<` atau `>` → NameError "Name cannot contain special characters like '<', '>'"; di `_server_messages` teksnya
   ter-escape `'&lt;', '&gt;'`, di `exception` tidak (409 [O]).

### 2.10 `db_insert` dan nama ganda [O]

- Tabrakan PK dengan `meta.autoname == "hash"` (persis, peka huruf) → `_handle_hash_conflict`: `flags.retry_count += 1`,
  percobaan ke-5 melempar error DB asli, selain itu `name = None` dan `db_insert()` lagi (sudah di-port M1). Child
  dengan `autoname` kosong yang jatuh ke hash **tidak** mendapat retry.
- Tabrakan PK lainnya → `msgprint("{doctype} <strong>{name}</strong> already exists", title="Duplicate Name",
  indicator="red")` (tanpa `raise_exception`/`__frappe_exc_id`) lalu `raise frappe.DuplicateEntryError(doctype, name,
  e)` → **409**, `exception` = `frappe.exceptions.DuplicateEntryError: ('KT Types', 'research-types-1',
  IntegrityError(1062, "Duplicate entry 'research-types-1' for key 'PRIMARY'"))`. Collation `utf8mb4_unicode_ci`:
  `RESEARCH-TREE-1` bertabrakan dengan `research-tree-1`, pesan memakai nama yang dikirim.
- Tabrakan unique lain → `show_unique_validation_message`: key name diambil dari pesan error
  (`str(e).split("'")[-2]`), `SHOW INDEX FROM tab<dt> WHERE key_name=%s AND Non_unique=0` → kolom → label →
  `msgprint("{label} must be unique")` lalu `UniqueValidationError(doctype, name, e)` → 417, mis. "Title must be
  unique" dengan nama `KTP-00016` yang sudah terpakai di teks `exception` (KT Parent `title` unique).

### 2.11 `revert_series_if_last` saat hapus (delete_doc.py 264–270, naming.py 435–487) [O, K]

`update_naming_series(doc)` dipanggil `delete_doc` sebelum `delete_from_table`:

- `autoname` diawali `naming_series:` dan `doc.naming_series` truthy → `revert_series_if_last(doc.naming_series,
  doc.name, doc)`.
- `autoname.split(":", 1)[0]` bukan `Prompt`/`field`/`hash`/`autoincrement` (peka huruf) →
  `revert_series_if_last(autoname, name, doc)`. Untuk `format:…`, `UUID`, `prompt` (huruf kecil) panggilan ini terjadi
  tetapi tidak menemukan baris (kunci `format:KTP-{#####}`), jadi tidak pernah revert.

Penurunan kunci: `.#` di key → `prefix, hashes = key.rsplit(".", 1)`; bila `#` tidak di `hashes` (mis. `RS-.####.-X`)
cari `#+` di key, hapus `hashes` dari name dan `####` dari prefix. Tanpa `.#` → `prefix = key`. Prefix berisi `.`
(placeholder tanggal) → `boundary = len(parse_naming_series(prefix.split("."), doc=doc))` (hanya panjang; memakai
`getseries` default bila prefix masih punya bagian `#`), `count = cint(name[boundary:])`, `prefix = name[:boundary]`
(diambil dari nama dokumen, jadi hapus di hari/tahun lain tetap benar); selain itu `count = cint(name.replace(prefix,
""))`. Lalu `SELECT current … FOR UPDATE`; bila `current == count`: `UPDATE tabSeries SET current = current - 1 WHERE
name=%s`. Nama amendment (`KTS-00007-1` → `cint("00007-1")=0`) tidak pernah revert.

Hapus [O]: `DELETE /api/resource/KT Series/KT-SER-2026-00154` (terakhir) → 202 `{"data":"ok"}`, `current` 154→153;
`KT-SER-2026-00100` (bukan terakhir) → tetap 153; `DELETE KT Parent/KTP-00016` → child ikut terhapus, `''` tetap 16.
Efek samping setiap hapus: baris `tabDeleted Document` (`data` = `as_json` termasuk child) dan `tabComment`
`comment_type=Deleted`, `subject="<DocType> <name>"`.

### 2.12 Child table: konstruksi dari dict [O, S]

`Document.update(d)` / `set(key, value)` untuk field `Table`/`Table MultiSelect` (`model.table_fields`): list diganti
`[]` lalu `extend(key, value)` → `iter(value)` (bukan iterable → `ValueError` tanpa pesan, 500) → `append` setiap
elemen → `_init_child(value, key)`:

1. Bukan `Document` → `value["doctype"] = <options>` (str/dict-key → `TypeError: 'str' object does not support item
   assignment` 500 [O]; `None` → `{}` → baris kosong, nanti mandatory [O]).
2. `parent = self.name` (nama saat konstruksi), `parenttype = self.doctype`, `parentfield = key` (**menimpa** nilai klien
   [O: `parentfield="bogus"`, `doctype="Bogus"` diabaikan]).
3. `docstatus` None → 0. `name` kosong → `__islocal = 1` dan `__temporary_name = generate_hash(10)`.
4. `idx`: `append` dengan `position=-1` → bila `idx` falsy, `idx = len(table)` setelah append. **Tidak ada penomoran
   ulang**: idx klien dipertahankan (1, 7, 3 tersimpan apa adanya [O]); `append(position=n)` dan `remove()` adalah
   satu-satunya yang menomori ulang (dipakai controller, bukan jalur HTTP).
5. `init_valid_columns` per child (default `docstatus=0`, `idx=0`, kolom lain None).

Child dengan `name` **tidak** dianggap baru, kecuali klien juga mengirim `__islocal` truthy.

### 2.13 Child table: insert [O]

- `_set_defaults`: untuk setiap child `is_new()`, `update_if_missing(get_new_doc(child_dt, parent_doc, parentfield,
  as_dict=True))`; template berisi `__islocal: 1`, **`__unsaved: 1`**, `owner` = user sesi, default field. Baris ber-name
  tidak mendapat default.
- `set_user_and_timestamp`: setiap child `modified`/`modified_by` = induk; `owner`/`creation` hanya bila kosong →
  **child baru mewarisi `creation` induk** (bukan `now()`), dan `owner`/`creation` kiriman klien dipertahankan
  (`owner="someone@x"`, `creation="2020-01-01 00:00:00"` tersimpan [O]).
- `set_docstatus`: child = docstatus induk.
- Penamaan (`set_child_names`): child KT Child/KT Types Tag (`hash`) diberi hash baru walau klien mengirim `name`.
- `set_parent_in_children` setelah naming: `parent`/`parenttype` = nama induk final.
- Validasi child: mandatory (`Error: <strong>KT Child</strong> Row #1: Value missing for: Item`, MandatoryError
  `[KT Parent, KTP-00016]: item, item`), link (`Could not find Row #1: KT Simple: nope-1`, LinkValidationError 417),
  data/select/length/dll. per child (validasi lain di riset FR-DOC-3).
- SQL [K]: `INSERT INTO tabKT Parent …` lalu satu `INSERT INTO tabKT Child (name, owner, creation, modified,
  modified_by, docstatus, idx, item, qty, rate, amount, parent, parentfield, parenttype) VALUES (…)` per baris, urut
  list.
- Respons: child baru membawa **`"__unsaved": 1`** di v1 (`{"data": …}`), v2, `frappe.client.insert`, dan `savedocs`
  (induk dihapus `__unsaved`-nya oleh `insert`, child tidak). `__islocal` child menjadi False setelah `db_insert` dan
  tidak tampil.

### 2.14 Child table: update (`update_children`, document.py 887–928) [O, K]

Untuk setiap field tabel non-virtual (`meta.get_table_fields()`), bila `df.options` tidak di
`flags.ignore_children_type` dan DocType child tidak virtual:

```sql
DELETE FROM `tabKT Child` WHERE `parent`=%(param1)s AND `parenttype`=%(param2)s AND `parentfield`=%(param3)s
  AND `name` NOT IN (%(param4)s,%(param5)s)          -- tanpa NOT IN bila tidak ada baris lama
```

`existing_row_names` = `row.name` untuk baris ber-name yang bukan `is_new()`. Lalu `d.db_update()` per baris: baris
`__islocal` → `db_insert`; selain itu `UPDATE tabKT Child SET <semua kolom kecuali name> WHERE name=%s`. Akibat [O]:

- REST v1/v2 `PUT` mengganti seluruh list bila key tabel ada di body (`doc.update(data)`); tanpa key tabel, child dari DB
  dipertahankan; `items: []` menghapus semua baris.
- Baris lama yang dikirim sebagian (`{"name": "vgk5ojg5j2", "item": "b2", "idx": 1}`) menjadi dokumen baru berisi field
  itu saja: kolom lain di-UPDATE ke NULL/0 (qty 2 → 0).
- **Baris dengan `name` yang tidak ada di DB** (`research-nonexistent`) tidak di-insert (UPDATE 0 baris) tetapi tetap ada
  di respons dan di Version `added` (hilang diam-diam).
- **Baris milik induk lain** (`vn75ghmai9` dari KTP-00014 dikirim di KTP-00013) dipindah: UPDATE hanya `WHERE name`,
  sehingga `parent` berubah ke induk yang disimpan.
- Baris baru: `creation` = `creation` induk (bukan waktu save), `owner` = owner template/induk, `idx` = `len(list)` bila
  tidak dikirim.
- `frappe.client.insert` dengan doc child (`insert_doc`): wajib `parenttype`, `parent`, `parentfield` (417 "Parenttype,
  Parent and Parentfield are required to insert a child record"), lalu `parent.append(parentfield, doc)` +
  `parent.save()`; respons `message` = induk `as_dict()` (dengan null). `idx = len(items)` dapat **ganda** (dua baris
  idx 2 [O]); doc child dengan `name` dari klien hilang (UPDATE 0 baris) [O].
- Klien yang mengirim `__islocal: 1` bersama `name` memilih nama child sendiri (`research-child-islocal` tersimpan [O]);
  v2 POST ber-name juga mempertahankan nama child klien (`research-v2-child` [O]).
- Version (`track_changes`): `added`/`removed` berisi `[fieldname, row_as_dict]`, `row_changed` berisi `[fieldname,
  indeks_list, row_name, [[field, lama, baru], …]]` (contoh 3.4; detail format milik riset FR-DOC-9).
- Muat ulang (`getdoc`, `get_doc`): `SELECT * FROM tabKT Child WHERE parent=… AND parenttype=… AND parentfield=… ORDER BY
  idx ASC` (dengan `FOR UPDATE` di `check_if_latest`) — urutan baris ber-idx sama tidak ditentukan.

### 2.15 Desk `savedocs` dengan child [O]

`set_local_name`: bila induk atau child `__islocal`, `d.localname = d.name; d.name = None` (child `new-kt-child-…`
dinamai ulang hash); `__newname` (Prompt) ditaruh ke `doc.name`. Respons `docs[0]` memuat `localname` induk saja; child
tidak membawa `localname` (bukan valid column, `send_updated_docs` hanya menambahkan milik induk) tetapi membawa
`__unsaved: 1` kiriman klien atau template. Update dari Desk (idx sudah dinomori klien 1..n) menghapus baris yang hilang
dan menyisipkan baris baru seperti 2.14.

### 2.16 Efek samping DB dan Redis

| Operasi | Tabel yang berubah | Redis |
| --- | --- | --- |
| insert ber-series | `tabSeries` (UPDATE/INSERT), tabel DocType, tabel child | tidak ada untuk penamaan (realtime `doc_update`/`list_update` setelah commit: S-DOC-09) |
| insert `autoincrement` | sequence `<dt>_id_seq` (non-transaksional), tabel | – |
| Document Naming Rule | `tabDocument Naming Rule.counter` + `modified`/`modified_by` (`frappe.db.set_value`), `SELECT counter … FOR UPDATE` [K] | baca `document_naming_rule_map::<dt>` (`client_cache`) dan `document_cache::Document Naming Rule::<n>`; `on_update`/`on_trash` aturan menghapus kunci map |
| update dengan child | tabel child (DELETE NOT IN, UPDATE, INSERT), `tabVersion` bila `track_changes` | – |
| hapus | tabel + semua tabel child, `tabSeries` (revert), `tabDeleted Document`, `tabComment` (Deleted) | – |

Tidak ada `tabActivity Log`, `tabToDo`, `_assign`, atau `_user_tags` yang ditulis oleh penamaan/child. Dokumen baru
mengosongkan `_user_tags`, `_assign`, `_liked_by`, `_seen` (`optional_fields`) [S, M1].

### 2.17 Administrator vs user terbatas

Penamaan dan child table tidak bercabang menurut user; bedanya hanya kapan permission menolak dan apakah DB dibaca
sebelum `getseries` (2.7). `user_limited` (KT User): KT Series create ditolak 403 sebelum naming (Custom DocPerm hanya
read); KT Parent dengan child berhasil, `owner`/`modified_by` induk dan child = `user_limited@example.com` [O]; KT Types
dan KT Tree hanya read. `validate_higher_perm_levels` untuk child (permlevel field child) adalah riset FR-PERM tulis.

## 3. Contoh nyata dari oracle

Semua request ke `http://127.0.0.1:8020` dengan `Host: oracle.localhost`. Administrator memakai cookie sesi + header
`X-Frappe-CSRF-Token: <CSRF>`; `user_limited` memakai `Authorization: token <key>:<secret>` atau sesi.

### 3.1 KT Series default dan pilihan seri

```bash
curl -b admin.jar -H 'Host: oracle.localhost' -H 'X-Frappe-CSRF-Token: <CSRF>' -H 'Content-Type: application/json' \
  -X POST 'http://127.0.0.1:8020/api/resource/KT%20Series' -d '{"title":"research-naming-e1"}'
# 200 {"data":{"name":"KT-SER-2026-00004","owner":"Administrator","creation":"2026-12-08 09:04:00.107720",
#   "modified":"2026-12-08 09:04:00.107720","modified_by":"Administrator","docstatus":0,"idx":0,
#   "naming_series":"KT-SER-.YYYY.-","title":"research-naming-e1","doctype":"KT Series"}}
# tabSeries: KT-SER-2026- 3 -> 4

... -d '{"title":"research-naming-e2","name":"research-ignored","naming_series":"KT-.####"}'
# 200 name "KT-0003" (name klien dibuang); tabSeries KT- 2 -> 3
```

### 3.2 REST v2 dengan `name` (melewati penamaan)

```bash
... -X POST '/api/v2/document/KT%20Series' -d '{"title":"research-naming-e3","name":"research-v2-name"}'
# 200 data.name "research-v2-name", naming_series default tetap diisi, tabSeries tidak berubah
... -d '{"title":"research-naming-e4","name":"  research-v2-<b> "}'
# 200 data.name "  research-v2-<b> </b>"  (tanpa strip/validate_name; `_sanitize_content` menyanitasi kolom name)
```

### 3.3 Prompt, Table MultiSelect, error nama (KT Types)

```bash
... -X POST '/api/resource/KT%20Types' -d '{"title":"research-types-noname"}'
# 417 exc_type ValidationError, _server_messages [{"message":"Please set the document name",...,"indicator":"red",
#     "raise_exception":1,"__frappe_exc_id":"<ID>"}]
... -d '{"name":"research-types-1","title":"research-types-1","tags":[{"simple":"kt-simple-seed-1"},
        {"simple":"kt-simple-seed-2","idx":9,"name":"research-tagname","parentfield":"bogus","doctype":"Bogus"}]}'
# 200 tags: [{"name":"v7v7cpq4eu",...,"idx":1,"simple":"kt-simple-seed-1","parent":"research-types-1",
#   "parentfield":"tags","parenttype":"KT Types","doctype":"KT Types Tag","__unsaved":1},
#   {"name":"v7vj7t36qn",...,"idx":9,"simple":"kt-simple-seed-2",...,"doctype":"KT Types Tag"}]
... -d '{"name":"research-types-1","title":"dup"}'
# 409 DuplicateEntryError; _server_messages [{"message":"KT Types <strong>research-types-1</strong> already exists",
#     "as_table":false,"title":"Duplicate Name","indicator":"red"}]
# name "research-<x>"  -> 409 NameError "Name cannot contain special characters like '&lt;', '&gt;'"
# name "  research-types-2  " -> 200 "research-types-2"
# name "KT Types" -> 409 "Name of KT Types cannot be KT Types"; "New KT Types 3" -> 409; 5 -> 409 "Invalid name type
#   (integer) for varchar name column"
```

Baris DB `tabKT Types Tag` [O]: `(v7v7cpq4eu, creation=modified=09:06:17.568478, owner Administrator, docstatus 0, idx 1,
simple kt-simple-seed-1, parent research-types-1, parentfield tags, parenttype KT Types)` dan `(v7vj7t36qn, …, idx 9,
kt-simple-seed-2, …)`.

### 3.4 KT Parent: insert, update, pindah baris

```bash
... -X POST '/api/resource/KT%20Parent' -d '{"title":"research-parent-1","items":[{"item":"a","qty":1},
     {"item":"b","qty":2,"idx":7},{"item":"c","name":"research-childname","owner":"someone@x",
     "creation":"2020-01-01 00:00:00"}]}'
# 200 name KTP-00013; tabSeries '' 12 -> 13
```

| name | idx | item | qty | owner | creation |
| --- | --- | --- | --- | --- | --- |
| `vgks999b2b` | 1 | a | 1.000000000 | Administrator | 2026-12-08 09:06:45.216768 |
| `vgkt9mq3in` | 3 | c | 0.000000000 | someone@x | 2020-01-01 00:00:00.000000 |
| `vgk5ojg5j2` | 7 | b | 2.000000000 | Administrator | 2026-12-08 09:06:45.216768 |

```bash
... -X PUT '/api/resource/KT%20Parent/KTP-00013' -d '{"items":[{"name":"vgk5ojg5j2","item":"b2","idx":1},
     {"item":"d","qty":4},{"name":"research-nonexistent","item":"ghost","qty":9}]}'
# 200: respons berisi 3 baris (b2 idx 1, d idx 2 __unsaved 1 creation = creation induk, research-nonexistent idx 3)
```

DB setelahnya hanya `vgk5ojg5j2 idx 1 b2 qty 0` dan `vjinai81h1 idx 2 d qty 4`. `tabVersion.data`:

```json
{"added":[["items",{"__unsaved":1,"amount":0.0,"creation":"2026-12-08 09:06:45.216768","docstatus":0,
 "doctype":"KT Child","idx":2,"item":"d",...,"name":"vjinai81h1",...}],["items",{...,"idx":3,"item":"ghost",
 "name":"research-nonexistent",...}]],"changed":[],"data_import":null,
 "removed":[["items",{...,"name":"vgks999b2b",...}],["items",{...,"name":"vgkt9mq3in","owner":"someone@x",...}]],
 "row_changed":[["items",0,"vgk5ojg5j2",[["item","b","b2"],["qty","2",null],["rate",0.0,null],["amount",0.0,null]]]],
 "updater_reference":null}
```

Pindah baris: setelah `KTP-00014` dibuat dengan `vn75ghmai9`, `PUT KTP-00013` dengan `{"name":"vn75ghmai9", …}`
→ baris itu sekarang `parent = KTP-00013`, KTP-00014 tinggal satu baris (idx 2, tidak dinomori ulang) [O].

### 3.5 `frappe.client.insert` child

```bash
... -X POST '/api/method/frappe.client.insert' -d '{"doc":{"doctype":"KT Child","parenttype":"KT Parent",
     "parent":"KTP-00014","parentfield":"items","item":"via-client"}}'
# 200 message = KT Parent as_dict (dengan "simple": null); items: (vn7gp261q8 idx 2), (vsupjovm77 idx 2 __unsaved 1)
... -d '{"doc":{"doctype":"KT Child","parent":"KTP-00014","item":"x"}}'
# 417 ValidationError "Parenttype, Parent and Parentfield are required to insert a child record"
```

### 3.6 Desk `savedocs` dengan child

```bash
curl -b admin.jar -H 'X-Frappe-CSRF-Token: <CSRF>' --data-urlencode 'action=Save' --data-urlencode 'doc={"doctype":
 "KT Parent","name":"new-kt-parent-abc123","__islocal":1,"__unsaved":1,"title":"research-parent-3","items":[
 {"doctype":"KT Child","name":"new-kt-child-aaa111","__islocal":1,"__unsaved":1,"parent":"new-kt-parent-abc123",
  "parentfield":"items","parenttype":"KT Parent","idx":1,"item":"s1","qty":1}, {... "new-kt-child-bbb222" idx 2 ...}]}' \
  http://127.0.0.1:8020/api/method/frappe.desk.form.save.savedocs
# 200 keys [docs, docinfo, _server_messages]; docs[0].name KTP-00015, localname "new-kt-parent-abc123";
#   items: 006m30i7v4 (idx 1, __unsaved 1), 006kns73ge (idx 2, __unsaved 1); tanpa localname di child
```

### 3.7 KT Tree (`field:`)

`{"node_name":"research-tree-1","name":"ignored"}` → 200 `research-tree-1`; ulang → 409 DuplicateEntryError;
`RESEARCH-TREE-1` → 409 (collation); `"   "` → 417 "Node Name is required"; `" research-tree-2 "` → 200 nama dan
`node_name` `research-tree-2` [O].

### 3.8 Error child dan unique [O]

| Body ke `POST /api/resource/KT Parent` | Status | `exc_type` / pesan |
| --- | --- | --- |
| `items: [{"qty":1},{"item":"ok"},{"qty":2}]` | 417 | MandatoryError `[KT Parent, KTP-00016]: item, item`; dua msgprint Row #1, Row #3 |
| `items: "abc"` / `items: {"item":"x"}` | 500 | TypeError `'str' object does not support item assignment` |
| `items: 5` | 500 | ValueError (pesan kosong) |
| `items: [null]` | 417 | MandatoryError Row #1 |
| `title` sama dengan dokumen lain | 417 | UniqueValidationError, msgprint "Title must be unique" |
| KT Types `tags: [{"simple":"nope-1"}, …]` | 417 | LinkValidationError "Could not find Row #1: KT Simple: nope-1" |

`tabSeries ''` tetap sama setelah semua error (rollback).

### 3.9 Data riset dan pembersihan

Dibuat lewat HTTP: 234 KT Series (`research-par-*`, `research-naming-e1..e4`), 114 KT Submittable
(`research-par-{limsub,admsub,limsess}-*`), KT Parent `KTP-00013..00016` + `research-parent-v2` (+ child), KT Types
`research-types-1/2` (+ tag), KT Tree `research-tree-1/2`, 7 `tabVersion` KT Parent, 3 hapus contoh (`tabDeleted
Document` + `tabComment`). Semuanya dihapus lewat SQL terarah (judul/nama `research-` milik riset ini), counter
dikembalikan bersyarat (`UPDATE tabSeries SET current=3 WHERE name='KT-SER-2026-' AND current=153`, dst.) dan baris
`research-par-` dihapus. Akhir: `tabSeries` = `('',12) ('KT-',2) ('KT-SER-2026-',3) ('KTS-',7)`. `fixtures/verify-v2.sql`
hanya berbeda pada cek KT Types karena dokumen `research-rf2-*` milik agen lain. Sesi oracle di-logout.

## 4. Kebutuhan M3

### 4.1 Wajib nyata

1. Port penuh `naming.set_new_name` dengan urutan 2.3 (kecuali langkah controller, lihat 4.2), termasuk `in_import`
   tidak (flag tidak pernah aktif di jalur HTTP M3).
2. `NamingSeries.validate`, `parse_naming_series` (semua bagian 2.5, termasuk aturan tipe nilai), `getseries` dengan SQL
   persis, `make_autoname`, `_format_autoname` (termasuk bug kunci `''`), `_field_autoname`, `_prompt_autoname` dan
   `__newname`, `set_name_by_naming_series` + `get_default_naming_series`.
3. `autoincrement`: `nextval`/`SETVAL` sequence, nama int di dokumen, respons JSON, `validate_name` cabang int, child
   autoincrement (`Web Form List Column`).
4. `UUID`: `uuid7()` dan validasi `UUID(str)` gaya Python (prefix `urn:`/`uuid:`, kurung, tanda hubung dibuang,
   panjang 32, `int(hex, 16)` Python), nama disimpan apa adanya.
5. `_set_amended_name` (Amend Counter dan Default Naming, `Amended Document Naming Settings`), termasuk 500 untuk DocType
   tanpa kolom `amended_from`.
6. Document Naming Rule lewat `client_cache` `document_naming_rule_map::<dt>` + `get_cached_doc`, `apply` dengan
   `evaluate_filters`, `counter … FOR UPDATE`, `set_value` (dengan `modified`); invalidasi saat aturan disimpan/dihapus
   (DocType ini ber-controller: simpan aturan lewat Desk adalah M5, tetapi membaca aturan di jalur insert wajib M3
   supaya tidak D-4).
7. `validate_name` lengkap; `db_insert` DuplicateEntryError (409) dan UniqueValidationError (417) termasuk teks
   `exception` repr tuple Python.
8. `revert_series_if_last` di jalur hapus (dikerjakan bersama riset FR-DOC-11).
9. Child table penuh (2.12–2.15) untuk `Table` dan `Table MultiSelect`: konstruksi, default, timestamp, docstatus,
   penamaan, insert, `update_children`, `__unsaved` di respons, Desk `set_local_name`, REST v1/v2 PUT mengganti list,
   v2 `name_set`, `frappe.client.insert` child, `insert_many` (batas 200: "Only 200 inserts allowed in one request"),
   `frappe.client.save`. Bug yang terlihat dari luar ditiru (5).
10. FR-DOC-8: 50 insert paralel tanpa nama ganda, dan **jalur sesi tanpa consistent read sebelum `getseries`** supaya
    pola sukses/gagal sama dengan oracle (6.4).

### 4.2 Boleh ditunda

| Item | Milestone | Alasan |
| --- | --- | --- |
| `run_method("before_naming")`, `run_method("autoname")` controller ("By script") dan `doc_events` untuk keduanya | M6 (SDK controller), sesuai ADR strategi controller | Tidak ada DocType uji dengan logika; guard S-DOC-01/S-DOC-08 tetap menolak D-4 |
| Hook `naming_series_variables` | M6 | Kode Python app; tidak dipakai app terpasang. Guard: hook ada → D-4 |
| `NamingSeries.get_preview`/`update_counter`/`get_current_value`, Document Naming Settings (controller) | M5 | Dipakai form Document Naming Settings, bukan jalur insert |
| `append_number_if_name_exists` | M5 | Hanya dipanggil controller inti (Contact, Number Card, Dashboard Chart, …) |
| `copy_attachments_from_amended_from`, `relink_mismatched_files`, `__temporary_name` untuk lampiran | M4 | Butuh controller File (M4) |
| Child table virtual / computed (`reset_computed_child_tables`) | M6 | S-DOC-01 |
| `frappe.client.rename_doc` / `Document.rename` | perlu keputusan (lihat pertanyaan terbuka) | Bukan penamaan saat insert; `model/rename_doc.py` memperbarui semua Link |
| Cabang postgres/sqlite (`ON CONFLICT`, `RETURNING`) | tidak pernah | Karat hanya MariaDB |

### 4.3 Stub yang terhapus

- **S-DOC-03** (M3) seluruhnya: `naming.rs:set_new_name`, `validate_name`.
- **S-DOC-07** (M3) sebagian: "simpan dokumen dengan baris child table", "nama ganda non-hash (`DuplicateEntryError`)"
  (`lib.rs:DocState::from_values`, `db.rs:db_insert`). Sisa S-DOC-07 (dict JSON, list/dict kolom, Single, virtual)
  milik riset serializer/lifecycle.
- **S-DOC-04** sebagian: "Version untuk child table/amendment" bergantung pada port ini; penghapusannya di riset
  FR-DOC-9.
- Penamaan dan child dipakai oleh penghapusan **S-HTTP-16** (rute tulis REST) dan **S-DOC-11** (`savedocs` Submit/
  Update/Cancel) di riset API/lifecycle.

## 5. Jebakan dan kasus tepi

Bug upstream yang terlihat dari luar dan harus ditiru (CLAUDE.md "Gaya port"):

1. `format:` dengan `{#…}` memakai kunci `tabSeries` `''` bersama semua DocType `format:`; beberapa `{#}` = beberapa
   increment; hapus tidak pernah revert.
2. `naming_series` tidak divalidasi terhadap opsi; user dengan izin create bisa membuat kunci `tabSeries` apa pun yang
   cocok pola. `naming_series` int → 500 TypeError.
3. v2 POST ber-`name`: tanpa `validate_name` (spasi dipertahankan, `<`/`>` lolos lalu disanitasi `_sanitize_content`
   menjadi `<b> </b>`, tergantung port ammonia S-DOC-05), tanpa naming child.
4. Child ber-`name` yang tidak ada di DB hilang diam-diam saat update dan `frappe.client.insert`, tetapi muncul di respons
   dan Version `added`.
5. Child milik induk lain dipindah oleh UPDATE `WHERE name` (dampak keamanan: user dengan write di induk A bisa
   memindahkan baris induk B). Perlu keputusan tiru atau deviasi (pertanyaan terbuka).
6. Dict child parsial menghapus field lain baris itu.
7. `idx` tidak dinomori ulang; `idx` ganda mungkin; urutan muat untuk idx sama tidak deterministik.
8. Child baru: `creation` = `creation` induk; `owner`/`creation` klien dipertahankan.
9. `__unsaved: 1` tetap ada di child dalam respons; `localname` child tidak dikirim.
10. Prompt dengan `__newname` tidak menamai child di `set_new_name` (dinamai di `db_insert`).
11. `amended_from` di DocType tanpa kolom → 500 1054; nama amendment dihitung sebelum `validate_amended_from`;
    `split("-")` + `cint` (sufiks bukan angka → `-1`).
12. `revert_series_if_last`: hanya bila `count == current`; prefix bertanggal dari nama dokumen; prefix yang masih punya
    bagian `#` memanggil `getseries` (increment) saat hapus; `autoname` `prompt` huruf kecil/`UUID`/`format:` memicu
    query tanpa efek.
13. `NAMING_SERIES_PATTERN` memakai `$` Python (boleh `\n` di akhir) dan `\w` Unicode; Rust: `^[\w\- /.#{}]+\n?\z`.
14. Bagian seri: `float`/`Decimal`/`None` dibuang, `bool` → `True`, str tidak di-strip; bagian tanpa kurung yang
    kebetulan nama atribut (`doctype`, `name`, `idx`, `docstatus`, field apa pun) diganti nilainya; `YY`/`MM`/… menang atas
    field bernama sama; `#A` dihitung 2 digit.
15. `timestamp` = `str(datetime)`: tanpa `.ffffff` bila mikrodetik 0.
16. `.YYYY.` memakai zona waktu site. **M3 kemungkinan melewati 1 Januari 2027**: default KT Series menjadi
    `KT-SER-2027-00001` (kunci baru, tidak ada di snapshot), skenario yang menulis angka tahun di harapan atau yang
    mengandalkan kunci yang sudah ada (paralel) berubah.
17. 1020 (snapshot isolation) dan 1213 (gap lock kunci baru) di bawah konkurensi → 500 `QueryDeadlockError`, tanpa retry.
18. Retry tabrakan PK hanya untuk `autoname == "hash"` persis; child dengan `autoname` kosong → 409.
19. Validasi nama: cek `New {doctype}` sebelum strip (`" New KT Types 3"` lolos menjadi `New KT Types 3` [S]); `<>`
    ter-escape hanya di `_server_messages` [O].
20. `items` bukan list → 500 (`TypeError`/`ValueError` tanpa pesan); `[null]` → baris kosong.
21. Sequence `autoincrement` non-transaksional dan `nocache`: rollback meninggalkan celah; `validate_name(int)` memanggil
    `SETVAL(seq, n, true)`.
22. DuplicateEntryError: msgprint tanpa `raise_exception`/`__frappe_exc_id`, status 409; nama di pesan apa adanya (beda
    huruf karena collation).

## 6. Usulan desain Rust

### 6.1 Modul

`karat-doc/src/naming/` menggantikan `naming.rs`:

- `mod.rs`: `set_new_name(ctx, st_or_doc, meta, NamingOpts { in_import: false })` urutan 2.3; `validate_name` menerima
  `Value::Int`; `make_hash` (yang sudah ada).
- `series.rs`: `NamingSeries { series }` + `validate()`; perencanaan murni `plan(parts, doc, now) -> SeriesPlan {
  before: String, counter: Option<usize>, after: String }` (counter hanya `#` pertama; bagian hook →
  `Err(not_implemented)`), lalu `async getseries(ctx, key, digits) -> String`. `_format_autoname` = loop regex,
  setiap parameter `plan` sendiri dengan `before=""`. Fungsi `part_value(doc, e)` menerapkan aturan tipe 2.5.
  `revert_series_if_last(ctx, key, name, doc)`.
- `amend.rs`: `_set_amended_name` (baca `tabAmended Document Naming Settings` via `get_values` dengan
  `value_cache`, `get_single_value` Document Naming Settings via `karat_db::singles`).
- `rule.rs`: Document Naming Rule: kunci `client_cache` `document_naming_rule_map::<dt>` (format nilai sama dengan
  upstream `frappe.get_all` list of dict; L1 + Redis seperti meta), `get_cached_doc` dari `document_cache`, `apply`
  memakai `evaluate_filters` (port di karat-db/query bila belum ada) dan `getseries` bila prefix berisi `#`.
- `uuid.rs`: `uuid7()` tanpa dependency baru, meniru CPython 3.14 `uuid.uuid7` (dibaca dari interpreter oracle):
  48 bit `unix_ts_ms` | versi 7 | counter 42 bit (12 bit `counter_hi` + 30 bit `counter_lo`, MSB 0, diacak ulang per
  ms baru, +1 dalam ms yang sama, timestamp maju bila overflow atau jam mundur) | varian | 32 bit acak per UUID; state
  `_last_timestamp_v7`/`_last_counter_v7` per proses. Byte acak dari `getrandom`. Plus `parse_py_uuid` (validasi
  `UUID(str)`).

`karat-db`: `sequence.rs` (`get_next_val(doctype) -> i64`, `set_next_val(doctype, v, is_val_used)`; nama
`scrub(doctype + "_id_seq")`, error `SequenceGeneratorLimitExceeded` bila `nextval` kosong).

`karat-doc/src/child.rs`:

- `init_child(parent: &Document, key, value: Value) -> FrappeResult<Document>` (2.12, termasuk error `TypeError`/
  `ValueError` Python) dan `append(parent, key, value)` dengan aturan `idx`.
- `set_parent_in_children`, `set_name_in_children`, `set_children_timestamps`, `set_children_docstatus`,
  `set_children_defaults` (template child dengan `__unsaved`).
- `update_child_table(ctx, st, df)`: DELETE (sea-query, `NOT IN` hanya bila ada nama), lalu `db_update` per baris
  (`__islocal` → `db_insert`). `existing_row_names` int untuk child autoincrement.

`DocState::from_values` memakai `child::append` alih-alih stub; `save.rs` mengisi langkah child yang kini komentar;
`db.rs:db_insert` mendapat `ignore_if_duplicate`, `set_new_name` bila `name` kosong (child), DuplicateEntryError/
UniqueValidationError; `serialize::as_dict` sudah mengeluarkan `__unsaved` bila truthy (cek untuk child).

### 6.2 Error

- `ExcType::DuplicateEntryError` (409) dengan `msgprint(title="Duplicate Name", indicator red)` dan teks exception
  `('<dt>', '<name>', IntegrityError(1062, "<pesan MariaDB>"))`: perlu helper repr tuple Python (str memakai aturan kutip
  `repr`; nama non-ASCII → `pyval` escape seperti DOC-7).
- `InvalidNamingSeriesError`, `InvalidUUIDValue` (keduanya ValidationError, 417) ditambahkan ke tabel `karat_core::error`
  bila belum ada.
- `QueryDeadlockError` 1020/1213 sudah dipetakan (`error.rs` 404–419).

### 6.3 Urutan baca DB dan konkurensi (FR-DOC-8)

Agar jalur sesi Karat sama dengan oracle (6.4), transaksi request tidak boleh melakukan consistent read sebelum
`getseries` untuk data yang upstream ambil dari cache. Yang saat ini membaca DB di jalur insert Karat sebelum penamaan:

- `guard::check_save` (`GUARD_SQL`, query pertama di `insert`),
- `defaults::get_defaults_for` lewat `new_doc_template` (`_set_defaults`; upstream `client_cache`),
- stub DNR di `naming.rs` (`SELECT name FROM tabDocument Naming Rule`; upstream `client_cache`),
- permission non-Administrator (sebagian sudah di Redis sejak M2; periksa `karat-perm` untuk `create`).

Usulan: pindahkan ketiganya ke cache Redis/L1 dengan invalidasi (pola `EpochMap` M2), atau baca lewat koneksi lepas di
luar `Tx` seperti `singles::get_detached` bila datanya konfigurasi. Jangan mengubah isolation level (deviasi visibilitas).
Jalur token tetap membaca `tabUser` di transaksi (sama dengan upstream), jadi 1020 di jalur token adalah perilaku yang
benar.

### 6.4 Skenario difftest `scenarios/write/` yang diusulkan

Prasyarat harness (perubahan kecil, M3):

1. `db_check` mengurutkan baris tabel child dengan `creation, parent, parentfield, idx, name` (sekarang `creation, name`:
   child satu induk berbagi `creation`, jadi urutan bergantung hash acak).
2. Self-check terhadap oracle hidup: nomor seri berbeda antara sisi A dan B (counter bergerak). Usul field skenario
   `self_check_volatile: [paths]` (diabaikan hanya di `--self-check`) atau skenario `restore_only: true`.
3. Aturan data uji diperluas: judul/nama `e2e-` untuk KT Series, KT Parent, KT Types, KT Tree, KT Submittable.
4. Hindari angka tahun di skenario yang bergantung kunci yang sudah ada: pakai `naming_series: "KT-.####"`; skenario
   default `KT-SER-.YYYY.-` hanya membandingkan oracle vs Karat (keduanya jam yang sama).

| File | Isi | `db_check` |
| --- | --- | --- |
| `write/naming/series_explicit.yaml` | Administrator: KT Series `naming_series` `KT-.####` dua kali (KT-0003, KT-0004), name klien diabaikan | `tabSeries`, `{tabKT Series, where title like 'e2e-%'}` |
| `write/naming/series_default.yaml` | KT Series tanpa `naming_series` (default dari opsi), `naming_series: ""` | `tabSeries` |
| `write/naming/series_custom.yaml` | `E2E-X-` (kunci baru), `E2E-.##`, `E2E##` (→ `E2E##00001`), `E2E$` 417, `5` 500 TypeError | `tabSeries` |
| `write/naming/series_rollback.yaml` | Insert gagal mandatory (pesan memuat nama), lalu insert sukses mendapat nomor yang sama | `tabSeries` |
| `write/naming/series_perm.yaml` | `user_limited` token dan sesi: 403 sebelum penamaan | `tabSeries` |
| `write/naming/format_shared_counter.yaml` | KT Parent → `KTP-00013`, `tabSeries ''` 12→13; error unique tidak memakan nomor | `{tabSeries, where name=''}` |
| `write/naming/field_autoname.yaml` | KT Tree: strip, `name` klien diabaikan, ganda 409, beda huruf 409, kosong 417, int | `{tabKT Tree, where name like 'e2e-%'}` |
| `write/naming/prompt.yaml` | KT Types: tanpa name 417, strip, `KT Types`/`New KT Types 3`/`a<b`/int 409, ganda 409; `savedocs` dengan `__newname` | `{tabKT Types, …}`, `{tabKT Types Tag, …}` |
| `write/naming/v2_name_set.yaml` | v2 POST ber-name KT Series dan KT Parent (seri tidak bergerak, child klien dipertahankan) | `tabSeries`, `tabKT Child` |
| `write/naming/amend.yaml` | KT Submittable insert → submit → cancel → amend `-1` → amend `-2`; amend dari dokumen belum batal (error, nama dihitung) | `tabSeries`, `{tabKT Submittable, …}` (butuh FR-DOC-1 submit/cancel) |
| `write/naming/delete_revert.yaml` | Hapus seri terakhir revert, bukan terakhir tidak, KT Parent tidak revert | `tabSeries`, `{tabDeleted Document, …}`, `{tabComment, where comment_type='Deleted' …}` |
| `write/child/insert_rows.yaml` | KT Parent dengan idx 1/7/kosong, name/owner/creation/parentfield/doctype klien, `__unsaved` di respons; v2 dan `frappe.client.insert` | `{tabKT Child, where parent='${name}'}` |
| `write/child/update_rows.yaml` | v1 PUT: ubah sebagian, tambah, hapus, name tidak ada (hilang); PUT tanpa `items`; `items: []` | `tabKT Child`, `{tabVersion, where docname='${name}'}` |
| `write/child/move_row.yaml` | Baris induk lain dipindah (bila diputuskan ditiru) | `tabKT Child` |
| `write/child/client_insert_child.yaml` | `frappe.client.insert` child: sukses (idx ganda), tanpa parent 417, dengan name (hilang) | `tabKT Child` |
| `write/child/savedocs_rows.yaml` | Desk insert dengan `new-kt-child-*`, update hapus/tambah/urut ulang, `getdoc` | `tabKT Child`, `tabVersion` |
| `write/child/table_multiselect.yaml` | KT Types `tags` insert/update, Link child salah, baris kosong mandatory | `{tabKT Types Tag, …}` |
| `write/child/errors.yaml` | `items` str/dict/int/`[null]`, mandatory child, unique induk | tanpa tulisan |
| `write/client/insert_many.yaml` | `insert_many` 3 KT Series `KT-.####` (respons list nama), 201 dokumen → 417 | `tabSeries` |

Uji paralel (acceptance FR-DOC-8): perintah baru `karat-difftest parallel --target {oracle,karat} --doctype "KT Series"
--n 50 --auth {session,token}` atau skrip `scripts/parallel-series.sh`. Lulus bila: tidak ada nama ganda, nama
berurutan tanpa celah, `tabSeries.current` naik sebanyak jumlah 2xx, dan untuk `--auth session` semua 2xx (sama dengan
oracle). Jalankan juga dengan kunci baru (`naming_series` `E2E-PAR-.####`) untuk menangkap 1213; hasilnya dicatat, tidak
digerbang (oracle tidak deterministik di sini).

### 6.5 Unit test

- `NamingSeries::validate`: tanpa titik, karakter terlarang, `#` tanpa `.#`, `\n` di akhir, huruf Unicode, spasi dan `/`.
- `plan`: semua bagian 2.5 (WW 1 Jan/31 Des, `timestamp` dengan dan tanpa mikrodetik, tipe nilai field, bagian kosong,
  `#` kedua, `#A`), `_format_autoname` (regex kurung, beberapa `{#}`, `Format:`).
- `revert_series_if_last`: semua contoh docstring, prefix bertanggal tahun lain, amendment, `format:`.
- `validate_name`: semua cabang termasuk `" New …"`.
- `_set_amended_name`: rantai `-1`/`-2`, nama tanpa `amended_from`, sufiks bukan angka.
- `parse_py_uuid`: kurung, `urn:uuid:`, huruf besar, tanpa tanda hubung, `+`/`_` gaya `int()` Python, panjang salah;
  `uuid7` versi/varian.
- `child::init_child`/`append`: idx, name/`__islocal`, timpa `parentfield`/`doctype`, error tipe.
- `update_child_table` SQL builder (dengan/tanpa `NOT IN`, nama int).
- Uji integrasi DB (`KARAT_TEST_SITES`): `getseries` baru/lama, rollback mengembalikan counter, sequence
  `web_form_list_column_id_seq`, DNR dengan aturan yang dibuat di DB uji, 20 task paralel `getseries` (pool) tanpa
  duplikat.

## 7. Perkiraan ukuran dan urutan kerja

| # | Pekerjaan | Perkiraan |
| --- | --- | --- |
| 1 | Harness: urutan `db_check` child, `self_check_volatile`, aturan data `e2e-` | 1 jam |
| 2 | `naming/series.rs` + `getseries` + `format` + `field`/`prompt`/`naming_series`, `validate_name`, unit test | 3–4 jam |
| 3 | DuplicateEntryError/UniqueValidationError di `db_insert` | 1–1,5 jam |
| 4 | Child table (`child.rs`, `from_values`, langkah insert/save, `update_children`, respons), REST PUT/v2/`frappe.client` child | 5–6 jam |
| 5 | Amend, Document Naming Rule (cache), autoincrement, UUID | 3–4 jam |
| 6 | Konkurensi: defaults/guard/DNR lewat cache, uji paralel | 2–3 jam |
| 7 | `revert_series_if_last` di jalur hapus (bersama FR-DOC-11) | 1 jam |
| 8 | Skenario 6.4 + self-check + perbaikan sampai lulus | 4–5 jam |

Total ±20–25 jam (≈3,5–4,5 H dengan H = 5,7 jam) untuk area ini saja; sebagian (4, 8) tumpang tindih dengan riset
lifecycle/API. Urutan: 1 → 2 → 3 → 4 (butuh 2 untuk nama child) → 7 → 5 → 6 → 8. Ketergantungan keluar: submit/cancel
(skenario amend), Version child (FR-DOC-9), rute tulis REST (S-HTTP-16), ammonia (S-DOC-05, skenario v2 `<b>`).

Pertanyaan terbuka:

1. Fixture v3 untuk `autoincrement`, `UUID`, Document Naming Rule, `format:` dengan `{field}`/`{YYYY}`? Butuh rebuild
   oracle dan snapshot baru (dan memengaruhi uji `bench migrate` bolak-balik). Tanpa itu, mode tersebut hanya teruji
   unit/integrasi Karat dan console oracle.
2. Errata SPEC FR-DOC-6: upstream tidak "mengurutkan ulang `idx`" di server (klien Desk yang menomori). Usul ubah menjadi
   "`idx` disimpan seperti dikirim; baris tanpa `idx` mendapat posisinya".
3. Pindah baris child antar induk (5.5): tiru (aturan bug terlihat) atau deviasi demi keamanan?
4. Paritas 1020: setuju jalur sesi wajib tanpa consistent read sebelum `getseries` (memaksa cache defaults/guard di M3)?
5. Skenario seri dan pergantian tahun 2027: setuju memakai `KT-.####` untuk skenario bergerbang?
6. `frappe.client.rename_doc` masuk M3 ("method frappe.client.* yang menulis") atau ditunda?
7. Kebijakan data uji tulis di oracle hidup (DocType selain KT Simple) dan pembersihan setelah self-check.
