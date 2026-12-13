# Serah terima M5 tahap S4 (gelombang 1): fixture v5

S4 mengerjakan fixture v5 (U1, F1-F12): modul `Karat Fixtures V5`, seed `kt5-*`, patch
`karat_fixtures.patches.seed_v5`, `fixtures/verify-v5.sql`, uji kering independen di image kandidat, dan prosedur
jendela G1. Acuan: [plan.md](plan.md) bagian 3.2 S4, U1, M5-D5 (a, c, h, k), M5-D6 (port 19304, Redis uji kering
19804, DB `karat_m5s04`/`karat_m5s04_fx`), M5-D21, dan [acceptance.md](acceptance.md) 5.3. **Snapshot v5 dan rekaman
boot belum ada di repo**: semuanya dibuat agen gerbang G1 dengan prosedur di bagian 4. Sampai saat itu
`fixtures/snapshot.sql.gz` tetap v4 dan oracle hidup tetap image v4. Fixture v5 tidak menambah berkas di disk, jadi
`fixtures/files.tar` dan `fixtures/files-v4.sha256` tetap (tidak ada `files-v5.sha256`).

## Progres

| Butir | Status | Commit |
| --- | --- | --- |
| Kerangka handoff | selesai | `a1580c2` |
| Pilihan rincian F1-F12 dicocokkan ke catatan pemilik (bagian 1) | selesai | `b447963` |
| Modul `Karat Fixtures V5` (7 DocType), `seed.py:seed_v5`, patch `seed_v5`, `setup.after_install` | selesai | `99527f7` |
| `fixtures/verify-v5.sql` (92 cek v1-v4 + 40 cek v5) | selesai | `cf8ab3f` |
| `docs/difftest.md` bagian "Data fixture (snapshot v5)" (draf) | selesai | `79cf9cc` |
| Uji kering run 1 (eksplorasi), run 2 (sumber harapan), run 3 (independen) | selesai, run 2 dan 3 `JUMLAH BEDA 0` | `b447963` (bagian 5) |
| Skenario `read/fixture/v5_users.yaml` | selesai: `--check` lulus, self-check `--repeat 2` lulus terhadap instans v5 uji kering; logout ber-CSRF | `b447963`, (commit ini) |
| Prosedur jendela G1, jalan kembali, ulang uji kering (bagian 4) | selesai | `b447963` |
| Pembersihan | lihat bagian "Lingkungan" | (commit ini) |

## 1. Pilihan rincian F1-F12

Semua DocType v5 di modul `Karat Fixtures V5`, `autoname` hash, controller `pass`, JSON `creation` 2026-12-14 12:00.
Timestamp seed 2 Des 2026 (`ts5(kelompok, n)`: jam = kelompok), unik per dokumen induk, sebelum batas runtime
2026-12-09 yang dipakai cek v2-v4.

