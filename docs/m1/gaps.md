# M1: kritik kelengkapan catatan riset

Pemeriksaan silang tujuh catatan di `docs/m1/` (lifecycle, auth, www, boot, meta, document, misc-realtime),
ringkasan catatan reportview (hanya ada di keluaran orchestrator, lihat G1), `docs/desk-contract.md`,
`e2e/tests/desk-slice.spec.ts`, dan SPEC.md, terhadap oracle v16.63.1 yang berjalan. Ditulis 7 Des 2026.

Label:

- **[O]**: dicek ulang ke oracle saat menulis catatan ini (curl, query DB, `bench console` baca saja, atau
  Playwright).
- **[S]**: dari membaca `reference/frappe` (v16.63.1). Path relatif ke `reference/frappe/frappe/`.
- **[N]**: klaim catatan lain yang tidak saya ulang.

## 0. Ringkasan

1. Setiap request backend di HAR dan setiap langkah e2e sudah punya pemilik catatan (§2). Satu catatan
   **belum ada di disk**: `docs/m1/reportview.md` ditolak tool Write milik agennya, dan isinya hanya ada di
   keluaran JSON orchestrator. Tiga endpoint list (`reportview.get`, `get_count`, `get_list`) bergantung padanya.
2. Ada tiga klaim yang salah atau usang:
   - lifecycle menyebut boot memakai `frappe.as_json` (key terurut, indent). Yang benar: `orjson` kompak dengan
     urutan sisip [O].
   - reportview dan `karat-db/src/decode.rs` menyebut driver pymysql. Oracle memakai mysqlclient (`MySQLdb`) [O].
   - boot menganggap `last_known_versions` sudah terisi. Di snapshot Karat (`karat_dev`) nilainya NULL, sehingga
     upstream menempuh cabang lain yang **menulis** ke DB [O].
3. Sepuluh klaim berisiko dicek ulang ke oracle, dan semuanya cocok (§3.2). Alur slice lengkap juga dijalankan
   ulang dengan Playwright terhadap oracle: nol error console, nol 4xx/5xx, tanpa favicon, manifest, atau service
   worker [O].
4. Celah yang belum dipegang siapa pun (§4) bersifat lintas-catatan, bukan per endpoint:
   - zona waktu IANA di Rust;
   - sumber data hooks;
   - salinan source app (template, `page.js`) di runtime;
   - keputusan Redis di M1;
   - konvensi error "belum didukung";
   - harness `e2e-karat` yang belum menyalakan Karat;
   - resolusi `karat.localhost` ke `::1`.
5. Urutan kerja yang disarankan dimulai dari fondasi: encoder, error, lifecycle, auth, aset, dan `/login`. Setelah
   itu meta, lalu boot dan `/desk`, lalu socket.io, query engine, dan dokumen (§5). Risiko terbesar adalah lebar
   boot (72 key nyata, ditambah satu kegagalan senyap) dan ukuran M1 yang jauh melebihi daftar 4 endpoint di
   SPEC.

## 1. Sumber yang dibaca

Catatan dan kontrak:

- `docs/m1/{lifecycle,auth,www,boot,meta,document,misc-realtime}.md` (bagian 2, 5, 6, dan 7).
- Ringkasan JSON reportview dari orchestrator.
- `docs/desk-contract.md` (indeks 208 request).
- `e2e/tests/{desk-slice.spec.ts,helpers.ts,record-har.spec.ts}`, `e2e/playwright.config.ts`.
- SPEC.md: keputusan D1–D14, "Jalur satu request", "Tipe inti", M1, normalisasi.
- `docs/{stubs,deviations,deps,upstream-map}.md`, `docs/adr/0001-ci-lokal.md`.
- `scripts/{ci.sh,karat-env.sh}`, `Makefile`.
- `crates/karat-core/src/value.rs`, `crates/karat-db/src/decode.rs`.

Upstream yang dibuka untuk memutus konflik [S]:

| Path: fungsi | Baris | Untuk |
| --- | --- | --- |
| `www/desk.html` | 66–68 | boot = `frappe.utils.orjson_dumps(boot, default=frappe.json_handler)` |
| `www/desk.py: get_context` | 50–65 | urutan `sessions.get()` lalu `get_csrf_token()` ("this needs commit") |
| `sessions.py: get_csrf_token`, `generate_csrf_token` | 235–245 | token dibuat, `session_obj.update(force=True)` |
| `sessions.py: Session.update` | ~455–490 | `frappe.db.commit(chain=True)` (baris 485) |
| `sessions.py: Session.insert_session_record`, `update` | 352, 478 | `frappe.as_json(data, indent=None, separators=(",", ":"))` |
| `__init__.py: as_json` | 1437–1462 | default `indent=1`, `sort_keys=True`, `ensure_ascii=True` |
| `sessions.py: get` | 162, 191 | `change_log = get_change_log()` hanya pada cache miss |
| `utils/change_log.py: get_change_log` | 18–60 | `last_known_versions` kosong → `update_last_known_versions()` lalu `[]` |
| `utils/change_log.py: update_last_known_versions`, `get_versions` | 90–135 | `set_value(..., json.dumps(get_versions()), update_modified=False)` |
| `database/__init__.py: get_db` | 78–95 | `use_mysqlclient` default 1 → `database/mariadb/mysqlclient.py` |
| `database/mariadb/mysqlclient.py: MariaDBDatabase.CONVERSION_MAP` | 198–202 | `MySQLdb.converters.conversions` + `NEWDECIMAL→float`, `DATETIME→get_datetime` |
| `boot.py: get_bootinfo` | 136 | `is_fc_site` bool |
| `website/utils.py: get_boot_data` | 211 | `is_fc_site` int `1 if … else 0` |
| `flow/launcher.py: add_to_page` | 19–40 | sisipan Flow (hook `after_request`) |
| `public/js/frappe/views/pageview.js` | 20 | `ui_islands` hanya untuk page island |
| `www/desk.html`, `templates/base.html`, `templates/web.html`, `www/login.html` | — | tidak ada `rel="manifest"`, `serviceWorker`, atau `apple-touch-icon` |

## 2. Cakupan endpoint dan langkah e2e

### 2.1 Request backend → catatan → nyata/stub

Nomor `#` mengacu ke indeks `docs/desk-contract.md`. Lintas-semua (resolusi site, `form_dict`, method registry,
amplop, encoder, cookie, transaksi, error) dimiliki **lifecycle** dan tidak diulang per baris.

