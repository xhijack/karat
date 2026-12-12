# M4 riset: realtime (FR-RT-1..4, acceptance "dua browser")

Riset 11 Des 2026 untuk perencanaan M4, terhadap oracle Frappe v16.63.1 (`042b589`, server realtime Node
`socketio.js`) dan source `reference/frappe` pada tag yang sama. Cakupan: `frappe/realtime/__init__.py`
(`publish_realtime`, after-commit, `emit_via_redis`, nama room, `has_permission`, `get_user_info`), server Node
`realtime/` (`index.js`, `middlewares/authenticate.js`, `handlers.js`, `flow_handlers.js`), client Desk
`socketio_client.js` dan pemakai event (form, list, `model.js`, `form_viewers.js`), `Document.notify_update`, produsen
event lain yang terjangkau jalur M4, penerima event untuk user terbatas, FR-RT-4 (Redis pub/sub antar-proses), NFR-8
(namespace per site), dan keadaan `crates/karat-realtime` + antrean `AfterCommit::Realtime` (S-RT-01, S-RT-02,
S-DOC-09). Catatan M1 [docs/m1/misc-realtime.md](../m1/misc-realtime.md) (transport, CONNECT, DEV-13) tidak
diulang; dokumen ini melanjutkannya.

Penanda verifikasi:

- **[O]**: diamati di oracle lewat klien Socket.IO mentah (Python `websocket-client`, engine.io v4 websocket,
  skrip di scratchpad) dan HTTP (`requests`/curl). Dokumen uji berjudul `research-m4-rt-*`, dihapus setelahnya.
- **[O-PW]**: diamati di oracle dengan Playwright, dua browser context dan bundle Desk asli (frame websocket, request
  HTTP, console).
- **[K]**: diamati di instans Karat pribadi (`karat_m4r5`, port 18395, HEAD `2db826c`) dengan skrip yang sama.
- **[S]**: hanya dari membaca source; belum diamati.

Sid, cookie, CSRF, dan token disamarkan (`<SID>`, `<CSRF>`, `<EIO_SID>`). Nama dokumen hash dibiarkan karena sudah
dihapus.

## 0. Ringkasan temuan

1. **Model kirim upstream sederhana dan sudah dibangun separuh di Karat.** Proses web memanggil
   `publish_realtime`, yang menghitung room lalu mem-publish `{"event","message","room","namespace"}` ke kanal Redis
   `events` (langsung atau setelah commit). Server Node berlangganan kanal itu lalu memanggil
   `io.of("/"+namespace).to(room).emit(event, message)`. Karat sudah punya transport, CONNECT, room awal, dan antrean
   `AfterCommit::Realtime` yang isinya sama dengan upstream. Yang belum ada: pengiriman antrean (S-DOC-09), bridge
   Redis, handler event client (S-RT-01), dan tiga method HTTP (S-RT-02 plus `get_user_info_for_viewers`) [K].
2. **Penerima ditentukan saat subscribe, bukan saat emit** [O]:
   - `doc_update` dikirim ke room `doc:<dt>/<name>`. Socket hanya bergabung bila `frappe.has_permission(dt,
     doc=name)` lolos saat `doc_subscribe`.
   - `list_update` dikirim ke room `doctype:<dt>`. Syaratnya hanya permission level DocType saat
     `doctype_subscribe`.
   - Akibatnya `user_perm`, yang dibatasi User Permission, tetap menerima `list_update` berisi nama dokumen yang
     tidak boleh ia baca. Begitu juga `user_limited` untuk KT Owned milik Administrator (`if_owner`, tanpa share).
     Ini kebocoran nama dokumen yang terlihat dari luar, dan harus ditiru.
   - Guest menerima event KT Public (role Guest), dan ditolak untuk KT Simple.
3. **Event dikirim setelah commit, sebelum respons HTTP** [O]. Di klien lain, event tiba 1–3 ms sebelum respons
   HTTP penulis. Urutannya `doc_update` lalu `list_update`. Tulis yang gagal (417 Mandatory), GET, dan `discard` tidak
   mengirim apa pun. `PUT` tanpa perubahan tetap mengirim kedua event karena `modified` berubah.
   - Delete mengirim `doc_update` dengan `modified` lama, lalu `list_update`.
   - Insert internal juga mengirim `list_update` sendiri: Version saat `track_changes`, dan Comment feed `Deleted`
     saat delete.
4. **Dua browser** [O-PW]: Desk di browser A menerima `doc_update` ketika B menyimpan.
   - Form A yang bersih dimuat ulang lewat `getdoc` setelah debounce 1 detik (`form.js:91`). Form A yang dirty diberi
     tanda `__needs_refresh` tanpa dimuat ulang.
   - List A menerima `list_update`, lalu setelah debounce 2 detik memanggil `reportview.get` dengan filter
     `name in [...]` dan menampilkan baris baru.
   - `doc_viewers` membuat Desk memanggil `frappe.desk.form.load.get_user_info_for_viewers` (HTTP `QUERY`). Karat
     menjawab method ini 501 [K]. Jadi **begitu `doc_viewers` dikirim Karat, method ini wajib ada**, atau E2E gagal
     karena respons 5xx.
5. **Pesan per user** [O]: `delete_items` untuk 5 dokumen mengirim `progress` ×5 dan `msgprint` "Deleted 5 records
   from KT Simple doctype" ke room `user:<user>`. Pesan itu sampai ke **semua** socket user tersebut (dua tab).
   `progress` dikirim segera (bukan after-commit), jadi urutannya berselang dengan `list_update` per item:
   `progress(1), list_update(1), progress(2), ...` lalu `msgprint`.
6. **Bug Node yang terlihat dari luar** [O]:
   - `doc_close` mengosongkan seluruh `subscribed_documents` (callback `filter` tanpa `return`). Setelah socket
     menutup satu form lalu putus, viewer form lain tidak diberi tahu.
   - `doc_open` ganda menghasilkan `doc_viewers` ganda saat socket putus.
   - Setelah logout, socket tetap menerima event di room lama. Subscribe baru ditolak karena sid mati dibaca sebagai
     Guest.
   - `has_permission` lewat loopback HTTP kadang gagal `ECONNRESET` saat subscribe beruntun. Ini flake infrastruktur
     oracle (tiga kali dalam satu burst lima `doc_subscribe`), bukan perilaku yang perlu ditiru. Skenario oracle harus
     memberi jeda antar-subscribe.
7. **Payload berbentuk `frappe.as_json` (`sort_keys=True`) lalu melewati `JSON.parse`/`JSON.stringify` Node**
   [O][S]. Key objek di setiap level terurut, dan angka mengikuti semantik JS. serde_json workspace memakai
   `preserve_order`, jadi Karat harus mengurutkan key secara eksplisit.
8. **Karat sekarang** [K]: CONNECT nyata untuk Administrator, user terbatas, token API, dan Guest. Selain itu
   **nol event**: `ping` tidak dibalas `pong`, tidak ada `doc_update`, `list_update`, `doc_viewers`, `msgprint`,
   maupun `progress`.
   - Dua browser Administrator: form A tidak dimuat ulang (qty tetap 1 setelah B menyimpan 7), dan list A tidak
     menampilkan dokumen baru dalam 10 detik.
   - `user_limited` bahkan belum bisa membuka `/desk` (501 `S-BOOT`, topik boot M4).
   - Tidak ada console error di skenario Administrator.

## 1. Sumber upstream

Relatif `reference/frappe/`.

### 1.1 Python (penerbit)

