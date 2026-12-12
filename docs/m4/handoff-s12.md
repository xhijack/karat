# Handoff S12 — Realtime (M4 gelombang 2)

Rencana mengikat: `docs/m4/plan.md` bagian 3.2 S12 dan `docs/m4/handoff-wave1.md` bagian 10 (S12). Riset:
`docs/m4/realtime.md` (R1–R13), spike `docs/m4/handoff-spike-sio.md` (socketioxide 0.19.1 apa adanya, tanpa fork).
Port pribadi 18312 (proses kedua 18412), DB `karat_m4s12`, prefix Redis `karat_m4s12`.

## Progres

| Butir | Status | Commit |
| --- | --- | --- |
| R1–R4: `publish_realtime` sebagai `RealtimeSink` (resolusi room, `publish_progress`/`publish_to_*` lewat `RealtimeMsg`, dedup `_realtime_log` per transaksi, Now/AfterCommit), PUBLISH `<db>\|events` ke `redis_queue` dengan payload kanonik | selesai | `ed23448` |
| R3: bridge subscriber satu per proses (`PSUBSCRIBE *\|events`), saring DB dan site; tanpa room → semua namespace yang site-nya memakai DB sama | selesai | `17f7b2d`, `ed23448` |
| R4: runner after-commit menerbitkan item Realtime per commit; badan `CommitFlush` (`Ctx::flush_after_commit`, M4-D10); Job ditunda ke akhir request | selesai | `ed23448`, `3416e7e` |
| R5: handler socket `ping`→`pong`, subscribe/unsubscribe doctype/doc/task/progress, `doc_open`/`doc_close`/disconnect + `doc_viewers` per proses (DEV-33) | selesai | `ed23448`, `c31047e` |
| R6: izin tiap subscribe lewat loopback in-process `frappe.realtime.has_permission` dengan kredensial socket (identitas dibaca ulang tiap subscribe) | selesai | `ed23448` |
| R7: method HTTP `frappe.realtime.has_permission`, `get_user_info` (S-RT-02 dihapus) | selesai | `ed23448` |
| Flow (`flow:subscribe` ack `{"subscribed": false}`), `open_in_editor` diabaikan (DEV-34) | selesai | `ed23448`, `a64686b` |
| D-4 di handler socket → `tracing::error!` "Karat M1: …" + uji unit | selesai | `ed23448` (`handlers::tests::d4_handler_socket_dicatat_error`) |
| R10: pembersihan namespace yang bukan site | selesai | `ed23448`, `c31047e` |
| R12/R13: `crates/karat-realtime/tests/two_process.rs` (dua proses, dua site, port ephemeral, nama site acak) + socket setelah logout (U6) | selesai | `99a4b60`, `7f536a0` |
| `scripts/karat-env.sh` hunk `redis_queue` | selesai | `ed23448` |
| Hapus stub S-RT-01, S-RT-02, S-DOC-09; DEV-33, DEV-34 | selesai | `a64686b` |
| Skenario `desk/realtime/*` (10 file), `desk/limited/realtime_{list,doc}` | sebagian (lihat "Skenario") | `4b76aac`, `fbaabca`, `8390a43`, `0127c2a` |
| Spec `e2e/tests/desk-realtime-two.spec.ts` (@M4) + komentar `desk-realtime.spec.ts` | selesai | `5ef07dc` |

ORCH untuk S12: `4653dc5` (owners `karat-db/src/cache/pubsub.rs` dan baris `pub mod pubsub`), `9e89465` (hunk
`Cargo.lock` paket karat-realtime).

U6 ditiru sebagai risiko diterima (tidak ada DEV-38): `list_update` membocorkan nama dokumen ke subscriber dengan read
level DocType (`desk/realtime/doc_list_update`, `if_owner_share`), dan socket tetap di room lama setelah logout sampai
terputus (`two_process.rs`: subscribe baru setelah logout ditolak, room lama tetap menerima).

## Antarmuka nyata (path:fungsi)

- `crates/karat-realtime/src/publish.rs`
  - `events_channel(db)` → `<db>|events`; room `doctype_room`, `doc_room`, `user_room`, `task_progress_room`,
    `SITE_ROOM` (`all`), `WEBSITE_ROOM`.
  - `resolve(msg: RealtimeMsg, mode, session_user) -> Resolved` (`realtime/__init__.py:publish_realtime` 30–90:
    event bawaan `task_progress`/`global`, `msgprint` tanpa user → user sesi, `list_update`/`docinfo_update` room
    paksa, `task_id` memaksa Now); `Resolved::into_item()`.
  - `item_room(&Realtime)`: room untuk item lifecycle yang belum diresolusi (`notify_update` M3).
  - `canonical_message`, `encode_event(event, message, room, namespace)`: payload `{event, message, room, namespace}`
    `sort_keys`, angka seperti JSON Python→JS.
  - `RedisSink` (`RealtimeSink::publish`/`emit`), `RedisSink::emit_via_redis(&Site, event, &Json, room)`;
    `redis_sink()`.