| # HAR | Request | Pemilik | M1 | Bagian yang stub (ringkas) |
| --- | --- | --- | --- | --- |
| 1 | `GET /login` | www §2.5, auth §2.5/2.9 | nyata | footer `web_block` (konstanta 664 byte, ber-guard), social login/LDAP, Website Route Meta |
| 5 | `GET /website_script.js` | www §2.7 | nyata | — |
| 2–4, 6–11, 14–39, … | `GET /assets/**` (33 path unik, 200/206) | www §2.12–2.13 dan §7.5 (AssetService); boot (`assets_json`) | nyata | — (`dist/flow/*` dan `flow_launcher` hilang bila DEV-6 diterima) |
| 12 | `POST /api/method/login` (form `cmd=login`) | auth §2.2–2.6, lifecycle §2.5 (cabang `cmd`) | nyata | Activity Log, hook login, LoginAttemptTracker, setelan keamanan fail-closed |
| 13, 50 | `GET /desk` | www §2.4, boot, auth §2.7 (CSRF dan commit) | nyata | S-BOOT-01..19 (snapshot ber-guard) |
| 86, 130, 170 | `GET /desk/kt-simple`, `/desk/kt-simple/new`, `/desk/karat-fixtures/kt-simple/<n>` | www (shell sama), boot | nyata | sama dengan `/desk` |
| 41, 78, … | `GET …session_default_settings.get_session_default_values` | misc §2.1 | nyata | field `default` null bila ada baris (fixture: tidak ada) |
| 42 | `GET frappe.desk.desk_page.getpage?name=desktop` | misc §2.2 | campuran | `script`, `style`, dan `_dynamic_page` dari snapshot; field Page dan roles dari DB |
| 43, 47, … | `GET …notification_log.get_notification_logs?limit=20` | misc §2.3 | nyata | — |
| 115, 159, 200 | `GET frappe.desk.form.load.getdoctype` | meta §2.3 | nyata | persistensi `user_settings` in-process, cache meta tanpa invalidasi |
| 121 | `GET frappe.desk.listview.get_list_settings` | meta §2.7 | nyata | — |
| 125 | `GET frappe.desk.reportview.get_list` (List Filter) | reportview (**belum di disk**) | nyata | — |
| 126 | `QUERY frappe.desk.reportview.get` | reportview | nyata | bypass permission hanya untuk Administrator; fitur di luar slice ditolak eksplisit |
| 127–128 | `QUERY frappe.model.utils.user_settings.save` | meta §2.6 | nyata | persistensi in-process (tanpa sync ke `__UserSettings`) |
| 129 | `GET frappe.desk.reportview.get_count` | reportview | nyata | — |
| 163 | `GET getdoc?name=new` | document §2.3 | nyata | — |
| 169 | `POST frappe.desk.form.save.savedocs` (insert) | document §2.5–2.7 | nyata | hook `doc_events`, `notify_update`, sanitasi HTML (belum diputuskan) |
| 205 | `GET getdoc?name=<n>` | document §2.3–2.4 | nyata | daftar docinfo yang tabelnya kosong (comments, communications, dst.) |
| — | `POST savedocs` (update, langkah e2e kedua; **tidak ada di HAR**) | document §2.8, §2.10 | nyata | Version wajib nyata termasuk `fmt_money`/`format_date` |
| 40, 44–46, … | `/socket.io` polling + upgrade websocket | misc §2.5–2.7 | transport dan CONNECT nyata | event tidak pernah di-emit |
| — | `GET getdoctype?doctype=Page` (tidak boleh terpanggil) | boot §5.1 + meta | dicegah | meta Page dan Has Role harus ada di `boot.docs` (cadangan S-BOOT-17) |
| — | `POST /api/method/logout` (bukan slice) | auth §2.8 | disarankan nyata | — |

Kesimpulan: tidak ada request HAR yang yatim. `user_settings.save` tidak muncul di run Playwright terhadap oracle
(misc [N] dan run saya [O]) karena Redis oracle sudah menyimpan setting. Di Karat, yang mulai dari snapshot dengan
`__UserSettings` kosong, request ini **akan** terpanggil seperti di HAR. Karena itu perlakukan sebagai wajib.

### 2.2 Langkah `desk-slice.spec.ts` → yang harus benar

| Langkah | Request yang terjadi [O] | Syarat lulus yang paling rapuh | Pemilik |
| --- | --- | --- | --- |
| `login(page)`: `GET /login`, isi form, klik | `/login`, `website_script.js`, aset web, `POST login`, `GET /desk` | `home_page: "desk"` membuat JS menuju `/desk` (`waitForURL(/\/desk/)`); cookie `sid` HttpOnly | www, auth |
| (`/desk` setelah login) | socket.io, `get_session_default_values`, `getpage desktop`, `get_notification_logs` ×2 | boot tanpa key yang hilang; `sitename` = namespace socket; `assets_json` cocok dengan aset yang dilayani | boot, misc, www |
| `goto /desk/kt-simple`, `.list-row-container` terlihat | `getdoctype`, `get_list_settings`, `get_list` (List Filter), `QUERY reportview.get`, `get_count`, `list_filter.bundle.js` | `user.can_read` memuat KT Simple (router); `reportview.get` berbentuk `{keys,values,user_info}` | boot, meta, reportview |
| `goto /desk/kt-simple/new`, isi `title`, `qty` | `getdoctype`, `getdoc?name=new` → `{"message":[]}` | **kegagalan senyap**: `user.roles: []` membuat form tidak tampil tanpa error console (boot §5.3) | boot, document |
| Ctrl+S → `savedocs` 200, `title`, `qty === 3` | `POST savedocs` | `qty` dikoersi `cint` ("3" atau 3 → 3), `docs[0].localname`, `_server_messages` "Saved" | document, lifecycle |
| `waitForURL(/kt-simple/<name>$/)` | — | rename route dari `localname`. Prefix `/karat-fixtures/` dari `canonical_shell` (S-BOOT-09) tidak diperlukan oleh regex, tetapi harus sama dengan oracle | document, boot |
| `goto(page.url())`, nilai `title` sama | shell, `getdoctype`, `getdoc?name=<n>` | `getdoc` tanpa null (`no_nulls`), `modified` dengan presisi mikrodetik yang benar | document |
| ubah `qty` 5, Ctrl+S → `name` sama, `qty === 5` | `POST savedocs` (update) | `modified` dari klien == DB (kalau tidak: 417 `TimestampMismatchError`), `creation`/`owner` set-once, Version insert | document |
| `expect(errors).toEqual([])` | — | nol `console.error`, nol `pageerror`, nol respons ≥500. 4xx XHR **memang** tercatat sebagai `console.error "Failed to load resource"` (misc §2.7, [P] untuk `/socket.io` 404) | semua |