| Path:fungsi | Baris | Isi |
| --- | --- | --- |
| `frappe/realtime/__init__.py:publish_progress` | 19–27 | `progress`, `user=None` bila doctype+docname ada |
| `frappe/realtime/__init__.py:publish_realtime` | 30–90 | Resolusi room (lihat 2.1), after-commit log, dedup `params not in _realtime_log` |
| `frappe/realtime/__init__.py:flush_realtime_log`, `clear_realtime_log` | 93–104 | Flush saat `after_commit`, buang saat `after_rollback` |
| `frappe/realtime/__init__.py:emit_via_redis` | 107–122 | `PUBLISH events as_json({"event","message","room","namespace": local.site})`; `ConnectionError` ditelan |
| `frappe/realtime/__init__.py:has_permission` | 125–128 | `@whitelist(allow_guest=True)`, `frappe.has_permission(doctype, doc=name, ptype, throw=True)` |
| `frappe/realtime/__init__.py:get_socketio_secret`, `get_user_info` | 131–164 | Secret Redis `socketio_auth_secret` (`SET NX`); tanpa header secret yang cocok → `{}` |
| `frappe/realtime/__init__.py:get_*_room` | 167–188 | `doctype:{dt}`, `doc:{dt}/{cstr(name)}`, `user:{u}`, `all`, `task_progress:{id}`, `website` |
| `frappe/realtime/__init__.py:publish_to_*` | 196–233 | Helper bernama (user, doc, doctype, task, website, all, room) |
| `frappe/__init__.py` | 197 | `local.task_id = None` (selalu ada, jadi cabang `task_id` hanya dari argumen) |
| `frappe/__init__.py:has_permission` | 613–658 | `throw` → `check_doctype_permission` lalu `PermissionError` "No permission for ..." |
| `frappe/__init__.py:as_json` | 1437–1462 | `json.dumps(indent=1, sort_keys=True, default=json_handler)` |
| `frappe/utils/background_jobs.py:get_redis_connection_without_auth` | 687–692 | Koneksi `redis_queue` (bukan `redis_cache`) |
| `frappe/database/database.py:rollback` | 1260–1281 | Rollback savepoint tidak mereset `after_commit` |
| `frappe/model/document.py:run_post_save_methods` | 1766–1800 | `if self.flags.get("notify_update", True): self.notify_update()` (1788–1789), lalu `save_version` |
| `frappe/model/document.py:notify_update` | 1816–1836 | Lewati bila `in_import/in_patch/in_migrate/in_install`; `doc_update` (doctype+docname, after-commit); `list_update` bila bukan `read_only`/`issingle`/`istable` |
| `frappe/model/document.py:db_set` | 1838–1897 | `notify=False` default; `notify_update()` hanya bila `notify` (1893–1894) |
| `frappe/model/document.py:execute_action` | 3742–3758 | `notify_update()` (aksi latar) |
| `frappe/model/delete_doc.py:delete_doc` | 240–250 | `doc.notify_update()` kecuali `for_reload`/`in_patch` |
| `frappe/desk/reportview.py:delete_items`, `delete_bulk` | 805–858 | > 10 item `enqueue`; `progress` bila `len(items) >= 5` (826–836, langsung, `user=session.user`); `msgprint(realtime=True)` sukses/gagal (846–858) |
| `frappe/utils/messages.py:msgprint` | 11–118 | `realtime=True` → `publish_realtime(event="msgprint", message=out)` dan **tidak** masuk `message_log` (115–118) |
| `frappe/core/doctype/comment/comment.py` | 59–113 | `after_insert` → `notify_change("add")`; `on_update` → `"update"` bila `not is_new()`; `on_trash` → `"delete"`; `docinfo_update` ke room dokumen referensi, after-commit, untuk tipe `key_map` |
| `frappe/model/rename_doc.py` | 222–229 | `doc_rename` (rename = M7, SPEC.md:82) |
| `frappe/desk/form/linked_with.py:notify_linked_docs_processed` | 653–659 | `msgprint` alert ke user, after-commit (cancel/hapus dokumen tertaut) |
| `frappe/core/doctype/user_permission/user_permission.py` | 38–44 | `update_user_permissions` ke user (M5, controller User Permission) |
| `frappe/migrate.py` | 115 | `version-update` ke room `all` (FR-CLI-11) |
| `frappe/desk/form/load.py:get_user_info_for_viewers` | 545–550 | `add_user_info` untuk setiap user di `users` (dipanggil Desk setelah `doc_viewers`) |
| `frappe/boot.py:get_user_info` | 444–449 | Boot hanya memuat `user_info` user sesi |

### 1.2 Server Node (oracle)

| Path:fungsi | Baris | Isi |
| --- | --- | --- |
| `socketio.js` | 1 | `require("./realtime")` |
| `node_utils.js:get_conf`, `get_redis_subscriber` | 17–74 | Default `kind="redis_queue"` |
| `realtime/index.js` | 11–18 | `cors origin:true`, `cleanupEmptyChildNamespaces: true` |
| `realtime/index.js` | 23, 27 | `io.of(/^\/.*$/)`, `realtime.use(authenticate)` |
| `realtime/index.js:on_connection` | 30–46 | Handler per app terpasang (`<app>/realtime/handlers.js`), `open_in_editor` → publish Redis `open_in_editor` |
| `realtime/index.js` | 74–89 | `subscribe("events")`: dengan room → `io.of("/"+ns).to(room).emit`; tanpa room → semua namespace |
| `realtime/middlewares/authenticate.js:authenticate_with_frappe` | 14–90 | Dibahas M1; `frappe_request` (46–68) dipakai lagi oleh `has_permission` |
| `realtime/handlers.js:frappe_handlers` | 6–110 | Room awal (7–12), `has_permission` loopback (14–29), `ping` (31–33), `doctype_subscribe/unsubscribe` (35–43), `task_*`, `progress_subscribe` (45–58), `doc_subscribe/unsubscribe` (60–69), `doc_open` (71–85), `doc_close` (87–103), `disconnect` (105–107) |
| `realtime/handlers.js:doc_close` | 93–95 | `filter(([dt, dn]) => { !(...); })`: **bug**, mengosongkan daftar |
| `realtime/handlers.js:notify_subscribed_doc_users` | 120–146 | Socket di room `open_doc:`, urut koneksi namespace; lewati bila satu-satunya user = pengirim; `users` di-dedup `Set` |
| `realtime/handlers.js` | 148–152 | Nama room (gabung string JS) |
| `realtime/flow_handlers.js:flow_handlers` | 25–46 | `flow:subscribe` (ack `{subscribed}`), `flow:unsubscribe` (Flow = Non-goal SPEC.md:73) |
| `realtime/utils.js:get_url` | 12–34 | Loopback ke `webserver_host:webserver_port` (oracle: `backend:8000`) |

Server Python `frappe/realtime/server.py` + `handlers.py` (35–149) + `bridge.py` (46–120) adalah port bersih dari
server Node. Ia dedup `subscribed_documents`, memperbaiki filter `doc_close`, dan tidak join ulang. Oracle **tidak**
memakainya (`oracle/compose.yaml`, service `websocket`: `node .../socketio.js`), jadi acuan perilaku tetap Node.

### 1.3 Client Desk (`frappe/public/js/frappe/`)

| Path:fungsi | Baris | Isi |
| --- | --- | --- |
| `socketio_client.js:RealTimeClient.init` | 39–118 | Listener `connect_error`, `msgprint` → `frappe.msgprint`, `progress` → `show_progress`; `form-load`/`form-rename` → `doc_subscribe`, `form-refresh` → `doc_open`, `form-unload` → `doc_close` (dokumen tersimpan saja) |
| `socketio_client.js:doc_subscribe` | 151–169 | Throttle 1 detik (`console.log("throttled")`), set `open_docs` |
| `socketio_client.js:subscribe`, `setup_listeners` | 133–138, 180–217 | `task_subscribe` + `progress_subscribe`; `task_status_change`, `task_progress` |
| `model/model.js:init` | 152–181 | `doc_update`: form aktif bersih → `debounced_reload_doc`; dirty → `__needs_refresh` + `show_conflict_message`; dokumen lain di `locals` → `remove_from_locals` |
| `form/form.js` | 91, 391–399, 1512–1527, 2439–2477 | `debounced_reload_doc` (1000 ms), `doc_rename`, pesan konflik, `setup_docinfo_change_listener` (`docinfo_update` add/update/delete) |
| `form/form_viewers.js` | 46–80 | `doc_viewers` → `update_users` → `get_user_info_for_viewers` bila user belum dikenal |
| `list/list_view.js` | 35–38, 2622–2754 | Debounce 2000 ms (15000 `is_large_table`); `setup_realtime_updates` (`doctype_subscribe`, `list_update` → `reportview.get` dengan `name in`), `disable_realtime_updates` (`doctype_unsubscribe`), `avoid_realtime_update` |
| `views/reports/report_view.js` | 82–83 | Report view juga `doctype_subscribe` + `list_update` |
| `desk.js` | 178, 369–377 | `version-update`, `update_user_permissions` |

## 2. Perilaku presisi

### 2.1 `publish_realtime(event, message, room, user, doctype, docname, task_id, after_commit)` [S]

Langkah persis (`realtime/__init__.py:30–90`):

1. `message` None → `{}`.
2. `task_id` None dan `frappe.local.task_id` ada → `task_id = local.task_id` (selalu None kecuali di job yang
   mengisinya; `__init__.py:197`).
3. Penyesuaian per event:
   - `event` None → `"task_progress"` bila `task_id`, selain itu `"global"`.
   - `msgprint` tanpa `user` → `user = session.user`.
   - `list_update` → `doctype = doctype or message.get("doctype")`; `room = doctype:<doctype>` **menimpa** `room`
     argumen.
   - `docinfo_update` → `room = doc:<doctype>/<cstr(docname)>` **menimpa** `room` argumen.
4. Bila `room` masih kosong:
   - `task_id` → `after_commit = False`, `message.setdefault("task_id", task_id)`, `room = task_progress:<id>`.
   - `user` → `user:<user>`.
   - `doctype and docname` (truthy) → `doc:<dt>/<cstr(name)>`.
   - selain itu → `all` (System User site ini).
5. `after_commit`:
   - True → `params = [event, message, room]`. Bila belum ada di `local._realtime_log`, ditambahkan; dedup memakai
     kesetaraan Python, jadi urutan key dict diabaikan. Log pertama mendaftarkan `flush_realtime_log` di
     `db.after_commit` dan `clear_realtime_log` di `db.after_rollback`.
   - False → `emit_via_redis` langsung, sebelum commit dan walau transaksi nanti di-rollback.
6. `emit_via_redis`: `PUBLISH events <as_json({"event","message","room","namespace": site})>` ke `redis_queue`;
   `redis.ConnectionError` ditelan (event hilang, request tetap sukses).

Room dihitung saat `publish_realtime` dipanggil, bukan saat flush. Contohnya `msgprint` memakai `session.user` saat
itu.

### 2.2 Server Node: dari Redis ke socket [S][O]