- `crates/karat-realtime/src/events.rs`: `EVENTS_PATTERN`, `parse_event(channel, payload)`, `start(io, state) ->
  EventBridge` (`connects()` untuk uji), dispatch room/tanpa room per DB.
- `crates/karat-realtime/src/handlers.rs`: `install(&SocketRef)` (semua handler `realtime/handlers.js`),
  `SocketEnv::new(state, site, user, cred)`, `has_permission_query`, `classify_permission_response`
  (`PermOutcome`), `log_unported`, `js_string`/`js_truthy`/`js_doc_room`/`open_doc_room` (koersi `String()` JS).
- `crates/karat-realtime/src/methods.rs`: `register(reg)` (`frappe.realtime.has_permission`, `get_user_info`),
  `SOCKETIO_SECRET_KEY`.
- `crates/karat-realtime/src/server.rs`: `Realtime::start_bridge(&AppState)`, `Realtime::bridge_connects()`,
  `cleanup_namespace` (R10); `Realtime::close()` menghentikan bridge dulu.
- `crates/karat-realtime/src/lib.rs:register(reg)`: method HTTP + `reg.realtime_sink(redis_sink())`.
- `crates/karat-db/src/cache/pubsub.rs:psubscribe(url, pattern, tag) -> (PatternSubscriber, Receiver<PubMessage>)`
  (reconnect backoff 200 ms–5 s; crate `redis` tetap hanya di karat-db, realtime.md 7.1).
- `crates/karat-http/src/after_commit.rs`: `dedup_realtime(Vec<AfterCommit>)` (per batch commit), `run_ready`
  (item Job dari `flush_after_commit` ditunda ke `DeferredJobs` dan dijalankan di akhir request),
  `CommitFlush::flush`.
- `crates/karat-cli/src/main.rs`: `realtime.start_bridge(&state)` setelah `Realtime::new`.

Config: `redis_queue` wajib di `common_site_config.json` (ditulis `scripts/karat-env.sh`; config site pribadi lama
tambahkan manual `"redis_queue": "redis://127.0.0.1:6320"` tanpa `FORCE=1`). Tanpa key itu penerbit memakai bawaan
upstream `redis://127.0.0.1:11311` dan event hilang diam-diam (galat Redis ditelan seperti `emit_via_redis`).

## Cara uji

```sh
export PATH=$HOME/.cargo/bin:$PATH
cargo test -p karat-realtime --lib                      # 20 uji: resolusi, kanonik, koersi JS, D-4 handler
cargo test -p karat-realtime --test socketio            # pong, ack flow, namespace R10 (tanpa DB)
cargo test -p karat-http --lib after_commit             # dedup per batch, CommitFlush
cargo test -p karat-db --lib pubsub
# Uji DB (butuh Redis Karat 6320 dan config site pribadi ber-redis_queue):
KARAT_TEST_SITES=$PWD/var/sites-karat_m4s12 cargo test -p karat-realtime --test two_process --test socketio_db
KARAT_TEST_SITES=$PWD/var/sites-karat_m4s12 cargo test -p karat-http --test after_commit
# Uji hidup klien H4 terhadap Karat pribadi:
DIFFTEST_SIO_LIVE_URL=http://127.0.0.1:18312 DIFFTEST_SIO_LIVE_HOST=karat.localhost \
  cargo test -p karat-difftest --test sio_live
# Skenario (oracle hidup, tanpa pemulihan) dan E2E dua proses:
karat-difftest --karat-url http://127.0.0.1:18312 --karat-sites var/sites-karat_m4s12 --db-diff off \
  --only desk/realtime/ --only desk/limited/realtime_ --only write/harness/realtime_poll
(cd e2e && TARGET=karat KARAT_URL=http://karat.localhost:18312 KARAT_URL_B=http://karat.localhost:18412 \
  npx playwright test tests/desk-realtime-two.spec.ts tests/desk-realtime.spec.ts --project desk)
```

`two_process.rs` membuat dua site sementara `rt<hex>-a/b.localhost` (salinan `karat.localhost` dari
`KARAT_TEST_SITES`), dua `AppState` + `Realtime` di port ephemeral, dan menghapus site sesudahnya. "Prefix Redis
acak" (plan M4-D2) dipenuhi lewat nama site acak; kanal tetap `<db_name>|events` (M4-D10), jadi kedua site berbagi
DB uji dan isolasi per DB diuji dengan pesan sintetis ke DB lain.

Hasil di akhir tahap (worktree build di HEAD `0127c2a`):