## 3. Konflik antar catatan dan pengecekan ulang ke oracle

### 3.1 Klaim yang bertentangan

| ID | Klaim A | Klaim B | Bukti | Putusan |
| --- | --- | --- | --- | --- |
| C1 | lifecycle §2.8 dan §6.4.8: boot memakai `frappe.as_json` (key terurut, indent 1, `ensure_ascii`, float `repr`) | boot §2.4, www §2.11: `orjson` kompak, urutan sisip, UTF-8 mentah | `www/desk.html:66` [S]. Boot oracle 162.811 byte, tanpa newline, tanpa `": "`, key pertama `user, sitename, sysdefaults, server_date, …` (tidak terurut), karakter non-ASCII mentah [O] | **lifecycle salah.** Encoder boot = encoder respons API (`orjson_dumps`). `frappe.as_json` hanya dipakai untuk `sessiondata` dan `Version.data` |
| C2 | lifecycle §2.8: `sessiondata` lewat `frappe.as_json` (implisit indent 1, `": "`) | auth §2.4: JSON terurut, kompak `(",",":")`, `ensure_ascii` | `sessions.py:352,478` memanggil `as_json(…, indent=None, separators=(",", ":"))` [S]. Contoh `sessiondata` di auth [N] | **auth benar.** Ada tiga encoder berbeda: orjson (respons dan boot), `as_json` kompak terurut (`sessiondata`, `Version.data`), dan `json.dumps` default `", "`/`": "` (`user_settings`, `last_known_versions`) |
| C3 | reportview §1.2/§2.13 dan komentar `karat-db/src/decode.rs`: konversi pymysql, `database/mariadb/database.py: CONVERSION_MAP` | lifecycle: driver mysqlclient | `bench console`: `type(frappe.db._conn)` = `MySQLdb.connections.Connection` [O]. Pemilihan `database/__init__.py:78-95`, map di `mysqlclient.py:198-202` [S] | **lifecycle benar.** Efek untuk NEWDECIMAL/DATETIME sama, tetapi konverter lain (TIME, DATE, BIT, tanggal nol) berasal dari `MySQLdb.converters`. Perbaiki rujukan di reportview dan decode.rs. Varian pymysql sudah deprecated |
| C4 | boot §5.1: `metadata_version` "disimpan di Redis Karat" | auth §5.3: M1 tanpa Redis (tabSessions + cache in-process); meta §5.2: user_settings in-process "atau Redis bila ada"; lifecycle: Redis mana? | `docs/deps.md`: `redis` masih "direncanakan" | **Belum diputuskan** (D-1 di §6). Usul: M1 tanpa Redis |
| C5 | Status untuk "belum didukung Karat M1": reportview 417 `ValidationError`; boot guard 500; auth 401 `AuthenticationError`; meta dan misc "error eksplisit" tanpa bentuk | — | — | **Perlu satu konvensi** (D-4) |
| C6 | boot §5.1 butir 9 dan S-BOOT-19: `change_log: []` karena `last_known_versions` sudah sama dengan `versions` ("benar untuk fixture [O]") | snapshot Karat | `karat_dev.tabUser.last_known_versions` untuk Administrator = **NULL**. Di oracle hidup sudah terisi [O] | **boot keliru untuk snapshot.** Dengan nilai NULL, upstream memanggil `update_last_known_versions()`, lalu tulisan itu ikut ter-commit oleh commit CSRF pada `/desk` pertama sesi (`desk.py:60-65`, `sessions.py:485`). Respons tetap `[]`. Kalau Karat hanya mengirim `[]` + WARN, Karat akan WARN di tiap `/desk` dan isi DB berbeda dengan oracle. Implementasikan cabang NULL secara nyata: tulis `json.dumps(get_versions())` dengan format Python. Stub hanya untuk cabang "versi berbeda" |
| C7 | SPEC "Tipe inti": `Date(NaiveDate)`, `Datetime(NaiveDateTime)`, `Time(NaiveTime)` (chrono) | kode (commit `054696f`): crate `time`, `Value::Time(Duration)`; lifecycle §6.4.5 meminta timedelta | `crates/karat-core/src/value.rs` | Kode sudah benar, SPEC usang. Perbarui teks SPEC (bukan keputusan D, jadi cukup catatan). Pertanyaan terbuka lifecycle tentang `Value::Time` sudah terjawab |
| C8 | reportview §7.2: renderer SQL `ListQuery` buatan tangan, "belum perlu sea-query" | SPEC D5: "SQL dibangun `sea-query`" | — | **Mengubah D5 butuh ADR.** Pilih: tulis ADR (renderer sendiri, karena dialek MariaDB khusus seperti `SET STATEMENT … FOR` dan IFNULL compat), atau pakai sea-query sejak M1 |
| C9 | SPEC "Jalur satu request" butir 5: "Error dan GET di-rollback"; butir 2: auth lalu CSRF | lifecycle, auth, www | `QUERY` juga di-rollback. `GET /desk` **commit** di tengah request (CSRF). `Session.update` commit setelah respons. Login terjadi sebelum CSRF. Cabang `cmd` didahulukan sebelum `/api`. `OPTIONS` tanpa sesi. Cookie di-flush juga pada respons error [N, sebagian O] | Semua catatan sepakat; SPEC yang tertinggal. Perbarui teks SPEC |
| C10 | meta §6.6: `ORDER BY` tanpa arah = DESC (query builder v16) | reportview §2.1/§2.9: tanpa arah = ASC | Keduanya benar untuk pemanggilnya masing-masing: `frappe.get_all`/qb (meta loader, `user_info`) vs `db_query_compat=True` (reportview) [N] | Query engine Rust wajib punya flag `compat`. Bila satu engine dipakai tanpa flag, salah satu jalur akan salah urut |
| C11 | boot §5.1: `is_fc_site: false` (bool) | www §2.11: `is_fc_site: 0` (int) | Desk boot `False`, boot web `/login` `0` [O]. `boot.py:136` vs `website/utils.py:211` [S] | Bukan konflik: dua sumber berbeda. Jangan disatukan |
| C12 | lifecycle §5.1 (pertanyaan terbuka): apakah 4xx XHR menjadi error console? | misc §2.7 [P]: `/socket.io` 404 menghasilkan `console.error "Failed to load resource … 404"` | — | Terjawab: ya. Semua respons slice harus 2xx, 3xx, atau 206 |
| C13 | lifecycle §2.8 [O]: Time `"0:00:1e-06"`, float `1e+16` | `value.rs: format_timedelta` memakai `format!("{rounded}")` (Rust menulis `0.000001`), dan `Value::Float` lewat `serde_json` (`1e16`) | baca kode | Kode belum sesuai catatan. Tidak terpicu slice (KT Simple tanpa Time, `decimal(21,9)` < 1e16), tetapi perlu unit test sebelum dipakai difftest |
| C14 | reportview §6.17: "key berulang dalam satu sumber belum diverifikasi" | lifecycle §2.4 [O]: nilai **pertama** yang dipakai | — | Terjawab oleh lifecycle |
| C15 | HAR: `user_settings.save` ×2 | misc §2.4 [P]: tidak terpanggil | run saya [O]: tidak terpanggil, karena Redis oracle sudah berisi `KT Simple::Administrator` | Bergantung keadaan. Di Karat (snapshot kosong) akan terpanggil, jadi wajib nyata |
| C16 | `docs/upstream-map.md`: `model/base_document.py` sebagai file dokumen; realtime hanya Node | document: isi BaseDocument ada di `model/document.py`; misc: ada server realtime Python `realtime/server.py` | [N] | Perbarui `upstream-map.md` (pemilik dokumen itu, bukan catatan ini) |