| # | Catatan pemilik | Pilihan S4 | Alasan |
| --- | --- | --- | --- |
| F1 | customize.md 5.4 butir 1; acceptance.md 5.1 acceptance 1 | `KT Customize` (Data `title`/`code`, Int `qty`, Currency `rate` precision 3, Select `status` Open/Closed, Link `simple` KT Simple, Check `flag`, Date, Small Text `description`, Text Editor `notes`, Table `rows`) + child `KT Customize Row` (`item`, `qty`). `track_changes` 1. DocPerm System Manager penuh, KT User read/write/create/report. Seed `kt5-cust-1..3`: `code` `KT5-DUP` ganda di `-1`/`-2`, `description` 175 karakter di `-1` | Acceptance 1 menyunting DocType ini (bukan KT Simple); unique dan "Data Too Long" butuh data yang sudah ada; `user_limited` di proses B harus bisa membuka dan menyimpan (acceptance.md 5.1 butir c) |
| F1 (tidak diambil) | customize.md 5.4 butir 2, 3, 5 | Tanpa DocType `custom = 1`, tanpa DocType `allow_auto_repeat`, tanpa role read-only Customize Form | Tidak ada di daftar U1 F1-F12; DocType `allow_auto_repeat` membuat `fetch_to_customize` menjalankan DDL, berbahaya di oracle hidup. Skenario `isolation: reset` bisa membuat keduanya sendiri |
| F2 | customize.md 3.1, acceptance.md 5.3.1 | `KT Customized` + `KT Customized Row`. Property Setter dulu (label `title`, hidden `description`, reqd `category`, options `status`, default `status`, DocType `search_fields`/`sort_field`/`sort_order`/`title_field`), lalu Custom Field (`custom_note` Data `in_list_view`, `custom_score` Int `search_index`, `custom_grade` Select, `KT Customized Row-custom_row_note`), lalu `field_order` (JSON `json.dumps` seperti Customize Form). Semua `is_system_generated` 0, `property_type` sama dengan `customize_form.py:doctype_properties/docfield_properties` | Urutan ini membuat `frappe.db.updatedb` (dipanggil `CustomField.on_update`) menyinkronkan tabel terhadap meta gabungan: kolom `status` ber-default `'Active'`, index `custom_score_index`. Schema sync Karat atas DocType ini (S12) seharusnya tanpa perubahan |
| F3 | users.md 5.4 butir 1 | `user_sysmgr@example.com` (System Manager + KT User), API key `ktsysmgrkey0001:ktsysmgrsec0001` (pola v2 `seed_users`) | Kunci uji fixture, sama terbukanya dengan kunci v2 di `CLAUDE.md` |
| F4 | users.md 5.4 butir 2 | Role `KT Manager` (`desk_access` 1), `KT Custom Role` (`desk_access` 1, `is_custom` 1); tanpa user dan DocPerm | Sesuai catatan |
| F5 | users.md 5.4 butir 3 | `KT Perm Target` (`title`, Link `simple` KT Simple, `secret` permlevel 1), DocPerm hanya System Manager (permlevel 0 penuh, permlevel 1 read/write), `track_changes` 0; seed `kt5-permtarget-1..2` | Uji `effect_immediate` butuh baris untuk `get_list`; `track_changes` 0 sekaligus memenuhi F10 bagian kedua |
| F6 | auth.md 5.4 butir 1 | `user_lockout@example.com` (KT User, tanpa API key), dengan Notification Settings | Hanya skenario `isolation: reset` dan jendela (M5-D5 c) |
| F7 | auth.md 5.4 butir 2 | KT Types `kt5-badtoken`: kolom `password` `*****`, `__Auth` = token Fernet tetap (`BADTOKEN` di `seed.py`) dari key `b"karat-fixture-v5-other-fernetkey"`, waktu 1764633600, IV nol | Token tetap supaya sidik sama antar-migrate; `get_password` memberi 417 "Failed to decrypt key ... Encryption key is invalid!" (diperiksa uji kering) |
| F8 | timeline.md 5.4 butir 1-2 | DocType baru `KT Timeline` (bukan KT Simple seperti catatan timeline). `kt5-timeline-1` (Administrator) dan `kt5-timeline-2` (`user_limited`), isi di bagian "Data fixture (snapshot v5)" `docs/difftest.md` | DocShare `everyone` di KT Simple menambah dokumen ke daftar dan opsi Link `user_perm` (`db_query.py:build_match_conditions`, cabang `_fetch_shared_documents` untuk DocType ber-User Permission), sehingga mengubah harapan E2E `desk-user-perm.spec.ts` (opsi Link tepat `["kt-m2-002", "kt-simple-seed-1"]`) |
| F8 (jalur) | timeline.md 5.4 | Comment dan Like disisipkan langsung dengan nama tetap (`kt5-cmt-*`; Like = Comment `Like` "Liked" + `_liked_by`, bentuk `desk/like.py:_toggle_like`/`add_comment`); ToDo lewat controller (`todo.py:ToDo.validate/on_update`, menulis Comment Assigned/Assignment Completed dan `_assign`; status Closed/Cancelled lewat `save(ignore_version=True)`); DocShare lewat `share.py:add_docshare`; Version disisipkan dengan `version.py:Version.update_version_info` atas salinan dokumen; Communication lewat insert langsung (tanpa `email.py:make`, tanpa kirim email) | Tanpa Notification Log (`_toggle_like` dan `assign_to.add` mengantre notifikasi), dan isi sama di jalur patch dan install (`document.py:save_version` menulis Version hanya saat patch) |
| F8 (lampiran) | timeline.md 5.4 butir 2 | File `kt5-file-comm-1` = URL remote `https://example.com/files/kt5-surat.txt` (bukan PDF) terlampir ke `kt5-comm-1` | Tanpa berkas di disk: `files.tar`/`files-v4.sha256` tetap, `scripts/snapshot.sh` dan `FILES_SHA` bawaan `scripts/harness.sh` (S2) tidak perlu diubah (plan: `files-v5.sha256` hanya "bila lampiran F8 menambah berkas") |
| F9 | timeline.md 5.4 butir 3-4 | `user_follow@example.com` (`document_follow_notify` 1, `document_follow_frequency` Daily, lima `follow_*_documents` 1) dan user baru `user_nonotif@example.com` (Notification Settings `enabled` 0). Ditambah Document Follow `kt5-follow-1` (`user_follow` atas `kt5-timeline-1`) | `user_nosettings` tetap untuk cabang "tanpa settings"; Document Follow memberi data baca `is_document_followed` tanpa menulis |
| F10 | timeline.md 5.4 butir 5 | Field `assigned_to` (Link User) di `KT Timeline`, berisi `user_limited` (pemegang ToDo Open, seperti `assign_to.py:add`); DocType tanpa `track_changes`: `KT Perm Target` (juga `KT Queued Submit`) | Satu DocType timeline cukup |
| F11 | users.md 5.4 butir 4-5, timeline.md 5.4 butir 6 | Role Profile `KT Profile` (KT User), User Group `kt5-group` (`user_limited`, `user_follow`), baris Session Default `kt5-session-default-1` (`KT Simple`) disisipkan langsung ke `tabSession Default` (Single tanpa controller) | Tidak diambil: DefaultValue Administrator `kt_simple` (users.md 5.4 butir 4). Default user Administrator akan menimpa default global v3 `kt_simple` = `kt-simple-seed-2` untuk dokumen baru Administrator di skenario lama; bug J2 bisa direproduksi skenario `reset` dengan `set_session_default_values` lebih dulu |
| F12 | jobs.md 5.4 | `KT Queued Submit` (submittable, `queue_in_background` 1; KT User semua hak termasuk submit/cancel/amend), draf `kt5-queued-1` | S-DOC-18 dihapus S20 (plan bagian 4.1) |
| Umum | acceptance.md 5.3.1 larangan | Tanpa `scheduler_events`, Email Account, Tag baru, seri, DNR, autoincrement; nilai System Settings tetap (hanya `modified` di `tabSingles` yang selalu ditulis ulang `bench migrate`, seperti v4); setiap user baru ber-Notification Settings | `counter-doctypes.txt` tetap 19 DocType (diperiksa terhadap DB uji kering run 3) |

## 2. Antarmuka nyata

### 2.1 Fixture (`oracle/apps/karat_fixtures/karat_fixtures/`)

- `seed.py:seed_v5()` memanggil berurutan: `seed_v5_roles`, `seed_v5_users`, `seed_v5_groups`, `seed_v5_customize`,
  `seed_v5_customized`, `seed_v5_docs`, `seed_v5_badtoken`, `seed_v5_timeline`, `seed_v5_communications`,
  `fix_v5_side_rows`, `fix_v5_children`, commit, lalu `frappe.clear_cache()`. Idempoten terhadap DB v4 dan dijalankan
  sekali oleh patch. Konstanta: `V5_USERS`, `V5_API_KEYS`, `BADTOKEN`, `V5_PROPERTY_SETTERS`, `V5_CUSTOM_FIELDS`,
  `V5_FIELD_ORDER`, `V5_SIDE_ROWS`, `V5_CHILD_PARENTS`, fungsi `ts5`.
- `patches/seed_v5.py:execute` (`patches.txt`, `post_model_sync`, sesudah `seed_v4`) dan `setup.py:after_install`
  (site baru, sesudah `seed_v4`). Jalur `after_install` tidak diuji S4 (G1 memakai `bench migrate`; `karat new-site`
  baru M6).
- `modules.txt` menambah `Karat Fixtures V5`; DocType di `karat_fixtures_v5/doctype/{kt_customize,kt_customize_row,
  kt_customized,kt_customized_row,kt_perm_target,kt_timeline,kt_queued_submit}`.

### 2.2 `fixtures/verify-v5.sql`

```sh
bash -c 'source scripts/harness.sh; _mariadb_root -N -B "$(oracle_db_name)" <fixtures/verify-v5.sql' \
  | awk -F'\t' '$4 != "ok"'      # kosong bila lulus (baris terakhir JUMLAH BEDA<TAB>0<TAB>0<TAB>ok)
mariadb -h127.0.0.1 -P3320 -uroot -pkarat-oracle -N -B <db Karat v5> <fixtures/verify-v5.sql | tail -1
```