- Pesan `events` di-`JSON.parse`. Dengan room, pesan di-emit ke `io.of("/"+namespace).to(room)`. Tanpa room, pesan
  dikirim ke semua namespace (hanya untuk build event).
- Namespace adalah nama site (`frappe.local.site`). Site lain punya namespace lain, jadi isolasi NFR-8 di oracle
  berasal dari namespace. Oracle hanya punya satu site.
- Frame yang diterima browser: `42/<site>,["<event>",<message>]`. Key `<message>` terurut karena `sort_keys`.

### 2.3 Server Node: event dari client [S][O]

Setiap socket yang lolos middleware (M1) bergabung ke `user:<user>` dan `website`, ditambah `all` bila
`user_type == "System User"`. Handler (`handlers.js`):

| Event client | Argumen | Aksi | Cek permission |
| --- | --- | --- | --- |
| `ping` | – | emit `pong` ke socket itu | – |
| `doctype_subscribe` | `doctype` | join `doctype:<dt>` | `has_permission(dt, "")` = level DocType |
| `doctype_unsubscribe` | `doctype` | leave | – |
| `doc_subscribe` | `doctype, docname` | join `doc:<dt>/<dn>` | `has_permission(dt, dn \|\| "")` = level dokumen |
| `doc_unsubscribe` | `doctype, docname` | leave | – |
| `doc_open` | `doctype, docname` | join `open_doc:<dt>/<dn>`, push `[dt,dn]` ke `subscribed_documents` (tanpa dedup), `notify_subscribed_doc_users` | level dokumen |
| `doc_close` | `doctype, docname` | leave `open_doc:...`, **kosongkan** `subscribed_documents` (bug), notify | – |
| `task_subscribe`, `progress_subscribe` | `task_id` | join `task_progress:<id>` | – |
| `task_unsubscribe` | `task_id` | leave | – |
| `disconnect` | – | notify untuk setiap entri `subscribed_documents` (termasuk duplikat) | – |
| `flow:subscribe` | `session, [token], ack` | Flow (Non-goal SPEC.md:73); ack `{subscribed: bool}` | `has_permission("Flow Session", session)` |
| `flow:unsubscribe` | `session` | release | – |
| `open_in_editor` | `data` | `PUBLISH open_in_editor` (esbuild dev) | – |
| lainnya | – | diabaikan, tanpa ack | – |

- `has_permission` (`handlers.js:14–29`) adalah `GET /api/method/frappe.realtime.has_permission?doctype=..&name=..`
  ke backend dengan kredensial **socket itu** (`Cookie: sid=` atau `Authorization`), plus `X-Frappe-Socket-Secret`
  dan `X-Frappe-Site-Name`.
  - Join hanya bila `message` truthy.
  - Jalur gagal (403/404, error fetch) tidak pernah resolve. Tidak ada join, tidak ada balasan ke client, dan di log
    tercatat `Can't check permissions`.
- Identitas dicek ulang di setiap subscribe, karena sid dikirim ulang. Room yang sudah di-join tidak pernah dicek
  ulang.
- Argumen dirangkai sebagai string JS. `undefined` atau `null` menjadi `"undefined"`/`"null"` di nama room, dan
  menjadi `""` di `name` (cek level DocType). Angka menjadi teks desimal JS.
- Handler tidak memanggil ack. Desk juga tidak menunggu ack.

`notify_subscribed_doc_users({socket, doctype, docname})`:

1. `clients` = id socket di room `open_doc:<dt>/<dn>` (adapter lokal satu proses Node).
2. `users` = user dari `socket.nsp.sockets` (urutan koneksi ke namespace) yang ada di `clients`.
3. Bila `users.length == 1 && users[0] == socket.user`, tidak ada yang dikirim ("dont send update to self").
4. Selain itu, `nsp.to(room).emit("doc_viewers", {"doctype","docname","users": unik, urutan pertama})`.

### 2.4 Siapa menerima apa (Administrator vs user terbatas) [O]

Dari `e1`, `e3`, `e5`, `e6`, dan `e7` (bagian 3). Kolom menyebut socket yang sudah subscribe yang relevan.

| Kejadian | Administrator (`doctype_subscribe` + `doc_subscribe`) | `user_limited` (KT User) | `user_perm` (KT User + User Permission KT Simple) | Guest |
| --- | --- | --- | --- | --- |
| Insert KT Simple (Admin) | `list_update` | `list_update` | `list_update` (bocor nama) | – (subscribe ditolak) |
| Update KT Simple | `doc_update`, `list_update` | `doc_update`, `list_update` | `list_update` saja (`doc_subscribe` ditolak) | – |
| Insert/update KT Public | `list_update` (+`doc_update` bila `doc_subscribe`) | – (tidak subscribe di uji) | – | `list_update`, `doc_update` |
| Insert KT Owned milik Admin, tanpa share | – | `list_update` (bocor; `if_owner` lolos level DocType) | – | – |
| `doc_subscribe` KT Owned milik Admin tanpa share | – | ditolak, tanpa `doc_update` | – | – |
| `has_permission` KT Owned `kto-admin-1` (share read) / `kto-admin-4` (share write) | – | `true` | – | – |
| Submit / cancel / delete KT Ref Doc (oleh `user_limited`) | `doc_update` + `list_update` per transisi, `user` = `user_limited` | idem | – | – |
| `add_comment` / `update_comment` / hapus Comment | `docinfo_update` `add`+`update` / `update` / `delete` | idem (doc room) | – | – |
| Upload lampiran ke dokumen | `docinfo_update` `add`+`update` key `attachment_logs`, `list_update` Comment dan File | `docinfo_update` (doc room) | – | – |
| `delete_items` 5 dokumen (Admin) | `progress` ×5, `list_update` ×5, `msgprint` di **setiap** socket Admin | `list_update` ×5 | `list_update` ×5 | – |
| Tulis gagal (417), GET | – | – | – | – |
| Setelah logout (socket lama tetap) | – | room lama tetap menerima; subscribe baru ditolak | – | – |

### 2.5 Urutan request Desk dan efeknya [O-PW]

Dua context: A = Administrator, B = `user_limited`. Detik dihitung dari awal skrip (log lengkap di bagian 3.4).

1. Login A dan B. Setiap halaman: handshake polling, upgrade websocket (`2probe`/`3probe`/`5`), CONNECT `40`.
   Halaman `/desk` tidak mengirim event aplikasi.
2. A membuka form `KT Simple/<n>`: `getdoctype`, `getdoc`, lalu `doc_subscribe` dan `doc_open` lewat websocket.
3. B membuka form yang sama: `doc_subscribe`, `doc_open`. Server mengirim `doc_viewers` `users:
   ["Administrator","user_limited@example.com"]` ke A dan B. A memanggil `QUERY
   /api/method/frappe.desk.form.load.get_user_info_for_viewers`, karena B tidak ada di `boot.user_info` A maupun di
   `docinfo.user_info`. B tidak memanggilnya, karena Administrator (pemilik dokumen) sudah ada di `docinfo`.
4. B menyimpan (`savedocs`). `doc_update` tiba di A **sebelum** respons `savedocs` tiba di B. B juga menerima
   `doc_update` itu, tetapi no-op karena `is_saving` dan `modified` sama. Setelah `form-refresh`, B mengirim
   `doc_open` lagi, dan `doc_viewers` dikirim ulang.
5. A (form bersih): sekitar 1,05 detik kemudian `getdoc` dipanggil dan `cur_frm.doc.qty` menjadi 7. A mengirim
   `doc_open` lagi.
6. A dirty, lalu B menyimpan lagi. A mendapat `doc.__needs_refresh = true` tanpa reload (`qty` tetap 7).
7. A pindah ke list (`page.goto`, full reload). Socket lama putus tanpa `doc_close`. Server mengirim `doc_viewers`
   `["user_limited@example.com"]` ke B **dua kali**, karena A memanggil `doc_open` dua kali (bug duplikat).
8. A di list: `doctype_subscribe KT Simple`. B insert, dan A menerima `list_update`. Sekitar 2,0 detik kemudian A
   memanggil `QUERY reportview.get` (filter `name in`) dan `get_count`, lalu baris baru tampil.
9. Hapus: A menerima `list_update` lalu refresh, dan baris hilang. B (form dokumen yang dihapus) menerima
   `doc_update` dengan `modified` lama, yang no-op.
10. Console error A dan B: nol. Respons 5xx: nol.

### 2.6 Bentuk payload di kabel [O]

```text
doc_update      {"doctype":"KT Simple","modified":"2026-12-11 09:36:34.016796","name":"k6f8atkolj"}
list_update     {"doctype":"KT Simple","name":"k6f8atkolj","user":"Administrator"}
doc_viewers     {"doctype":"KT Simple","docname":"k6f8atkolj","users":["Administrator","user_limited@example.com"]}
progress        {"description":"ljck16p7in","progress":[1,5],"title":"Deleting KT Simple"}
msgprint        {"as_table":false,"message":"Deleted 5 records from KT Simple doctype","title":"Bulk Operation Successful"}
docinfo_update  {"action":"add","doc":{"__unsaved":1,"comment_by":"Administrator",...,"subject":null},"key":"comments"}
pong            (tanpa argumen: 42/<site>,["pong"])
```