- `make check`: fmt dan clippy `-D warnings` bersih; `cargo test --workspace --no-fail-fast` hanya gagal
  `karat-cli --test stub_registry` karena `STUB S-HTTP-02` di `crates/karat-desk/src/file_api.rs:278` (milik S10,
  `c25ef9f`) belum ada di kolom Lokasi `docs/stubs.md`. Bukan S12.
- `cargo deny check`: advisories, bans, licenses, sources ok.
- Skenario S12 oracle vs Karat: 11 file + `write/harness/realtime_poll` lulus, nol D-4, nol 5xx; self-check oracle
  lulus.
- Spec `desk-realtime-two` + `desk-realtime` lulus terhadap oracle dan dua proses Karat (18312/18412).
- Regresi M1–M3 tanpa pemulihan (`--db-diff off --milestone M3`): `read/`, `auth/`, `www/` 263/271 (2 gagal
  bergerbang: `read/meta/getdoctype_all_2` user_settings KT Attach yang ditulis run E2E di DB pribadi,
  `read/reportview/get_count_variants` jumlah dokumen agen lain di oracle hidup); `desk/` 40/48 (3 gagal bergerbang
  `desk/form_new`, `desk/list_view`, `desk/savedocs`: user_settings dan dokumen `e2e-difftest-*` sisa agen lain di
  oracle hidup, `db_check` butuh pemulihan). Semuanya keadaan data, bukan perilaku realtime.

## Skenario

Semua `isolation: shared`, milestone M4, dokumen hash berjudul `e2e-${uniq}-rt*` yang dihapus di skenario itu sendiri;
`match` menyaring event agen lain (M4-D14). **Daftar `isolation: reset` untuk jendela G2: tidak ada.**

| File | Langkah | Isi |
| --- | --- | --- |
| `desk/realtime/connect` | 7 | CONNECT Administrator, Website User, Guest; identitas dibaca ulang tiap subscribe (KT Public diterima, KT Simple ditolak untuk Website User) |
| `desk/realtime/doc_list_update` | 9 | KT Types/KT Simple: Admin, user_limited, user_perm (doc ditolak, list bocor U6), Guest nol |
| `desk/realtime/no_event` | 7 | update gagal, GET, discard → nol event |
| `desk/realtime/guest_public` | 6 | Guest KT Public diterima, KT Simple ditolak |
| `desk/realtime/if_owner_share` | 6 | KT Owned `if_owner`: `list_update` bocor, `doc_subscribe` ditolak, dokumen sendiri diterima |
| `desk/realtime/submit_cancel` | 4 | KT Sub Hash insert/submit/cancel/delete per transisi |
| `desk/realtime/kt_admin_only` | 4 | KT Restricted: user_limited ditolak dengan event nyata yang tidak sampai |
| `desk/realtime/http_methods` | 16 | `frappe.realtime.has_permission` (level DocType, dokumen, 404, 403, share, User Permission, Guest, ptype) dan `get_user_info` (tanpa secret, secret salah, Guest) |
| `desk/realtime/attachment_docinfo` | 4 | `upload_file` terlampir → `docinfo_update`; hapus File → `docinfo_update` |
| `desk/realtime/internal_inserts` | 3 | Version (track_changes) dan Comment Deleted (`insert_feed`) → `list_update`; Deleted Document nol |
| `desk/limited/realtime_list` | 6 | list view user_limited: `doctype_subscribe`, `list_update`, reload baris |
| `desk/limited/realtime_doc` | 7 | form user_limited: `doc_subscribe`/`doc_open` (tanpa `doc_viewers` diri sendiri), `doc_update`, `doc_close`, `has_permission` ditolak |

Tidak ditulis sebagai skenario (alasan, cakupan pengganti):

- `doc_viewers`: harness H4 membuka satu socket per langkah dan baru mengumpulkan event setelah semua emit
  `subscribe` + jeda 400 ms, sedangkan `doc_viewers` dipicu `doc_open` itu sendiri (sebelum pemicu HTTP). Diuji di
  `two_process.rs` (per proses, `doc_close`, putus) dan spec `desk-realtime-two` langkah C6.
- `after_logout`: butuh socket yang tetap terbuka melewati dua request (logout lalu publish). Diuji di
  `two_process.rs`.
- `delete_items_progress`: `karat-doc/src/delete.rs:delete_bulk` (milik S10/S9) belum menerbitkan `progress` dan
  `msgprint(realtime=True)` dan belum memanggil `ctx.flush_after_commit()` per item; tanpa itu urutan
  `progress`/`list_update` tidak bisa sama dengan oracle. Penerbit siap: `RealtimeMsg` + `PublishMode::Now`, dan
  `flush_after_commit` menerbitkan item Realtime batch itu segera.

Jumlah: 10 file `desk/realtime` + 2 `desk/limited` (plan: 12–14 termasuk ketiga yang di atas).