Cek v5 memakai `information_schema` dengan `DATABASE()`, jadi DB harus dipilih lewat argumen klien (seperti di atas).
Terhadap DB v4 skrip ini **gagal dengan galat SQL** (tabel v5 belum ada); itu wajar sampai G1. Sejak commit
`cf8ab3f`, `scripts/ci.sh` (`finalize_oracle`, `sort -V`) memilih `verify-v5.sql`: `ci.sh full`/`oracle-final`
terhadap snapshot v4 akan gagal di langkah verify sampai snapshot v5 masuk (hanya agen gerbang yang menjalankannya).

## 3. Cara uji

Uji kering S4 (tanpa oracle hidup; skrip sekali pakai di scratch tahap, langkahnya di bagian 4.4):

```sh
# di root repo, slot OE dipegang: tok="$(scripts/res-lock.sh hold oe --label S4-dryrun)"
REBUILD=1 <scratch>/dryrun.sh 2       # image kandidat, DB karat_m5s04_fx dari snapshot v4, migrate, worker, verify, snapshot
<scratch>/logintest.sh <scratch>/run2 # login pertama user v5 vs user_limited, token, get_password kt5-badtoken
target/debug/karat-difftest counter-doctypes --db mysql://root:karat-oracle@127.0.0.1:3320/karat_m5s04_fx --check
target/debug/karat-difftest --check   # skenario read/fixture/v5_users valid
```

## 4. Prosedur jendela G1 (agen gerbang)

Target 45-60 menit ditambah `ci.sh full`. **Batal bila lewat 2 jam** sejak langkah 1, atau bila `verify-v5` ≠ 0 tidak
bisa diperbaiki tanpa mengubah fixture; jalan kembali di 4.3. Port G1 19510, DB `karat_m5g1` (plan bagian 3.3).
Scheduler oracle tetap mati sepanjang jendela. Fungsi harness yang diubah S2 di gelombang 1 (pagar `restore_oracle`,
O1 `reset-db`, penanda `.dirty`, `ensure_pristine_db`/`pristine-v*.sums`) dipakai menurut `docs/m5/handoff-s02.md`;
langkah di bawah menyebut fungsinya, bukan signature barunya.

Setiap panggilan shell agen adalah shell baru. Simpan token jendela di berkas, lalu awali setiap perintah dengan:

```sh
cd /home/erpnext/karat && export PATH=$HOME/.cargo/bin:$PATH
G1=<scratch>/g1 && mkdir -p "$G1"
source scripts/harness.sh            # mengekspor ORACLE_IMAGE=karat-oracle:v16.63.1 untuk docker compose
[ -f "$G1/window.env" ] && . "$G1/window.env"
DC=(docker compose -f oracle/compose.yaml -p karat-oracle)
```

### 4.1 Langkah

0. **Prasyarat**: semua agen gelombang 1 selesai, `git status --short` bersih, `git log` memuat `99527f7`, `cf8ab3f`,
   `79cf9cc`; tidak ada penanda `$ORACLE_LOCK.dirty` (bila ada: mulai dari pemulihan, M5-D5 k); `df -h /` ≥ 8 GB;
   `oracle/local.env` memuat `ORACLE_BUILD_DIR` di `/mnt`; `docker image inspect karat-oracle-base:v16.63.1` ada
   (base tidak dibangun ulang); `scripts/res-lock.sh mem` lulus. Catat jam mulai (`date -u`) dan jam DB
   (`_mariadb_root -N -e 'SELECT NOW(6)'`, dipakai cek Error Log).
1. **Buka jendela**: `oracle_window_begin G1-fixture-v5 | grep '^export ' >"$G1/window.env"`, lalu periksa label di
   berkas jendela. Bila kunci bersama agen lain masih dipegang, perintah menunggu paling lama 10 menit lalu gagal.
2. **Simpan v4**:
   - `docker tag karat-oracle:v16.63.1 karat-oracle:v16.63.1-v4`; catat
     `docker image inspect -f '{{.Id}} {{index .Config.Labels "karat.fixture-hash"}}' karat-oracle:v16.63.1-v4`
     (label v4 `32b8cad38f699454`).
   - `cp fixtures/snapshot.sql.gz "$G1/snapshot-v4.sql.gz"` (salinan v4 juga ada di `git show HEAD:…`).
3. **Pemulihan awal (v4)**: antrean kosong lebih dulu
   (`"${DC[@]}" exec -T backend bench --site oracle.localhost show-pending-jobs`), lalu `restore_oracle` (keluaran
   memuat 6 berkas dari `fixtures/files.tar`). Garis dasar:
   `_mariadb_root -N -B "$(oracle_db_name)" <fixtures/verify-v4.sql | tail -1` = `JUMLAH BEDA	0	0	ok`.
4. **Rebuild lapis fixture**: `DOCKER_BUILDKIT=0 oracle/build.sh` (1-2 menit; hanya lapis fixture, label
   `karat.fixture-hash` baru menimpa tag `karat-oracle:v16.63.1`; di akhir `build.sh` menjalankan
   `docker builder prune -af`).
5. **Nyalakan ulang dengan image baru**: `make oracle-up`. Compose membuat ulang backend, queue, scheduler, websocket,
   dan frontend; DB, Redis, dan volume sites tetap; `.karat-ready` sudah ada jadi tanpa `new-site`. Periksa
   `"${DC[@]}" ps` dan `curl -s -H 'Host: oracle.localhost' 127.0.0.1:8020/api/method/ping`.
6. **Migrate**: `"${DC[@]}" exec -T backend bench --site oracle.localhost migrate 2>&1 | tee "$G1/migrate.log"`. Uji
   kering: 13-14 detik, baris `Executing karat_fixtures.patches.seed_v5`, tanpa traceback. Sesudahnya
   `bench --site oracle.localhost scheduler status` tetap *disabled*.
7. **Tunggu antrean kosong** (worker container `queue`): ulangi `show-pending-jobs` sampai kosong. Uji kering mencatat
   6 job: 4 `frappe.core.doctype.user.user.create_contact` (empat user v5, antrean default),
   `frappe.model.document.execute_action` Role Profile `KT Profile` `update_all_users` (antrean long, tanpa user), dan
   `build_index_for_all_routes`. Lalu Error Log baru:
   ``_mariadb_root -N "$(oracle_db_name)" -e "SELECT COUNT(*) FROM `tabError Log` WHERE creation >= '<jam DB mulai>'"`` = 0.