- Key terurut di semua level: `doctype < modified < name`, dan `doc` milik `docinfo_update` juga terurut.
- `modified` adalah teks `str(datetime)` dari `json_handler`. Bila mikrodetiknya 0, bentuknya tanpa pecahan [S].
- `msgprint` membawa `as_table: false`, karena `str` adalah `Sequence`. `indicator` tidak ada, kecuali diisi.
- `docinfo_update` untuk Comment yang baru di-insert membawa `__unsaved: 1`, baik pada `add` maupun `update` (bug
  `is_new()` di `on_update` saat insert).

## 3. Contoh nyata

### 3.1 HTTP `frappe.realtime.has_permission` [O] (token API; tanpa header = Guest)

```text
user_limited  KT Simple / ''                → 200 {"message": true}
user_limited  KT Simple / kt-simple-seed-1  → 200 {"message": true}
user_limited  KT Simple / does-not-exist    → 404 {"exc_type":"DoesNotExistError","_server_messages":"[{\"message\":\"KT Simple does-not-exist not found\",...,\"indicator\":\"red\",\"raise_exception\":1,...}]"}
user_limited  Role / ''                     → 403 {"exception":"frappe.exceptions.PermissionError","exc_type":"PermissionError",
              "_server_messages":"[{\"message\":\"User <strong>user_limited@example.com</strong> does not have doctype access via role permission for document <strong>Role</strong>\",...}]",
              "_error_message":"No permission for Role"}
user_limited  Error Log / ''                → 403 (pola sama)
user_limited  KT Owned / '' | kto-admin-1 | kto-admin-4 → 200 true (kto-admin-1 share read, kto-admin-4 share write)
user_limited  KT Public / ''                → 200 true (role Guest)
user_limited  Nope DocType / ''             → 403 PermissionError "... document <strong>DocType</strong>", _error_message "No permission for DocType" (tanpa key "exception")
user_perm     KT Simple / ''                → 200 true
user_perm     KT Simple / kt-simple-seed-1  → 200 true
user_perm     KT Simple / kt-simple-seed-2  → 403 "Not allowed for KT Simple: kt-simple-seed-2", _error_message "No permission for KT Simple kt-simple-seed-2"
Guest         KT Simple / '' | seed-1       → 403 "User <strong>Guest</strong> does not have doctype access ..." (tanpa key "exception")
Guest         KT Public / ''                → 200 true
Administrator GET frappe.realtime.get_user_info (tanpa X-Frappe-Socket-Secret) → 200 {"message": {}}
Administrator QUERY frappe.desk.form.load.get_user_info_for_viewers users=["user_limited@example.com"]
              → 200 {"message":{"user_limited@example.com":{"fullname":"User Terbatas","image":null,"name":"user_limited@example.com","email":"user_limited@example.com","time_zone":null}}}
```

Karat untuk tiga method itu [K]: `501 {"exc_type":"NotImplementedError","exception":"NotImplementedError: Karat M1:
method frappe.realtime.has_permission", ...}` (juga `get_user_info` dan `get_user_info_for_viewers`).

### 3.2 Socket mentah, siklus KT Simple (`e1`) [O]

Socket A1/A2 = dua socket sesi Administrator yang sama (A2 tidak subscribe apa pun). L = sesi `user_limited`. LT =
token `user_limited`. P = `user_perm`. G = `sid=Guest`. Semua `doctype_subscribe KT Simple`, lalu `doc_subscribe` ke
dokumen baru. `dt` = waktu terima dikurangi waktu respons HTTP penulis diterima.

```text
insert 200 k6f8atkolj (Admin)
  A1, L, LT, P: ["list_update",{"doctype":"KT Simple","name":"k6f8atkolj","user":"Administrator"}] dt=-1..0ms ; A2, G: -
update Admin 200 modified 09:36:34.016796
  A1, L: ["doc_update",{"doctype":"KT Simple","modified":"2026-12-11 09:36:34.016796","name":"k6f8atkolj"}] dt=-2ms
         ["list_update",{... "user":"Administrator"}] dt=-1ms
  P: list_update saja (doc_subscribe ditolak User Permission); G: -
update user_limited (token) → list_update.user = "user_limited@example.com"
update gagal 417 MandatoryError → tidak ada event di socket mana pun
GET → tidak ada event
frappe.client.set_value (user_limited) → doc_update + list_update
PUT {} (tanpa perubahan) → doc_update (modified baru) + list_update
doc_open L                 → (tidak ada: hanya diri sendiri)
doc_open A1                → A1, L: ["doc_viewers",{"doctype":"KT Simple","docname":"k6f8atkolj","users":["Administrator","user_limited@example.com"]}]
doc_open A1 lagi           → dikirim lagi ke A1, L (tanpa dedup)
doc_close L                → A1: ["doc_viewers",{...,"users":["Administrator"]}]
L doc_unsubscribe, LT doctype_unsubscribe, update Admin → L: list_update saja; LT: -
delete 202 → A1: doc_update (modified LAMA 09:36:53.203898) + list_update; L, P: list_update
```

Catatan flake: pada `e1`, `doc_subscribe` LT gagal karena tiga loopback `has_permission` dalam burst lima subscribe
gagal `TypeError: fetch failed ... ECONNRESET` (log container `websocket`, 02:36:32Z). Saat diulang dengan jeda (`e2`),
LT menerima `doc_update`.

### 3.3 Permission, Guest, komentar, submit, bulk (`e3`) [O]

```text
user_perm doc_subscribe (dokumen di luar User Permission, berjeda 0,4 s) → update: P hanya list_update
Guest doctype_subscribe KT Public → insert: G list_update; G doc_subscribe → update: G doc_update + list_update
Guest doctype_subscribe KT Simple → tidak pernah menerima apa pun
user_limited doctype_subscribe KT Owned → insert Admin (tanpa share): L ["list_update",{"doctype":"KT Owned","name":"lchp6daapn","user":"Administrator"}]
  L doc_subscribe dokumen itu → update: L hanya list_update
add_comment → ["docinfo_update",{"action":"add","doc":{"__unsaved":1,"comment_by":"Administrator","comment_email":"Administrator",
  "comment_type":"Comment","content":"research-m4-rt komentar","creation":"...","docstatus":0,"doctype":"Comment","idx":0,"ip_address":null,
  "modified":"...","modified_by":"Administrator","name":"le8hotvbho","owner":"Administrator","published":0,"reference_doctype":"KT Simple",
  "reference_name":"l8o9khagai","reference_owner":null,"seen":0,"subject":null},"key":"comments"}]
  disusul ["docinfo_update",{"action":"update", doc sama (masih __unsaved:1)}]
update_comment → 1× action "update" (tanpa __unsaved); DELETE Comment → 1× action "delete"
KT Ref Doc user_limited: insert → list_update; PUT docstatus=1 → doc_update + list_update; frappe.client.cancel → doc_update + list_update; delete → doc_update (modified lama) + list_update
delete_items 5 (Admin) → A1 (dua-duanya sesi Admin):
  progress [1,5] (-116ms), list_update#1 (-106), progress [2,5] (-93), list_update#2 (-82), ..., progress [5,5] (-11), list_update#5 (-2),
  ["msgprint",{"as_table":false,"message":"Deleted 5 records from KT Simple doctype","title":"Bulk Operation Successful"}] (-1)
  A2: progress ×5 + msgprint (tanpa list_update, tidak doctype_subscribe); L, P: list_update ×5
```

### 3.4 Dua browser (Playwright, `two.cjs`) [O-PW]

```text
[3.25] U WS => 42/oracle.localhost,["doc_subscribe","KT Simple","mg1g0ccujf"]
[3.25] U WS => 42/oracle.localhost,["doc_open","KT Simple","mg1g0ccujf"]
[3.25] U WS <= 42/oracle.localhost,["doc_viewers",{"doctype":"KT Simple","docname":"mg1g0ccujf","users":["Administrator","user_limited@example.com"]}]
[3.25] A WS <= 42/oracle.localhost,["doc_viewers",{...sama...}]
[3.26] A HTTP 200 QUERY /api/method/frappe.desk.form.load.get_user_info_for_viewers
[6.45] A WS <= 42/oracle.localhost,["doc_update",{"doctype":"KT Simple","modified":"2026-12-11 09:40:29.704791","name":"mg1g0ccujf"}]
[6.45] U HTTP 200 POST /api/method/frappe.desk.form.save.savedocs
[7.50] A HTTP 200 GET /api/method/frappe.desk.form.load.getdoc?doctype=KT%20Simple&name=mg1g0ccujf&_=...
[7.50] --- A melihat qty=7 (reload realtime)
[12.01] --- A setelah U simpan saat A dirty: {"needs":true,"dirty":true,"qty":7}
[12.08] U WS <= 42/oracle.localhost,["doc_viewers",{...,"users":["user_limited@example.com"]}]   (2×, A putus)
[14.40] A WS <= 42/oracle.localhost,["list_update",{"doctype":"KT Simple","name":"mjok27ci5i","user":"user_limited@example.com"}]
[14.40] U HTTP 200 POST /api/method/frappe.client.insert
[16.41] A HTTP 200 QUERY /api/method/frappe.desk.reportview.get
[16.76] --- A list menampilkan mjok27ci5i
ERRORS A [] ; ERRORS U []
```

Karat, skrip yang sama [K]:

- Dengan `user_limited`: `GET /desk` 501 `Karat M1: boot Desk untuk keadaan di luar rekaman stub S-BOOT (user
  user_limited@example.com ...)`.