### 3.2 Klaim berisiko yang dicek ulang ke oracle [O]

Semua dengan `curl` ke `http://127.0.0.1:8020` + `Host: oracle.localhost`, satu sesi Administrator. `sid`, CSRF,
dan `__frappe_exc_id` disamarkan. Header nginx (`Server`, `Date`, `X-Frame-Options`, HSTS,
`X-Content-Type-Options`, `X-XSS-Protection`, `Referrer-Policy`) tidak dikutip.

| # | Klaim (catatan) | Hasil |
| --- | --- | --- |
| V1 | Atribut cookie login (auth §2.5, lifecycle §2.9) | cocok, lihat 3.3.1 |
| V2 | QUERY tanpa CSRF lolos; POST tanpa token lolos sebelum `/desk` dan 400 sesudahnya (auth §2.7) | cocok: 200 / 200 / 400 `CSRFTokenError` |
| V3 | Bentuk `reportview.get` dan hasil kosong `{"message":[]}` (reportview) | cocok, lihat 3.3.2 |
| V4 | `get_count` dengan `count == limit` → `Cache-Control: private,max-age=600,stale-while-revalidate=10800` dan `Set-Cookie` tetap ada (reportview) | cocok |
| V5 | Respons `savedocs` insert: urutan key, null dipertahankan, `localname` terakhir, `"3"` → 3, `creation == modified` 6 digit di Asia/Jakarta, pesan Saved (document §2.5–2.9) | cocok, lihat 3.3.3 |
| V6 | Autoname hash: 3 karakter prefix dari `int(time*10) % 32**4` + 7 acak, alfabet `0-9a-v` (document §2.7) | cocok: `d6135g609s` dibuat pukul 04:39:21.77 UTC, prefix hitungan `d61` |
| V7 | `getdoc`: tanpa null, key `docs, docinfo, _link_titles` (`{}`), `docinfo` 23 key dengan tipe tabel document §2.4, `name=new` → 200 `{"message":[]}` | cocok |
| V8 | Update membuat Version dengan `data` `as_json` kompak terurut; Int diformat `cstr` (document §2.10) | cocok: `{"added":[],"changed":[["qty","3","5"]],"data_import":null,"removed":[],"row_changed":[],"updater_reference":null}` |
| V9 | Datetime dengan mikrodetik 0 tanpa pecahan. Check/Int sebagai int, flag sebagai bool. `idx` Single sebagai string | cocok: `"modified": "2026-12-01 16:00:00"` (meta User lewat `getdoctype?doctype=Block Module&with_parent=1`); `reqd/in_list_view/hidden: 0` int; `issingle: 0`; `is_large_table: false`; `desk_settings.*` int kecuali `dock_mode`; `navbar_settings.idx: "0"`, `docstatus: 0` |
| V10 | Encoder boot (C1) dan driver DB (C3) | lihat C1 dan C3 |
| V11 | Endpoint misc dan meta: `get_session_default_values` → `{"message":"[]"}`; `get_notification_logs` → `{"message":{"notification_logs":[],"user_info":{}}}`; `getpage` → `{"docs":[…]}` dengan `_dynamic_page: 1`; `get_list_settings` → `{}`; `getdoctype.user_settings` bertipe **string** | cocok |
| V12 | Alur slice lengkap di browser (Playwright 1.65.1, chromium-headless-shell, skrip scratch dengan judul `research-gaps-pw-…`) | nol `console.error`, nol `pageerror`, nol `requestfailed`. Semua respons 200, kecuali 28× 206 (mp3). Tidak ada request favicon, manifest, atau service worker. Tidak ada `user_settings.save` (C15). `localStorage` berisi `_version_number`, `_last_load`, `_page:desktop`, `metadata_version`, `page_info`, `flow_launcher` |

### 3.3 Contoh nyata

#### 3.3.1 Login (V1)

```http
POST /api/method/login HTTP/1.1
Host: oracle.localhost
Content-Type: application/json

{"usr":"Administrator","pwd":"admin"}
```

```http
HTTP/1.1 200 OK
Content-Type: application/json
Content-Length: 70
Cache-Control: no-store,no-cache,must-revalidate,max-age=0
Set-Cookie: sid=<SID>; Expires=Mon, 14 Dec 2026 06:38:51 GMT; Max-Age=612000; HttpOnly; Path=/; SameSite=Lax
Set-Cookie: system_user=yes; Path=/; SameSite=Lax
Set-Cookie: full_name=Administrator; Path=/; SameSite=Lax
Set-Cookie: user_id=Administrator; Path=/; SameSite=Lax
Set-Cookie: user_lang=en; Path=/; SameSite=Lax

{"message":"Logged In","home_page":"desk","full_name":"Administrator"}
```

`GET /login` sebagai Guest mengirim `sid=Guest; Expires=…; Max-Age=612000; HttpOnly; Path=/; SameSite=Lax`, lalu
`system_user=no`, `full_name=Guest`, `user_id=Guest`, `user_lang=en`. Body berisi `frappe.csrf_token = "None"` dan
boot web dengan `"is_fc_site":0` (int).