8. **Verifikasi**: `_mariadb_root -N -B "$(oracle_db_name)" <fixtures/verify-v5.sql | tee "$G1/verify-v5.tsv"`; baris
   terakhir harus `JUMLAH BEDA	0	0	ok` (132 cek). Bila ada BEDA, lihat 4.2. Sampai snapshot selesai: **jangan**
   membuka Desk di browser, **jangan** login sebagai siapa pun (termasuk user v5 dan `user_nosettings`), **jangan**
   membuka workspace ber-chart.
9. **Snapshot v5**: `FORCE=1 scripts/snapshot.sh`. Keluaran yang diharapkan: `fixtures/snapshot.sql.gz` (±352K),
   `fixtures/files.tar` 6 berkas dengan sha256 **sama dengan v4**
   `c972d3312c392185b7abf2b9eab05056b924954c36a7f656ae60cb11fc4ff6ef` (uji kering run 1-3 identik byte), dan
   `fixtures/files-v4.sha256` tidak berubah (`git diff --stat fixtures/` hanya `snapshot.sql.gz`). Lalu
   `verify_files oracle` harus OK. Uji pemulihan sekali: `restore_oracle`, verify-v5 = 0, `verify_files oracle` OK.
10. **Login pertama user v5 (M5-D5 h)**, sesudah snapshot (menulis sesi; dipulihkan di langkah akhir): untuk
    `user_limited` (pembanding), `user_sysmgr`, `user_follow`, `user_nonotif` lewat `http://oracle.localhost:8020`:
    login JSON, `frappe.auth.get_logged_user`, `GET /desk`, logout dengan `X-Frappe-CSRF-Token` dari HTML `/desk`.
    Ambil `CHECKSUM TABLE` semua tabel DB oracle sebelum dan sesudah setiap user (pola `logintest.sh`, bagian 4.4).
    Harapan dari uji kering run 2 dan 3: setiap user hanya mengubah `tabActivity Log` dan `tabUser` (sesi dibuat lalu
    dihapus logout), sama persis dengan `user_limited`; Notification Settings keempat user tetap
    (`creation` = `modified` = timestamp seed). Bila ada tabel lain (mis. Notification Settings, Dashboard Settings),
    `user_sysmgr`/`user_follow` **tidak** boleh dipakai di oracle hidup (catat sebagai temuan G1). `user_lockout`
    diperiksa sama di uji kering, tetapi di oracle hidup tetap hanya untuk `reset`/jendela (M5-D5 c). Lalu jalankan
    `read/fixture/v5_users` (self-check terhadap oracle dan oracle vs Karat G1, informatif: skenario M5).
11. **DB dan site Karat G1**: `FORCE=1 KARAT_DB=karat_m5g1 KARAT_SITES_DIR=var/sites-karat_m5g1 scripts/karat-env.sh`
    (`var/apps` tersalin ulang otomatis karena label fixture berubah; keluaran memuat 6 berkas), lalu
    `mariadb -h127.0.0.1 -P3320 -uroot -pkarat-oracle -N -B karat_m5g1 <fixtures/verify-v5.sql | tail -1` = 0.
12. **Rekam ulang boot dan korpus Desk** (baca, tetapi login): `scripts/record-boot.sh`
    (`crates/karat-desk/data/boot-administrator.json`), `scripts/record-page-desktop.sh`, `scripts/record-nav-corpus.sh`;
    lalu `cargo build -p karat-cli`, `cargo test -p karat-desk --lib misc::desk_page`, dan
    `KARAT_TEST_SITES=$PWD/var/sites-karat_m5g1 cargo test -p karat-desk --test nav_db`. Boot Administrator berubah
    (modul `Karat Fixtures V5`, DocType baru, Session Default).
13. **Matrix dan `gen`**: tambah 7 DocType ke `doctypes:` di `crates/karat-difftest/matrix/read-meta.yaml` (urut code
    point, `LC_ALL=C sort`): `KT Customize`, `KT Customize Row`, `KT Customized`, `KT Customized Row`, `KT Perm Target`,
    `KT Queued Submit`, `KT Timeline`; ubah komentar "snapshot v4" menjadi "v5". Cek: `SELECT COUNT(*) FROM tabDocType`
    di `karat_m5g1` = 383 (v4: 376). `groups.links` tetap (`SELECT COUNT(DISTINCT parent) FROM tabDocType Link` = 17
    seperti v4); DocType baru tanpa template HTML. Lalu `cargo run -q -p karat-difftest -- gen`, `gen --check`, dan
    `scripts/difftest.sh --self-check --only read/meta/ --repeat 2`. `getdoctype` `KT Customized` memuat Custom Field
    dan Property Setter (jalur loader meta gabungan Karat sejak M2).
14. **Daftar tolak counter**: `cargo run -q -p karat-difftest -- counter-doctypes --db
    mysql://root:karat-oracle@127.0.0.1:3320/karat_m5g1 --check` harus lulus tanpa perubahan (19 DocType; diperiksa
    terhadap DB uji kering run 3).
15. **Penjaga seed dan pristine**: `cargo run -q -p karat-difftest -- seed-docs --db
    mysql://root:karat-oracle@127.0.0.1:3320/karat_m5g1` (bertambah dokumen `kt5-*`, Custom Field, Property Setter,
    Role, User, dan baris child v5 yang namanya hash; pratinjau uji kering 371 dokumen dari 39 tabel), lalu
    `seed-docs --check`. Manifest pristine (`pristine-v5.sums` atau nama yang dipakai S2) dibangkitkan dengan alat S2
    menurut `docs/m5/handoff-s02.md`.
16. **Data E2E**: `(cd e2e && npm run gen-data)` dengan `KARAT_ORACLE_WINDOW` terekspor, lalu periksa diff
    `e2e/tests/data/**`: `limited-can-read.json` diharapkan bertambah `KT Customize`, `KT Customized`, `KT Queued Submit`,
    `KT Timeline` (bukan `KT Perm Target`, hanya System Manager).
17. **Website**: `DIFFTEST_DB=karat_m5g1 DIFFTEST_SITES_DIR=var/sites-karat_m5g1 DIFFTEST_PORT=19510 scripts/difftest.sh
    --only www/` (pemulihan bawaan `all`, sah di jendela).