- Dengan dua Administrator: CONNECT `40/karat.localhost,{"sid":...}`, tanpa satu pun event. Hasilnya `--- A TIDAK
  melihat qty=7`, `needs:false`, `--- A list TIDAK menampilkan o6obqssd9b`, dan console error nol.

### 3.5 Insert internal, logout, viewer (`e4`–`e6`) [O]

```text
Admin doctype_subscribe Version, Comment, Deleted Document, Activity Log, Route History, KT Simple
insert KT Simple (track_changes) → list_update KT Simple saja (tanpa Version saat insert)
update → list_update KT Simple, lalu ["list_update",{"doctype":"Version","name":"q03f05g028","user":"Administrator"}]
delete → list_update KT Simple, lalu list_update Comment (feed "Deleted"); Deleted Document (db_insert) tidak mengirim apa pun
logout sesi user_limited (socket tetap) → update dokumen yang sudah di-doc_subscribe: doc_update + list_update tetap diterima
  insert baru → list_update diterima; doc_subscribe baru lalu update → hanya list_update (subscribe ditolak sebagai Guest)
doctype_subscribe dua kali → satu event per publish
A) S1 doc_open X, doc_open Y, doc_close X, lalu putus → S2 (viewer Y) tidak menerima apa pun (bug filter)
B) S1 doc_open X dua kali, lalu putus → S2 menerima doc_viewers ["user_limited@example.com"] dua kali
C) S1 doc_open X dan Y, lalu putus → S2 menerima doc_viewers untuk X dan Y
```

### 3.6 Lampiran (`e7`, `upload_file` `is_private=1` ke dokumen) [O]

```text
upload → A, L (doc room): docinfo_update action=add key=attachment_logs doc.comment_type="Attachment"
         content="<a href=\"/private/files/research-m4-rt.txt\" target=\"_blank\" rel=\"noopener noreferrer\">research-m4-rt.txt</a> <i class=\"fa fa-lock text-warning\"></i>"
         lalu action=update (doc sama, __unsaved:1); A (doctype_subscribe Comment, File): list_update Comment, list_update File
hapus File → docinfo_update add+update comment_type "Attachment Removed" content "research-m4-rt.txt"; list_update Comment, list_update File
hapus dokumen → doc_update (modified lama); list_update Comment (feed Deleted)
```

Dokumen referensi tidak menerima `doc_update` saat dilampiri. Tidak ada event untuk `Deleted Document`.

## 4. Keadaan Karat sekarang

Sudah nyata dan terverifikasi:

- `crates/karat-realtime/src/server.rs:Realtime::new` (101–138): engine.io v4 polling + websocket, `dyn_ns("/{site}")`
  dengan middleware `authenticate` (159), dan namespace root. Middleware memeriksa namespace, Origin, kredensial,
  lalu identitas in-process (`lookup_identity` 216, lewat lapisan sesi `karat-auth`, plus `session.finish` seperti
  loopback). Room awal `user:`, `website`, `all` ada di `on_connect` (260) [K: enam socket uji CONNECT].
- `crates/karat-realtime/src/auth.rs`: teks penolakan persis `authenticate.js` dan parser cookie npm. Unit test sudah
  ada.
- `karat-core/src/after_commit.rs:Realtime` (69): `{event, message, room, user, doctype, docname}`.
  `lifecycle.rs:notify_update` (465–499) mengantrekan `doc_update` dan `list_update` dengan isi dan kondisi
  `read_only`/`issingle`/`istable` seperti upstream. `notify_update` dipanggil dari post-save (519), `db_set` dengan
  `notify` (980), dan delete (`delete.rs:479`). Version dan feed Comment di-insert lewat lifecycle penuh, jadi item
  realtime-nya ikut terantre.
- Bus pub/sub Redis untuk invalidasi (`karat-db/src/cache/bus.rs`, `PSUBSCRIBE *|karat:invalidate`, reconnect dan
  keepalive) bisa menjadi pola bridge `events`. `SiteCache::publish` sudah ada.

Stub (registri `docs/stubs.md`):

- **S-RT-01** (`server.rs:on_connect`, komentar 270):
  - Semua event client diterima lalu diabaikan, termasuk `ping` tanpa `pong`.
  - Server tidak pernah emit apa pun.
  - Tidak ada bridge Redis `events`.

  Terverifikasi [K] lewat `e1` terhadap Karat: nol event di semua langkah.
- **S-RT-02** (`lib.rs:register`, 20): `frappe.realtime.has_permission` dan `get_user_info` belum terdaftar, sehingga
  D-4 501 [K].
- **S-DOC-09** (`lifecycle.rs:477`, `karat-http/src/after_commit.rs:59`): item `AfterCommit::Realtime` dibuang
  runner. Klausa kedua baris ini, "`clear_cache`/`clear_document_cache` no-op karena Karat tidak meng-cache dokumen",
  bukan bagian realtime. Ia dibahas di bagian 5.3.
- Terkait: **S-DESK-01** (`delete_items` > 10 item, D-4). Upstream meng-enqueue `delete_bulk`, yang hasilnya hanya
  terlihat lewat realtime (`progress`/`msgprint`). **S-DOC-12** (Comment `after_insert`/`on_update` yang bertindak,
  D-4) dijangkau insert Comment `Attachment` oleh controller File M4.

Belum ada dan tidak tercatat sebagai stub, karena jatuh ke jalur D-4 S-HTTP-02:

- `frappe.desk.form.load.get_user_info_for_viewers`: 501 [K].
- `msgprint(realtime=True)` dan `progress` di `delete_bulk`: dibuang. Komentar di `delete.rs:553` dan `:601` menunjuk
  S-DOC-09.

Hal yang salah atau berisiko di kode sekarang:

1. `Realtime` di antrean menyimpan argumen mentah (`room: None`, `user`, `doctype`, `docname`). Room harus dihitung
   saat publish (2.1), terutama `session.user` untuk `msgprint`. Dedup `_realtime_log` juga belum ada.
2. socketioxide menyisipkan namespace anak ke `nsps` sebelum middleware berjalan
   (`socketioxide-0.19.1/src/client.rs:40–49`), dan tidak pernah menghapusnya. Node memakai
   `cleanupEmptyChildNamespaces: true`. CONNECT ke `/acak-1`, `/acak-2`, ... (satu segmen apa pun cocok `/{site}`)
   membuat namespace yang hidup selamanya. Ini vektor pertumbuhan memori [S]. Relevan untuk NFR-8, yaitu seratus
   site tanpa restart.
3. `io.of(path)` hanya menemukan namespace anak setelah ada socket yang pernah CONNECT ke sana (`client.rs:47`).
   Ini benar untuk publish (tidak ada socket berarti tidak ada penerima), tetapi dokumentasi `of()` menyebut dynamic
   namespace "cannot be selected". Uji integrasi harus mengunci perilaku ini [S].
4. Ekstraktor `Data<T>` socketioxide hanya membaca **argumen pertama** bila `T` bukan tuple, dan tuple harus pas
   panjangnya (`socketioxide-parser-common-0.18.0/src/value/mod.rs:28–42`). `doc_subscribe(doctype, docname)` yang
   argumennya kurang, lebih, atau bertipe aneh perlu dekoder variadik sendiri supaya semantik JS (2.3) tertiru [S].

## 5. Kebutuhan M4

### 5.1 Wajib nyata

| # | Kebutuhan | Acuan |
| --- | --- | --- |
| R1 | `publish_realtime` Rust dengan resolusi room persis 2.1. Juga `publish_progress` dan helper `publish_to_*`, opsi `after_commit`, dedup per transaksi, serta publish langsung | FR-RT-3, SPEC.md:378 |
| R2 | Penerbitan lewat Redis: payload Frappe `{"event","message","room","namespace"}`, message dikanonkan (key terurut rekursif, angka semantik JS, `json_handler`), `ConnectionError` ditelan | FR-RT-4, SPEC.md:379; SPEC.md:213 butir 6 |
| R3 | Bridge di `karat serve`: berlangganan kanal event, memfilter DB/site, lalu `io.of("/"+site).to(room).emit`. Pesan tanpa room dikirim ke semua namespace site ber-DB sama | FR-RT-4, NFR-8 (SPEC.md:467) |
| R4 | Runner after-commit mengirim `AfterCommit::Realtime`. Item yang siap di commit tengah handler (`delete_bulk`) dikirim saat commit itu, supaya urutannya sama dengan oracle (3.3) | FR-RT-3; hapus S-DOC-09 |
| R5 | Handler socket: `ping`→`pong`, keluarga subscribe/unsubscribe (doctype, doc, task, progress), `doc_open`/`doc_close`/`disconnect` dengan `doc_viewers` | FR-RT-2, SPEC.md:377; acceptance 2 |
| R6 | Cek permission per subscribe sebagai user socket, dengan identitas dibaca ulang dari kredensial socket (padanan loopback: sid mati menjadi Guest). Dipakai `has_permission` `karat-perm` (`throw` semantics: false/err = tidak join) | FR-RT-1, SPEC.md:376; acceptance 1 (user terbatas) |
| R7 | Method HTTP `frappe.realtime.has_permission` (allow_guest, bentuk 403/404 seperti 3.1) dan `frappe.realtime.get_user_info` (secret Redis `socketio_auth_secret`, `{}` bila header tidak cocok) | Hapus S-RT-02 (tidak ada jangkar > M4) |
| R8 | `frappe.desk.form.load.get_user_info_for_viewers` (memakai ulang `reportview.rs:add_user_info`) | Acceptance 2: `doc_viewers` memicu method ini, dan 501 adalah 5xx |
| R9 | Produsen jalur M4: `delete_bulk` mengirim `progress` (≥ 5 item) dan `msgprint(realtime=True)`. `msgprint` realtime tidak masuk `_server_messages`. `notify_change` Comment untuk tipe `Attachment`/`Attachment Removed` (dipakai controller File) | FR-DESK-4 (hapus dari list), controller File SPEC.md:410 |
| R10 | Pembersihan namespace anak yang tidak valid (padanan `cleanupEmptyChildNamespaces`) | NFR-8 |
| R11 | Uji dua browser Playwright: Administrator + `user_limited`, form reload, list refresh, nol console error dan nol 5xx, terhadap oracle dan Karat | Acceptance 2 (SPEC.md:547) |
| R12 | Uji antar-proses: dua `karat serve` pada DB dan Redis sama. Socket di proses 2 menerima event dari tulis di proses 1 | FR-RT-4 |
| R13 | Uji isolasi: dua site dalam satu proses, dan dua DB berprefix berbeda pada Redis bersama. Tidak ada event yang menyeberang | NFR-8 |