#### 3.3.2 Reportview (V3, V4)

```http
QUERY /api/method/frappe.desk.reportview.get HTTP/1.1
Host: oracle.localhost
Accept: application/json
Content-Type: application/x-www-form-urlencoded; charset=UTF-8

doctype=KT+Simple&fields=[`tabKT Simple`.`name`, …creation, docstatus, qty, rate, _assign]&filters=[["KT Simple","name","like","kt-simple-seed-%"]]&order_by=`tabKT Simple`.`creation` desc&start=0&page_length=20&view=List&group_by=&with_comment_count=1
```

(Body aslinya ter-encode URL; di atas ditulis terdekode agar terbaca. Tanpa header CSRF.)

```http
HTTP/1.1 200 OK
Content-Type: application/json
Cache-Control: no-store,no-cache,must-revalidate,max-age=0

{"message":{"keys":["name","creation","docstatus","qty","rate","_assign","_comment_count"],"values":[["kt-simple-seed-3","2026-12-07 07:49:49.085406",0,3,3000.5,null,0],["kt-simple-seed-2","2026-12-07 07:49:49.083719",0,2,2000.5,null,0],["kt-simple-seed-1","2026-12-07 07:49:49.081963",0,1,1000.5,null,0]],"user_info":{}}}
```

Filter tanpa hasil memberi `{"message":[]}`. `GET get_count?…&limit=3` memberi `{"message":3}` dengan
`Cache-Control: private,max-age=600,stale-while-revalidate=10800` dan
`Set-Cookie: sid=<SID>; Expires=…; Max-Age=612000; HttpOnly; Path=/; SameSite=Lax`.

#### 3.3.3 savedocs insert dan update (V5–V8)

Request (form-urlencoded, header `X-Frappe-CSRF-Token`): `action=Save` dan
`doc={"docstatus":0,"doctype":"KT Simple","name":"new-kt-simple-zzgapsaaaa","__islocal":1,"__unsaved":1,"owner":"Administrator","status":"Open","title":"research-gaps-1","qty":"3"}`.

Respons 200 `application/json`, key `docs, docinfo, _server_messages`:

```json
{"name":"d6135g609s","owner":"Administrator","creation":"2026-12-07 11:39:21.778023","modified":"2026-12-07 11:39:21.778023","modified_by":"Administrator","docstatus":0,"idx":0,"title":"research-gaps-1","qty":3,"rate":0.0,"amount":0.0,"status":"Open","posting_date":null,"user":null,"notes":null,"secret_note":null,"doctype":"KT Simple","localname":"new-kt-simple-zzgapsaaaa"}
```

`_server_messages` = `["{\"message\":\"Saved\",\"as_table\":false,\"title\":\"Message\",\"indicator\":\"green\",\"alert\":1}"]`
(string JSON berlapis dua).

Setelah itu `getdoc` dokumen yang sama mengembalikan objek tanpa `posting_date`, `user`, `notes`, dan
`secret_note`. Update dengan payload `getdoc` ditambah `qty: 5`, `__unsaved: 1`, dan `__last_sync_on` mengembalikan
`modified` baru (`11:39:32.937442`), tanpa `localname`. `docinfo.versions` berisi satu entri
`{name, owner, creation, data}` (V8).

## 4. Celah yang belum dipegang catatan mana pun