18. **CI**: `scripts/ci.sh full` (gerbang bawaan M4). `ci.sh` memakai jendela yang terbuka (token di env); tahap
    `oracle` menjalankan `make oracle-up` tanpa build ulang (label cocok); `finalize_oracle` memilih `verify-v5.sql`
    (`sort -V`) dan `files-v4.sha256`. Risiko yang perlu diamati (data v5 baru tersentuh oleh suite M4): docinfo
    dokumen `KT Timeline` (S-DOC-10 D-4: guard "tanpa Comment tipe Comment dan Communication" tidak berlaku lagi),
    form `KT Queued Submit` (S-DOC-18), dan `get_session_default_values` kini memuat satu baris (S-MISC-01; label `en`
    nyata). Spec M4 yang menyapu semua DocType terbaca KT User atau membuka dokumen sembarang perlu diperiksa di log
    D-4 (`Karat M1:`).
19. **Langkah akhir M5-D5 (a)**: `scripts/ci.sh oracle-final` bila oracle dipakai lagi sesudah `ci.sh` (pemulihan,
    berkas, verify-v5 = 0, counter = DB pristine dari snapshot yang sama, `verify_files oracle`, penanda `.dirty`
    dihapus).
20. **Dokumen**: `docs/difftest.md` bagian "Data fixture (snapshot v5)": ganti kalimat "Draf (tahap S4 M5)" dan "tetap v4
    ... sampai jendela G1" dengan status snapshot v5 (tanggal, label `karat.fixture-hash`); baris fixture di `CLAUDE.md`:
    DocType v5, user v5 beserta aturan pakai (`user_lockout` hanya `reset`/jendela; `user_sysmgr`/`user_follow`/
    `user_nonotif` di oracle hidup hanya bila langkah 10 lulus), API key `user_sysmgr`, `verify-v5.sql` (132 cek).
21. **Tutup jendela** sesudah langkah 19 lulus: `oracle_window_end`, lalu `rm "$G1/window.env"`.
22. **Commit** satu commit `scripts/commit-own.sh -s G1`: `fixtures/snapshot.sql.gz` (dan `files.tar`/`files-v4.sha256`
    hanya bila berubah, yang tidak diharapkan), manifest pristine, `crates/karat-desk/data/boot-administrator.json`,
    `crates/karat-desk/tests/data/**`, `crates/karat-difftest/matrix/read-meta.yaml`, `scenarios/read/meta/**`,
    `crates/karat-difftest/data/seed-docs.txt`, `e2e/tests/data/**`, `docs/difftest.md`, `CLAUDE.md`. Umumkan:
    `FORCE=1 KARAT_DB=<db> KARAT_SITES_DIR=var/sites-<db> scripts/karat-env.sh` (DB dan berkas site v5).
23. **Bersih-bersih**: `docker rmi karat-oracle:v16.63.1-v4` sesudah review G1 tidak lagi butuh jalan kembali; DB
    `karat_m5g1` sesuai kebijakan gerbang.

### 4.2 Bila verify-v5 berbeda

| Baris BEDA | Sebab yang mungkin | Tindakan |
| --- | --- | --- |
| `v5 Contact user baru` | Job `create_contact` belum selesai | Tunggu `show-pending-jobs` kosong, ulangi langkah 8 |
| Cek `v1 …` sampai `v4 …` | Data lama tersentuh; tidak terjadi di tiga uji kering, jadi kemungkinan besar oracle tidak dipulihkan di langkah 3 | Batal (4.3), atau ulangi dari langkah 3 bila masih < 2 jam |
| Sidik/literal v5 (meta, Custom Field, kolom/index, Comment, Communication, Version) | Perbedaan lingkungan oracle hidup dari container uji kering | Bandingkan isi tabel dengan ekspresi cek di `fixtures/verify-v5.sql` (nilai literal sebagian besar langsung terbaca). Harapan tidak boleh diubah agar cocok tanpa alasan; perbedaan runtime yang sah dicatat sebagai temuan G1 dan diputuskan bersama ORCH |
| `v5 sequence` | Sequence baru dari app lain | Tidak terjadi di uji kering (`flow_knowledge_chunk_id_seq`, `kt_autoinc_id_seq`, `web_form_list_column_id_seq` sama dengan v4); periksa migrate |
| `/desk` 500 sesudah migrate | Cache Redis lama (seed sudah memanggil `frappe.clear_cache`) | `"${DC[@]}" exec -T backend bench --site oracle.localhost clear-cache` |
| `restore_oracle` berhenti dengan ERROR 1205 | MDL dari koneksi aktif | `SHOW PROCESSLIST`; di jendela `"${DC[@]}" restart backend queue`, lalu ulangi |

### 4.3 Jalan kembali ke v4

Lakukan bila batal sebelum commit G1. **Jangan** memakai `make oracle-up`/`oracle/up.sh`: `build.sh` menghitung hash
tree (v5) dan akan membangun ulang lapis v5.

1. `docker tag karat-oracle:v16.63.1-v4 karat-oracle:v16.63.1`, lalu
   `ORACLE_IMAGE=karat-oracle:v16.63.1 "${DC[@]}" up -d`; periksa id image di `"${DC[@]}" ps`.
2. Bila langkah 9 sudah jalan: `git show HEAD:fixtures/snapshot.sql.gz >fixtures/snapshot.sql.gz` (atau
   `cp "$G1/snapshot-v4.sql.gz" fixtures/snapshot.sql.gz`); `files.tar`/`files-v4.sha256` tidak berubah oleh v5.
3. `restore_oracle` (6 berkas). Snapshot v4 cocok dengan image v4, jadi **tanpa** migrate (Patch Log v4 tidak memuat
   `seed_v5`).
4. Verifikasi manual, karena `ci.sh` akan memilih `verify-v5.sql`: `verify-v4.sql` = 0; counter oracle sama dengan DB
   pristine dari snapshot v4 (`karat-difftest counters --out`/`--compare`); `verify_files oracle`.
5. Kembalikan berkas lain yang sudah diubah G1 ke HEAD, hanya path G1 dari daftar langkah 22 (`git diff --stat` dulu).
6. Hapus penanda `.dirty` lewat langkah akhir yang disediakan S2, lalu `oracle_window_end`. Image v5 yang tidak
   bertag dihapus dengan `docker rmi <id>`.