Keputusan yang perlu diambil rencana M4 (rekomendasi dicetak tebal):

1. **Redis untuk event**: `redis_queue` atau `redis_cache`. Upstream memakai `redis_queue` di kedua sisi.
   **Rekomendasi: `redis_queue`, wajib eksplisit seperti M2-D1** (`karat-env.sh` menulis `redis_queue:
   redis://127.0.0.1:6320`). Kanalnya `<db_name>|events`, karena semua instans Karat di server ini berbagi Redis dan
   menamai site-nya `karat.localhost`. Alasannya sama dengan kanal invalidasi `<db>|karat:invalidate` (bus.rs:8–9).
   Ini format internal Redis yang tidak terlihat klien, jadi cukup dicatat sebagai keputusan M4-D, bukan DEV. Antrean
   job M5 nanti memakai URL yang sama.
2. **Bug Node** (`doc_close` mengosongkan daftar, duplikat `doc_open`, urutan `users`): **tiru Node**, karena oracle
   adalah sumber kebenaran pertama dan biayanya kecil. Server Python upstream memperbaikinya, tetapi oracle tidak
   memakainya.
3. **Socket setelah logout** tetap menerima event dari room lama: **tiru**, lalu catat sebagai risiko keamanan
   diterima. Hardening (memutus socket saat logout) bisa diusulkan di M7, dan bila diambil dicatat sebagai DEV.
4. **Flow dan `open_in_editor`**:
   - **`flow:subscribe` di-ack `{"subscribed": false}`, `flow:unsubscribe` dan `open_in_editor` diabaikan.**
   - Dicatat sebagai satu DEV baru: Flow adalah Non-goal (SPEC.md:73), dan tidak ada esbuild watcher (FR-CLI-15).
   - Alternatifnya baris stub berjangkar SPEC.md:73. Tetapi Non-goal tidak akan pernah dihapus, jadi registri yang
     tepat adalah deviasi.
5. **`doc_viewers` lintas proses**: Node menghitung viewer dari adapter lokal satu proses. **M4 menghitung per
   proses**, karena topologi uji dan NFR-8 adalah satu proses. Bila nanti ada lebih dari satu `karat serve` di
   belakang load balancer, daftar viewer hanya memuat socket di proses yang sama. Ini dicatat sebagai DEV, atau
   ditunda dengan jangkar NFR-8 bila user memilih adapter Redis.

### 5.2 Boleh ditunda

| Item | Milestone | Jangkar SPEC | Alasan |
| --- | --- | --- | --- |
| `doc_rename` dari `rename_doc` | M7 | SPEC.md:82 ("Rename dan merge dokumen") | Rename belum ada di Karat (M3-D20) |
| `update_user_permissions` | M5 | SPEC.md:411 (controller User Permission M5) | Controller-nya M5 |
| `notification`/`indicator_hide` (Notification Log), mention/assign | M5 | SPEC.md:355 (FR-DESK-7) | Timeline/docinfo M5 |
| `docinfo_update` untuk Comment biasa, Like, Assigned | M5 | SPEC.md:355, SPEC.md:411 (Comment M5) | `add_comment` M5 (M3-D20). Bagian Attachment wajib M4 (R9) |
| `task_progress`, `task_status_change`, `progress` dari job | M5 | SPEC.md:367–369 (FR-JOB), SPEC.md:554 | `frappe.call` antre dan worker M5. Handler `task_subscribe` tetap M4 (R5) |
| `version-update` setelah migrate | M6 | SPEC.md:398 (FR-CLI-11), SPEC.md:566 | Tidak ada migrate rilis di M4 |
| `delete_items` > 10 item (enqueue) | ditentukan topik desk/list | S-DESK-01 | Bila diambil di M4 lewat runner M3-D4, realtime R9 sudah cukup untuk hasilnya |
| Adapter Redis untuk room lintas proses (`doc_viewers` lintas proses) | M7 | NFR-8 (SPEC.md:467) | Topologi satu proses (keputusan 5) |

### 5.3 Baris stub

- **S-RT-01**: dihapus seluruhnya oleh R3 + R5 + R6. Sisa Flow dan `open_in_editor` dipindah ke DEV baru (keputusan
  4), tidak dibiarkan sebagai stub.
- **S-RT-02**: dihapus oleh R7.
- **S-DOC-09**: bagian realtime dihapus oleh R1, R2, dan R4. Klausa `clear_cache`/`clear_document_cache` perlu dicek
  ulang:
  - Bila Karat memang tidak punya cache dokumen, no-op itu setara perilaku dan bukan stub. Hapus klausa itu, lalu
    catat di dokumen keputusan M4.
  - Bila M4 menambah `document_cache` (Redis), klausa itu menjadi kerja nyata di topik lain.
- **S-DOC-12**: dipecah. `notify_change` untuk `Attachment`/`Attachment Removed` diambil oleh R9 (M4). Sisanya
  (`update_comment_in_doc`, `notify_mentions`, tipe lain) tetap M5 dengan jangkar SPEC.md:411 (Comment di kelompok M5).
- **S-DESK-01**: tidak tersentuh langsung oleh topik ini.
- Baris baru: tidak ada. Pengecualian yang tersisa (Flow, `doc_viewers` lintas proses) masuk DEV.

### 5.4 Kebutuhan fixture v4

1. **DocType hash tanpa izin KT User dan Guest**, misalnya `KT Admin Only` (hanya System Manager, hash). Gunanya untuk
   membuktikan `doctype_subscribe` yang ditolak dengan event nyata di difftest dan E2E. Sekarang semua DocType KT
   terbaca `user_limited`: KT Public lewat role Guest implisit (3.1), dan KT Single/KT Tree/KT Types lewat read KT
   User. Penolakan hanya bisa diamati di DocType inti (Role, Error Log) yang tidak boleh ditulis skenario.
2. Opsional: DocType `read_only=1` (misalnya `KT Read Only`) untuk mengunci "tanpa `list_update`".
3. Tidak perlu: dokumen KT Owned ber-share (`kto-admin-1` read, `kto-admin-4` write, `kto-admin-3` tanpa share) dan
   User Permission `user_perm` sudah cukup. Skenario `isolation: reset` boleh menulis `kto-admin-3` untuk mengamati
   penolakan `doc_subscribe` level dokumen.

## 6. Jebakan, kasus tepi, bug upstream

1. **Kebocoran `list_update`** (2.4): penerima ditentukan permission level DocType. **Jangan** menambah filter per
   dokumen saat emit. Desk menyaringnya sendiri lewat `reportview.get`.
2. **Permission dibaca saat subscribe saja.** Share yang dicabut tidak mengeluarkan socket dari room. Logout tidak
   memutus socket (3.5).
3. **Identitas per subscribe dibaca ulang dari kredensial socket**, bukan dari identitas CONNECT. Akibatnya sid mati
   menjadi Guest. Loopback upstream juga memperpanjang sesi; `lookup_identity` sudah meniru lewat `session.finish`.
4. **Room dihitung saat publish** (2.1). `list_update` dan `docinfo_update` menimpa argumen `room`. `msgprint` tanpa
   user memakai `session.user`. `doctype and docname` dicek truthy: nama `0` atau `""` jatuh ke room `all` [S].
5. **Dedup** hanya untuk after-commit, dalam satu transaksi, dengan kesetaraan Python. Save kedua untuk dokumen yang
   sama dalam satu request menghasilkan `list_update` identik yang di-dedup, sedangkan `doc_update`-nya tidak
   (`modified` berbeda) [S].
6. **Savepoint rollback tidak membuang event** (`database.py:1262–1264`). `Tx` Karat sudah sama (tx.rs:198).
7. **Publish langsung tetap terkirim walau rollback**. Contohnya `progress` di `delete_bulk` dikirim sebelum commit
   item.