| ID | Celah | Kenapa penting untuk slice | Usulan |
| --- | --- | --- | --- |
| G1 | `docs/m1/reportview.md` tidak ada di disk | Tiga endpoint list (#125, #126, #129) dan desain query engine (FR-DB-1/3/5) hanya terdokumentasi di keluaran orchestrator | Orchestrator menyimpan isi field `file` dari agen reportview ke `docs/m1/reportview.md`, lalu terapkan koreksi C3 |
| G2 | **Zona waktu IANA** di Rust. Crate `time` tidak membawa database zona. `chrono` ditolak (RUSTSEC). Belum ada entri `docs/deps.md` | `now()` di Asia/Jakarta dipakai untuk `creation`/`modified` (document), `tabSessions.lastupdate` dan perbandingan expiry (auth), `server_date`/`telemetry_site_age` (boot), dan filter `expire_notification_on > now()` (notes) | Satu `Clock` di `Ctx` (`ctx.now()` → `PrimitiveDateTime` naive di zona System Settings). Pilih satu crate tz (mis. `jiff` hanya untuk konversi zona, atau `time-tz`/`tzdb`), catat di `deps.md`. Uji terhadap oracle: `now()` vs `SELECT NOW()` UTC + 7 jam |
| G3 | **Sumber data hooks** tidak punya pemilik. Pemakainya: www (`app_include_js/css/icons`, `sounds`, `website_redirects`), boot (`versions`, `calendars`, `treeviews`, `app_logo_url`, `flow_supported_file_types`, `extend_bootinfo`), lifecycle (`override_whitelisted_methods`), meta (`doctype_js`), document (`doc_events["*"]`) | Nilai yang salah langsung terlihat dari luar (HTML, boot) | Satu modul `karat-sdk::hooks` (manifest app frappe + karat_fixtures) yang di-port manual dari `hooks.py`, dengan uji yang membandingkannya ke dump `frappe.get_hooks()` dari oracle (`bench console`, disimpan sebagai fixture uji). Status S3: `karat-sdk::hooks`, diuji terhadap `tests/data/hooks.v16.63.1.json` |
| G4 | **Source app di runtime**: www (template `www/`, `templates/`, `website/web_template/`), meta (`page.js` untuk `__js` Page di boot, `.js`/`.css` doctype, `modules.txt`), boot (`change_log/` bila versi berbeda) | Boot butuh `__js` Page. Tanpa template, `/login` dan `/desk` tidak bisa dirender | Putuskan sekali (D-3): `scripts/karat-env.sh` menyalin pohon `apps/frappe/frappe` (tanpa `public/node_modules`) dan `apps/karat_fixtures` dari container ke `var/apps/`, dengan key config `apps_path`. Polanya sama dengan aset, dan tag dijamin sama dengan oracle. `reference/` tidak dipakai di runtime |
| G5 | **Harness `e2e-karat` belum lengkap**. `scripts/ci.sh: stage_e2e-karat` hanya `make e2e TARGET=karat`: tidak memulihkan `karat_dev`, tidak menyalakan `karat serve` (dengan `KARAT_SITES`, `KARAT_ASSETS`, `KARAT_BIND`), dan tidak mematikannya. `target/ci/history.tsv` belum punya baris `ci-full`. CLAUDE.md masih "M0, jangan mulai M1" | Acceptance M1 dinilai lewat `make ci-full` di server ini (ADR 0001) | Tahap `e2e-karat`: `FORCE=1 scripts/karat-env.sh` → build → jalankan `karat serve` di background dan tunggu `ping` → Playwright → kill. Tes ditulis lebih dulu dan harus merah terhadap Karat. Status CLAUDE.md diperbarui setelah acceptance M0 tercatat |
| G6 | **Resolusi `karat.localhost`**: di server ini `getent hosts karat.localhost` → `::1`, sedangkan `karat serve` bind `127.0.0.1:8021` | Bila Chromium mencoba `::1` lebih dulu tanpa fallback, semua navigasi gagal. **Belum diverifikasi**: percobaan saya menyalakan server uji ditolak izin | Cek pertama saat G5: buka `http://karat.localhost:8021/api/method/ping` dari Playwright. Mitigasi: bind dual-stack (`[::]` + `127.0.0.1`), atau arg Chromium `--host-resolver-rules=MAP karat.localhost 127.0.0.1` di project `karat` |
| G7 | **Cache in-process vs restore snapshot**. Sesi (auth), `user_settings` (meta), meta (meta §6.24), dan `metadata_version` (boot) hidup di proses, sedangkan `karat_dev` bisa dipulihkan ulang | Sesi atau meta basi setelah `FORCE=1 karat-env.sh` menghasilkan perilaku yang tidak cocok dengan DB | Harness me-restart Karat setiap kali DB dipulihkan. Jangan ada endpoint flush di M1 |
| G8 | **Commit di tengah request**. Commit CSRF pada `GET /desk` ikut meng-commit tulisan sebelumnya dalam transaksi yang sama (contoh C6: `last_known_versions`). Lifecycle hanya merumuskan aturan akhir request (`flags.commit`) | Tanpa API commit eksplisit, token CSRF tidak tersimpan, lalu `savedocs` berikutnya ditolak 400 | `karat-db::Tx` menyediakan `commit_and_chain()` yang bisa dipanggil handler, ditambah aturan akhir request lifecycle. Unit test: GET `/desk` → token ada di `tabSessions` setelah respons |
| G9 | **Registri stub dan deviasi tersebar** di tujuh catatan dengan format berbeda. Bypass permission (getdoc, savedocs, reportview, getdoctype) disetujui SPEC, tetapi tidak semua catatan mendaftarkannya | Acceptance M1: setiap stub terdaftar di `docs/stubs.md` | Satu tabel konsolidasi saat implementasi (§6 D-5): ID `S-<area>-NN`, perilaku, guard, milestone hapus. Deviasi baru diberi nomor lanjut DEV-6.. tanpa bentrok (www sudah memakai DEV-6..8) |
| G10 | **Keluarga encoder JSON** tersebar di empat catatan: orjson (respons dan boot), `as_json` terurut kompak (`sessiondata`, `Version.data`), `json.dumps` default (`user_settings`, `last_known_versions`), serta `serde_json/preserve_order` | Urutan key `user_settings` dibaca Desk, dan string itu harus identik | Satu modul `karat-core::json` dengan tiga fungsi bernama sesuai upstream, `preserve_order` diaktifkan workspace-wide (fitur serde_json teragregasi) dan dicatat di `deps.md` |
| G11 | Catatan memverifikasi [O] pada oracle **hidup yang sudah termutasi** (26 KT Simple, 19 Version, ~300 sesi dan Activity Log, Redis `user_settings`, `last_known_versions` terisi), sedangkan Karat dan difftest memakai snapshot | Contoh C6 dan C15: cabang kode berbeda | Difftest memulihkan snapshot ke kedua sisi (SPEC). E2E oracle tetap jalan di DB hidup. Catat bahwa jalur kondisional bisa berbeda |
| G12 | Favicon, manifest, service worker | Diminta brief | Tidak ada celah. Tidak ada request favicon di headless shell [O]. `<link rel="icon">` menunjuk `/assets/frappe/images/frappe-favicon.svg` (200 di oracle, ada di `var/assets`). `/favicon.ico` 404 di oracle dan tidak diminta. Tidak ada manifest atau service worker di template v16 [S]. AssetService (www) sudah cukup |
| G13 | Method `/api/method/frappe.*` kondisional | Diminta brief | Sudah didaftar misc §2.4 (~40 method). Agar tetap tidak terpanggil, boot wajib mengirim: `has_app_updates: false`, `notes: []`, `show_new_navigation_prompt: false`, `show_gravatar_deletion_prompt: false`, `success_action: []`, `onboarding_tours: []`, `change_log: []`, `sysdefaults` tanpa `email_user_password`, `disable_async: null`, dan meta `Page` di `docs`. Playwright menyetel `navigator.webdriver`, yang mematikan dialog change log dan tour. Browser manual bisa memicu method lain, tetapi itu di luar acceptance |
| G14 | Header khusus | Diminta brief | Request Desk: `X-Frappe-CSRF-Token` (termasuk `None` saat login), `X-Frappe-CMD`, `X-Frappe-Doctype` (diabaikan server), `X-Requested-With: XMLHttpRequest` (menentukan error JSON vs HTML, lifecycle §2.10), dan `Origin` pada POST/QUERY (tidak boleh dipakai sebagai cek CORS atau CSRF). Respons: `X-Page-Name`, `X-From-Cache: False`, `Link` (batas 1000 byte) di HTML; override `Cache-Control` per handler (`get_count`); `Content-Type: application/json` tanpa charset. Semuanya sudah dipegang www, lifecycle, dan reportview |
| G15 | Batas body axum (`DefaultBodyLimit` 2 MB) vs Frappe 25 MiB (`max_content_length`) | Tidak tersentuh slice (body `savedocs` kecil) | Catat di lifecycle §7 sebagai setelan eksplisit, supaya M4 (upload) tidak kaget |

Hal yang sempat saya curigai sebagai risiko, tetapi ternyata tidak:

- `SET STATEMENT max_statement_time=1 FOR SELECT …` (`get_count`) bisa di-`PREPARE` di MariaDB 11.8.9 dengan
  placeholder. Hasilnya 3 untuk `karat_dev` [O]. Jadi protokol biner sqlx aman.
- `tabNotification Settings/Administrator` sudah ada di snapshot `karat_dev` [O], sehingga cabang "buat lalu commit
  saat GET `/desk`" (boot) tidak terpicu di M1.

## 5. Urutan implementasi dan risiko

### 5.1 Urutan (fondasi dulu, tiap tahap punya titik uji)

0. **Harness dan keputusan.**
   - G5: tahap `e2e-karat` yang menyalakan Karat. Cek G6 di sini.
   - G1: simpan `reportview.md`.
   - Ambil keputusan D-1..D-6 (§6).
   - Tulis skenario difftest `desk/` untuk login, `/desk` (boot ternormalisasi), `getdoctype`, `reportview`, dan
     `savedocs`. Semuanya harus merah terhadap Karat.
1. **`karat-core`.**
   - `json` (G10, plus perbaikan C13).
   - `ExcKind` → status dan body v1 (lifecycle §2.10), termasuk konvensi D-4.
   - `msgprint`/`_server_messages`.
   - `Ctx` dengan `Clock` (G2), `SiteCache` (D-1), user, dan flag.
2. **`karat-http` lifecycle.**
   - Resolusi site, `form_dict`, method registry dengan `any()` (QUERY, `MethodSet`, binding argumen gaya
     `get_newargs`), cabang `cmd`, dan amplop.
   - `Cache-Control` default yang bisa ditimpa, titik flush cookie, dan transaksi per request dengan commit
     eksplisit (G8).
   - Titik uji: difftest `ping`, method tidak dikenal, JSON rusak.
3. **`karat-auth`.**
   - Sesi (`tabSessions` sha256 + cache), login (fase sesi, sebelum CSRF), cookie, CSRF (validasi; pembuatan
     menyusul di tahap 6).
   - Titik uji: difftest login sukses, gagal, dan sesi kedaluwarsa.
4. **AssetService + minijinja + `/login` + `/website_script.js`.**
   - Titik uji: Playwright bisa login dan berhenti di `/desk` (masih error).
5. **`karat-meta`.**
   - Loader generik, `_serialize`, FormMeta (butuh G4), `getdoctype`, `get_list_settings`,
     `user_settings.get/save`.
   - Titik uji: difftest `getdoctype` KT Simple dan Page.
6. **Boot + shell `/desk`.**
   - 72 key nyata, S-BOOT snapshot ber-guard, pembuatan CSRF dengan commit, dan cabang `get_change_log` (C6).
   - Titik uji: difftest boot ternormalisasi. Playwright `/desk` tanpa error selain socket.io dan XHR yang belum
     ada.
7. **`/socket.io` (socketioxide) + misc** (`get_session_default_values`, `get_notification_logs`, `getpage`).
   - Titik uji: `/desk` nol error console.
8. **Query engine (`compat` dan non-compat, C10) + reportview** (`get`, `get_count`, `get_list`).
   - Titik uji: langkah list hijau.
9. **Dokumen.**
   - `getdoc` + docinfo.
   - `savedocs` insert: naming hash, default, validasi, `now()` zona sistem.
   - `savedocs` update: `FOR UPDATE`, cek `modified`, set-once, Version dengan `fmt_money`/`format_date`.
   - Titik uji: acceptance penuh terhadap Karat dan oracle.
10. **Penutupan.**
    - `docs/stubs.md` dan `docs/deviations.md` dari konsolidasi G9.
    - `docs/upstream-map.md` (C16), CHANGELOG, dan laporan Gate 1.

Tahap 5 sengaja ditaruh sebelum boot: `boot.docs` membutuhkan meta Page dari loader yang sama. Tanpa itu, cadangan
S-BOOT-17 terpakai dan harus didaftarkan.

### 5.2 Risiko terbesar

| Risiko | Dampak | Mitigasi |
| --- | --- | --- |
| **Lebar boot**: 90 key, 72 dihitung nyata, `user` dengan 17 list `can_*` | Satu key hilang menjadi `TypeError` di Desk. `user.roles: []` gagal **senyap** (form baru tidak tampil, nol error console), sehingga hanya tertangkap oleh `toBeVisible` | Difftest boot ternormalisasi (boot §5.4) sebelum Playwright. Tambahkan asersi e2e eksplisit bahwa form baru tampil (sudah tersirat oleh `fill` pada input `title`) |
| **Ukuran M1 vs SPEC**: SPEC menyebut 4 endpoint, kenyataannya 14 method API, 4 route HTML, aset, socket.io, query engine, dan lifecycle dokumen termasuk Version | Estimasi 2–3 minggu terlampaui. Aturan CLAUDE.md: lebih dari 3× estimasi → berhenti dan tanya | Laporkan angka ini di Gate 1. Ukur jam per tahap §5.1 |
| **Round trip simpan**: `modified` (mikrodetik), `creation`/`owner` set-once, `localname`, koersi Int | Satu selisih → 417 → error console → acceptance gagal | Difftest `savedocs` insert lalu update dengan payload persis dari Desk (HAR + document §2.5) |
| **Template**: minijinja vs Jinja (block di macro, escape `/` dan `'`, tanpa `DebugUndefined`) | `/login` atau `getpage` berbeda dari oracle | Override `web.html` (www), `AutoEscape::None`, `getpage` dari snapshot. Uji equivalence byte per byte |
| **Lingkungan** (G5, G6, G7, J1) | Merah palsu: Karat tidak menyala, `::1`, cache basi, 500 oracle karena login Administrator paralel | Tahap harness sebelum fitur. E2E dan difftest terhadap oracle selalu serial |
| **Zona waktu** (G2) | `creation`, expiry sesi, dan `server_date` bergeser 7 jam. Tidak memicu error di browser, tetapi difftest dan isi DB berbeda | `Clock` tunggal, uji terhadap oracle |
| **Dependency baru** sekaligus (minijinja, socketioxide, tz, mungkin sea-query, ammonia) | NFR-6 (waktu build), `cargo deny` | Tambah satu per satu dengan entri `deps.md` |

## 6. Keputusan yang dibutuhkan sebelum kode

| ID | Pertanyaan | Usulan | Asal |
| --- | --- | --- | --- |
| D-1 | Redis di M1? | Tidak. `SiteCache` in-process per site (sesi, `user_settings`, meta, `metadata_version` dibuat saat start). `metadata_version` yang berubah tiap restart aman [E boot]. Redis milik Karat masuk di M2 | C4 |
| D-2 | Crate zona waktu | Satu crate khusus konversi IANA, ditimbang terhadap NFR-6. Catat di `deps.md` | G2 |
| D-3 | Sumber template dan source app di runtime | Salin dari container ke `var/apps` lewat `karat-env.sh`, dengan key config `apps_path` | G4, www/meta open question |
| D-4 | Bentuk error "belum didukung Karat M1" | Satu `ExcKind::Unsupported`: status 501, `exc_type` `"NotImplementedError"`, pesan `"Karat M1: <fitur>"`. Bentuk ini mudah di-grep, tidak meniru error oracle mana pun, dan karena 5xx, otomatis menggagalkan acceptance bila tersentuh. Pengecualian yang tetap ikut kelas aslinya: login fail-closed (auth, 401) dan guard boot (bisa 501 juga) | C5 |
| D-5 | Format registri stub | Satu baris per stub di `docs/stubs.md` dengan ID `S-<AREA>-NN` (boot sudah memakai S-BOOT-01..19). Deviasi lanjut dari DEV-6 (www). Sertakan bypass permission M1 | G9 |
| D-6 | sea-query (D5) vs renderer sendiri | ADR bila memilih renderer sendiri. Kode `karat-db` saat ini sudah memakai SQL mentah + `quote_ident` | C8 |
| D-7 | Logout dan Activity Log di M1 | Logout nyata (murah, auth). Activity Log ditunda ke M2 sebagai beda isi DB yang terdaftar | auth open question |
| D-8 | Sanitasi HTML di `savedocs` | M1: tolak nilai yang mengandung `<` atau `>` dengan `ValidationError`, dan catat sebagai deviasi. Port ammonia di M3. Slice tidak mengirim HTML | document open question |
| D-9 | Flow launcher (DEV-6) | Terima: Flow non-goal (SPEC baris 73). `ui_islands` tetap dikirim karena dibaca `pageview.js:20` dan `island/loader.js` | www |

Pertanyaan terbuka per catatan yang tidak tercantum di atas cukup diputuskan pemilik catatannya saat
implementasi. Contohnya: teks "method tidak ada" (lifecycle), argon2 (auth), dan normalisasi difftest
`Set-Cookie`, `__frappe_exc_id`, serta netloc `WWW-Authenticate`. Satu catatan: SPEC "Normalisasi" saat ini hanya
menyebut `sid`, CSRF, dan `exc`. Lifecycle, auth, dan boot meminta tambahan:

- `__frappe_exc_id`;
- hash di dalam pesan `exception`;
- `Expires` cookie;
- urutan cookie hapus sebagai multiset;
- varian boot `from_cache`/`change_log`/`user.recent`;
- `metadata_version`;
- list `set()` yang dibandingkan sebagai himpunan.

Daftar ini perlu masuk SPEC atau dokumen difftest.

## 7. Usulan desain Rust lintas-catatan

Hanya bagian yang tidak dimiliki satu catatan. Detail per area ada di §7 tiap catatan.

```rust
// karat-core::clock — G2. Satu sumber waktu; tidak ada SystemTime::now() di luar modul ini.
pub trait Clock: Send + Sync {
    fn now_utc(&self) -> time::OffsetDateTime;
}
impl Ctx {
    /// `frappe.utils.now_datetime()`: naive di zona System Settings.
    pub fn now(&self) -> Result<time::PrimitiveDateTime, CoreError>;
}

// karat-core::json — G10. Tiga encoder bernama sesuai upstream.
pub fn orjson_dumps(v: &serde_json::Value) -> String;   // respons API dan boot: kompak, urutan sisip, `1e+16`
pub fn frappe_as_json_compact(v: &serde_json::Value) -> String; // sessiondata, Version.data: sort_keys, ensure_ascii
pub fn py_json_dumps(v: &serde_json::Value) -> String;  // user_settings, last_known_versions: ", " dan ": ", ensure_ascii

// karat-core::cache — D-1. In-process di M1, Redis milik Karat di M2.
pub trait SiteCache: Send + Sync {
    fn hget(&self, key: &str, field: &str) -> Option<String>;
    fn hset(&self, key: &str, field: &str, value: String);
    fn hdel(&self, key: &str, field: &str);
}

// karat-db — G8. Commit eksplisit di tengah request (CSRF, Session.update), selain aturan akhir request.
impl Tx {
    pub async fn commit_and_chain(&mut self) -> Result<(), DbError>;
    pub async fn rollback_and_chain(&mut self) -> Result<(), DbError>;
}

// karat-core::error — D-4.
#[derive(Debug, thiserror::Error)]
pub enum ExcKind {
    // … kelas Frappe dengan http_status_code masing-masing …
    #[error("Karat M1: {0}")]
    Unsupported(&'static str), // 501, exc_type "NotImplementedError"
}

// karat-sdk::hooks — G3. Manifest statis per app, diuji terhadap dump frappe.get_hooks() oracle.
pub struct AppHooks {
    pub app_include_js: &'static [&'static str],
    pub app_include_css: &'static [&'static str],
    pub app_include_icons: &'static [&'static str],
    pub sounds: &'static [Sound],
    pub website_redirects: &'static [Redirect],
    // … calendars, treeviews, app_logo_url, flow_supported_file_types, doctype_js …
}

// karat-core::apps — G4. Akses file source app, dibatasi di bawah apps_path.
pub trait AppFiles: Send + Sync {
    fn read(&self, app: &str, rel: &str) -> Result<Option<String>, CoreError>;
}
```

Query engine (reportview §7) menerima `mode: QueryMode::{Compat, Qb}` (C10). Loader meta memakai `Qb`, dan
reportview memakai `Compat`.

## Data yang ditulis ke oracle selama kritik ini

- KT Simple `d6135g609s` (`research-gaps-1`, `qty` 3 lalu 5) dengan Version `d9hj75mkdp`, lewat curl `savedocs`.
- KT Simple `e0snaj39kt` (`research-gaps-pw-1796618447435`, `qty` 3 lalu 5) dengan Version `e2b6l1m7ej`, lewat
  Playwright.
- Dua sesi Administrator baru (curl dan Playwright), beserta Activity Log login dan `tabUser.last_active`.
- Tidak ada yang dihapus atau diubah di luar itu. `karat_dev` hanya dibaca (`SELECT`, dan `PREPARE` + `EXECUTE`
  untuk `SELECT COUNT`). File sementara ada di
  `/tmp/claude-1001/-home-erpnext/29f46c08-90ff-4805-979d-54bdb854c2a3/scratchpad/m1-gaps/`, termasuk cookie jar.