7. Laporkan ke ORCH. Dalam keadaan ini tree berisi fixture v5 dan `verify-v5.sql`, sedangkan oracle v4: `ci.sh full`
   dan `make oracle-up` **tidak boleh** dijalankan sampai jendela diulang. Perbaikan fixture dikerjakan pemilik
   `oracle/apps/karat_fixtures` (S4 atau `G1-fix`) dengan uji kering ulang (4.4).

### 4.4 Mengulang uji kering (bila fixture diubah)

Pola S4 (tanpa menyentuh oracle hidup; server MariaDB 3320 dipakai bersama). Port S4: HTTP 19304 (gunicorn uji
kering; OE tahap memakai 19704), Redis 19804; DB `karat_m5s04_fx`; slot `scripts/res-lock.sh hold oe`.

1. **Image kandidat** (tag oracle hidup tidak disentuh):
   `DOCKER_BUILDKIT=0 docker build -q --network host --build-arg BASE_IMAGE=karat-oracle-base:v16.63.1 --label
   karat.fixture-hash=s04-<hash tree> -t karat-oracle:v16.63.1-fx5rc -f oracle/Containerfile oracle`.
2. **DB salinan v4**: `DROP`/`CREATE DATABASE karat_m5s04_fx` (utf8mb4_unicode_ci), lalu
   `gunzip -c fixtures/snapshot.sql.gz | _mariadb_root karat_m5s04_fx`; `verify-v4.sql` = 0.
3. **Direktori sites sementara** `<run>/sites`: `apps.txt` (`frappe`, `karat_fixtures`), `common_site_config.json`
   (`db_host` 127.0.0.1, `db_port` 3320, ketiga `redis_*` ke Redis sementara), `oracle.localhost/site_config.json`
   (`db_name` `karat_m5s04_fx`, `db_user` root, `encryption_key` = `karat_fixtures.seed.ENCRYPTION_KEY`,
   `developer_mode` 0), berkas v4 dari `tar -xf fixtures/files.tar -C <run>/sites/oracle.localhost`, lalu
   `chmod -R a+rwX` (container berjalan sebagai uid frappe).
4. **Redis sementara**: `docker run -d --rm --name karat-m5-s04-<pid>-redis --network host -v <run>/ctl:/rt:ro redis:7.2
   sh -c "redis-server --bind 127.0.0.1 --port 19804 --save '' --appendonly no --daemonize yes && <tunggu /rt/alive>"`.
5. **Container sementara** `--rm`, `--network host`, `-v <run>/sites:/home/frappe/frappe-bench/sites`,
   `-v var/assets:/home/frappe/frappe-bench/sites/assets:ro`, `-v <run>/ctl:/rt`: `bench --site oracle.localhost
   migrate`, `show-pending-jobs`, `worker --burst`, `show-pending-jobs`, lalu `env/bin/gunicorn --chdir sites -b
   127.0.0.1:19304 -w 1 --threads 2 frappe.app:application` sampai `/rt/stop` ada atau `/rt/alive` hilang
   (`--chdir sites` wajib: `frappe.app` membaca site dari direktori kerja). Berhenti: `touch <run>/ctl/stop; rm
   <run>/ctl/alive` (tanpa `docker stop`).
6. **Verifikasi dan snapshot**: Error Log baru = 0, `verify-v5.sql` terhadap `karat_m5s04_fx` = 0, lalu
   `SNAPSHOT_DB=karat_m5s04_fx SNAPSHOT_SITE_DIR=<run>/sites/oracle.localhost SNAPSHOT_OUT=<run>/out scripts/snapshot.sh`
   (`files.tar` harus identik byte dengan `fixtures/files.tar`).
7. **Login pertama** (`logintest.sh`): `CHECKSUM TABLE` semua tabel sebelum dan sesudah login/get_logged_user/`/desk`/
   logout (CSRF dari HTML `/desk`) untuk `user_limited`, `user_sysmgr`, `user_follow`, `user_lockout`, `user_nonotif`;
   token `ktsysmgrkey0001:ktsysmgrsec0001`; `frappe.client.get_password` `KT Types`/`kt5-badtoken`/`password` = 417.
8. **Counter**: `karat-difftest counter-doctypes --db mysql://root:karat-oracle@127.0.0.1:3320/karat_m5s04_fx --check`.
9. **Bila harapan v5 harus diperbarui** (fixture sengaja diubah): ganti harapan cek yang terdampak dengan hasil run baru,
   lalu ulangi uji kering sekali lagi secara independen (DB, Redis, dan container baru) dan pastikan `JUMLAH BEDA 0`.
10. Bersihkan: image kandidat (`docker image rm karat-oracle:v16.63.1-fx5rc`), `DROP DATABASE karat_m5s04_fx`,
    direktori run.

## 5. Hasil uji kering (14 Desember 2026)

Image kandidat `karat-oracle:v16.63.1-fx5rc` dari `oracle/Containerfile` di atas base hidup (run 1 dari tree sebelum
dua perbaikan; run 2 dan 3 dari tree `99527f7`, label `s04-4abff87d15ca9ccc`). Setiap run: DB `karat_m5s04_fx` baru
dari snapshot v4 (`verify-v4.sql` = 0 sebelum migrate), Redis sementara baru 127.0.0.1:19804, container `--rm` baru.

| | Run 1 (eksplorasi) | Run 2 (sumber harapan v5) | Run 3 (independen) |
| --- | --- | --- | --- |
| `bench migrate` | rc 0, 13 detik | rc 0, 13 detik | rc 0, 14 detik |
| Job sesudah migrate | 6 (4 `create_contact`, Role Profile `update_all_users`, `build_index_for_all_routes`), antrean kosong sesudah `worker --burst` | sama | sama |
| Error Log baru | 0 | 0 | 0 |
| `verify-v4.sql` | 4 BEDA yang diharapkan (cek v2 seluruh tabel DocShare, `__Auth`, File, Comment Attachment/Shared menghitung baris v5); bagian v1-v4 `verify-v5.sql` 0 | bagian v1-v4 0 | bagian v1-v4 0 |
| `verify-v5.sql` | (belum ada; menemukan dua perbaikan: Version ToDo tertulis karena `Document._save` menimpa `flags.ignore_version`, dan `field_order` belum `json.dumps`) | `JUMLAH BEDA 0` (harapan v5 diambil dari run ini) | `JUMLAH BEDA 0` (132 cek) |
| Snapshot ke scratch | `files.tar` sha256 `c972d331…` = v4 | sama, `snapshot.sql.gz` 352K | sama |
| Login pertama (gunicorn 127.0.0.1:19304) | footprint `tabActivity Log`, `tabSessions`, `tabUser` untuk semua (logout 400 tanpa CSRF, skrip diperbaiki) | `tabActivity Log`, `tabUser` untuk `user_limited` dan keempat user v5; `/desk` 200; Notification Settings tetap | sama dengan run 2 |
| Token `user_sysmgr`, `get_password` `kt5-badtoken` | `user_sysmgr@example.com`; InvalidToken | sama | sama; status 417 |
| `counter-doctypes --check` | | | lulus, 19 DocType |