8. **Urutan dan waktu**: oracle menerbitkan event di setiap commit, sebelum respons. Untuk `delete_bulk`, `progress`
   dan `list_update` berselang (3.3). Bila Karat hanya mengirim di akhir request, urutan socket berubah: `progress`
   ×5 dan `msgprint` lebih dulu, lalu `list_update` ×5. Desk tidak peduli, tetapi difftest yang membandingkan
   berurutan akan gagal. Karena itu R4: kirim item realtime saat commit.
9. **Bentuk JSON**:
   - `sort_keys=True` rekursif. Key `__unsaved` ikut terurut di depan, karena `_` (0x5F) lebih kecil dari huruf
     kecil.
   - Angka lewat `JSON.parse` Node: float integral (`1000.0`) tampil `1000`, int di atas 2^53 kehilangan presisi, dan
     `NaN` membuat `JSON.parse` gagal sehingga event hilang [S].
   - serde_json workspace memakai `preserve_order` dan `float_roundtrip`, jadi Karat harus mengurutkan dan
     menormalkan angka secara eksplisit sebelum emit.
10. **`doc_close` mengosongkan seluruh daftar, `doc_open` tanpa dedup** (3.5 A/B). Bila ditiru, `disconnect` bisa
    mengirim `doc_viewers` ganda, atau tidak mengirim sama sekali setelah `doc_close` lain.
11. **"Dont send update to self"** hanya berlaku bila satu-satunya viewer adalah pengirim. `doc_close` oleh B tetap
    mengirim `users:["Administrator"]` ke A (3.2), dan Desk menyaring diri sendiri.
12. **Urutan `users`** mengikuti urutan koneksi socket di namespace. socketioxide menyimpan socket di peta tanpa
    urutan, jadi simpan nomor urut koneksi di extension lalu urutkan. Difftest membandingkan `users` sebagai
    multiset.
13. **Throttle `doc_subscribe` di client** (1 detik, `console.log("throttled")`). Pindah form cepat bisa membuat
    socket tidak subscribe ke dokumen kedua. Ini perilaku client, bukan server.
14. **Desk tidak pernah mengirim `doc_unsubscribe`**. Room `doc:` menumpuk per socket sampai reload. Saat dokumen
    dihapus, socket di form itu menerima `doc_update` yang no-op (3.4 butir 9).
15. **Flake oracle `ECONNRESET`** pada loopback `has_permission` saat subscribe beruntun. Skenario difftest dan E2E
    terhadap oracle harus memberi jeda sekitar 0,4 detik antar-subscribe, atau mencoba ulang. Karat in-process tidak
    perlu meniru ini.
16. **Argumen bukan string** (2.3): `doc_subscribe("KT Simple", null)` berarti cek level DocType dan room
    `doc:KT Simple/null`. User dengan read DocType tetapi tanpa izin dokumen bisa menerima `doc_update` untuk
    dokumen yang bernama persis `null`/`undefined` (bug upstream; tiru dengan koersi `String()` JS) [S].
17. **`get_user_info_for_viewers` dipanggil lewat HTTP `QUERY`** (`frappe.xcall`). Method ini harus diterima registry
    untuk `QUERY`, dan `QUERY` tidak di-commit (bukan metode tak-aman).
18. **Namespace anak socketioxide tidak pernah dibersihkan** (4, butir 2). Hapus hanya bila nama namespace bukan site
    yang ada di registri, karena `delete_ns` memutus semua socket di namespace itu.
19. **Kanal bersama di Redis dev**: `karat_dev`, `karat_difftest`, `karat_citest`, dan DB `karat_m4*` paralel semuanya
    memakai site `karat.localhost` di Redis 6320. Tanpa prefix DB, event satu instans terkirim ke socket instans lain.
    Filter di bridge: kirim hanya bila `db_name` site namespace itu sama dengan prefix kanal.
20. **Event lain di oracle yang hidup**: agen paralel menulis ke oracle yang sama, jadi room `doctype:KT Simple`
    menerima event dari luar skenario (tidak terjadi selama riset ini, tetapi mungkin). Harness harus menyaring per
    nama yang ditangkap skenario.
21. **`modified` di `doc_update` delete** adalah nilai lama dokumen, bukan waktu hapus. Normalizer timestamp difftest
    jangan dibuat bergantung pada "baru".
22. **`execute_action`, `db_set(notify=True)`** tidak terjangkau jalur HTTP M4 [S]. `discard` tidak mengirim apa pun
    (docs/m3/lifecycle.md 2.8).

## 7. Usulan desain Rust

### 7.1 Pembagian crate

Penerbit (proses web, worker M5) tidak boleh bergantung pada `karat-realtime`, karena `karat-doc` memanggil
`notify_update`. Pembagiannya mengikuti pemisahan upstream: proses web mem-publish ke Redis, server realtime
berlangganan.

```text
karat-core   realtime.rs (baru): PublishArgs, publish_realtime(ctx, ..), resolve_room, canonical_message,
             RealtimeEvent { event, message, room, namespace }; after_commit::Realtime berisi room TERESOLUSI;
             dedup di AfterCommitQueue::push untuk Realtime
karat-db     cache: SiteCache::publish_event(&RealtimeEvent) -> `<db>|events` (redis_queue);
             events_bus.rs: PSUBSCRIBE *|events (pola bus.rs: backoff, keepalive), keluaran mpsc (db, Json)
karat-http   after_commit.rs: Realtime -> publish_event; flush item realtime siap setelah commit tengah handler
             (hook kecil: karat_core::realtime::flush_ready(ctx) dipanggil delete_bulk sesudah commit per item)
karat-realtime  bridge.rs: konsumsi events_bus -> filter (namespace site, db_name sama) -> io.of(ns).to(room).emit
                handlers.rs: ping, *_subscribe, doc_open/close, disconnect, doc_viewers, flow ack
                perm.rs: identitas ulang dari Credential socket + karat_perm::has_permission
                register(): frappe.realtime.has_permission, frappe.realtime.get_user_info
karat-desk   form/load.rs: frappe.desk.form.load.get_user_info_for_viewers
karat-doc    delete.rs: progress + msgprint realtime; comment.rs: notify_change Attachment*
```

### 7.2 Sketsa API inti

```rust
// karat-core/src/realtime.rs
pub struct PublishArgs<'a> {
    pub event: Option<&'a str>, pub message: Option<Json>, pub room: Option<String>,
    pub user: Option<&'a str>, pub doctype: Option<&'a str>, pub docname: Option<&'a Value>,
    pub task_id: Option<&'a str>, pub after_commit: bool,
}
/// `realtime/__init__.py:publish_realtime` (30–90). Publish langsung = async Redis; after_commit = antrean Tx.
pub async fn publish_realtime(ctx: &mut Ctx, a: PublishArgs<'_>);
/// Langkah 1–4 bagian 2.1, murni (unit test per cabang).
pub fn resolve(a: PublishArgs<'_>, session_user: &str) -> (String /*event*/, Json /*message*/, String /*room*/, bool);
/// `as_json(sort_keys=True)` + `JSON.parse` Node: key terurut rekursif, float integral -> int, NaN -> event dibuang.
pub fn canonical_message(v: &Json) -> Option<Json>;
pub fn doc_room(dt: &str, name: &str) -> String; // + doctype_room, user_room, task_progress_room, SITE_ROOM, WEBSITE_ROOM
```

- `AfterCommit::Realtime(Realtime { event, message, room })` dengan dedup di `push`. `notify_update` dan pemanggil
  lain memakai `publish_realtime(.., after_commit: true)`.
- `RealtimeEvent` diserialisasi sebagai `{"event","message","room","namespace"}`, dengan `namespace = ctx.site.name`.
  Kanalnya `<db_name>|events`.
- Bridge (`karat-realtime`):
  1. Peta `namespace -> db_name` diisi saat CONNECT dari `Site`.
  2. Untuk setiap pesan `(db, ev)`: bila `ns_db[ev.namespace] == db` dan `io.of("/"+ns)` ada, maka
     `.to(room).emit(event, &message)`.
  3. Tanpa room: semua namespace dengan `db` itu.
  4. Saat bus tersambung ulang, cukup catat log. Event selama putus hilang, sama dengan Node.
- Handler:
  - Gunakan dekoder argumen variadik sendiri (`TryData<serde_json::Value>` pada paket utuh, atau tipe yang
    meng-implement `Deserialize` lewat `deserialize_seq`). Koersi `js_string(&Json) -> String` meniru `String()` JS:
    `null`→`"null"`, argumen hilang→`"undefined"`, angka JS, array di-join `,`, objek `"[object Object]"`.
  - Cek permission berjalan async lalu `s.join(room)` (socket yang sudah putus diabaikan).
  - `SubscribedDocs(Vec<(String,String)>)` di extension socket dengan semantik Node. `ConnectSeq(u64)` untuk urutan
    `users`.
- Shutdown (NFR-3): `io.close()` lalu batalkan task bridge.

### 7.3 Skenario difftest

Harness belum mengenal socket. Usulan perluasan `karat-difftest` tanpa dependency baru: klien engine.io **polling**
di atas hyper yang sudah ada.

- Handshake GET, `POST 40/<site>,`, task long-poll, `2`→`3`, dan `41`/close saat teardown.
- Skema YAML:
  - top-level `sockets: [{id, as, auth: cookie|token|guest}]`;
  - langkah `socket_emit: [{id, event, args}]` plus `settle`;
  - langkah `expect_events: {settle, sockets, match: ["${docname}"], unordered: [..]}`.