## Registri

- Stub dihapus (`a64686b`): S-RT-01, S-RT-02, S-DOC-09. Facet `clear_cache`/`clear_document_cache` S-DOC-09
  kini bukan stub: Karat tidak meng-cache dokumen, jadi tidak ada yang dibuang. Bila cache info User (B7, S17)
  ditambahkan, invalidasinya wajib ikut.
- DEV baru: DEV-33 (`doc_viewers` per proses), DEV-34 (Flow, `open_in_editor`).
- Tidak ada baris baru dan tidak ada DEV-38 (U6 ditiru).
- Rujukan teks basi ke stub yang sudah dihapus, di berkas milik tahap lain (untuk G2):
  - `crates/karat-http/src/bridge.rs` baris 11, 106, 471 (S-DOC-09, S-RT-01; `DiscardSink` kini hanya bawaan
    uji/tanpa registrasi);
  - `crates/karat-core/src/realtime.rs:4`, `crates/karat-core/src/after_commit.rs:10, 79`;
  - `crates/karat-doc/src/lifecycle.rs:519`, `crates/karat-doc/src/delete.rs:437, 533, 582`;
  - `docs/m4/interfaces.md:97`, `docs/upstream-map.md:38`, `scenarios/write/harness/realtime_poll.yaml:10`.
- `docs/deps.md`: `serde` dan `serde_json` kini dependency normal karat-realtime (bukan dev); `karat-perm` path
  dependency baru. Mohon ORCH memperbarui anotasi.
- Kandidat DEV (S12 tidak punya nomor): `frappe.realtime.get_user_info` tanpa header `X-Frappe-Socket-Secret`
  menjawab `{}` tanpa menyentuh Redis; upstream memanggil `get_socketio_secret()` lebih dulu (membuat kunci
  `socketio_auth_secret` di `redis_queue`). Respons HTTP identik; beda hanya keadaan Redis. Kunci dibuat dengan
  `SET` lalu `GET` ulang (fasad cache Karat tanpa `SET NX`): dua proses yang balapan tetap membaca nilai terakhir
  yang sama.

## Upstream map

| Upstream | Karat |
| --- | --- |
| `frappe/realtime/__init__.py:publish_realtime`, `publish_progress`, `flush_realtime_log`, `emit_via_redis` | `karat-realtime/src/publish.rs` (`resolve`, `RedisSink`), `karat-http/src/after_commit.rs:dedup_realtime` |
| `frappe/realtime/__init__.py:has_permission`, `get_user_info`, `get_socketio_secret` | `karat-realtime/src/methods.rs` |
| `realtime/index.js` (bridge `subscriber.psubscribe("*events")`, namespace dinamis), `realtime/utils.js` | `karat-realtime/src/events.rs`, `server.rs:cleanup_namespace` |
| `realtime/handlers.js:frappe_handlers`, `can_subscribe_doc`/`can_subscribe_doctype`, `notify_subscribed_doc_users` | `karat-realtime/src/handlers.rs:install` |
| `realtime/handlers.js` (flow), `realtime/flow_handlers.js`, `realtime/index.js` (`open_in_editor`) | `handlers.rs` (`flow:subscribe` ack false, fallback), DEV-34 |
| `frappe/database/database.py:Database.commit` → `run_after_commit` | `karat-http/src/after_commit.rs:CommitFlush::flush` |

## Jumlah baris produksi

Perkiraan plan S12: 1.600–1.950 baris Rust produksi. Realisasi (tanpa blok `#[cfg(test)]`, termasuk komentar):
`publish.rs` 320, `handlers.rs` 446, `events.rs` 145, `methods.rs` 119, `karat-db/src/cache/pubsub.rs` 155, tambahan
`server.rs` +67, `lib.rs` +22, `after_commit.rs` +93, `main.rs` +2, `lifecycle.rs` +3: **±1.370 baris**, di bawah
perkiraan (resolusi room dan koersi JS lebih ringkas dari dugaan; adapter lintas proses tidak dibuat, DEV-33). Uji:
`two_process.rs`, `socketio.rs` (tambahan), dan blok uji unit ±1.200 baris.

## Lingkungan

- Build dilakukan di worktree terpisah `/home/erpnext/.cache/karat-s12-wt` (`CARGO_TARGET_DIR`
  `/home/erpnext/.cache/karat-s12-target`) karena working tree utama memuat perubahan tahap lain yang belum
  terkompilasi. Keduanya dihapus di akhir tahap.
- Kunci `socketio_auth_secret` (tanpa prefix DB, sama dengan upstream) dapat tertinggal di Redis Karat 6320 setelah
  `desk/realtime/http_methods`; `flush_karat_redis <db>` tidak menghapusnya. Isinya acak dan dibagi semua instans
  Karat di server ini, seperti satu bench Frappe.