Pemeriksaan tambahan:

- Bagian v1-v4 `verify-v5.sql` (empat cek v2 dengan pengecualian v5) lulus di DB oracle hidup (baca saja, di bawah
  `oracle_lock_shared`) dan di salinan snapshot v4 (`karat_m5s04`); `verify-v4.sql` di oracle hidup tetap 0.
- Tabel yang berubah dari snapshot v4 ke DB run 1 (`CHECKSUM TABLE`): tabel v5 baru, tabel isi seed
  (`__Auth`, Comment, Communication, Communication Link, Contact, Contact Email, Custom Field, DefaultValue, DocField,
  DocPerm, DocShare, DocType, Document Follow, File, Has Role, KT Types, Module Def, Notification Settings,
  Notification Type Preference, Property Setter, Role, Role Profile, Session Default, ToDo, User, User Group, User Group
  Member, User Social Login, Version), dan derau setiap `bench migrate` yang sama dengan v4 (Installed Application,
  Patch Log, Navbar Item, `tabSingles` `modified` Installed Applications/Navbar Settings/System Settings, Workspace
  Flow beserta Has Role/Workspace Link/Workspace Shortcut-nya). Perbandingan baris per tabel isi seed (DB salinan v4
  vs DB run 3): tidak ada baris v4 yang hilang atau berubah, kecuali dua baris Has Role Workspace Flow (derau migrate)
  dan kolom `last_login`/`last_active`/`last_ip` `tabUser` Administrator dan `user_limited` dari uji login.
- `karat-difftest seed-docs` atas DB run 3 (pratinjau, tidak ditulis): 371 dokumen dari 39 tabel.

## 6. Skenario

| Skenario | Isi | Isolasi | Kapan berarti |
| --- | --- | --- | --- |
| `read/fixture/v5_users` (M5) | Login JSON `user_sysmgr`, `user_follow`, `user_nonotif` (Activity Log), `get_logged_user`, `GET /desk` dengan `db_check` Notification Settings user itu, logout; token API `user_sysmgr` | shared | Sesudah snapshot v5 (G1). Sebelum itu ketiga user belum ada dan login ditolak sama di kedua sisi; terhadap Karat dengan DB v4 skenario ini gagal sebagai harapan |

`user_lockout` sengaja tidak dipakai di skenario shared (M5-D5 c). Daftar `reset`/`ddl` untuk jendela gerbang dari S4:
tidak ada. Self-check `read/fixture/v5_users` `--repeat 2` lulus (22 langkah) terhadap instans v5 uji kering
(gunicorn 127.0.0.1:19704 atas DB run 3, `--oracle-db` DB itu); Notification Settings ketiga user tetap dan tidak
ada sesi tersisa sesudahnya. Self-check terhadap oracle hidup v5 dan run oracle vs Karat dijalankan G1 (langkah 10).

Data v5 untuk tahap berikut (nama di `docs/difftest.md` bagian "Data fixture (snapshot v5)"):

- S12/S16 (schema sync, Customize Form, acceptance 1): KT Customize (data ganda, teks panjang), KT Customized
  (kustomisasi bawaan; schema sync tanpa perubahan), `user_sysmgr` untuk cabang System Manager bukan Administrator.
- S15/S18 (Permission Manager, User Permission, acceptance 2): `user_sysmgr`, `KT Manager`, `KT Custom Role`,
  KT Perm Target, `KT Profile`.
- S6/S8 (auth): `user_lockout` (reset), `kt5-badtoken`.
- S14/S19 (timeline, acceptance 4): `kt5-timeline-1/-2`, `user_follow`, `user_nonotif`, `kt5-group`, `kt5-follow-1`,
  KT Perm Target untuk toast follow tanpa `track_changes`.
- S20 (Submission Queue): KT Queued Submit `kt5-queued-1`.
- S9 (global search) dan S25 (bench T11/T12): KT Customized.

## Ukuran dibanding plan bagian 8

| | Plan (S4) | Nyata |
| --- | --- | --- |
| Rust produksi | 0 | 0 |
| Shell | 100-200 | 0 di repo; skrip uji kering ±180 baris tetap di scratch (langkahnya ditulis di bagian 4.4), karena `scripts/` bukan path S4 |
| Python/JSON fixture | 0,8-1,2 ribu | ±1,2 ribu (`seed.py` +±640, 7 DocType JSON 525, sisanya `__init__`/controller/patch/setup) |
| SQL | 250-350 | 237 baris cek v5 baru (+ ±480 baris v1-v4 yang disalin dari `verify-v4.sql`, empat cek diberi pengecualian v5) |
| Skenario | 1 | 1 (`read/fixture/v5_users`) |

## Registri

S4 tidak menambah atau mengubah baris `docs/stubs.md` maupun `docs/deviations.md`. Permintaan untuk agen gerbang G1
(M5-D22 a), karena snapshot v5 membuat guard tiga baris tidak lagi benar (pemilik baris tetap tahap penghapusnya):

| ID | Guard sekarang | Usulan guard sesudah snapshot v5 |
| --- | --- | --- |
| S-MISC-01 | "Snapshot: `tabSession Default` kosong, respons `"[]"` nyata untuk user mana pun" | "Snapshot v5: satu baris Session Default (`kt5-session-default-1`, `KT Simple`); semua user fixture berbahasa `en`, label nyata" |
| S-DOC-10 | "Fixture tanpa Comment tipe `Comment` dan tanpa Communication [O DB]; …" | Sebut bahwa fixture v5 punya Comment tipe `Comment` dan Communication hanya di `KT Timeline` `kt5-timeline-1/-2` (docinfo dokumen itu menyentuh jalur D-4 sampai S14/S19), sisanya tetap |
| S-DOC-18 | "Tidak ada DocType fixture ber-`queue_in_background`; Karat tidak membuat lock" | "Fixture v5 `KT Queued Submit` ber-`queue_in_background` (draf `kt5-queued-1`), dipakai S20; sampai itu submit DocType ini D-4" |