- Event dinormalkan dengan normalizer yang ada (timestamp, nama hash), lalu oracle dan Karat dibandingkan per socket.

| File | Isi singkat |
| --- | --- |
| `desk/realtime/connect.yaml` | CONNECT Administrator, `user_limited`, token, Guest; `ping`→`pong`; penolakan tanpa cookie / cookie tanpa `sid` (namespace salah: `deviation: DEV-13`) |
| `desk/realtime/doc_list_update.yaml` | Empat socket (Admin, limited, perm, Guest). Insert, update, `set_value`, PUT kosong, delete. `doc_subscribe` `user_perm` ditolak. Guest nol event |
| `desk/realtime/no_event.yaml` | Update gagal (Mandatory), GET, `discard` → nol event |
| `desk/realtime/guest_public.yaml` | Guest `doctype_subscribe`/`doc_subscribe` KT Public diterima, KT Simple ditolak |
| `desk/realtime/if_owner_share.yaml` | `user_limited` + KT Owned: `list_update` bocor untuk dokumen Admin, `doc_subscribe` ditolak; dokumen milik sendiri diterima |
| `desk/realtime/submit_cancel.yaml` | KT Ref Doc (atau KT Submittable dengan `isolation: reset`, `volatile` KTS-): insert, submit, cancel, delete per transisi |
| `desk/realtime/delete_items_progress.yaml` | 5 item: `progress` ×5 berselang dengan `list_update`, lalu `msgprint` di dua socket Administrator |
| `desk/realtime/doc_viewers.yaml` | `doc_open`/`doc_close`/putus, termasuk bug Node A/B (3.5); `users` multiset. Anotasi penutupan M4 (review G4 D-4): tidak dibuat S12 (handoff-wave2 bagian 8 butir 3); cakupan nyata `desk/viewers_info`, `desk/limited/realtime_doc` (`doc_viewers` expect/forbid), `two_process.rs`, `desk-realtime-two` c |
| `desk/realtime/internal_inserts.yaml` | Update `track_changes` → `list_update` Version; delete → `list_update` Comment (feed); Deleted Document tanpa event |
| `desk/realtime/after_logout.yaml` | Room lama tetap menerima setelah logout; subscribe baru ditolak. Anotasi penutupan M4: tidak dibuat S12 (handoff-wave2 bagian 8 butir 3; perilakunya risiko diterima U6) |
| `desk/realtime/attachment_docinfo.yaml` | `upload_file` terlampir → `docinfo_update` add+update `attachment_logs`, `list_update` Comment/File; hapus File → `Attachment Removed` (bergantung tahap File) |
| `desk/realtime/kt_admin_only.yaml` | Fixture v4: `doctype_subscribe` ditolak untuk `user_limited`, dengan event nyata yang tidak sampai |
| `read/realtime/has_permission.yaml` | Matriks 3.1 (16 kasus) lewat HTTP, ditambah `get_user_info` tanpa/dengan secret salah → `{}` |
| `desk/form_viewers_user_info.yaml` | `QUERY get_user_info_for_viewers` (satu user, dua user, user tidak ada, Guest 403) |

### 7.4 E2E Playwright

- `e2e/tests/desk-realtime.spec.ts` dipertahankan (transport M1). Tambah asersi `pong` untuk `frappe.realtime.emit("ping")`.
- **Baru `e2e/tests/desk-realtime-two.spec.ts`** (acceptance 2). Dua `browser.newContext()`: Administrator dan
  `user_limited`, dengan `watchErrors` di keduanya.
  1. Keduanya membuka form `KT Simple` baru (judul `e2e-...`). `doc_viewers` membuat avatar viewer muncul di A.
  2. B `set_value('qty', 7)` lalu Ctrl+S. A `waitForFunction(cur_frm.doc.qty === 7)` dalam 10 detik.
  3. A dirty, B menyimpan. Periksa `cur_frm.doc.__needs_refresh === true` dan form A tidak berubah.
  4. A ke list `/desk/kt-simple`, B membuat dokumen. A menampilkan `[data-name=<baru>]` dalam 10 detik.
  5. Hapus kedua dokumen. Nol console error, nol 5xx di kedua context.

  Spec ini harus lulus terhadap oracle (sudah terbukti dengan `two.cjs` [O-PW]). Ia bergantung pada boot Desk
  `user_limited` (topik FR-DESK-2, S-BOOT).
- Opsional FR-RT-4 E2E: context A ke Karat port 1, context B ke Karat port 2 (dua proses, DB dan Redis sama). Langkah
  2 dan 4 diulang.

### 7.5 Unit test

- `karat-core::realtime`:
  - tabel `resolve` untuk setiap cabang 2.1 (event None ± task, `msgprint` ± user, `list_update` menimpa room,
    `docinfo_update`, user, doctype+docname, nama falsy jatuh ke `all`, `task_id` memaksa `after_commit=false` dan
    menyisipkan `task_id`);
  - dedup;
  - `canonical_message` (key rekursif, float integral, NaN).
- `karat-db::events_bus`: `parse_message("<db>|events")`, kanal asing, dan JSON rusak dilewati tanpa panik.
- `karat-realtime`:
  - `js_string`, nama room, semantik `SubscribedDocs` (bug Node), urutan dan dedup `users`, filter
    `ns_db`/`db_name`;
  - keputusan hapus namespace (site tidak dikenal: hapus; site dikenal di Host lain: jangan).
- Integrasi (`crates/karat-realtime/tests/socketio_db.rs`, `KARAT_TEST_SITES`):
  - publish lalu diterima;
  - gerbang permission Administrator, `user_limited`, `user_perm`, dan Guest;
  - logout;
  - dua `Realtime`/`AppState` pada satu Redis (antar-proses);
  - dua site;
  - prefix DB berbeda tidak menyeberang;
  - Redis mati: tulis tetap 200 dan event hilang tanpa 5xx;
  - `io.of()` untuk namespace anak (butir 4.3).

## 8. Perkiraan ukuran dan urutan kerja

| Bagian | Produksi | Uji | Catatan |
| --- | --- | --- | --- |
| `karat-core` realtime + antrean (R1, R4 sebagian) | ±250 | ±220 | Resolusi room, dedup, kanonisasi |
| `karat-db` publish + `events_bus` (R2) | ±170 | ±90 | Pola `bus.rs`; konfigurasi `redis_queue` + harness `karat-env.sh` |
| `karat-http` runner + flush saat commit (R4) | ±50 | ±60 | `after_commit.rs`, `delete_bulk` |
| `karat-realtime` bridge, handler, perm, cleanup (R3, R5, R6, R10) | ±520 | ±450 | Termasuk dekoder argumen variadik |
| Method HTTP (R7, R8) | ±130 | ±60 | `has_permission`, `get_user_info` + secret, `get_user_info_for_viewers` |
| Produsen (R9) | ±90 | ±60 | `msgprint(realtime)`, `progress`, `notify_change` Attachment |
| `karat-difftest` socket polling + skema + normalisasi | ±600 | ±150 | Tanpa dependency baru (hyper) |
| E2E | – | ±180 TS | `desk-realtime-two.spec.ts` (+ tambahan `pong`) |
| **Total** | **±1.800** | **±1.300** | 14 file skenario (12 `desk/realtime` + 1 `read/realtime` + 1 `desk`), 1 spec E2E baru |

Dengan laju M3, kerja ini kira-kira 3–4 tahap agen, atau sekitar 0,4–0,6 H dari anggaran M4.

Urutan kerja (jalur kritis dicetak tebal):

1. **RT1 (fondasi)**: `karat-core::realtime` + `AfterCommit::Realtime` teresolusi + dedup; `SiteCache::publish_event`
   + `events_bus`; keputusan `redis_queue` (karat-env.sh, cek kesehatan ci.sh); runner mem-publish. Baris S-DOC-09
   dihapus.
2. **RT2 (server)**: bridge + handler + permission per subscribe + `doc_viewers` + cleanup namespace; uji integrasi
   antar-proses dan dua site. Baris S-RT-01 dihapus, DEV Flow/`open_in_editor` ditambah.
3. RT3 (HTTP + produsen, bisa paralel dengan RT2 setelah RT1): R7, R8, R9. Baris S-RT-02 dihapus, S-DOC-12 dipecah
   bersama tahap File.
4. RT4 (harness): socket polling di `karat-difftest`, skenario 7.3, self-check terhadap oracle (dengan jeda subscribe).
5. **RT5 (acceptance)**: `desk-realtime-two.spec.ts` terhadap oracle lalu Karat, setelah boot `user_limited` (FR-DESK-2)
   dan File (lampiran) selesai. Dokumen yang dimutakhirkan: `docs/stubs.md`, `docs/deviations.md`,
   `docs/upstream-map.md` (baris Realtime: kanal, server Node vs Python), `docs/deps.md` (konsumen baru `redis` bila
   `karat-realtime` memakainya langsung; sebaiknya tidak, lewat `karat-db`), dan `CHANGELOG.md`.

Risiko jadwal:

- E2E acceptance 2 terhalang oleh topik boot (S-BOOT) dan File, jadi realtime sendiri bukan jalur kritis.
- Dekoder argumen socketioxide dan penghapusan namespace adalah area API pihak ketiga yang belum diuji. Sediakan
  spike kecil di awal RT2.