## Notice

Tidak ada teks pihak ketiga baru. Fixture hanya memakai API Frappe (MIT) dari app `karat_fixtures` milik repo ini.

## Upstream map

Usulan baris `docs/upstream-map.md` (digabung gerbang, M5-D22 b):

| Subsistem | File | Catatan verifikasi |
| --- | --- | --- |
| Fixture v5: Custom Field | `frappe/custom/doctype/custom_field/custom_field.py:CustomField.set_fieldname`, `on_update` | Nama `<dt>-<fieldname>`, awalan `custom_` hanya bila fieldname kosong; `on_update` -> `frappe.db.updatedb` (kolom dan index ikut meta gabungan termasuk Property Setter `default`) |
| Fixture v5: Property Setter | `frappe/custom/doctype/property_setter/property_setter.py:PropertySetter.autoname`, `make_property_setter`; `frappe/custom/doctype/customize_form/customize_form.py:set_property_setter_for_field_order`, `doctype_properties`, `docfield_properties` | Nama `<dt>-<field atau main>-<property>`; `field_order` = `json.dumps`; Customize Form `is_system_generated` 0 |
| Fixture v5: ToDo | `frappe/desk/doctype/todo/todo.py:ToDo.validate`, `on_update`, `update_in_reference` | Comment Assigned/Assignment Completed lewat dokumen referensi; `_assign` = ToDo selain Closed/Cancelled |
| Fixture v5: Like | `frappe/desk/like.py:_toggle_like`, `add_comment` | `_liked_by` JSON + Comment `Like` "Liked"; follow bila `follow_liked_documents` |
| Fixture v5: Version | `frappe/model/document.py:Document.save_version`, `_save`; `frappe/core/doctype/version/version.py:Version.update_version_info`, `get_diff` | Version ditulis saat patch tetapi tidak saat install; `save(ignore_version=...)` menimpa `flags.ignore_version` |
| Fixture v5: Communication | `frappe/core/doctype/communication/communication.py:Communication.validate`, `add_link`, `on_update`, `set_timeline_links` | `_comments` dokumen referensi untuk semua Communication; status `Linked` bila ber-referensi |
| Fixture v5: lampiran | `frappe/core/doctype/file/file.py:File.create_attachment_record` | Comment `Attachment` di dokumen terlampir (di sini Communication) |
| Fixture v5: user baru | `frappe/core/doctype/user/user.py:User.after_insert`, `on_update`; `frappe/desk/doctype/notification_settings/notification_settings.py:create_notification_settings` | Notification Settings + 4 Notification Type Preference saat insert; Contact lewat job `create_contact` |
| Fixture v5: Role Profile | `frappe/core/doctype/role_profile/role_profile.py:RoleProfile.on_update` | `queue_action("update_all_users", queue="long")` di setiap simpan |
| Fixture v5: Session Default | `frappe/core/doctype/session_default_settings/session_default_settings.py:get_session_default_values`, `clear_session_defaults` (hook `on_logout`) | Satu baris membuat setiap logout menghapus default user `kt_simple` user sesi |
| Fixture v5: password key lain | `frappe/utils/password.py:decrypt` | InvalidToken -> `frappe.throw` "Failed to decrypt key …" (417) |
| Fixture v5: daftar shared | `frappe/model/db_query.py:DatabaseQuery.build_match_conditions` (`_fetch_shared_documents`) | DocType ber-User Permission menambah dokumen shared ke daftar; alasan timeline seed di DocType baru |

## Lingkungan

- Uji kering memakai slot `oe` `scripts/res-lock.sh hold` (token `oe-20261213T222437Z-1747821-27271`), container
  `karat-m5-s04-<pid>` dan `-redis` (`--rm`, berhenti lewat berkas kendali, tanpa `docker stop`), port 19304 (gunicorn
  uji kering) dan 19804 (Redis), serta 19404 sekali di run 1 untuk gunicorn kedua lewat `docker exec` (perbaikan
  `--chdir sites`). Port 19304 dipakai gunicorn uji kering, bukan Karat; G1-fix yang mengulang sebaiknya memakai 19704
  (OE tahap, M5-D6).
- Memori: swap terpakai naik ke ±6,8-7,8 GB sesudah run 3 (di atas ambang 6 GB res-lock; MemAvailable tetap ±8 GB).
  Sesudahnya tidak ada migrate baru; hanya satu container gunicorn ringan (port 19704, DB run 3) untuk self-check
  skenario dengan slot `oe` yang masih dipegang sejak awal.
- Self-check skenario memakai `KARAT_ORACLE_LOCK=<scratch>/fake-oracle.lock` karena targetnya instans uji kering
  (19704, DB `karat_m5s04_fx`), bukan oracle hidup; kunci oracle bersama yang asli tidak diambil untuk run itu.
- Pembersihan selesai: container `karat-m5-s04-*` berhenti sendiri lewat berkas kendali (`docker ps -a --filter
  name=karat-m5-s04` kosong); image kandidat `karat-oracle:v16.63.1-fx5rc` dihapus (run 1 sebelum run 2, run 2/3
  di akhir); DB `karat_m5s04_fx` dan `karat_m5s04` di-`DROP` (tanpa user DB tahap: uji kering memakai root, dan
  `karat-env.sh` tidak dijalankan, jadi tidak ada `var/sites-karat_m5s04`); `flush_karat_redis` `karat_m5s04` dan
  `karat_m5s04_fx` (0 kunci); slot `oe` dilepas. Oracle hidup hanya dibaca (`verify-v4.sql` dan bagian v1-v4
  `verify-v5.sql` di bawah `oracle_lock_shared`), tanpa dokumen `research-m5-`/`e2e-` dan tanpa sesi.
- **Ditolak izin**: `rm -rf` direktori run uji kering di scratch tahap
  (`/tmp/claude-1001/s/655688306844/scratchpad/m5-s04/run1`, `run2`, `run3`, beserta `ck-*.tsv`,
  `counter-run3.txt`, `seed-docs-run3.txt`, `fake-oracle.lock`; total scratch ±4,3 MB). Isinya dump DB uji kering
  (data fixture saja), direktori sites sementara dengan `encryption_key` fixture (nilai publik di
  `karat_fixtures.seed.ENCRYPTION_KEY`), log, dan skrip kecil; tidak ada rahasia nyata. Perlu dihapus pihak berizin
  (pola K-G4-6).
