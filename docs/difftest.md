# Difftest

Harness pembanding Karat dengan oracle Frappe (SPEC "Strategi testing", "Cara kerja difftest",
"Normalisasi", "Aturan suite"). Kode: `crates/karat-difftest`. Skenario: `scenarios/`. Harness proses:
`scripts/difftest.sh`, `scripts/e2e-karat.sh`, fungsi bersama di `scripts/harness.sh`.

## Menjalankan

| Perintah | Isi |
| --- | --- |
| `make difftest-check` | Validasi skema semua skenario tanpa server (dipakai tahap CI `rust`) |
| `make difftest-self` | Self-check: kedua sisi = oracle. Wajib hijau untuk setiap skenario |
| `make difftest` | Oracle vs Karat: pulihkan DB oracle dan DB `karat_difftest`, nyalakan Karat di `127.0.0.1:8022`, bandingkan, matikan |
| `make e2e-karat` | Pulihkan `karat_dev`, nyalakan Karat di `127.0.0.1:8021` dan `[::1]:8021`, Playwright `TARGET=karat` |
| `scripts/ci.sh difftest` | Tahap CI: self-check berpemulihan (`DIFFTEST_RESTORE=all`, + property 200 kasus), lalu oracle vs Karat dengan `--milestone $KARAT_MILESTONE` (bawaan M2 sejak penutupan M2, sebelumnya M1; + property 1.000 kasus); sejak gerbang M3 juga dbdiff penuh, uji paralel, dan bolak-balik (lihat "Tahap CI difftest sejak M3"); jumlah kasus lewat `KARAT_PROPERTY_SELF_CASES`/`KARAT_PROPERTY_CASES` (0 mematikan). Waktu: lihat "Suite M2" |
| `karat-difftest dbdiff` | dbdiff penuh DB oracle vs DB Karat saat itu, di luar run (lihat "dbdiff"); di dalam run pakai `--full-dbdiff` |
| `karat-difftest parallel --target oracle\|karat --variant p1 [--n 50] [--in-flight K]` | Uji naming serentak (lihat "Uji paralel") |
| `scripts/roundtrip.sh <db> [--copy]` | Uji bolak-balik `bench migrate` oracle atas DB Karat (lihat "Uji bolak-balik") |
| `cargo run -q -p karat-difftest -- gen` | Bangkitkan `scenarios/read/filter/` dan `scenarios/read/meta/{getdoctype_all_*,meta_v2_all}` dari `crates/karat-difftest/matrix/*.yaml`; `gen --check` (tahap CI `rust`) gagal bila file ter-commit berbeda (lihat "Generator matriks") |

Argumen tambahan untuk binary lewat `ARGS`, mis. `make difftest ARGS="--only desk/savedocs --dump target/dt"`.

Opsi binary `karat-difftest [ROOT]` (default `scenarios`):

| Opsi | Arti |
| --- | --- |
| `--check` | Validasi saja: skema YAML, nama = path, path `expect_same`/`unordered`/`unordered_keys`/`capture`, variabel terdefinisi, regex, nama tabel, user dikenal, aturan langkah `HEAD`, rujukan `deviation` (lihat "Milestone gerbang dan deviasi"), `listdir_order` (lihat "Normalisasi lingkungan"), dan skema M3 (`isolation`, `volatile`, `db_diff`, `settle`, `decrypt`, aturan data `write/**`; lihat "Data tulis (M3)"). Lalu mencetak penghitung `read/**` per milestone dan daftar langkah per `DEV-n` |
| `--self-check` | Sisi B = oracle (label `oracle#2`), DB sisi B = DB oracle. `deviation` tidak memaafkan selisih; `ignore` tetap membuang path-nya |
| `--self-check-target karat` | Self-check dengan kedua sisi Karat (`--karat-*`): menguji harness (mis. `isolation: reset`) tanpa oracle. Tanpa antrean job oracle; `encryption_key` dari config site Karat |
| `--db-diff auto\|all\|off` | dbdiff skenario (env `DIFFTEST_DBDIFF`, bawaan `auto`); lihat "dbdiff" |
| `--only TEKS` | Hanya skenario yang namanya memuat TEKS (boleh diulang). File yang gagal di-parse atau gagal validasi hanya fatal bila termasuk pilihan (peringatan untuk sisanya); `--check` dan run tanpa `--only` tetap fatal untuk semua file |
| `--only-exact NAMA` | Hanya skenario yang namanya persis NAMA (boleh diulang; digabung dengan `--only`). Nama yang tidak ada menggagalkan run. `--only` mencocokkan substring: `--only desk/` ikut memilih `write/desk/*`, `--only read/link/get_link_title` ikut memilih `..._user_perm`. Untuk oracle hidup (M4-D21) pakai `--only-exact` supaya skenario tulis tidak ikut terpilih (review G1 bagian 6, G2-fix) |
| `--milestone Mn` | Skenario dengan milestone di atas `Mn` tetap dijalankan dan dilaporkan, tetapi tidak menentukan exit code. Skenario bergerbang dijalankan lebih dulu (`suite::gating_first`). Diabaikan pada `--self-check` |
| `--full-dbdiff` | dbdiff penuh oracle vs Karat di dalam run (K17): dengan `--milestone` tepat setelah kelompok skenario bergerbang, tanpa `--milestone` setelah semua skenario; gagal = exit 1. Tidak bisa dengan `--self-check` (lihat "dbdiff") |
| `--oracle-url`, `--oracle-host` | Default `http://127.0.0.1:8020`, `oracle.localhost` (env `DIFFTEST_ORACLE_URL`/`_HOST`) |
| `--oracle-db` | `mysql://root:…@127.0.0.1:3320/<db site>` (env `DIFFTEST_ORACLE_DB`; script mengisinya) |
| `--karat-url`, `--karat-host` | Default `http://127.0.0.1:8022`, `karat.localhost` |
| `--karat-db` / `--karat-sites` | URL DB Karat, atau dibaca dari `<sites>/common_site_config.json` + `<sites>/<host>/site_config.json` (default `var/sites-difftest`) |
| `--dump DIR` | Tulis dokumen respons ternormalisasi per langkah per sisi (`DIR/<skenario>/<NN>-<sisi>.json`) |
| `--repeat N` | Ulangi suite (dan property test) N kali (uji determinisme) |
| `--list-oe` | M6 (R0B-3): daftar skenario bertanda `oracle: oe`/`site: fresh`, `<nama>TAB<fresh\|->` per baris urut nama, tanpa server dan DB; berkas skenario rusak = exit 2 (lihat "Harness M6") |
| `--without-oe` | M6 (R0B-3): run utuh terhadap oracle hidup mengeluarkan skenario bertanda dan mencetak jumlahnya; ditolak terhadap OE, Karat vs Karat, dan bila `--only`/`--only-exact` menunjuk skenario bertanda |
| `--without-fresh` | M6 (M6-D11): run utuh ber-fixture terhadap OE atau Karat vs Karat mengeluarkan skenario `site: fresh` dan mencetak jumlahnya; ditolak terhadap oracle hidup, bersama `--site fresh`, dan bila `--only`/`--only-exact` menunjuk skenario fresh |
| `--without AWALAN` | M6 (K-M6-70): run utuh mengeluarkan skenario yang namanya berawalan itu dan mencetak jumlahnya (boleh diulang); ditolak bersama `--only`/`--only-exact`/`--list-oe`, dan bila awalannya tidak cocok dengan skenario mana pun |
| `--site fixture\|fresh` | M6 (M6-D11): site kedua sisi (env `DIFFTEST_SITE`, bawaan `fixture`); `fresh` = site hasil `new-site` (lihat "Harness M6") |
| `--smtp-host`, `--smtp-port` | M6: sink SMTP run ini untuk `${smtp_host}`/`${smtp_port}` (env `DIFFTEST_SMTP_HOST`/`DIFFTEST_SMTP_PORT`; lihat "Harness M6") |
| `--smtp-log FILE` | M6: catatan JSONL sink itu (env `DIFFTEST_SMTP_LOG`), dibaca langkah ber-`expect_mail` |
| `--property N` | Property test filter N kasus sah sebelum skenario (lihat "Property test"); 0 = tidak (default) |
| `--seed HEX` | Seed property test (1–64 digit hex, atau `random`; env `KARAT_PROPTEST_SEED`); default dari spesifikasi |
| `--property-spec FILE` | Spesifikasi property test (default `<ROOT>/property/filters.yaml`) |
| `--property-only` | Hanya property test, tanpa skenario |
| `--karat-log FILE` | M4 (H5): log `karat serve` sisi Karat (env `DIFFTEST_KARAT_LOG`, diisi `scripts/difftest.sh`); baris D-4 `Karat M1:` diatribusikan ke langkah (lihat "Atribusi log D-4 dan ringkasan run (M4)"). Diabaikan pada self-check oracle |
| `--log-barrier` | M5 (O5, K-M5-58): akhir skenario H5 lewat request penanda ke Karat, bukan jeda `END_PAUSE` 200 ms (env `DIFFTEST_LOG_BARRIER`, dinyalakan `scripts/difftest.sh`; lihat "Penghalang log H5 (O5)"). Hanya bermakna dengan `--karat-log` |

Subperintah tambahan M4 (tahap S3, M4-D21; lihat "Oracle hidup bersama (M4)"):

| Subperintah | Arti |
| --- | --- |
| `karat-difftest counters --out FILE` / `--compare FILE` | Rekam / bandingkan counter oracle (`tabSeries.current`, `counter` Document Naming Rule, `next_not_cached_value` sequence autoincrement), jejak baris terlarang M4-D4 b/g (jenis `rows`: jumlah baris `tabDashboard Settings` dan `tabUser Permission`, ada/tidaknya Notification Settings `user_nosettings@example.com`, `MAX(last_synced_on)` Dashboard Chart; review G1 B-4), dan ringkasan dokumen seed (jenis `seed`, review G3 A-5, lihat "Penjaga seed") dari `--oracle-db`. Berbeda (nilai berubah, kunci hilang, kunci seri baru) = exit 1 "counter oracle bergeser". Rekaman dari biner sebelum G3-fix-h tidak memuat `seed`: bandingkan hanya rekaman dari biner yang sama |
| `karat-difftest counter-doctypes [--db URL] [--check]` | Bangkitkan daftar tolak `crates/karat-difftest/data/counter-doctypes.txt` dari DB hasil snapshot (bawaan DB Karat `--karat-sites`); `--check` gagal bila file ter-commit berbeda. Dibangkitkan ulang G1 setelah fixture v4 |
| `karat-difftest seed-docs [--db URL] [--check]` | Bangkitkan daftar dokumen seed `crates/karat-difftest/data/seed-docs.txt` (penjaga seed, review G3 A-5) dari DB yang **baru** dipulihkan dari snapshot (bawaan DB Karat `--karat-sites`): semua baris tabel `tabKT %` dan Report, User Permission, DocShare, Number Card, Custom Icon, ditambah sejak K-M5-28 Comment, Communication, Document Follow, ToDo, Version, User Group, User Group Member, Session Default (`guard.rs:SEED_EXTRA_TABLES`); `--check` gagal bila file ter-commit berbeda. Bangkitkan ulang setiap kali fixture/snapshot berubah (jendela gerbang) |

Exit code: 0 semua skenario yang menentukan lulus, 1 ada yang gagal, 2 skenario tidak valid atau konfigurasi
salah.

Env `scripts/difftest.sh`:

- `DIFFTEST_RESTORE`: `all` (default oracle vs Karat) memulihkan `fixtures/snapshot.sql.gz` ke DB site
  oracle (DROP + CREATE + impor, ~30 detik) lalu `redis-cli FLUSHALL` di `redis-cache` oracle, dan memulihkan
  DB Karat lewat `scripts/karat-env.sh` (DB di-drop dulu, aset tidak disalin ulang) lalu menghapus kunci
  `<DB Karat>|*` di Redis Karat. `karat`: hanya DB Karat. `0`: tanpa pemulihan (default self-check).
- `DIFFTEST_PORT` (8022), `DIFFTEST_DB` (`karat_difftest`), `DIFFTEST_SITES_DIR` (`var/sites-difftest`).
- `KARAT_NO_BUILD=1`: pakai `target/debug/karat` yang ada (dengan `KARAT_CI_PROFILE=ciopt`: binary ciopt yang ada,
  hanya bila segar menurut stamp; lihat "Binary Karat profil `ciopt`").
- `KARAT_CI_PROFILE` (`dev` bawaan, `ciopt`): profil Cargo binary Karat sisi Karat (O2b, M5 tahap G2-fix-c).
- `DIFFTEST_RESET` (`all`/`karat`/`0`, bawaan mengikuti `DIFFTEST_RESTORE`) dan `DIFFTEST_PRISTINE_DB` (bawaan
  `karat_pristine`): `isolation: reset`, lihat bagian itu. `DIFFTEST_DBDIFF`: dbdiff skenario.
- `DIFFTEST_FULL_DBDIFF=1` (oracle vs Karat: `--full-dbdiff` diteruskan ke run skenario, K17), `DIFFTEST_PARALLEL`
  (mis. `"p1 p2 p3 p4"`), `DIFFTEST_PARALLEL_N` (50), `DIFFTEST_PARALLEL_OUT`: langkah tambahan oracle vs Karat,
  dipakai tahap CI sejak M3. `DIFFTEST_PARALLEL_IN_FLIGHT` dan `DIFFTEST_PARALLEL_WARMUP` dibaca langsung oleh
  `karat-difftest parallel` (bagian "Uji paralel").
- `KARAT_DB_MAX_CONNECTIONS` (K18): ukuran pool MariaDB Karat. Bila kosong, script mengisinya dengan jumlah request
  serentak oracle (lihat "Kesetaraan konkurensi (K18)") sebelum `karat serve` dinyalakan.
- M5 (O5, G3-fix-h): `DIFFTEST_LOG_BARRIER` (bawaan `1`: akhir skenario H5 lewat penghalang log dan `karat serve`
  dinyalakan dengan `KARAT_LOG_BARRIER=1`; `0` = jeda `END_PAUSE` lama; lihat "Penghalang log H5 (O5)").
- M4 (tahap S3): `DIFFTEST_KARAT_LOG` (bawaan log `karat serve` run itu, `0` mematikan atribusi H5),
  `DIFFTEST_SUMMARY_OUT` (ringkasan TSV run untuk `scripts/ci.sh`), `ORACLE_LOCK_WAIT` (detik menunggu kunci bersama
  oracle bila jendela gerbang aktif, bawaan 600, `0` gagal cepat). Kunci bersama dan penjaga counter: lihat
  "Oracle hidup bersama (M4)".

Redis Karat (M2-D1, M2-D2): container `karat-redis` di `127.0.0.1:6320` (`make redis-up`), satu untuk semua
instans Karat di server ini (dev, difftest, DB pribadi agen); kunci tiap DB berprefix `<db_name>|`. "Redis
masing-masing dikosongkan" (SPEC) untuk sisi Karat berarti `flush_karat_redis` (`scripts/harness.sh`): hanya
`<DB>|*` milik DB yang dipulihkan yang dihapus, tidak pernah `FLUSHALL`. Wajib, karena sesi di cache mengalahkan DB
(`sessions.py:get_session_data`). Harness mensyaratkan Redis Karat menjawab PING dan `redis_cache` di config Karat
menunjuk ke sana (Karat fail-open, jadi Redis yang mati tidak terlihat sebagai error).

Karat selalu dinyalakan ulang setelah DB dipulihkan, karena cache L1 (meta, Single, template) per proses (G7).
Script menolak jalan bila port sudah dipakai proses lain, supaya tidak membandingkan server yang salah.
Bila Karat tidak menjawab ping, skenario tetap dijalankan (laporan menunjukkan semuanya merah) dan exit
code 1. Log server: `target/difftest/karat-serve.log` (port bawaan 8022; port lain `karat-serve-<port>.log` supaya
agen paralel dengan port pribadi tidak saling menimpa), `target/e2e-karat/karat-serve.log`.

`scripts/e2e-karat.sh`: `E2E_KARAT_PORT` (8021), `E2E_KARAT_DB` (`karat_dev`), `E2E_KARAT_SITES_DIR`
(`var/sites`), `E2E_KARAT_FORCE` (1: `FORCE=1 scripts/karat-env.sh`, 0: hanya DB, untuk menguji harness
dengan DB pribadi). Memulihkan `karat_dev` hanya boleh dari harness ini; `restore_karat_db` menolak
`karat_dev` kecuali `ALLOW_KARAT_DEV=1`.

G6 (`karat.localhost` resolve ke `::1`): diperiksa 7 Des 2026 dengan server uji yang hanya bind `127.0.0.1`
dan yang hanya bind `::1`. Chromium Playwright menjangkau `http://karat.localhost:<port>` pada keduanya
(Chromium memetakan `*.localhost` ke loopback dan mencoba alamat berikutnya). Project Playwright `reach`
(`e2e/tests/reach.spec.ts`) memeriksa ini setiap run sebelum project `desk`.

## Alur satu langkah

1. Render request per sisi: `${var}` diganti nilai sisi itu (hasil `capture` sisi itu).
2. Kirim ke sisi A (oracle), lalu sisi B. Serial, tidak paralel (login paralel Administrator bisa 500 di
   oracle). Satu koneksi TCP per request, header `Host` eksplisit, tanpa `Accept-Encoding`.
3. `Set-Cookie` diterapkan ke jar sisi itu seperti browser (cookie ber-`Expires` lampau atau `Max-Age<=0`
   dihapus). Nilai `sid` dicatat sebagai rahasia `<SID>`. Kecuali (K-G1-5, sejak G1-fix): langkah yang menulis
   header `Cookie` sendiri (level skenario atau langkah, termasuk `Cookie: ""`) tidak memakai jar skenario, jadi
   `Set-Cookie` responsnya **tidak** mengubah jar skenario; akar `cookies` langkah itu tetap jar skenario ditambah
   `Set-Cookie`-nya (salinan), dan `sid` barunya tetap dimasker. Langkah ber-`Authorization` tanpa `Cookie`
   eksplisit membawa jar dan tetap memperbaruinya seperti browser (`runner.rs:explicit_cookie`).
4. `capture` diambil dari respons mentah.
5. Normalisasi (di bawah), lalu setiap path `expect_same` dibandingkan.
6. `db_check`: tabel di-dump dari kedua DB, dinormalisasi, dibandingkan.

Sebelum langkah pertama, bila `as` diisi, harness login di kedua sisi (`POST /api/method/login` JSON).
Login setup dicoba ulang dua kali bila 500/502/503/504 atau gagal koneksi. Setelah langkah terakhir,
harness logout (hasilnya diabaikan) supaya sesi tidak menumpuk: **setiap** `sid` non-Guest yang pernah diterima sisi
itu lewat `Set-Cookie` (login setup, login di langkah, termasuk langkah ber-`Cookie` eksplisit dan skenario Guest
tanpa `as`), satu per satu dengan token CSRF yang terlihat untuknya (`runner.rs:teardown_logout`, review G3 E-1;
dulu hanya `sid` jar terakhir skenario non-Guest, sehingga `desk/login`, `desk/login_json`, `auth/session_expired`,
dan `auth/login_variants` meninggalkan 6 sesi Administrator per sisi di oracle hidup). Sesi yang sudah di-logout
langkah skenario dijawab sebagai Guest tanpa menulis apa pun. Socket `realtime.as` memakai sesi sendiri yang
di-logout sesudah langkah.

## Format skenario

Format SPEC lampiran C, diperluas. Field yang tidak dikenal ditolak.

```yaml
name: desk/savedocs            # wajib sama dengan path relatif tanpa .yaml
as: Administrator              # opsional; kosong = Guest. User lain: user_limited@example.com, user_perm@example.com, user_website@example.com
milestone: M1                  # opsional, default M1 (lihat "Milestone gerbang")
description: …                 # opsional
headers: { Accept: application/json }   # header semua langkah; header langkah menimpa (nama tidak peka huruf)
vars: { title: "e2e-${uniq}-x" }        # variabel awal, di-render per sisi (lihat di bawah)
ts_tolerance: 300              # detik, untuk cek pergeseran timestamp (default 300)
isolation: shared              # M3: shared (default) | reset (tahap S4; lihat "Data tulis (M3)")
ddl: false                     # M5 (S3): skenario DDL; wajib isolation: reset (lihat "Langkah berisiko dan ddl (M5)")
oracle: oe                     # M6 (S3): hanya oracle efemeral (lihat "Harness M6"); kosong = juga oracle hidup
site: fresh                    # M6 (S3): site hasil new-site; menyiratkan oracle: oe dan isolation: reset
seed: []                       # M6 (S3, K-M6-13): baris DB kedua sisi sebelum skenario (lihat "Harness M6")
volatile: ['KTS-\d{5}(-\d+)?'] # M3: regex nilai yang berbeda antar sisi hanya di self-check (counter bersama)
db_diff: auto                  # M3 (perilaku tahap S4): auto | { mode: off, reason: "…" } | { mode: off, deviation: DEV-n }
steps:
  - name: savedocs insert
    request:
      method: POST             # GET POST PUT PATCH DELETE QUERY OPTIONS HEAD
      path: /api/method/frappe.desk.form.save.savedocs
      headers: { Origin: "${origin}" }
      query: { _: "1" }        # encodeURIComponent (spasi %20), seperti GET Desk
      form:                    # URLSearchParams (spasi +); objek/array di-JSON.stringify
        doc: { doctype: KT Simple, title: "${title}", qty: 3 }
        action: Save
      # json: {...}            # atau body JSON
      # body: "..."            # atau body mentah (Content-Type lewat headers)
    expect_same: [status, headers.content-type, body, raw]
    unordered: [body.message.roles]     # array yang dibandingkan sebagai multiset ([*] boleh)
    # tolerance: { headers.retry-after: 5 }  # M5 (S3): daun angka sama bila selisih <= 5 (lihat di bawah)
    # unordered_keys: ["body.data[*]"]  # objek yang urutan key-nya tidak dibandingkan (tanpa raw)
    capture:
      docname: body.docs[0].name
      csrf: { path: raw, regex: 'csrf_token = "([^"]+)"', secret: CSRF }
    db_check:
      - tabKT Simple
      - { table: tabVersion, where: "docname = '${docname}'", settle: 5000 }   # M3: ms, 1..5000
      - { table: tabUser, where: "name = 'Administrator'", columns: [name, last_known_versions] }
      - { table: __Auth, where: "name = '${docname}' and encrypted = 1", decrypt: [password] }  # M3
    deviation: DEV-7           # perbedaan di langkah ini disengaja (docs/deviations.md)
    # ignore:                  # key body tak deterministik di oracle, dibuang dari kedua sisi (juga raw)
    #   - { path: "body.data.links[*].added", deviation: DEV-22 }
    # listdir_order:           # K12: urutan os.listdir dikanonikkan di kedua sisi (lihat "Normalisasi lingkungan")
    #   - { path: "body.docs[0].__templates", form: keys, source: "desk/form/meta.py:FormMeta.add_html_templates" }
  - name: upload (M4)
    request:
      method: POST
      path: /api/method/upload_file
      multipart:               # M4 H1: multipart/form-data, pengganti json/form/body
        files:
          - { field: file, filename: "e2e-${uniq}.txt", content: "isi ${uniq}\n", content_type: text/plain }
          # - { field: file, filename: a.png, content_hex: "89504e47…" }   # isi biner
        fields: { is_private: 1, folder: Home }
        # fields_first: true   # field dulu, lalu berkas (bawaan: berkas dulu seperti Desk FileUploader.vue)
    expect_same: [status, body]
    capture:
      f: body.message.name
      disk: { path: body.message.file_url, regex: '^/private/files/(.+)$' }
    fs_check:                  # M4 H2: keadaan berkas site kedua sisi setelah langkah
      - { path: "private/files/${disk}" }                  # ada di kedua sisi, sha256 sama
      - { path: "public/files/${disk}", absent: true }     # tidak ada di kedua sisi
      # - { path: "private/files/x.txt", sha256: "<64 hex>" }  # ada dengan isi tertentu
  - name: update terlihat di socket (M4)
    request: { method: PUT, path: "/api/resource/KT Simple/${n}", json: { qty: 2 } }
    realtime:                  # M4 H4: request langkah menjadi pemicu; event masuk akar `realtime`
      as: Administrator        # kosong: user skenario; Guest: tanpa sesi; user lain: login terpisah lalu logout
      subscribe: [[doc_subscribe, KT Simple, "${n}"], [doctype_subscribe, KT Simple]]
      expect_events: [doc_update, list_update]
      require: [doc_update, list_update]  # wajib tiba di SETIAP sisi (review G1 B-1); atau expect_none: true
      match: ["${n}"]          # hanya event yang teks argumennya memuat semua string ini
      within_ms: 3000          # 1..15000, bawaan 2000
    expect_same: [status, realtime]
```

Variabel bawaan per sisi: `host` (header Host), `origin` (`http://<host>:<port>`, seperti header `Origin`
browser), `user`, `run_id` (sama di kedua sisi, detik Unix awal run), dan `uniq` (M3-D12, H3): unik per eksekusi
skenario, berupa digit `<run_id><pid 5 digit><nomor eksekusi>` (agen paralel yang mulai di detik yang sama tidak
bertabrakan; `--repeat` memberi nilai baru). Oracle vs Karat: nilainya sama di kedua sisi dan dibandingkan literal.
Self-check: `<uniq>a` di sisi A dan `<uniq>b` di sisi B, dan keduanya disamarkan `<UNIQ>` di kedua sisi (list yang
memuat dokumen sisi lain tetap simetris). `smtp_host` dan `smtp_port` (M6 S3) adalah sink SMTP run ini, lihat "Harness
M6"; sama di kedua sisi. `vars` di-render berurutan per sisi, jadi boleh memakai variabel bawaan dan
variabel sebelumnya (`t: "e2e-${uniq}-x"`, `u: "${t}-2"`); nama variabel bawaan tidak boleh dipakai ulang. String
yang isinya persis `${x}` diganti nilai JSON apa adanya (angka tetap angka); di tempat lain disisipkan sebagai teks.
`$${` menulis `${`. Content-Type default: `application/json` untuk `json`, `application/x-www-form-urlencoded;
charset=UTF-8` untuk `form`, `multipart/form-data; boundary=…` untuk `multipart`. Cookie jar dikirim otomatis bila langkah tidak menulis header `Cookie`. `capture`
diambil sebelum `db_check`, jadi `where` langkah yang sama boleh memakai tangkapannya.

**Toleransi angka** (`tolerance`, M5-D18 h, penutupan S3 14 Des 2026): `tolerance: { <path>: <n> }` per langkah.
Sesudah normalisasi dan sebelum perbandingan, daun angka di path itu disamakan bila jenisnya sama di kedua sisi
(keduanya angka JSON, atau keduanya string angka desimal biasa `-?\d+(\.\d+)?`) dan selisihnya `<= n`; array
dibandingkan per elemen dengan panjang sama. Selisih di atas `n`, jenis atau bentuk berbeda, nilai bukan angka, dan
header yang hanya ada di satu sisi tetap dilaporkan diff biasa. Kasus utama: `Retry-After` respons 429
`RateLimitExceededError` (`frappe/rate_limiter.py: rate_limit`: `max(ttl, 1)` kunci `rl:<method>:<ip>:<detik>`, turun
sedetik per detik), jadi `3600` vs `3599` sama dengan `tolerance: { headers.retry-after: 5 }`, sedangkan `3600` vs `60`
berbeda. `--check` menolak path yang tidak berada di bawah salah satu `expect_same`, path dengan `[*]`/`$keys`/`$len`,
akar `raw`/`shell`/`status`, dan `n` di luar 1..=60 (`scenario::MAX_NUM_TOLERANCE`); nama header tidak peka huruf.
`raw` tidak ikut disamakan. Self-check memakai aturan yang sama.

```yaml
  - name: kuota habis ditolak 429
    request: { method: POST, path: /api/method/frappe.www.login.send_login_link, json: {} }
    expect_same: [status, body, headers.retry-after]
    tolerance: { headers.retry-after: 5 }
```

### Multipart, `fs_check`, dan langkah `realtime` (M4, tahap S3)

- **`request.multipart`** (H1, `crates/karat-difftest/src/multipart.rs`) tidak boleh digabung dengan `json`, `form`,
  atau `body`. Header `Content-Type` (`multipart/form-data; boundary=…`) diisi dari body kecuali langkah menulisnya
  sendiri. Body dirakit manual tanpa crate: baris `CRLF`,
  boundary deterministik `----KaratDifftestBoundary7c1e94a0` (diberi akhiran angka bila muncul di isi bagian), jadi
  body sama di kedua sisi dan antar-run. Urutan bawaan berkas dulu lalu field, seperti
  `frappe/public/js/frappe/file_uploader/FileUploader.vue:upload_file`. Nama field dan nama berkas di-escape seperti
  browser (algoritma "multipart/form-data encoding" HTML: `"` → `%22`, CR → `%0D`, LF → `%0A`); Werkzeug oracle
  mendekode `%22` kembali menjadi `"` di `file_name` (self-test `write/harness/multipart_echo`). Nilai field string
  dikirim apa adanya dan nilai lain di-`JSON.stringify` (sama dengan `form`). `filename`, `content`, dan nilai field
  di-render template. Isi biner lewat `content_hex` (spasi dan baris baru diabaikan). `--check` mewajibkan tepat
  satu dari `content`/`content_hex`, hex sah, nama field dan `filename` tidak kosong, `content_type` tanpa CR/LF,
  minimal satu bagian, dan variabel terdefinisi; data `e2e-` di `write/**` wajib memuat `${uniq}` seperti `json`.
- **`fs_check: [{ path, sha256?, absent? }]`** (H2, `fsdiff.rs`): path relatif terhadap direktori site, wajib di bawah
  `public/files/` atau `private/files/`, tanpa `.`/`..`/segmen kosong, kutip tunggal, atau karakter kontrol (diperiksa
  `--check` sebelum render dan runner sesudah render). Kedua sisi harus sama (ada/tidak ada dan sha256 isi); tanpa
  `sha256`/`absent` berkas wajib ada; `sha256` (64 hex) juga mewajibkan isi itu; `absent: true` mewajibkan tidak ada
  (tidak boleh digabung dengan `sha256`). Oracle dibaca lewat `docker compose -p karat-oracle exec -T backend sh -c`
  (`test -f`, `sha256sum`; hanya baca) di `/home/frappe/frappe-bench/sites/<host>`, Karat dari
  `<--karat-sites>/<host>`. Self-check berurutan merekam keadaan berkas per fase sisi seperti dump DB. Nama berkas
  diambil dari `capture` (`file_url` respons), karena `file/utils.py:generate_file_name` memberi akhiran hash bila
  nama sudah dipakai. Catatan self-check oracle hidup: sisi B yang mengunggah isi sama dengan sisi A pada langkah
  yang sama mendapat `file_url` sisi A (`File.save_file`, duplikat `content_hash`), jadi kedua sisi memeriksa berkas
  yang sama.
- **`realtime: { as, subscribe, expect_events, match, within_ms }`** (H4, skema S3 di `scenario.rs`, klien
  socket.io polling S4 di `sio.rs`): socket sisi itu dibuka sebagai `as`, `subscribe` di-emit berurutan, lalu request
  langkah dikirim sebagai pemicu; event sesudah pemicu yang namanya ada di `expect_events` dan teks argumennya memuat
  semua string `match` dikumpulkan sampai `within_ms` sesudah respons, sebagai array `{"event", "data"}` di akar path
  `realtime` (dinormalisasi seperti body). `--check`: bukan langkah `HEAD`; `as` user dikenal, `Guest`, atau variabel;
  setiap entri `subscribe` diawali nama event (string); `expect_events` tanpa nama kosong atau ganda; `match` tanpa string kosong;
  `within_ms` 1..15000; variabel terdefinisi; akar `realtime` hanya boleh di langkah ber-`realtime`.
  Asersi per sisi (review G1 B-1): `require: [nama…]` (tidak kosong/ganda, himpunan bagian `expect_events` bila
  daftar itu diisi) wajib tiba di setiap sisi dalam `within_ms`, dan `expect_none: true` (tidak boleh digabung
  `require`) menolak event apa pun yang lolos saringan. Pelanggaran membuat langkah FAIL di sisi itu (tidak dimaafkan
  `deviation`), walau hasil kedua sisi sama-sama `[]`. Sejak G3 (K-G2-12) setiap langkah `realtime` **wajib**
  punya salah satunya: langkah tanpa keduanya ditolak validasi skema (`--check` dan semua run gagal, "realtime tanpa
  asersi per sisi"), dan `expect_none` wajib `within_ms` ≥ jendela tenang bawaan klien (`sio::DEFAULT_QUIET_MS`,
  500 ms; saran review G2 lensa D).
  **`count: { nama: n }`** (K-M6-66): jumlah event paling sedikit per nama (n ≥ 2, nama di `require`). Wajib di langkah yang
  event-nya terbit satu per satu dari job: pengumpulan tidak berhenti sesudah 500 ms tanpa event sebelum jumlah itu tiba,
  dan jumlah yang kurang membuat langkah FAIL di sisi itu (`realtime count: [progress 1/11]`).
  **`forbid: [nama…]`** (K-G3-7, permintaan R2 `docs/m4/handoff-s15.md`): bagian negatif langkah positif, "event ini
  tidak boleh tiba (lolos `expect_events`/`match`) di sisi mana pun dalam `within_ms`". Wajib bersama `require` (larangan
  saja lulus palsu bila subscribe gagal), tidak boleh bersama `expect_none` (sudah melarang semua), tiap nama tidak
  kosong/ganda, himpunan bagian `expect_events` bila daftar itu diisi (nama lain dibuang saringan sehingga larangannya
  kosong), tidak beririsan dengan `require`, dan `within_ms` ≥ 500 seperti `expect_none`; pelanggaran ditolak validasi
  skema (`--check` dan semua run). Langkah ber-`forbid` tidak berhenti dini sesudah `expect_events` terpenuhi
  (`sio::observe`), jadi event terlarang yang datang terlambat di dalam jendela tetap terdeteksi (uji
  `tests/sio_client.rs:forbid_catches_late_forbidden_event`); bila tiba, langkah FAIL di sisi itu dengan
  pesan `realtime forbid: event terlarang [...]`, walau kedua sisi sama. Larangan juga berlaku untuk event fase
  subscribe, sejak ack CONNECT sampai pemicu (review G4 C-1, `sio::check_forbidden_before_trigger`): `doc_viewers`
  lahir dari `doc_open`/`doc_close` di `subscribe` (`realtime/handlers.js:notify_subscribed_doc_users`), jadi jendela
  sesudah pemicu saja tidak pernah melihatnya; pesannya `realtime forbid: event terlarang [...] tiba di fase subscribe
  sebelum pemicu` (uji `tests/sio_client.rs:forbid_menangkap_event_fase_subscribe`; mutasi skip-self
  `karat-realtime/src/handlers.rs` menggagalkan `desk/limited/realtime_doc` #2/#4). Event fase subscribe tidak memenuhi
  `require` dan tidak ikut dibandingkan antarsisi. Dipakai di delapan langkah daftar R2
  (`desk/realtime/doc_list_update` #1 dan #4, `if_owner_share` #2, `no_event` #5, `attachment_docinfo` #2,
  `desk/limited/realtime_doc` #2 dan #4, `desk/limited/realtime_list` #2), nilainya dari self-check oracle hidup.
  Perilaku socket (jeda antar-subscribe, ping/pong, cookie Guest): bagian klien socket.io (S4).

### Path

| Path | Nilai |
| --- | --- |
| `status` | Status HTTP (angka) |
| `headers.<nama>` | Array nilai header (nama huruf kecil). `set-cookie` diurutkan: dibandingkan sebagai multiset, karena urutan cookie hapus Frappe berasal dari `set()` Python. Token tiap nilai `allow` (dipisah `, `) diurutkan: himpunan, karena werkzeug membentuk `Allow` 405 dari `set` (M2-D11, DEV-18); pemisah lain tidak dipecah, jadi format yang berbeda tetap terlihat |
| `cookies`, `cookies.<nama>` | Isi jar setelah respons diterapkan (urutan sesuai browser). Langkah ber-`Cookie` eksplisit: salinan jar skenario + `Set-Cookie` langkah itu; jar skenario tidak berubah (K-G1-5) |
| `body`, `body.<path>` | Body JSON (bila `Content-Type` memuat `json`), selain itu string. Segmen `.key`, `[0]`, `["key.titik"]`, `$keys` (daftar key berurutan, mis. `body.errors[0].$keys` untuk v2), `$len` |
| `raw` | Teks body utuh setelah normalisasi: menangkap urutan key, spasi, escape, dan format angka byte per byte |
| `error_shape`, `error_shape.<path>` | Bentuk error ADR 0002, dihitung dari body (lihat "error_shape") |
| `boot`, `boot.<path>` | Hanya untuk HTML shell `/desk`: objek `frappe.boot` ternormalisasi (lihat "Boot Desk"). Segmen sama dengan `body` |
| `shell` | Hanya untuk HTML shell `/desk`: `raw` dengan JSON boot diganti `<BOOT>` (bagian HTML di luar boot, termasuk `frappe.csrf_token`) |
| `realtime`, `realtime[<i>].<path>` | M4: event socket yang dikumpulkan langkah ber-`realtime` (lihat atas) |
| `mail`, `mail[<i>].<path>` | M6: email yang dikirim langkah ber-`expect_mail` (lihat "Email (`expect_mail`)") |

Path yang tidak ada di kedua sisi dianggap sama. Bila `raw` dan path `body` sama-sama berbeda, selisih `raw`
diringkas menjadi satu baris.

Segmen `[*]` (semua elemen array atau semua nilai objek) hanya berlaku di `unordered` dan `unordered_keys`;
`--check` menolaknya di `expect_same` dan `capture`, begitu juga `$keys`/`$len` di kedua daftar itu.

- `unordered: [<path array>]`: array dibandingkan sebagai multiset (diurutkan menurut teks JSON-nya setelah
  normalisasi). Cek pergeseran timestamp dilewati di bawah path ini.
- `unordered_keys: [<path objek>]` (M2-D11): key setiap objek yang cocok diurutkan sebelum dibandingkan, jadi isi
  dan tipe tetap dibandingkan tetapi urutan key tidak (key dari `set` Python: v2 `fields=["*"]`,
  `attach_expanded_links`; atau dari `SELECT` tanpa `ORDER BY`: Print Settings di `boot.docs[0]`, K-M6-146). Tidak rekursif: objek di bawahnya tetap berurutan kecuali disebut sendiri. Hanya untuk
  akar `body`, `boot`, `cookies`; tidak boleh digabung dengan `raw` (yang membandingkan urutan byte demi byte).
  Path yang ternyata menunjuk array (mis. `body.data` untuk `body.data[*]`) membuat langkah FAIL. v1 dan
  `frappe.client.get_list` dengan `["*"]` memakai urutan meta yang persis, jadi tidak memakai opsi ini.

### Langkah HEAD

Respons `HEAD` tidak punya body (werkzeug dan hyper sama-sama tidak mengirimnya; `Content-Length` tetap milik
respons GET). `--check` menolak body request (`json`, `form`, `body`) dan path berakar `body`, `raw`, `boot`, `shell`
di `expect_same`, `unordered`, `unordered_keys`, dan `capture` langkah `HEAD`; yang dibandingkan status dan header
(`headers.content-length`, `headers.content-type`, dst.) serta `error_shape`. Runner memeriksa body kosong di kedua
sisi; body yang tidak kosong membuat langkah FAIL walau ber-`deviation`.

## Perbandingan

Ketat. Objek harus punya key yang sama dengan **urutan yang sama** (D-11: urutan sisip orjson), angka int
dan float dibedakan (`0` ≠ `0.0`), angka lain dibandingkan persis. Format teks angka selain itu (mis.
`1e+16` vs `1e16`, gaps C13) hanya terlihat lewat `raw`. DEV-3 ("urutan key JSON tidak dijamin sama", M0)
dicabut di M1 karena bertentangan dengan D-11.

Diff dilaporkan per daun: `body.docs[0].qty: oracle=3 karat="3"`, key yang hanya ada di satu sisi, panjang
array, urutan key, dan untuk string panjang posisi karakter pertama yang berbeda dengan konteksnya (paling
banyak 25 baris per path). Placeholder di diff dijelaskan dengan baris `legenda <H1>: oracle="…" karat="…"`.

## Normalisasi

Tiga tahap, sama untuk respons dan dump tabel:

1. **Parse.** Body JSON di-parse. Sejak M4 (H6, acceptance.md 5.7) tanpa batas rekursi 128 serde
   (`Deserializer::disable_recursion_limit`; orjson oracle menulis body sedalam apa pun), dengan batas eksplisit
   2.000 tingkat yang dipindai iteratif sebelum parse. Body ber-`Content-Type` JSON yang tetap gagal di-parse
   (rusak atau lebih dalam dari batas) dibandingkan sebagai string dan langkahnya mendapat baris `PERINGATAN <sisi>:
   body JSON gagal di-parse (…)`; dulu diam. Body kosong (HEAD, 204) tetap string kosong tanpa peringatan. Parse,
   normalisasi, `diff`, dan drop berjalan di thread ber-stack 64 MiB (`main.rs` menjalankan seluruh perintah di
   thread itu; runtime `current_thread`). Uji: body 300 dan 1.100 tingkat
   di-capture dan dibandingkan (`normalize.rs`, `runner.rs`). `_server_messages` dan `_debug_messages` (string JSON
   berisi array string JSON) di-parse dua lapis; bila bentuknya bukan string, nilainya dibungkus `{"<bukan-string>": …}`
   supaya perbedaan tipe tetap terlihat. Token header `Allow` diurutkan (lihat "Path"), lalu `error_shape`
   dihitung dari body yang belum disamarkan.
2. **Masker.**
   - `exc` tingkat atas → `<EXC>` (isinya diabaikan, keberadaannya tetap dibandingkan; DEV-1).
   - v2: `errors[*].exception` (traceback penuh, `utils/response.py: report_error`) → `<EXC>` di body dan
     `raw` (DEV-1). Hanya `exception` langsung di elemen `errors` tingkat atas; `exception` v1 (baris terakhir
     traceback) tetap dibandingkan.
   - `Execution time: <angka> ms` (`database/database.py: Database.sql`, `debug=1`, format `{:.3f}`) →
     `Execution time: <MS>` di `_debug_messages[*]` dan `debug[*].message`, dan di mana pun di `raw` (M2-D12).
     Format angka selain tiga desimal tidak disamarkan. Teks SQL di sebelahnya tetap dibandingkan; langkah yang
     teks SQL-nya memang berbeda merujuk DEV-19.
   - `__frappe_exc_id` di mana pun → `<EXC_ID>`, juga di `raw`.
   - Nilai `sid` yang dikirim sisi itu → `<SID>`. `sid=Guest` tetap literal. `sha256(sid)` (`tabSessions.sid`,
     `sessions.py: sha256_hash`) → `<SID_HASH>`.
   - Capture ber-`secret` (mis. token CSRF) → `<NAMA>`.
   - Origin dan host sisi → `<ORIGIN>`, `<HOST>` (mis. `WWW-Authenticate: … http://<HOST>/.well-known/…`).
   - M3 (tahap S3), nilai per sisi:
     - `${uniq}` self-check (kedua nilai) → `<UNIQ>`;
     - IP klien → `<CLIENT_IP>`. Nilainya dipelajari dari `tabUser.last_ip` user skenario setelah login setup
       (`sessions.py: update_user_metadata`), hanya bila skenario punya `db_check` atau dbdiff: oracle melihat gateway
       docker (mis. `10.0.2.1`), Karat `127.0.0.1` (M2-D17). Runner mengingat IP terakhir per sisi; skenario tanpa
       login setup (Guest, token API) memakai IP itu, karena `last_ip` user lain yang ditulis login skenario sebelumnya
       ikut terlihat di dbdiff (Gerbang 3: `write/lifecycle/limited_token`). Skenario Guest `isolation: reset` yang
       membandingkan isi DB sebelum ada IP yang dipelajari (subset atau urutan run tanpa skenario ber-login dan dbdiff
       sebelumnya, mis. `write/auth/login_lockout` di subset W8) memicu probe: login dan logout Administrator ke kedua
       sisi sebelum reset skenario (`runner.rs:probe_client_ips`, K-M5-66 butir 5, G4-fix-h), lalu `last_ip`
       dibaca; tulisan login itu dipulihkan reset skenario. Berbatas: tetangga `[0-9A-Za-z.:]`
       memblok, jadi `10.0.2.15` atau `10.0.2.1:8000` tidak tersentuh;
     - nama DB sisi (dari `--oracle-db`/config site Karat) → `<DB>`, untuk pesan MariaDB yang memuatnya (1146
       `Table '<db>.tab…'`, 1292/4025 `` `<db>`.`tab…` ``; M3-D9). Berbatas identifier SQL.
   - M4 (tahap S3):
     - `ETag` file statis nginx (`ngx_http_set_etag`: `"<mtime hex>-<ukuran hex>"`, `W/` di depan bila dilemahkan
       gzip) → `"<MTIME>-<ukuran>"` (H7), **hanya** untuk request berkas unggahan `/files/…` dan `/private/files/…`
       (`normalize.rs: is_site_file_path`, `mask_file_etag`): berkas itu ditulis pada waktu berbeda per sisi, jadi
       hanya ukurannya yang dibandingkan. Aset `/assets/…` disalin dengan mtime tetap, jadi ETag-nya tetap dibandingkan
       utuh (`www/assets`). ETag bentuk lain (hash isi) tetap literal;
     - `traceback_html`: isi blok traceback halaman error website (`frappe/www/error.html`:
       `<div class="error-content hidden"><pre><code>…</code></pre>`, `website/page_renderers/error_page.py:ErrorPage`)
       → `<TRACEBACK>` di `raw` dan body, padanan masker `exc`. Bagian halaman lain tetap dibandingkan.
   - M5 (tahap S6, M5-D18 h): `calc_time` hasil zxcvbn (`frappe/core/doctype/user/user.py:test_password_strength`
     -> `result['calc_time'] = datetime.now() - start`, diserialkan `utils/data.py:format_timedelta`
     `H:MM:SS[.ffffff]`, bisa `9e-05`) → `<CALC_TIME>` di `body.message`/`body.data` dan `raw`
     (`normalize.rs: mask_calc_time`); key lain hasil zxcvbn tetap dibandingkan persis.
   - `volatile` (hanya self-check; `DIFFTEST_VOLATILE=always` juga untuk oracle vs Karat): kecocokan regex skenario →
     `<Sn>`, bernomor per sisi menurut urutan kemunculan pada walk ber-key terurut, bertahan selama skenario. Untuk
     nomor seri yang berbeda antar sisi self-check karena kedua sisi memakai counter yang sama. Oracle vs Karat
     membandingkannya literal: setelah pemulihan kedua counter sama. Regex harus spesifik (mis. `KTS-\d{5}(-\d+)?`);
     `--check` menolak regex yang cocok dengan string kosong.
3. **Token.**
   - Timestamp `YYYY-MM-DD HH:MM:SS[.f]` (juga dengan `T`) → `<TSn>`. Bernomor per nilai, sehingga relasi
     tetap terjaga: insert harus punya `creation == modified` di kedua sisi. Presisi ikut placeholder:
     `<TSn>` untuk 6 digit mikrodetik (format Frappe), `<TSn:s>` tanpa pecahan, `<TSn:fK>` untuk K digit,
     `<TSn:TK>` untuk pemisah `T`.
   - HTTP-date (`Expires` cookie, header `Last-Modified`/`Expires`/`Date`) → `<HTTPDATE>`. Pergeserannya antarsisi
     tetap dicek terhadap `ts_tolerance` seperti timestamp (cek pergeseran memakai nilai sebelum token; H7, uji
     `runner.rs: httpdate_header_with_tolerance`).
   - Nama hash → `<Hn>`. Bentuk nama v16: `frappe/model/naming.py: make_autoname("hash")` =
     `(_get_timestamp_prefix() + _generate_random_string(7))[:10]`, 10 karakter base32hex huruf kecil
     `[0-9a-v]`:
     - `_get_timestamp_prefix` = `request_part` + tiga karakter awalan waktu. `request_part` (karakter terakhir
       trace id `frappe.monitor`) kosong, karena `frappe.conf.monitor` mati di oracle (tidak ada header
       `X-Frappe-Request-Id`) dan Karat tidak punya monitor (S-HTTP-13). Awalan waktu = tiga karakter terakhir
       `b32hexencode((int(time.time() * 10) % 32**4).to_bytes(5, "big"))`, yaitu 15 bit terbawah desidetik saat
       nama dibuat. Putarannya 3276,8 detik (54,6 menit): karakter pertama berganti tiap 102,4 detik, kedua tiap
       3,2 detik, ketiga tiap 0,1 detik.
     - Tujuh karakter sisanya acak seragam (`_generate_random_string`: `b32hexencode(token_bytes(7))[:7]`).
     - Alfabet 10 angka + 22 huruf. Peluang per nama: tanpa angka `(22/32)^10` ≈ 2,4% (7,3% saat awalan waktu
       huruf semua); seluruhnya angka `(10/32)^10` ≈ 8,9e-6 (3,0e-4 saat awalan angka semua). Nama oracle dan
       Karat di langkah yang sama biasanya berbagi awalan waktu, karena request keduanya hanya berselang
       milidetik. Akibatnya kedua sisi tanpa angka di posisi yang sama ≈ 0,5% per pasangan saat awalan huruf
       semua.

     Aturan pengenalan (`normalize.rs`: `HashRule`, `paired_hashes`, `ReqWindow`):
     1. String yang **seluruhnya** berbentuk hash dan memuat huruf (10 karakter `[0-9a-v]`, atau 56 hex dari
        `frappe.generate_hash`) adalah hash. Kemunculannya di tempat lain di sisi yang sama (teks, `raw`) ikut
        dipetakan.
     2. Token di dalam teks yang berbentuk hash dan memuat angka **dan** huruf adalah hash. Kata biasa seperti
        `must-revalidate` atau `navigation` tidak disamarkan.
     3. Token yang sudah dipetakan `<Hn>` di langkah sebelumnya tetap hash, apa pun komposisinya.
     4. Pemasangan antarsisi untuk nama tanpa angka atau seluruhnya angka (K29, temuan Gerbang 5 G5-INT-2).
        Syarat: string di path yang sama dengan jumlah token yang sama, dan token `s` dan `t` di posisi yang sama
        berbentuk nama 10 karakter dan berbeda. Keduanya dikenali bersama bila:
        - masing-masing punya bukti di sisinya sendiri. Bukti = aturan 1–3, atau awalan waktunya cocok dengan
          **jendela request** langkah itu di sisinya: tiga karakter pertama, dibaca sebagai angka base32hex,
          jatuh di `[mulai − 2, selesai + 2]` desidetik modulo 32768. Waktu mulai dan selesai diukur runner
          sendiri (`http.rs: send`, sebelum koneksi dibuka dan sesudah body diterima), tidak dari header `Date`
          sisi yang diuji. Oracle (container) dan Karat memakai jam host yang sama;
        - paling sedikit salah satunya memuat huruf.

        Jendela hanya dipasang untuk respons dan `db_check` langkah itu. Langkah berikutnya dan dbdiff akhir
        skenario tidak memakai jendela; self-check berurutan memutar ulang jendela rekaman.
     5. Aturan lama tetap berlaku: token tanpa angka dipasangkan dengan hash berangka-berhuruf di posisi yang sama
        di sisi lain (tanpa syarat waktu).
     6. Khusus dbdiff penuh (K-G1-4, G1-INT-1; `dbdiff.rs: full_hash_evidence`): sebelum tabel pertama
        dinormalisasi, tiap sisi mengumpulkan bukti dari semua tabel yang checksum-nya berbeda. Bukti = nilai utuh
        kolom nama (`name`, `parent`, `deleted_name`, `reference_name`, `docname`, `document_name`,
        `attached_to_name`, `share_name`, `link_name`, `timeline_name`) yang berbentuk nama 10 karakter dan memuat
        huruf, hanya dari baris yang tidak ada persis sama di sisi lain, dikurangi token yang muncul literal di mana
        pun di dump sisi lain. Dengan begitu `tabDeleted Document.deleted_name` menjadi bukti untuk nama yang sama di
        `tabComment.subject` (`delete_doc.py: insert_feed`), apa pun urutan tabelnya. Fieldname skema (`references`,
        `parameters`), `tabSingles.field`, dan `defkey` tidak pernah menjadi bukti; angka 10 digit tetap literal.
        Uji negatif: `dbdiff.rs` `full_dbdiff_*` dan `full_hash_evidence_narrows_to_fresh_name_columns`.
        Nama hash seluruhnya angka di kolom `name` baris baru (gladi resik G4, oracle `tabActivity Log` `3902533522`)
        menjadi bukti bila awalan waktunya dikurangi `creation` baris itu (jam dinding zona situs) cocok ±2 desidetik
        dengan selisih yang sama dari paling sedikit tiga nama berhuruf baris baru di tabel dan sisi yang sama
        (`dbdiff.rs: timed_digit_names`, `full_timed_digit_evidence`; peluang angka bukan nama lolos ≈ 5/32768 per
        token, setara bukti jendela butir 4). Dua angka tetap tidak dipasangkan. Uji:
        `full_dbdiff_timed_digit_hash_name` (awalan tidak cocok dan pembanding kurang dari tiga tetap literal).
     7. Nama File (`core/doctype/file/file.py: File.autoname` = `frappe.generate_hash(length=10)`, 10 hex acak tanpa
        awalan waktu, seluruhnya angka ±0,9% per File; flake G2, review G2 E-1, gladi resik G4): nilai utuh key `name`
        objek File (`doctype` File atau key `file_url`/`file_name` sejajar, termasuk baris dbdiff `tabFile`) dan key
        `deleted_name` baris Deleted Document File (`deleted_doctype` File; File yang sudah dihapus hanya tersisa di
        sini) dipasangkan bila satu sisi 10 hex berhuruf dan sisi lain 10 angka (`normalize.rs: file_name_pair`,
        `is_file_object`, `is_deleted_file_row`). Sama untuk nilai parameter `fid` di teks (`?fid=`/`&fid=`,
        `File.unique_url` berkas privat, mis. HTML Text Editor sesudah `extract_images_from_html`; `fid_values`), yang
        muncul sebelum objek File-nya terlihat, untuk key `fid` termasuk di JSON tertanam (`Email Queue.attachments`,
        `communication/mixins.py: mail_attachments`), dan untuk unsur daftar pada key `attachments`
        (`communication/email.py: undo_email_send`; K-M6-140). Key/parameter lain dan DocType lain tetap literal. Dua angka 10 digit
        hanya dipasangkan sebagai `name` dokumen File yang utuh (`doctype` File di kedua sisi, bukan folder; `digit_file_names`,
        K-M6-144). Di dbdiff tabelnya yang menjadi bukti (`dbdiff.rs: digit_file_names`, K-M6-147): `name` baris `tabFile`
        yang bukan folder, dan `deleted_name` baris `tabDeleted Document` yang `data`-nya dokumen File itu juga; angka yang
        juga muncul di sisi lain gugur. Di tempat lain tetap literal.
        Uji: `regression_g2_all_digit_generate_hash_file_name`, `file_name_only_for_file_objects`,
        `generate_hash_file_name_negative`, `all_digit_file_name_in_deleted_document`,
        `all_digit_file_name_in_fid_text`, `all_digit_file_name_in_attachments_and_json_fid`,
        `two_all_digit_names_of_a_file_document`, `two_all_digit_file_names_in_a_dbdiff`.
     8. Nama baris child di JSON tertanam (G5 di S18b, run `20261213T030527Z` `write/report/save_report_admin`): string
        yang diawali `{`/`[` (≤ 1 MiB, mis. `data` Deleted Document = `doc.as_json()`) diurai, dan nilai `name` 10
        karakter `[0-9a-v]` di objek yang memuat `parent`, `parenttype`, dan `parentfield` menjadi bukti setara nilai
        utuh (butir 1), termasuk yang seluruhnya huruf atau angka: nama baris child selalu `make_autoname("hash")`
        (`model/naming.py: set_new_name`). Dulu nama child tanpa angka yang dibuat langkah sebelumnya dan baru tampil di
        Deleted Document tetap literal (batas di bawah). Objek lain di JSON tertanam tidak memberi bukti. Uji:
        `all_letter_child_name_in_deleted_document_json`.
     9. Nama baris child di `value` Property Setter `links_order`, `actions_order`, dan `states_order` (run gerbang M6
        `20261222T114350Z`): `customize_form.py: update_order_property_setter` menyimpan daftar `name` baris, jadi setiap
        unsur 10 karakter `[0-9a-v]` menjadi bukti, di barisnya sendiri maupun di `data` Deleted Document. `field_order`
        berisi fieldname dan tetap literal. Uji: `all_letter_child_name_in_property_setter_order`.

     Yang tetap dibandingkan literal:
     - Dua angka 10 digit di posisi yang sama (epoch detik, `_version_number`, counter, `(3000000000)`) tidak
       pernah dipasangkan.
     - Angka 10 digit melawan nama di sisi lain hanya dipasangkan bila awalan angka itu sendiri cocok dengan
       jendela sisinya.
     - Kata biasa tanpa angka (`navigation` vs `revalidate`) hanya dipasangkan bila **kedua** awalannya cocok
       dengan jendela masing-masing. Peluang token bukan-nama lolos bukti waktu adalah
       `(lebar jendela dalam desidetik + 5) / 32768` per token, sekitar 2e-4 untuk request 100 ms.

     Batas yang diketahui dan diuji:
     - Dua nama seluruhnya angka di posisi yang sama tetap literal. Peluangnya `(3,0e-4)^2` ≈ 9e-8 per pasangan
       saat awalan waktu angka semua.
     - Nama tanpa bukti komposisi yang pertama kali muncul di teks pada langkah **sesudah** langkah
       pembuatannya, tanpa pernah tampil sebagai nilai utuh, tetap literal (kecuali nama baris child di JSON
       tertanam, butir 8).
     - Dua kata biasa berbeda yang berbagi awalan tiga huruf (`navigation`/`navigating`) dan kebetulan cocok
       dengan jendela kedua sisi (≈ 2e-4 per langkah) tersamarkan.
     - Kunci urut dump (`hashless`, urutan H1) tetap hanya mengganti token yang memuat huruf. Nama seluruhnya
       angka hanya memengaruhi pemecah seri baris yang selain itu identik.

     Uji: `normalize.rs` `regresi_c6a2beb_*` (`desk/savedocs_errors` langkah 5: oracle `4818540434` vs Karat
     `481gk7vrfm`), `regresi_8e7d349_*` (`write/validate/mandatory` langkah 8: `gkmvcetbic` vs `gkmcksvobd`),
     uji negatif angka/kata/pemetaan/urutan, dan property test berseed `KARAT_NORMALIZE_SEED` (nama dibangkitkan
     menurut algoritme v16 dengan awalan waktu acak, sebagai nilai utuh dan di teks). Runner: `runner.rs`
     `request_window_is_evidence_for_hash_name_time_prefix`.
   - Nomor dibagikan menurut urutan kemunculan **per sisi**, dengan walk ber-key terurut (jadi tidak
     bergantung urutan emisi), dan bertahan selama satu skenario: `<H1>` di langkah 1 dan langkah 3 adalah
     dokumen yang sama.
   - **Nilai bersama tetap literal.** Token yang muncul di kedua sisi pada langkah yang sama tidak
     disamarkan: nama DocField, `creation` seed, dan nilai lain dari snapshot tetap dibandingkan persis.
     Pada self-check, dokumen yang dibuat sisi A dan B sama-sama terlihat di list kedua sisi, sehingga tetap
     literal dan sama.
   - **Pengecualian: timestamp baru yang kebetulan sama** (K-M6-25). Timestamp bermikrodetik yang terbentuk selama run
     dan tidak pernah sama di posisi sejajar tetap menjadi `<TSn>`. Kedua sisi berjalan serentak, jadi oracle dan Karat
     sesekali mencatat mikrodetik yang sama untuk baris yang berbeda (run gerbang M6 `20261222T114350Z`,
     `write/delete/disable_message`). Nilai snapshot, timestamp tanpa mikrodetik, dan nilai di posisi sejajar tetap
     literal. Uji: `same_microseconds_*` di `normalize.rs`, `run_time_without_zone` di `timeutil.rs`.

### error_shape

Akar virtual untuk ADR 0002 keputusan 3: bagian respons error yang wajib sama walau teks pesannya Tier B
(`normalize.rs: error_shape`). Dihitung untuk setiap respons, sebelum masker:

```text
{"status": 417,
 "exc_type": "ValidationError",          body.exc_type (v1) atau body.errors[0].type (v2)
 "exception": "frappe.exceptions.ValidationError",
                                         kelas di awal body.exception (v1) atau di baris exception
                                         traceback body.errors[0].exception (v2, blok traceback terakhir)
 "keys": ["exception", "exc_type", ...], body.$keys (urutan key body)
 "error_keys": ["type", "exception", ...],  body.errors[0].$keys (v2)
 "count": {"_server_messages": 1, "messages": 0, "errors": 0, "_debug_messages": 0, "debug": 0}}
```

Nilai yang tidak ada menjadi `null` (body bukan JSON: semua kecuali `status` dan `count`). Jumlah key yang tidak
ada adalah 0, dan `null` bila nilainya bukan array. Kelas diambil dari teks sebelum `: ` bila berbentuk nama
bertitik (`json.decoder.JSONDecodeError`, `MySQLdb.ProgrammingError`, `KeyError`), selain itu `null`. Langkah
Tier B menulis `expect_same: [error_shape, body, …]` dengan `deviation: DEV-23`: selisih teks menjadi `DEV`,
selisih `error_shape` tetap `FAIL`.

### Boot Desk

Body HTML yang memuat `frappe.boot = …;\n\t\t\tfrappe._messages` (`www/desk.html`) mendapat dua akar
tambahan (`normalize.rs:desk_boot`, docs/m1/boot.md §5.4):

- `boot`: JSON di antara kedua penanda, di-parse apa adanya (urutan key dan tipe tetap dibandingkan, D-11),
  lalu `from_cache`, `change_log`, dan `user.recent` dibuang dan `metadata_version` (string) menjadi
  `<METADATA_VERSION>`. Ketiga key pertama adalah varian cache `bootinfo` oracle (`sessions.py:get`): agen lain
  yang login sebagai Administrator membersihkan cache itu, jadi varian yang diterima tidak deterministik.
  `metadata_version` adalah hash acak per instans. `sitename` menjadi `<HOST>` lewat masker host biasa.
- `shell`: `raw` dengan JSON boot diganti `<BOOT>`, supaya HTML di luar boot (dan token CSRF tersamar lewat
  `capture` ber-`secret`) tetap dibandingkan byte demi byte tanpa terganggu urutan list boot.

Masker dan token (tahap 2 dan 3) berlaku juga untuk kedua akar ini. List boot yang upstream bentuk dari
`set()` (17 list `user.can_*`), dari `ORDER BY creation` dengan nilai kembar (`single_types`), atau dari
`os.listdir` (`desktop_icon_urls.*.*`) dibandingkan sebagai himpunan lewat `unordered` di skenario.

**Cek pergeseran timestamp.** Setelah path sama, timestamp mentah kedua sisi dipasangkan menurut posisinya
dan harus berselisih ≤ `ts_tolerance` (default 300 detik). Ini menangkap zona waktu yang salah (gaps G2,
geser 7 jam) walau keduanya sudah menjadi `<TSn>`. Path `unordered` tidak dicek.

## Normalisasi lingkungan

Selisih yang berasal dari lingkungan tempat proses berjalan, bukan dari perilaku Frappe atau Karat. Keputusan
orchestrator K12 dan K14 (docs/m3/handoff-keputusan.md bagian "Adendum orchestrator"): dinormalisasi di harness,
bukan diubah di Karat dan bukan DEV. Setiap aturan sempit (path atau tabel yang disebut) dan tetap mendeteksi item
yang hilang, item tambahan, dan isi yang berbeda.

### Urutan `os.listdir` (K12)

Upstream memakai urutan `os.listdir` untuk tiga nilai yang dibandingkan difftest:

| Nilai | Upstream | Karat |
| --- | --- | --- |
| key `__templates` meta form | `desk/form/meta.py:FormMeta.add_html_templates` | `karat-meta/src/form.rs` |
| baris `frappe.templates[...]` di awal `script` page | `core/doctype/page/page.py:Page.load_assets` | `karat-desk/src/misc/desk_page.rs:load_assets` |
| `desktop_icon_urls` boot | `boot.py:get_desktop_icon_urls` | `karat-desk/src/boot/keys.rs` |

Karat membaca direktori dengan `karat_core::apps::AppFiles::list_dir` (`std::fs::read_dir`), setara `os.listdir`
(keduanya `getdents64`, tanpa pengurutan). Di snapshot v3 hanya tiga direktori yang punya dua template HTML atau
lebih: `core/doctype/audit_trail` (2), `desk/page/desktop` (2), `printing/page/print_format_builder` (5).

**Temuan (8 Desember 2026, hanya baca).** Gerbang 2 menduga copy-up overlayfs di container oracle (`__pycache__`
ditulis setelah restart) mengubah urutan baca. Dugaan itu salah:

- Urutan `os.listdir` di kedua sisi adalah urutan hash htree ext4 (`dir_index`; half-MD4 dengan `s_hash_seed` per
  filesystem), bukan urutan pembuatan. Bukti: direktori baru di filesystem root (`/dev/nvme0n1p5`, tempat snapshot
  containerd `/var/lib/containerd/io.containerd.snapshotter.v1.overlayfs` berada) berisi nama file yang sama, dibuat
  dalam dua urutan berlawanan, memberi urutan yang persis sama dengan `os.listdir` oracle untuk kedua direktori
  (`print_format_builder`: `section, field, layout, sidebar, column_selector`; `audit_trail`: `audit_trail,
  audit_trail_rows_added_removed`). Uji yang sama di `/home` (`/dev/nvme0n1p2`, tempat `var/apps`) memberi urutan
  `ls -f var/apps/...` (`layout, column_selector, sidebar, field, section`; `audit_trail_rows_added_removed,
  audit_trail`). Ekstraksi ulang tar dari container (`scripts/karat-env.sh`) tidak mengubahnya.
- Copy-up tidak mengubah urutan relatif file lapisan bawah. Direktori merged overlayfs (`fs/overlayfs/readdir.c:
  ovl_dir_read_merged`, `ovl_fill_lowest`) mengurutkan entri lapisan terbawah menurut readdir lapisan itu, lalu entri
  yang hanya ada di lapisan atas. `os.listdir` `audit_trail` di container memang berakhir dengan `__pycache__`, dan
  direktori yang tidak di-copy-up (`print_format_builder`, tidak ada di `docker diff`) berbeda juga.
- Copy-up `audit_trail` terjadi 8 Des 05:11:35Z (12:11 WIB; mtime direktori dan `__pycache__` di container), sebelum
  CI hijau terakhir `8f1196d` (15:20 WIB) yang meluluskan kedua langkah. Jadi copy-up bukan penyebab perubahan.
- Mengapa kedua urutan sama sebelum reboot 16:46 WIB tidak bisa dibuktikan dengan akses baca saja: kernel sama
  (`6.8.0-149` sebelum dan sesudah, `last -x`), reboot bersih, container sama (dibuat 04:54Z, hanya di-restart), dan
  tidak ada rekaman urutan sebelum reboot (`/tmp` dibersihkan saat boot; log CI hanya PASS/FAIL). Memeriksa hash seed
  superblock (`dumpe2fs -h`) butuh akses root.

Kesimpulan: urutan `os.listdir` adalah sifat filesystem host (dan keadaannya), bukan sifat Frappe atau image oracle.
Merekam urutan oracle untuk ditiru Karat ditolak (tidak portabel ke host atau disk lain, dan sudah terbukti berubah
pada host yang sama), sesuai K12.

**Opsi langkah `listdir_order`** (`crates/karat-difftest/src/listdir.rs`, dipasang runner setelah `ignore`, sebelum
masker; berlaku di kedua sisi, juga self-check):

```yaml
listdir_order:
  - { path: "body.docs[0].__templates", form: keys, source: "desk/form/meta.py:FormMeta.add_html_templates" }
  - { path: "body.docs[0].script", form: js_templates, source: "core/doctype/page/page.py:Page.load_assets" }
```

- `form: keys`: key objek di path diurutkan menurut code point. Tidak rekursif. Isi setiap key tetap dibandingkan.
- `form: js_templates`: hanya deret baris `frappe.templates["<nama>"] = '<html>';\n` di AWAL string yang diurutkan
  (`bundler.py:html_to_js_template` menulis satu baris per template karena `scrub_html_template` merapatkan
  whitespace; `load_assets` menambahkannya di depan `script`). JS page sesudahnya tetap apa adanya.
- `raw` ikut ditulis ulang: member objek atau potongan baris (dipotong di escape `\n`) dipindah di teks JSON aslinya,
  sehingga pemisah, spasi, escape, dan isi lain tetap dibandingkan byte demi byte.
- Template yang hilang, template tambahan, isi template yang berbeda, dan JS page yang berbeda tetap FAIL (uji unit
  `listdir::tests::*_still_detect_*`, `runner::tests::listdir_order_end_to_end`).
- Nilai di path yang bukan objek/string (selain `null` atau path yang tidak ada) membuat langkah FAIL walau
  ber-`deviation`.
- `--check`: path berakar `body` tanpa `$keys`/`$len` (`[*]` boleh), entri tidak ganda atau bersarang, `source` wajib
  `path:fungsi` upstream, bukan langkah `HEAD`.

Pemakaian: `read/getpage_variants` langkah 7 (`print-format-builder`) dan 15 (`DESKTOP`, urutannya kini kebetulan
sama), dan `read/meta/getdoctype_all_1` langkah Audit Trail (dibangkitkan dari `listdir_order` per DocType di
`crates/karat-difftest/matrix/read-meta.yaml`). `desktop_icon_urls` boot sudah memakai `unordered`.
`read/getpage_desktop` dan `desk/after_desk_load` (langkah `getpage desktop`) juga mengambil page `desktop` (dua
template, `desktop.html` dan `desktop_icons.html`) dan memakai anotasi yang sama sejak K21 (S15, 10 Des 2026; urutannya
saat itu kebetulan sama di kedua sisi, oracle hidup vs Karat lulus).

### `tabSessions` di dbdiff penuh (K14)

Gerbang 2 (8 Desember 2026): setelah suite tersisa dua sesi Administrator per sisi, dan dbdiff penuh gagal karena
`tabSessions` saja walau semua skenario lulus. `karat-difftest dbdiff` berjalan sebagai proses terpisah, sehingga
masker runner tidak ada: `<SID_HASH>` hanya dibuat dari cookie yang dilihat runner skenario, dan `<CLIENT_IP>` dbdiff
penuh hanya dari `tabUser.last_ip` yang ada di satu sisi. Selisihnya `sid` (`sessions.py: hash_sid`, sha256 sid acak),
`session_ip` di `sessiondata` (`frappe.local.request_ip`, `Session.start`/`Session.update`: oracle melihat gateway
docker `10.0.2.1`, Karat `127.0.0.1`), dan urutan baris: tabel tanpa `creation`/`name` diurutkan menurut semua kolom,
termasuk `sid` yang acak, sehingga sesi yang dipasangkan bisa berbeda dan nomor `<TSn>` bergeser.

Aturan `full` di `scenarios/write/dbdiff.yaml` (`crates/karat-difftest/src/dbdiff.rs: FullRule`, dipakai `full_table`,
tidak dipakai dbdiff skenario; `--check` menolaknya di tabel selain `tabSessions`):

```yaml
tabSessions:
  full:
    number_columns: { sid: SID }                          # <SID1>, <SID2>, ... per sisi
    json_keys: { sessiondata: { session_ip: CLIENT_IP } } # "session_ip":"<CLIENT_IP>"
```

- `number_columns`: kolom tidak ikut menentukan urutan baris (`db::finish_neutral`), jadi baris berurut menurut `user`
  lalu `sessiondata` (diawali `creation`, kronologis), sama di kedua sisi. Sesudah diurutkan, nilainya diganti
  `<SIDn>` menurut urutan baris; sid yang sama di dua baris mendapat nomor sama (tetap terlihat).
- `json_keys`: hanya nilai string tidak kosong `session_ip` yang diganti; key lain, format teks JSON, `null`, dan
  string kosong tetap dibandingkan.
- Timestamp di `sessiondata` (`creation`, `last_updated`) dan kolom `lastupdate` menjadi `<TSn>` lewat token biasa
  (tahap 3 "Normalisasi"), jadi relasinya tetap dibandingkan (mis. `creation` = `last_updated` di satu sisi saja).
  `csrf_token` (56 hex, `sessions.py: generate_csrf_token`) menjadi `<Hn>`.
- `user`, `status`, `ipaddress`, isi `sessiondata` lain, dan jumlah baris tetap dibandingkan: sesi tambahan, user
  berbeda, status berbeda, dan key `sessiondata` berbeda tetap FAIL (uji unit `dbdiff::tests::full_sessions_rule_*`,
  `full_rule_only_in_full_dbdiff_and_only_tabsessions`).

Verifikasi (8 Desember 2026, dua DB pribadi dari snapshot, Karat `karat serve`): `karat_m3s18` (klien 127.0.0.1) dan
`karat_m3s18_copy` (bind dan klien 127.0.0.2), urutan sesi sama (dua login Administrator, satu `user_limited`,
`get_logged_user`, logout satu sesi). Sebelum aturan: berbeda 1 tabel (`tabSessions[*].sid`). Sesudah: 317 tabel,
berbeda 0, LULUS. Satu login `user_perm` tambahan di salah satu DB: `tabSessions` (baris tambahan), `tabActivity Log`,
dan `tabUser` dilaporkan. Verifikasi oracle vs Karat dilakukan Gerbang 3 (run berpemulihan).

## Atribusi log D-4 dan ringkasan run (M4)

Tahap S3 (docs/m4/plan.md H5, H11, M4-D3; `crates/karat-difftest/src/logattr.rs`, `report.rs`):

- **H5 `--karat-log`.** Stub D-4 Karat menulis `NotImplementedError: Karat M1: …` ke log server (tracing JSON,
  `karat_http::pipeline`). Respons stub bisa kebetulan sama dengan oracle setelah normalisasi, atau galatnya terjadi
  di luar respons (job after-commit), jadi log dibaca per langkah: ekor log dicatat sebelum dan sesudah tiap langkah,
  ditambah sekali lagi di akhir skenario sesudah penghalang log O5 (bagian "Penghalang log H5 (O5)"; jalan kembali
  jeda 200 ms). Baris sebelum langkah pertama (login persiapan) diatribusikan ke langkah pertama `[persiapan
  skenario]`, baris di antara dua langkah (efek asinkron) ke langkah sebelumnya `[sesudah langkah]`, sisa akhir
  skenario ke langkah terakhir. Baris diringkas `<METHOD> <path>: <galat>` (≤ 400 byte).
- **Ketegasan** (M4-D3): `--milestone` ≥ M4 dan skenario bergerbang: langkah menjadi FAIL dengan baris `GAGAL
  D4-LOG: …`; langkah ber-`deviation` tetap DEV dengan baris `D4-LOG (dimaafkan DEV-n): …`; log yang tidak terbaca
  juga menggagalkan langkah pertama. Selain itu (gerbang < M4, atau skenario di atas gerbang) baris `D4-LOG
  (laporan): …` tanpa mengubah status. Uji paralel (`karat-difftest parallel`) dan property test tidak diatribusikan.
  Run oracle vs Karat dengan `--milestone` ≥ M4 tanpa `--karat-log` (mis. `DIFFTEST_KARAT_LOG=0` terwaris yang dibuang
  `scripts/difftest.sh`) ditolak sebelum run (exit 2, review G4 C-2), kecuali `--property-only`; self-check tidak.
- **Ringkasan run** dicetak terpisah dari ringkasan lulus/gagal:
  - `Log D-4 Karat (H5): N baris di M skenario: <skenario> (n), …` (bila `--karat-log` aktif; maksimum antar-putaran);
  - `5xx (H11, E-18): 501 Karat a, 5xx khusus Karat b, 5xx tiruan oracle c`, lalu satu baris per langkah
    `skenario#n nama [statusA/statusB]`. 501 sisi B; 5xx khusus Karat = sisi B ≥ 500 dan oracle < 500; tiruan oracle
    = kedua sisi ≥ 500 (masukan laporan Gate 2 dan E-18);
  - `Durasi per direktori: <dir> <detik>s (<jumlah>), …; total …` (direktori = nama skenario tanpa segmen terakhir;
    G9, anggaran CI M4-D3). `--only desk/` membatasi run ke suite Desk.
- `DIFFTEST_SUMMARY_OUT=FILE` menulis ringkasan mesin `kunci<TAB>nilai`: `ok`, `gate`, `scenarios`, `failed_gating`,
  `above_gate`, `above_gate_passed` (skenario unik di atas gerbang yang lulus di semua putaran), `d4_mode` (`on` bila
  atribusi H5 aktif, `off` bila tidak; dibaca `scripts/ci.sh:d4_mode`, review G4 C-2), `d4_lines`,
  `karat_501`, `karat_only_5xx`, `mimic_5xx`, `seconds`, lalu `dir<TAB><direktori><TAB><detik><TAB><jumlah>`.
  Dibaca `scripts/ci.sh` (history `difftest:di-atas-gerbang`, `difftest:d4-log`, `difftest:5xx`; dulu juga
  `difftest:m4`, dihapus S18).

## Oracle hidup bersama (M4)

Agen paralel M4 memakai oracle yang sama (docs/m4/plan.md M4-D4, M4-D21; tahap S2 dan S3):

- **Sejak M5 (S2, M5-D5 k/l, M5-D18 h butir 1):** `oracle_window_begin` menulis penanda kotor `<kunci>.dirty` (label,
  token, waktu, `prev=` jendela sebelumnya yang tidak selesai) sebelum tulisan pertama; hanya `oracle_dirty_clear`
  (di dalam jendela sendiri, sesudah langkah akhir M5-D5 a lulus) yang menghapusnya, bukan `oracle_window_end`. Selama
  penanda ada, `oracle_lock_shared` dan `karat-difftest` (`guard::acquire_shared`, `GuardError::Dirty`) gagal
  "oracle kotor" walau penahan jendela sudah mati; agen gerbang yang melanjutkan memulai dari langkah pemulihan.
  `restore_oracle`, `reset_oracle_files`, dan `flush_oracle_cache` di luar jendela kini gagal `TIDAK-DIJALANKAN`
  (`require_oracle_window`), begitu juga `fsrestore::reset_files` sisi proyek compose `karat-oracle` dan
  `dbdiff::reset_db`/`reset-db` atas DB bukan `karat_…` (`fsrestore::guard_live_oracle`). Penjaga counter (M5-D21)
  menambah jumlah Custom Field, Property Setter, User, Role, Has Role, Custom DocPerm dan `skema tabKT* (sidik)`; crc
  ringkasan seed memuat `_liked_by`, `_comments`, `_user_tags`, `_assign` (ditulis tanpa `modified`); jenis `info`
  (lonceng `seen`, `desk_theme`, Notification Log per `for_user`, sesi user seed) dicetak bila berubah tetapi tidak
  menggagalkan.

- **Kunci** `/tmp/karat-oracle.lock` (`KARAT_ORACLE_LOCK` hanya untuk uji). Pemakai biasa memegang kunci bersama:
  `scripts/difftest.sh` (semua mode kecuali `--check`, lewat `scripts/harness.sh: oracle_lock_shared`) dan
  `karat-difftest` sendiri bila memanggil oracle (run skenario atau self-check oracle, `dbdiff`, `parallel --target
  oracle`, `counters`; `File::try_lock_shared` dengan tunggu `ORACLE_LOCK_WAIT`). Jendela gerbang
  (`oracle_window_begin`/`oracle_window_end`, kunci eksklusif) menunggu semua kunci bersama lepas. Perintah di dalam
  jendela membawa token `KARAT_ORACLE_WINDOW` dan tidak mengambil kunci bersama. Proses `karat serve` tidak mewarisi
  kunci (`start_karat`).
- **Penjaga counter** (`scripts/difftest.sh`, M4-D21 c): bila oracle tidak dipulihkan run itu (`DIFFTEST_RESTORE=0`
  atau `karat`) dan oracle disentuh (oracle vs Karat, self-check oracle), `karat-difftest counters --out` merekam
  counter sebelum skenario dan `--compare` sesudahnya; bergeser = exit 1 dengan daftar entri (`tabSeries `KT-`: 2 ->
  3`, `(baru) -> 1` untuk kunci seri baru, `rows `Dashboard Settings (jumlah baris)`: 0 -> 1`). Pelanggaran dipulihkan
  hanya di jendela gerbang berikutnya. Sejak G3-fix-h penjaga yang sama juga berjalan di `karat-difftest` sendiri: run
  skenario yang memakai oracle hidup dengan `--oracle-db` (DIFFTEST_ORACLE_DB) dan tanpa `DIFFTEST_RESTORE=all`
  mencetak "penjaga counter/seed oracle hidup: N entri direkam" lalu gagal "counter/seed oracle bergeser" sesudah suite
  bila ada yang berubah (agen yang memanggil `karat-difftest --only-exact` langsung ke oracle hidup ikut terjaga bila
  mengisi `--oracle-db`).
- **Penjaga seed** (review G3 A-5, insiden S9 `kt4-report-limited`): `counters` juga merekam jenis `seed`, satu entri
  per tabel seed (`tabKT %`, Report, User Permission, DocShare, Number Card, Custom Icon; sejak K-M5-28 juga seed v5
  di luar `tabKT*`: Comment, Communication, Document Follow, ToDo, Version, User Group, User Group Member, Session
  Default), bernilai `<ada>/<terdaftar> <BIT_XOR(CRC32(name|modified))>` atas dokumen snapshot di
  `crates/karat-difftest/data/seed-docs.txt`, ditambah jenis `rows` "User Permission (jumlah baris)". Skenario shared
  yang menyimpan atau menghapus seed lewat method apa pun (`save_report`, `delete_items`, `frappe.client.save`, PUT
  resource) lolos perbandingan antarsisi karena kedua sisi menulis hal yang sama, tetapi penjaga melihat `seed
  `tabReport`: 12/12 449826339 -> 12/12 567471697` atau `seed `tabKT Simple`: 46/46 … -> 45/46 …`. Dokumen `e2e-`
  dan nama hash buatan agen tidak ada di daftar, jadi tidak memicu penjaga. `--check` tidak menolak bentuk ini secara
  statis (langkah tulis atas seed yang memang diharapkan DITOLAK, mis. `save_report_limited_reject`, sah); penjaganya
  saat run. Penjaga counter Playwright (`e2e/tests/global-setup.ts`, `TARGET=oracle` di luar CI) memakai daftar dan
  rumus yang sama. Perluasan K-M5-28 (review G1 G1E-3): v16 `comment.py:update_comment_in_doc` hanya menaruh
  `{"name"}` di `_comments` induk, jadi isi Comment seed yang diubah dulu tidak terlihat di ringkasan induk; kini semua
  baris snapshot tabel di atas ikut daftar (baris baru buatan agen tidak), sedangkan tabel yang ditulis pemakaian biasa
  (`tabUser` saat login, `tabDashboard Chart.last_synced_on`, Workspace, DefaultValue, folder File) tetap di luar.
  Seperti `tabKT*`, yang terlihat adalah jalur Frappe (simpan memperbarui `modified`, hapus mengurangi `<ada>`); `UPDATE`
  SQL langsung tanpa `modified` di luar jangkauan penjaga.
- **Daftar tolak `--check`** (M4-D21 d): `crates/karat-difftest/data/counter-doctypes.txt` (dibangkitkan
  `counter-doctypes` dari DB snapshot: autoname `naming_series:`, `format:` ber-`#`, autoname ber-`#`,
  autoincrement, DocType ber-Document Naming Rule, Property Setter `autoname`, induk tabel anak ber-counter, dan
  Address; Single dikecualikan). Skenario `isolation: shared` ber-milestone M4 ke atas yang menyisip langsung ke
  DocType di daftar itu (`POST /api/resource/<DT>`, `POST /api/v2/document/<DT>`, `frappe.client.insert`/`insert_many`,
  `savedocs` dokumen baru) ditolak `--check`; skenario sebelum M4 dicetak sebagai warisan (ke oracle hanya dalam
  pemulihan). Sejak G1-fix (review G1 B-5) aturan warisan itu ditegakkan saat run: bila oracle hidup ikut run (oracle
  vs Karat atau self-check oracle) dan `DIFFTEST_RESTORE` bukan `all`, skenario warisan dilaporkan `TIDAK-DIJALANKAN:
  menyisip ke DocType ber-counter (M4-D21 d) di oracle hidup yang tidak dipulihkan` tanpa request apa pun (gagal, sama
  dengan `isolation: reset` tanpa pemulihan). Bentuk sisip lain ditangkap penjaga counter.

## db_check

`{table, where, columns}`: `columns` (opsional) membatasi dump ke kolom yang disebut (urutan tabel), untuk
kolom yang memang ditulis langkah itu ketika kolom lain berbeda antar deployment (mis. `tabUser.last_ip`,
`last_active`). Kolom yang tidak ada di tabel adalah error.

Dump lewat protokol teks MariaDB, jadi nilainya persis teks server (`decimal(21,9)` → `1000.500000000`,
`datetime(6)` lengkap). Kolom menurut urutan tabel. Hasilnya array objek yang dimasker (masker nilai sisi di atas,
termasuk `<SID_HASH>`, `<CLIENT_IP>`, `<UNIQ>`, `<DB>`, `volatile`), dinormalisasi, dan dibandingkan seperti body
(`db[tabKT Simple][3].qty: …`). Oracle dibaca sebagai root lewat `127.0.0.1:3320`. DB Karat dibaca dengan kredensial
site.

**Urutan baris** (H1, docs/m3/suite.md G1). Baris child berbagi `creation` induknya dan `idx` bisa ganda
(`frappe.client.insert`), jadi `ORDER BY creation, name` memecah seri dengan nama hash acak per sisi. Urutannya kini:

1. SQL `ORDER BY creation, parenttype, parentfield, idx, name` (kolom yang ada; tabel tanpa `creation` maupun `name`,
   mis. `tabSingles`, diurutkan menurut semua kolom). Kolom kunci tetap dibaca walau tidak disebut `columns`.
2. Urut ulang stabil dengan kunci `(creation, parenttype, parentfield, idx angka, isi baris tanpa hash)`. "Isi baris
   tanpa hash" adalah nilai kolom terpilih (sesudah dekripsi dan masker sisi) dengan setiap token berbentuk nama hash
   diganti `<H>`. Nama hash hanya memecah baris yang selain itu identik.

**`settle: <ms>`** (1..5000, M3-D12; H5). Untuk tulisan asinkron oracle: hapus dokumen meng-enqueue
`delete_dynamic_links` setelah commit (`model/delete_doc.py`), dan worker RQ oracle menghapus Version, Comment, ToDo,
DocShare, dan lainnya ±0,1–3 detik setelah respons (gaps V12). Sejak peralihan `KARAT_JOBS_BACKEND=redis` (M5 S10)
Karat juga menjalankannya di `karat worker` sesudah respons; runner menunggu kedua antrean (bagian "Worker Karat dan
antrean job"). Dengan `KARAT_JOBS_BACKEND=inline` Karat menjalankannya sinkron sebelum respons (DEV-29).
Runner lebih dulu menunggu antrean job oracle idle, lalu mengulang dump tiap 250 ms sampai kedua sisi sama atau
waktunya habis:

- Antrean idle berarti dua pembacaan berturut-turut (jeda 200 ms) bernilai nol: jumlah panjang list `rq:queue:*`
  (termasuk `…:intermediate` RQ 2.x), anggota `rq:wip:*`, dan bila keduanya kosong `rq:job:*` yang masih `queued`
  (K-M6-122). Dibaca lewat `docker compose -p karat-oracle exec -T
  redis-queue sh -c …` dengan perintah baca saja (`SCAN`, `TYPE`, `LLEN`, `ZCARD`, `HGET`), batas 15 detik per panggilan.
  Bagian ketiga diperlukan karena worker RQ 2.6 dengan beberapa antrean memakai `BLPOP`, sehingga job sempat keluar
  dari antrean sebelum tercatat di `rq:wip:*`; di host yang sibuk celah itu terukur 408 ms.
- Tanpa menunggu antrean, keadaan antara yang kebetulan sama di kedua sisi (mis. Version belum terhapus di keduanya
  pada self-check) akan lolos sebagai "sama".
- `settle` mengikat antrean Karat dan perbandingan dump. Antrean oracle ditunggu paling lama 60 detik
  (`DEFAULT_RESET_JOBS_SETTLE`, K-M6-27), juga sebelum dbdiff: lamanya bergantung pada beban mesin, dan di self-check satu
  worker RQ menjalankan job kedua sisi. Menunggu lebih lama tidak melonggarkan perbandingan.
- Antrean yang belum idle saat waktu habis, atau pembaca antrean yang gagal (mis. docker tidak bisa dipakai),
  menggagalkan langkah dengan alasannya. `DIFFTEST_ORACLE_JOBS=off` mematikan penantian (hanya ulang dump);
  `DIFFTEST_ORACLE_COMPOSE` mengganti nama proyek compose.
- Selisih yang masih ada setelah waktu habis dilaporkan dengan baris `masih berbeda setelah settle N ms`.
- Skenario dengan `db_diff: { mode: off, … }` tidak menunggu antrean di akhirnya. Karena itu skenario ber-dbdiff berikutnya
  yang tanpa reset menunggu antrean sebelum potret awalnya (K-M6-50, `Runner::leave`); antrean yang tidak pernah idle
  menggagalkan skenario itu dengan `job skenario sebelumnya: …`. Sesudah skenario yang sudah menunggu tidak ada pembacaan
  tambahan.
- `--check` mewajibkan `settle` di setiap `db_check` skenario `write/delete/**`.
- Tick scheduler oracle (gladi ulang G4, R2 `20261220T004710Z`): skenario yang memanggil `activate_scheduler`
  (`scenario::scheduler_reason`, di M5 hanya `write/jobs/scheduled_job_type_stop`) membiarkan `enable_scheduler` 1
  sampai reset skenario berikutnya. Tick `bench schedule` oracle (`frappe/utils/scheduler.py: sleep_duration`, 240 detik
  selaras jam dinding) yang jatuh di jendela itu meng-enqueue ±40 `run_scheduled_job`, sehingga dbdiff gagal "antrean
  job oracle belum idle" dan tulisan job hanya ada di satu sisi. Sesudah reset skenario seperti itu (scheduler mati
  lagi; self-check: sesudah reset fase A) runner menundanya bila tick berikut kurang dari 30 detik lagi atau tick
  terakhir belum 8 detik berlalu (`runner::scheduler_tick_wait`, paling lama 38 detik). Setiap tunda dicetak (`jeda
  tick scheduler oracle sebelum …`) dan dijumlah di ringkasan run (`jeda tick scheduler oracle (aktivasi scheduler,
  antrean Email Queue/Prepared Report): N kali X dtk`). Tidak ada perbandingan yang dilonggarkan. Sejak M6 S3 jeda yang
  sama berlaku untuk skenario yang menulis Email Account, Email Queue, atau Prepared Report (termasuk
  `make_prepared_report`): barisnya dikerjakan job terjadwal oracle (`frappe/hooks.py: scheduler_events`:
  `email.queue.flush`, `retry_sending_emails`, `expire_stalled_report`).

**`decrypt: [kolom]`** (H7, M3-D17). Kolom berisi token Fernet (`__Auth.password`, IV dan waktu acak per sisi, DEV-2)
didekripsi dengan `encryption_key` site (`karat_auth::crypto::fernet_decrypt`, port `utils/password.py: decrypt`)
sebelum diurutkan dan dibandingkan, jadi plaintext yang dibandingkan. `NULL` dilewati. Token yang gagal didekripsi
dibiarkan dan langkah gagal dengan baris `decrypt … baris N: InvalidToken`; ini berlaku juga bila kedua sisi
sama-sama gagal. Filter baris hash password user (`encrypted = 0`) lewat `where`. Kunci dicari sekali per run:

1. `DIFFTEST_ENCRYPTION_KEY`;
2. config site Karat `DIFFTEST_KARAT_SITES` (bawaan `var/sites-difftest`) dengan host `DIFFTEST_KARAT_HOST` (bawaan
   `karat.localhost`);
3. `site_config.json` oracle lewat `docker compose exec -T backend cat` (hanya baca).

Kedua sisi memakai kunci yang sama: `scripts/karat-env.sh` menyalin kunci oracle (M2-D19).

Tabel penuh hanya sama bila kedua DB baru dipulihkan dari snapshot dan menerima tulisan yang sama, karena
itu `make difftest` memulihkan keduanya. Pada self-check kedua sisi membaca DB yang sama. Skenario tulis M3 selalu
memfilter `db_check` dengan nama/judul tangkapan atau `${uniq}` (lihat "Data tulis (M3)").

## redis_check (M5, G2-fix-c)

Permintaan handoff-s09 bagian 3 (syarat S9 "skenario 5xx memeriksa antrean Redis, bukan `tabError Log`"):

```yaml
redis_check:
  - { key: "insert_queue_for_Error Log", delta: 1 }   # kind: list (LLEN, bawaan) atau zset (ZCARD)
```

Runner membaca jumlah elemen `<db_name>|<key>` (awalan `frappe/utils/redis_wrapper.py:RedisWrapper.make_key`) di Redis
sisi itu sebelum dan sesudah langkah, hanya dengan `LLEN`/`ZCARD`, lalu membandingkan SELISIHNYA: `delta: same` (bawaan)
= selisih kedua sisi sama, angka = selisih kedua sisi tepat sebesar itu. Sumber per sisi (`runner::RedisSource`,
dipasang `main.rs`): OE lewat TCP ke `DIFFTEST_ORACLE_REDIS` (cache dan antrean satu Redis), Karat lewat TCP ke
`redis_cache` site Karat (6320) dengan awalan DB Karat, oracle hidup lewat `docker compose exec redis-cache redis-cli`
hanya di dalam jendela oracle (di luar jendela langkah gagal `TIDAK-DIJALANKAN`). Oracle vs Karat (O4): pembacaan kedua
sisi mengapit request serentak; berurutan dan self-check: pembacaan mengapit request sisi itu saja (self-check merekam
selisih per sisi). Galat baca = beda; `deviation` memaafkan selisihnya seperti `db_check`. `--check`: kunci tidak
kosong, ≤ 200 byte, tanpa karakter kontrol, kutip tunggal, atau glob; kunci RQ `rq:*` (tanpa awalan DB) ditolak;
pasangan `key`/`kind` unik; `delta` angka |n| ≤ 10.000; `${var}` boleh, tanpa tangkapan langkah yang sama. Uji:
`runner::tests::redis_check_difference_per_side`, `compare_redis_read_error_is_reported`,
`scenario::tests::redis_check_is_validated`. Dipakai `write/jobs/error_log_insert_limited` langkah 4.

## Langkah realtime (socket.io polling, H4)

Tahap S4 M4 (docs/m4/plan.md S4 H4, M4-D1, M4-D12). Kode: `crates/karat-difftest/src/sio.rs`; skema langkah
`realtime` di `scenario.rs:RealtimeStep` (S3), titik panggil `runner.rs:run_realtime` -> `sio::run_step`.

```yaml
  - name: update terlihat di room doc dan doctype
    request: { method: PUT, path: "/api/resource/KT Simple/${n}", json: { qty: 2 } }   # pemicu
    realtime:
      as: user_limited@example.com      # opsional; kosong = user skenario, Guest = tanpa sesi (cookie sid=Guest)
      subscribe:                        # di-emit berurutan setelah CONNECT, tanpa ack
        - [doc_subscribe, KT Simple, "${n}"]
        - [doctype_subscribe, KT Simple]
      expect_events: [doc_update, list_update]   # nama event yang dikumpulkan; kosong = semua
      require: [doc_update, list_update] # wajib tiba di setiap sisi (B-1); langkah negatif: expect_none: true
      # forbid: [doc_viewers]           # K-G3-7: tidak boleh tiba (bersama require; tunggu within_ms penuh)
      match: ["${n}"]                   # hanya event yang teks JSON argumennya memuat semua string ini (M4-D14)
      within_ms: 3000                   # 1..15000, bawaan 2000, dihitung sejak respons pemicu
    expect_same: [status, realtime]
```

Per sisi `sio::run_step` membuka satu klien engine.io v4 **transport polling** (tanpa websocket, tanpa dependency
baru) ke namespace `/<Host>` dengan header `Origin` = origin sisi (socket.io oracle menolak Host != Origin) dan
cookie sesi `as` (login runner dengan jar terpisah, logout sesudah langkah):

1. handshake `GET /socket.io/?EIO=4&transport=polling`, lalu `POST 40/<ns>,` dan tunggu ack `40/<ns>,{"sid"}`
   (paling lama 10 detik; `44` connect_error menggagalkan langkah dengan isinya);
2. setiap `subscribe` di-emit sebagai `42/<ns>,[...]`, diikuti jeda `DIFFTEST_SIO_GAP_MS` (bawaan 400 ms) termasuk
   sesudah yang terakhir. Handler subscribe Node tidak memanggil ack, dan izinnya dicek lewat loopback HTTP
   `frappe.realtime.has_permission` yang bisa `ECONNRESET` bila beruntun (docs/m4/realtime.md jebakan 15). Jeda
   dipusatkan di sini, bukan di skenario;
3. request langkah dikirim sebagai pemicu. Event yang tiba sebelumnya (balasan subscribe, event agen lain) dibuang;
4. event sesudah pemicu yang lolos `expect_events` dan `match` dikumpulkan sampai `within_ms` setelah respons, atau
   berhenti dini bila semua `expect_events` dan jumlah di `count` sudah tiba, dan selama `DIFFTEST_SIO_QUIET_MS` (bawaan
   500; `0` = selalu tunggu penuh) tidak ada event cocok baru. Langkah ber-`forbid` tidak pernah berhenti dini (K-G3-7);
5. asersi per sisi: setiap nama `require` sudah tiba, langkah `expect_none` tidak menerima event apa pun yang lolos
   saringan, tidak ada nama `forbid` yang tiba sejak ack CONNECT (`sio::check_forbidden_before_trigger` untuk fase
   subscribe, `sio::check_arrivals` sesudah pemicu), dan jumlah di `count` tercapai; bila tidak, langkah gagal di sisi itu
   dengan pesan `realtime require:`, `realtime expect_none:`, `realtime forbid:`, atau `realtime count:` (review G1 B-1,
   K-G3-7, K-M6-66);
6. socket ditutup (`41/<ns>,` lalu `1`).

Hasilnya akar path `realtime`: array `{"event": <nama>, "data": <argumen>}` urut kedatangan (satu argumen apa
adanya, tanpa argumen `null`, lebih dari satu sebagai array). Normalisasinya sama dengan body (nama hash `<Hn>`,
timestamp `<TSn>`, `<UNIQ>`), dan path `realtime` hanya sah di langkah ber-`realtime`. Ping engine.io (`2`)
dibalas `3` kapan pun, termasuk ping Karat sebelum ack CONNECT yang tidak dikirim oracle (acceptance.md jebakan 12).
sid engine dan sid socket tidak dibandingkan (Karat memakai sid yang sama, oracle tidak).

Self-test: `write/harness/realtime_poll` (Administrator, PUT dan DELETE KT Simple `e2e-${uniq}-rt`; `doc_update`
lalu `list_update`, `milestone: M4`). Uji tanpa server: `cargo test -p karat-difftest --test sio_client` (server
engine.io tiruan). Uji hidup tanpa runner (dilewati kecuali `DIFFTEST_SIO_LIVE_URL` diisi; terhadap oracle di bawah
kunci bersama):

```sh
bash -c 'source scripts/harness.sh; oracle_lock_shared &&
  DIFFTEST_SIO_LIVE_URL=http://127.0.0.1:8020 DIFFTEST_SIO_LIVE_HOST=oracle.localhost \
  cargo test -p karat-difftest --test sio_live -- --nocapture'
```

## Data tulis (M3)

Aturan M3-D12 (docs/m3/plan.md bagian 5, suite.md H14) untuk skenario `write/**`. Tujuannya supaya self-check terhadap
oracle hidup (dipakai bersama agen lain, tanpa pemulihan) dan run oracle vs Karat sama-sama deterministik:

- Satu skenario per file di `scenarios/write/<area>/`, `milestone: M3`.
- Nama dan judul data uji di semua DocType KT memakai `e2e-${uniq}-…`; kunci seri memakai `E2E-${uniq}-.####`.
  `--check` menolak string request atau `vars` di `write/**` yang memuat `e2e-` (tanpa peduli huruf) tanpa
  `${uniq}`.
- Nama otomatis (hash, seri, `format:`) ditangkap dengan `capture`. `db_check` selalu difilter nama atau judul
  tangkapan, tidak pernah tabel penuh.
- Nomor seri yang dibagi kedua sisi self-check memakai `volatile`. Skenario tidak menulis angka tahun dan tidak
  mengandalkan kunci `KT-SER-<tahun>-` (M3-D19): pakai `naming_series: "KT-.####"` atau nama tangkapan.
- Perilaku counter bersama (seri bawaan, counter `''`, revert seri terakhir), KT Single, hapus Single, dan `user_perm`
  dengan `is_default` memakai `isolation: reset`. Skenario seperti ini hanya dijalankan di run berpemulihan; tanpa
  pemulihan runner melaporkannya `TIDAK-DIJALANKAN` sebagai kegagalan setup, tidak pernah lulus (lihat
  "isolation: reset").
- Skenario tidak membuat User Permission, tidak menghapus Single, dan tidak menyentuh seed di oracle hidup.
- Hapus memakai `settle` (lihat "db_check"). `db_diff: { mode: off, … }` wajib menyebut `reason` atau `deviation`
  yang ada di docs/deviations.md (lihat "dbdiff").

Skenario harness (tahap S3): `write/harness/uniq_names` (Prompt KT Types dan `format:` KT Format dengan nama dari
`${uniq}`, 409 untuk nama yang sama di sisi yang sama) dan `write/harness/settle_job` (Version dokumen yang dihapus
hilang setelah job oracle; Deleted Document dan Comment `Deleted` tetap). Keduanya lulus self-check `--repeat 2`
terhadap oracle hidup dan gagal terhadap Karat sampai jalur tulis REST ada (S13).

Suite `write/**` pada penutupan M3: 98 file tanpa `dbdiff.yaml` (97 di 11 subdirektori ditambah
`write/insert_simple_mandatory`). Gelombang 4 menambah `write/errors/` (S19, K20: `link_client`, `duplicate_v2`, `modified_v2`,
`modified_v1`, `modified_client`, `docstatus_v2`, `docstatus_client`; celah jalur error per pintu masuk dan user
terbatas, peta di docs/m3/plan.md bagian 5.2) dan sembilan skenario `review_*.yaml` dari review adversarial K22 (S20,
S21). Semuanya `isolation: shared`, hanya membuat dokumen `e2e-${uniq}-…` baru, dan lulus self-check oracle hidup.
Langkah token/Guest dulu ditaruh di akhir skenario (respons token mengganti cookie sesi di jar); sejak K-G1-5
langkah token ber-`Cookie: ""` tidak lagi mengubah jar, jadi boleh di tengah (review G1 B-2: `write/api/doc_method`
langkah 27-55 dulu berjalan sebagai Guest). Catatan oracle:
REST v2 `POST` ber-`name` pada DocType autoname hash yang namanya sudah ada **tidak** 409 (`model/document.py:
Document.db_insert` -> `_handle_hash_conflict` mengganti nama), 409 hanya untuk `format:`/Prompt. Skenario
`write/naming/review_field_autoname_repr` membuat nama KT Tree berbentuk `"['e2e-…-é']"`, jadi cek residu di oracle
memakai `LIKE '%e2e-%'`, bukan awalan.

## dbdiff

Tahap S4 (docs/m3/plan.md M3-D13 butir 1-2, docs/m3/suite.md H6). Kode: `crates/karat-difftest/src/dbdiff.rs`.

**dbdiff skenario.** Berlaku untuk `write/**`, skenario ber-`db_diff: auto`, atau semua skenario dengan
`--db-diff all` (env `DIFFTEST_DBDIFF=all`); `--db-diff off` atau `db_diff: { mode: off, … }` mematikannya. Per sisi:

1. setelah login setup: `CHECKSUM TABLE` semua `BASE TABLE` dan `SEQUENCE` DB sisi, baris semua sequence, lalu koneksi
   kedua membuka `START TRANSACTION WITH CONSISTENT SNAPSHOT, READ ONLY` (gambaran "sebelum" MVCC);
2. langkah skenario berjalan;
3. sebelum logout teardown: tunggu antrean job RQ oracle idle (maks 5 detik, `oracle_jobs.rs`), checksum lagi; untuk
   tabel yang checksum-nya berubah, baris "sebelum" dibaca dari transaksi snapshot dan baris "sesudah" dari koneksi
   biasa, lalu selisihnya dihitung sebagai multiset (`removed`, `added`; baris yang diubah = satu di masing-masing).

Lulus bila himpunan tabel yang berubah sama di kedua sisi dan isi `removed`/`added` per tabel sama setelah
normalisasi yang sama dengan `db_check` (urutan H1, nama hash `<Hn>`, timestamp `<TSn>`, masker sisi `<SID>`,
`<CLIENT_IP>`, `<DB>`, `<UNIQ>`, `volatile`) dan aturan `scenarios/write/dbdiff.yaml`, **dan** tidak ada timestamp
sejajar yang bergeser lebih dari `ts_tolerance` skenario (bawaan 300 detik). Cek pergeseran (temuan review L7-05,
`dbdiff.rs:compare_paired`) memakai nilai sebelum token `<TSn>`: token berpasangan menyamakan dua datetime berbeda di
posisi yang sama, jadi tanpa cek ini datetime yang hanya dilihat dbdiff (mis. `posting_dt` kiriman klien di
`write/validate/email`, `tabUser.last_login`) boleh bergeser berapa pun. Sama dengan `expect_same`/`db_check`
(`diff::drift`); berlaku juga untuk dbdiff penuh. Hasilnya langkah tambahan
`dbdiff (isi DB)` di laporan, beserta legenda placeholder. Login dan logout setup tidak termasuk jendela (sesi,
Activity Log, `tabUser.last_*`); login/logout yang menjadi langkah skenario termasuk.

**Tabel non-transaksional (W4, M5 S2, ci.md 2.4/7.6).** `START TRANSACTION WITH CONSISTENT SNAPSHOT` tidak berlaku
untuk MyISAM (`tabError Log`, `tabData Import Log`, `__global_search` di snapshot v4): dibaca dari snapshot pun isinya
"sesudah", jadi dulu selisihnya selalu kosong. Sejak M5 `Snapshot::begin` membaca isi "sebelum" tabel dasar ber-engine
selain InnoDB saat `begin` (seperti baris sequence). `DIFFTEST_MYISAM=gate` (bawaan sejak M5 S9, sesudah aturan Error
Log S9: `scenarios/write/dbdiff.yaml` `tabError Log`, DEV-37): selisihnya ikut perbandingan bergerbang.
`DIFFTEST_MYISAM=report` (jalan kembali, bawaan sampai M5 S9): selisihnya disimpan di `Delta::report` dan
`compare_report` memberi baris `myisam laporan: …` tanpa menggagalkan. Runner mencetak `difftest:myisam <mode> (W4,
S2): …` dan menulis kunci ringkasan `myisam_mode`; `scripts/ci.sh` mencatat `difftest:myisam <mode> <bagian> N skenario,
M baris laporan` (G2-fix-c, handoff-wave2 bagian 9 butir 6: dulu tertulis "laporan" walau mode `gate`). Bukti pembalikan (M5 S9, 15 Des 2026): semua `write/` OE vs Karat dalam mode laporan hanya menyisakan
selisih artefak OE (langkah realtime tanpa socket.io) dan `write/global_search/sync` (`milestone: M5`, menunggu
`execute_event` S11); selisih satu-satunya run CI G1 (`write/www/login_footer_topbar`, Error Log "Error Attaching
File") lulus OE vs Karat dengan `gate` (handoff-s09 bagian "Progres").

Self-check `isolation: shared` tidak menjalankan dbdiff (kedua sisi menulis DB yang sama berselang-seling);
self-check `isolation: reset` menjalankannya per fase. Terhadap oracle hidup tanpa pemulihan, tulisan agen lain di
jendela skenario ikut terlihat di sisi oracle: pakai run berpemulihan (CI) sebagai gerbang, atau `DIFFTEST_DBDIFF=off`
untuk run pengembangan. Biaya terukur ±0,45 detik per skenario (dua checksum 317 tabel per sisi).

**Aturan `scenarios/write/dbdiff.yaml`** (bukan skenario: dilewati pemuat, divalidasi `--check`):

```yaml
tables:
  <nama tabel>:
    exclude: true                      # tidak dibandingkan, juga tidak ikut himpunan tabel berubah
    exclude_columns: [kolom, ...]      # dibuang dari kedua sisi
    mask_columns: [kolom, ...]         # nilai tidak-NULL -> <MASK>
    join_soft_breaks: [message]        # hanya tabEmail Queue.message: soft line break quoted-printable dibuang sebelum mask_patterns
    mask_patterns: { kolom: [regex] }  # kecocokan -> <MASK>; regex tidak boleh cocok dengan string kosong
    decrypt: [kolom, ...]              # token Fernet gAAAAA... didekripsi dengan encryption_key bersama
    decrypt_invalid: [token, ...]      # token literal dari kunci lain (fixture): dibandingkan literal; wajib bersama decrypt
    unordered_sets: [changes]          # hanya tabPermission Log.changes: daftar dari set Python, tanpa urutan
    unordered_children: [kolom, ...]   # hanya tabWorkflow Action Permitted Role [role] (K-M6-78), tabEmail Queue Recipient
                                       # [recipient, status, error] (K-M6-88), dan tabCommunication Link [link_doctype,
                                       # link_name, link_title] (K-M6-123): himpunan per parent, kolomnya pindah bersama
    full:                              # K14: hanya dbdiff penuh, hanya tabSessions (lihat "Normalisasi lingkungan")
      number_columns: { kolom: PREFIX }        # nilai -> <PREFIXn> per sisi menurut urutan baris
      json_keys: { kolom: { key: PLACEHOLDER } }  # nilai string tidak kosong key JSON -> <PLACEHOLDER>
    reason: "..."                      # wajib reason atau deviation (DEV-n terdaftar, belum dicabut)
    deviation: DEV-n
```

Aturan awal: `__Auth` (`decrypt` password terenkripsi, samarkan hash pbkdf2; IV/salt acak per tulis) dan
`tabSessions` (`csrf_token` acak per login). Sejak fixture v5 `__Auth` juga punya `decrypt_invalid` berisi persis token
`seed.py:BADTOKEN` (KT Types `kt5-badtoken`, F7, kunci Fernet lain): hanya token itu yang dibiarkan literal dan
dibandingkan apa adanya dengan sisi lain; setiap token lain yang gagal didekripsi tetap dilaporkan `InvalidToken`, dan
token terdaftar yang ternyata bisa didekripsi dilaporkan sebagai aturan basi (G1 M5; uji
`dbdiff::tests::repo_rule_auth_decrypt_invalid_matches_seed_badtoken`). Aturan hanya untuk nilai acak per tulis atau beda yang tercatat sebagai
deviasi, tidak untuk menyembunyikan selisih perilaku.

`tabEmail Queue` memakai `join_soft_breaks: [message]`. Letak lipatan baris quoted-printable mengikuti panjang alamat di
dalamnya, dan `karat.localhost` satu huruf lebih pendek dari `oracle.localhost`. Jadi letak lipatan itu tidak dibandingkan
di sini; isi pesan yang sudah disambung tetap dibandingkan utuh. Letak lipatan dijaga golden MIME di
`crates/karat-email/tests/data/email.oracle.json`.

`tabPermission Log` memakai `unordered_sets: [changes]`. Saat dokumen diubah, daftar baris child di `from` dan `to`
berasal dari selisih dua `set` Python (`permission_log.py:get_changes_diff` 110-111), jadi urutannya acak per proses.
Daftar itu dibandingkan sebagai himpunan ganda: isi dan jumlah kemunculan harus sama, begitu juga semua teks di luar
urutan elemennya. Daftar dokumen baru atau yang dihapus ditulis apa adanya (`get_changes`), jadi urutannya tetap
dibandingkan. `--check` menolak aturan ini untuk tabel atau kolom lain. `db_check` tidak memakai aturan dbdiff:
langkah yang membaca Permission Log hasil ubah menyebut `columns` tanpa `changes`, dan isinya dibandingkan `db_diff`.

`tabWorkflow Action Permitted Role` memakai `unordered_children: [role]` (K-M6-78). Upstream membentuk barisnya dari `set`
Python (`workflow_action.py:process_workflow_actions`, `roles = {t.allowed for t in ...}`), dan `PYTHONHASHSEED` tidak
diisi. Enam proses Python berturut-turut di kontainer oracle ephemeral (24 Des 2026) memberi empat urutan untuk tiga role
yang sama, jadi tidak ada urutan yang bisa ditiru. Role dibandingkan sebagai himpunan ganda per `parent`; jumlah baris,
`parent`, dan `idx` 1..n tetap dibandingkan. Role yang hilang, berlebih, ganda, atau pindah induk tetap gagal
(`dbdiff::tests::workflow_action_roles_set_per_parent`). `--check` menolak aturan ini untuk tabel atau kolom lain.

`tabEmail Queue Recipient` memakai `unordered_children: [recipient, status, error]` (K-M6-88). Upstream membentuk
penerimanya dari `list(set(to + cc + bcc))` (`email_queue.py:QueueBuilder.process`, `send_emails`). Ketiga kolom itu pindah
sebagai satu baris, jadi status atau galat yang menempel ke penerima lain tetap gagal, begitu juga penerima yang hilang,
berlebih, atau ganda (`dbdiff::tests::email_queue_recipients_set_per_queue`). `--check` menuntut daftar kolom yang
sama persis. Yang tidak lagi dibandingkan hanya urutan penerima di dalam satu antrean.

`tabCommunication Link` memakai `unordered_children: [link_doctype, link_name, link_title]` (K-M6-123). Upstream menyusun
ulang tautan satu Communication dari `set` pasangan DocType dan nama (`communication.py:deduplicate_timeline_links`), jadi
urutannya acak per proses oracle. Judul yang menempel ke tautan lain, tautan yang hilang, dan tautan yang pindah email tetap
gagal (`dbdiff::tests::communication_links_set_per_email`).

**dbdiff penuh** (`karat-difftest --full-dbdiff` di dalam run, atau `karat-difftest dbdiff` terpisah; env
`DIFFTEST_ORACLE_DB` + `--karat-sites`/`--karat-db`): checksum semua tabel kedua DB, lalu isi lengkap tabel yang
checksum-nya berbeda dibandingkan dengan aturan yang sama. Masker: IP di
`tabUser.last_ip` yang hanya ada di satu sisi menjadi `<CLIENT_IP>`, nama DB menjadi `<DB>`; sesi yang tersisa di
`tabSessions` dinormalisasi aturan `full` (K14, lihat "Normalisasi lingkungan"). Sejak M5 (S2) skema kedua DB juga
dibandingkan (`dbdiff skema (A = …, B = …): index `tabX`.`y` hanya di B`), karena index, `MODIFY`, dan engine tidak
mengubah `CHECKSUM TABLE`; berlaku juga untuk segmen sebelum reset. Exit 1 bila ada selisih.
Bermakna hanya bila kedua DB dipulihkan dari snapshot lalu menerima suite yang sama (tahap CI). Terhadap oracle hidup
(8 Des 2026, `desk/login` saja) laporan berisi 18 tabel berbeda dari tulisan agen lain, contoh bentuk keluaran saja.

**Titik dbdiff penuh (K17**, docs/m3/handoff-keputusan.md "Adendum orchestrator 3"; `crates/karat-difftest/src/
suite.rs:drive`). `scripts/difftest.sh` dengan `DIFFTEST_FULL_DBDIFF=1` meneruskan `--full-dbdiff` ke run skenario:

- dengan `--milestone Mn`: skenario bergerbang (milestone ≤ Mn) dijalankan lebih dulu, dbdiff penuh diambil tepat
  setelah kelompok itu selesai (putaran terakhir bila `--repeat`), lalu skenario di atas gerbang berjalan. Skenario di
  atas gerbang tidak menentukan exit code, jadi tulisannya juga tidak menentukan dbdiff penuh (Gerbang 3:
  `write/api/csrf_user_desk` M4 hanya menulis di oracle karena `GET /desk` user non-Administrator Karat masih D-4).
  Langkah `dbdiff (isi DB)` milik skenario di atas gerbang tetap dijalankan dan dilaporkan di luar gerbang;
- tanpa `--milestone` (semua skenario bergerbang): setelah semua skenario, seperti sebelum K17;
- sebelum checksum, antrean job RQ oracle ditunggu idle (`Runner::settle_oracle_jobs`, batas sama dengan dbdiff
  skenario). dbdiff penuh yang gagal dijalankan (koneksi DB tidak ada) dihitung gagal.

Laporan menyebut titiknya, di tempatnya dan di ringkasan akhir:

```text
--- dbdiff penuh (H6, K17): diambil setelah 81 skenario bergerbang, terakhir write/x; 1 skenario di atas gerbang
    berjalan sesudahnya dan tidak ikut dbdiff penuh
dbdiff penuh <db oracle> vs karat_difftest: 317 tabel, berbeda 0, dikecualikan aturan 0
  => dbdiff LULUS
...
dbdiff penuh: LULUS (diambil setelah 81 skenario bergerbang, ...)
```

Uji unit `suite::tests` (tanpa server, tiruan dua DB): tulisan skenario di atas gerbang yang hanya ada di satu sisi
tidak menggagalkan dbdiff penuh dan skenarionya tetap dijalankan sesudah titik; selisih yang ditinggalkan skenario
bergerbang tetap terdeteksi dan menggagalkan run; tanpa gerbang titiknya setelah semua skenario; `--repeat`.

**Segmen sebelum reset (temuan review L7-04**, `suite.rs:drive`). Skenario `isolation: reset` memulihkan **kedua** DB
ke pristine (`runner.rs:reset_side`, `dbdiff::reset_db`), sehingga titik K17 hanya melihat efek skenario sesudah reset
terakhir (`write/perm/share_write` menurut urutan path). Karena itu, di putaran terakhir, dbdiff penuh juga diambil tepat
sebelum setiap skenario `isolation: reset` di kelompok bergerbang, bila sejak reset atau segmen sebelumnya ada skenario
yang berjalan (jumlahnya termasuk skenario reset itu sendiri). Segmen memakai aturan yang sama, menunggu antrean job
oracle seperti titik utama, dan segmen yang berbeda menggagalkan run. Dengan begitu tulisan `auth/`, `desk/` (mis.
`desk/savedocs_*` tanpa dbdiff skenario), `read/user_settings`, dan tulisan tertunda skenario `write/**` sebelum reset
ikut dibandingkan.

**`--repeat` dengan skenario di atas gerbang** (C-M5-2 baris 18, M6 S3; `suite.rs: drive`, `Exec::restore`). Residu
skenario di atas gerbang (mis. `milestone: M6` pada gerbang M5) dari satu putaran dulu ikut segmen dbdiff penuh putaran
berikutnya dan bisa menggagalkannya. Sekarang, di setiap putaran kecuali yang terakhir, segmen diambil di akhir kelompok
bergerbang, lalu kedua DB dipulihkan ke pristine sesudah kelompok di atas gerbang. Run mencetak `akhir putaran i/N: kedua
DB dipulihkan ke pristine sesudah K skenario di atas gerbang`; pemulihan yang tidak bisa dijalankan (mis. `DIFFTEST_RESET`
kosong) menggagalkan run. Contoh skenario: `write/harness/m6_repeat`.

Masker `secret` di dbdiff penuh (titik utama dan segmen): nilai `capture` ber-`secret` yang dideklarasikan skenario
sejak reset terakhir sisi itu dipasang sebagai masker sisi, sama seperti di dbdiff skenario yang mendeklarasikannya
(`Runner::secret_masks`, dikosongkan `reset_side`). Tanpa itu dbdiff penuh membandingkan literal nilai yang oleh
skenario sendiri dinyatakan berbeda per sisi. Run pertama Gerbang 4 dengan segmen (10 Des 2026, sebelum masker ini)
menemukan dua segmen GAGAL hanya karena itu: nama KT Simple `9<pd><US>2` dari `write/delete/review_items_int_join`
(mikrodetik `creation` per sisi, `secret: US`; ikut ke `tabComment.subject` dan `tabDeleted Document`) dan nama
`tabKT UUID` dari `write/naming/autoinc_uuid` (`uuid7` DEV-2, `secret: UUID`). Selisih lain tidak ada. Laporan:

```text
--- dbdiff penuh (H6, L7-04): segmen sebelum reset write/harness/reset_isolation: 292 skenario sejak titik
    sebelumnya, terakhir write/errors/modified_v2; reset memulihkan kedua DB ke pristine sesudahnya (L7-04)
...
dbdiff penuh segmen sebelum reset (L7-04): 10 diambil, 10 LULUS, 0 GAGAL
dbdiff penuh: LULUS (diambil setelah 351 skenario bergerbang, terakhir www/website_script_admin; 7 skenario di atas
    gerbang berjalan sesudahnya dan tidak ikut dbdiff penuh; isi DB = 28 skenario sejak reset terakhir (sebelumnya:
    segmen sebelum reset))
```

Uji unit `suite::tests::reset_segments_*`: selisih skenario `desk/` sebelum reset (yang dihapus reset sebelum titik
utama) terdeteksi segmen dan menggagalkan run; segmen hanya di putaran terakhir, hanya untuk reset bergerbang, dan
tidak diambil bila tidak ada skenario sejak reset sebelumnya. `runner::tests::secret_masks_accumulate_until_reset`:
masker `secret` terkumpul per sisi dan dibuang saat reset.

**Isolasi opt-in dari dbdiff penuh (K-M5-73 b, review G4 G4E-2, tahap G4-fix-h)**. Skenario bergerbang yang selisih
DB-nya adalah deviasi tercatat boleh diisolasi dari dbdiff penuh segmen, hanya dengan pernyataan eksplisit:

```yaml
isolation: reset
full_dbdiff:
  isolate: DEV-54          # wajib ada di docs/deviations.md dan dinyatakan langkah (`deviation:`) atau db_diff skenario
  reason: >-
    langkah 1 (DEV-54) menulis baris tabActivity Log login gagal ber-owner/modified_by Administrator di oracle dan Guest
    …
```

Loader (`scenario.rs:validate_full_dbdiff`) menolak DEV yang tidak ada di `docs/deviations.md`, `reason` kosong,
skenario bukan `isolation: reset`, dan DEV yang tidak dinyatakan skenario itu. Dengan `--full-dbdiff`, `suite::drive`
mengambil titik dbdiff penuh tepat sebelum skenario opt-in (putaran akhir), lalu sesudahnya `Exec::isolate`: tunggu job
oracle, dbdiff **skema** penuh oracle vs Karat (skema yang beda tetap menggagalkan run), lalu
`Runner::isolate_reset` memulihkan kedua DB ke pristine; segmen berikutnya mulai sesudah skenario itu. Asersi dan dbdiff
skenario opt-in sendiri tidak berubah. Skenario tanpa opt-in yang meninggalkan selisih tetap menggagalkan titik segmen
(uji `suite::tests::opt_in_isolation_only_for_scenarios_declaring_it`; kontrol negatif OE: tanpa opt-in subset W8
5 LULUS 2 GAGAL). Daftarnya: `grep -rl '^full_dbdiff:' scenarios`. Skenario baru yang mematikan `db_diff` karena sebuah
DEV dan benar-benar meninggalkan selisih wajib memakainya: subset tanpa `--full-dbdiff` dan run terhadap OE tidak
melihat segmen, jadi kelalaiannya baru tampak di `ci.sh full` (K-M6-110). Laporan `isolasi dbdiff penuh
opt-in (K-M5-73 b): N kali, X LULUS, Y GAGAL: …`, kunci ringkasan `full_dbdiff_isolations`,
`full_dbdiff_isolation_failures`, `full_dbdiff_isolation_seconds`, baris W7 `isolasi opt-in <n> kali <dtk> dtk`, dan
baris CI `difftest:rincian … isolasi=<n>x/<dtk>s/<gagal>gagal`.

## isolation: reset

Tahap S4 (H8, docs/m3/suite.md 2.3 opsi C). Untuk skenario yang menyentuh counter seri bawaan, KT Single, atau keadaan
bersama lain (lihat "Data tulis (M3)"). Contoh: `write/harness/reset_isolation` (counter `KT-` snapshot = 2, jadi
dokumen pertama `KT-0003` di kedua sisi).

- **DB pristine**: `scripts/harness.sh: ensure_pristine_db [DB]` membangun `karat_pristine` (nama wajib memuat
  `pristine`) di MariaDB oracle dari `fixtures/snapshot.sql.gz`, ±25-45 detik, dan menandainya dengan komentar DB
  `snapshot:<sha256>`; DB dibangun ulang hanya bila sha berubah (impor yang terputus tidak pernah bertanda).
- **Reset satu DB, sadar-skema** (M5 S2, customize.md H-C1, ci.md 7.2 O1; `dbdiff::reset_db` = `plan_reset` +
  `execute_reset`): tunggu job oracle idle, lalu checksum dan sidik skema ([`schema.rs`](../crates/karat-difftest/src/schema.rs),
  `information_schema` TABLES/COLUMNS/STATISTICS/foreign key, tanpa nama DB) DB target dibandingkan dengan pristine.
  Aksi per tabel (fungsi murni `plan_reset`): `Skip` (sama), `Dml` (isi beda: satu transaksi `FOREIGN_KEY_CHECKS = 0`,
  `DELETE` + `INSERT … SELECT * FROM <pristine>`), `Rebuild` (skema beda, mis. Custom Field `ADD COLUMN`, Property
  Setter `MODIFY`/`ADD INDEX`: `DROP TABLE` + `CREATE TABLE … LIKE <pristine>` + `INSERT … SELECT`, di luar transaksi
  DML karena DDL commit implisit), `Sequence` (`ALTER SEQUENCE … RESTART WITH <next_not_cached_value pristine>`;
  `SETVAL` tidak bisa menurunkan nilai), `Drop` (M6 V8: tabel `tab*` dan sequence `*_id_seq` di luar pristine, yaitu
  DocType yang lahir sesudahnya: `DROP`, daftarnya dicetak), `Fail` (tabel atau sequence lain di luar pristine, tabel
  hilang, objek non-tabel VIEW/TRIGGER/ROUTINE/EVENT, tabel ber-FK yang skemanya berubah, sidik sequence berubah, dan
  lebih dari 40 `Drop` sekaligus karena itu tanda DB pristine yang salah). Ada `Fail` = tidak
  menulis apa pun. Sesi admin memakai `lock_wait_timeout` dan `innodb_lock_wait_timeout` 60 detik
  (`DIFFTEST_RESET_LOCK_WAIT`), bukan 86400 milik server. Sesudahnya checksum **dan** sidik semua tabel diverifikasi sama
  dengan pristine. DB bukan `karat_…` (DB site oracle hidup) di luar jendela sendiri ditolak `TIDAK-DIJALANKAN` sebelum
  query apa pun (M5-D18 h butir 1). Snapshot v4: ADD COLUMN + ADD INDEX + MODIFY + baris MyISAM + sequence dipulihkan
  0,77 detik.
- **`karat-difftest reset-db`** (`cmd_db.rs`): `--target <db> [--pristine <db>] [--verify-only] [--manifest <f>]
  [--write-manifest <f> --label snapshot:<sha>]`, koneksi admin `--admin-db`/`DIFFTEST_ADMIN_DB` atau
  `DIFFTEST_ORACLE_DB`; kode 0 berhasil, 1 beda/gagal/`TIDAK-DIJALANKAN`, 2 salah pakai. `--verify-only` gagal bila
  checksum atau sidik skema target beda dari pristine (langkah akhir jendela M5-D5 a). Manifest `fixtures/pristine-v4.sums`
  (checksum + sidik skema 337 tabel DB pristine snapshot v4, header `# pristine snapshot:<sha256>`) dicek
  `ensure_pristine_db`: DB pristine tercemar dibangun ulang sekali, masih beda = gagal. Manifest dibangkitkan ulang di
  jendela fixture (G1 v5) dengan `reset-db --pristine <db> --write-manifest fixtures/pristine-v5.sums --label
  snapshot:$(sha256sum fixtures/snapshot.sql.gz)`.
- **Statistik tabel** (`dbdiff.rs: refresh_stats`, K-M6-147): InnoDB menghitung statistik di latar, kadang di antara `DELETE`
  dan `INSERT` reset, lalu baru mengulanginya paling cepat 10 detik kemudian. Selama itu rencana kueri dan urutan baris
  `SELECT` tanpa `ORDER BY` dapat berbeda di satu sisi. Karena itu tabel yang dipulihkan dan taksiran barisnya meleset lebih
  dari 10% dikenai `ANALYZE TABLE`; `reset-db` memeriksa semua tabel dan mencetak jumlahnya (`N analyzed`).
- **`karat-difftest schema --db <db> [--against <db>] [--out <f>]`**: dump skema (baris `T`/`C`/`I`/`F`/`O`) atau beda
  terhadap DB lain (A = `--against`); beda = kode 1.
- **Cache**: sisi oracle `FLUSHALL` `redis-cache` oracle (memutus semua sesi oracle, karena itu hanya bila
  `DIFFTEST_RESET=all`); sisi Karat hapus `<db>|*` di Redis Karat (127.0.0.1:6320 saja) lalu `PUBLISH
  <db>|karat:invalidate {"kind":"all"}` supaya cache L1 proses Karat ikut kosong.
- **Urutan**: oracle vs Karat: reset kedua sisi, lalu login dan langkah seperti biasa. Self-check: reset, semua langkah
  sisi A (respons, `capture`, dump `db_check`, selisih dbdiff direkam), reset, semua langkah sisi B, lalu perbandingan
  per langkah atas rekaman (dump tidak diulang; `settle` sudah ditunggu di fasenya).
- **Env** (diisi `scripts/difftest.sh`): `DIFFTEST_RESET=all` (pemulihan oracle diizinkan; bawaan saat
  `DIFFTEST_RESTORE=all`), `karat` (hanya sisi Karat; sisi oracle `TIDAK-DIJALANKAN`), `0` (tidak ada).
  `DIFFTEST_PRISTINE_DB`; koneksi admin `DIFFTEST_ADMIN_DB` atau URL `--oracle-db` (root) dengan database pristine. DB
  target harus di server MariaDB yang sama dengan pristine.
- **Tanpa pemulihan** (`make difftest-self` biasa, oracle hidup): skenario `isolation: reset` dilaporkan
  `GAGAL setup: TIDAK-DIJALANKAN: isolation: reset …` dan menggagalkan run (tidak ada hijau palsu). Tahap CI menjalankan
  self-check dengan `DIFFTEST_RESTORE=all`.
- **Tanpa oracle**: `DIFFTEST_RESTORE=karat scripts/difftest.sh --self-check --self-check-target karat --only …`
  menjalankan Karat vs Karat dengan reset di DB Karat (dipakai menguji harness; 8 Des 2026: savedocs KT Series
  `KT-.####` menghasilkan `KT-0003` di kedua fase, lulus).

## Uji paralel

Tahap S4 (H9, M3-D13 butir 3, docs/m3/naming.md 2.7). `karat-difftest parallel --target oracle|karat --variant
p1 [--variant p2 …] [--n 50] [--in-flight K]`: N `POST /api/resource/<DocType>` serentak (satu koneksi per request,
dilepas bersamaan), lalu `tabSeries` dan baris DB target diperiksa.

| Varian | Auth | DocType, seri | Gerbang |
| --- | --- | --- | --- |
| P1 | sesi Administrator | KT Series `KT-.####` (kunci ada) | N/N 2xx |
| P2 | sesi Administrator | KT Series `E2E-PAR-<uniq>-.####` (kunci baru) | dicatat |
| P3 | token `user_limited` | KT Submittable `KTS-.#####` | dicatat (oracle: sebagian 500 `QueryDeadlockError`) |
| P4 | sesi `user_limited` | KT Submittable `KTS-.#####` | dicatat |

Sebelum counter awal dibaca, setiap varian mengirim satu insert pemanasan yang tidak dihitung (judul
`e2e-parwarm-<uniq>`, di luar `title_prefix`; P2 memakai kunci lain `E2E-PARW-<uniq>-` supaya kunci P2 tetap baru;
hasilnya dicetak di baris `pemanasan`). Alasannya: setelah skenario `isolation: reset` cache oracle kosong (FLUSHALL),
request pertama memuat meta di dalam transaksi sebelum `getseries … FOR UPDATE`, dan oracle sendiri menjawab sebagian
500 `QueryDeadlockError` (Gerbang 2, 8 Des 2026: P1 oracle cache dingin 43/50 dua kali; pemanasan GET saja tetap
43/50; dengan insert pemanasan 50/50 dua kali). Gerbang P1 mengukur keadaan tunak. `DIFFTEST_PARALLEL_WARMUP=0`
mematikan pemanasan untuk mengukur keadaan cache dingin.

Sejak G3 M5 (G3-fix-d) P1 menambah ronde pemanasan serentak sesudah insert pemanasan: 16 insert body pemanasan
dilepas bersamaan (dua kali `workers x threads` gunicorn oracle, K18), diulang sampai satu ronde semuanya 2xx, paling
sedikit 2 dan paling banyak 6 ronde; hasilnya dicetak di baris `pemanasan serentak` dan tidak ikut dinilai (P2-P4 tetap
satu insert pemanasan). Alasannya: satu insert hanya menghangatkan satu dari dua proses worker gunicorn oracle, padahal
sebagian cache hidup per proses tanpa Redis. Kelas controller (`frappe/model/document.py: get_controller` ->
`import_controller`, `frappe.db.get_value("DocType", …)`) dikosongkan di semua worker oleh `frappe.clear_cache(doctype=…)`
(`cache_manager.py: clear_doctype_cache` -> `ClientCache.erase_persistent_caches`, pesan `clear_persistent_cache`),
mis. sesudah skenario yang menyimpan Custom DocPerm KT Series. Request yang jatuh ke worker dingin membuka read view
sebelum `getseries … FOR UPDATE` dan dijawab 500 1020 `Record has changed since last read in table 'tabSeries'`. Dua run
`ci.sh full` G3 gagal karena ini (P1 oracle 47/50 dan 46/50, Karat 50/50); di OE G3 `clear_cache(doctype="KT Series")`
lalu P1 dengan satu insert pemanasan 46/50, dengan ronde serentak 50/50 lima kali (ronde 1 12-15/16, ronde 2 16/16).
Sejak G4-fix-h (K-M5-77, review G4 G4E-4, merevisi K-M5-55) pemanasan P1 terhadap **Karat** ikut dinilai: insert
pemanasan wajib 2xx dan setiap ronde serentak wajib N/N 2xx, selain itu kegagalan gerbang `pemanasan serentak ronde <r>
hanya <ok>/<n> 2xx (gerbang pemanasan Karat: semua)` (baris laporan `pemanasan … (dinilai, gerbang Karat)`). Alasan
pemanasan di atas hanya berlaku untuk worker gunicorn oracle; tanpa penilaian, Karat yang gagal di burst dingin pertama
tersembunyi (bukti proksi 500 untuk ronde 1: dulu LULUS exit 0, kini GAGAL exit 1). Terhadap oracle pemanasan tetap
tidak dihitung. Laporan juga mencetak `rincian gagal`: `exception` dan tiga frame terdalam `exc` respons gagal
(oracle mengirimnya bila `allow_error_traceback` dan user System User, `frappe/utils/response.py: report_error`).

Invarian semua varian (pelanggaran = exit 1): tidak ada nama ganda; nama sukses = awal+1 … awal+sukses tanpa celah;
`tabSeries.current` = awal + sukses; baris DB berjudul `e2e-par-<uniq>-*` = nama sukses (satu baris per respons
sukses). P1 juga mensyaratkan N/N 2xx. `scripts/difftest.sh` dengan `DIFFTEST_PARALLEL` hanya menjadikan P1 penentu
exit; P2-P4 dicatat. Varian yang menulis counter bawaan oracle (P1, P3, P4) menolak jalan terhadap oracle kecuali
`DIFFTEST_RESTORE=all` (`TIDAK-DIJALANKAN`, exit 1). Angka terbaru terhadap Karat: bagian K18 dan K19 di bawah.

`--in-flight K` (env `DIFFTEST_PARALLEL_IN_FLIGHT`, K19): paling banyak K request terbuka sekaligus, request berikutnya
dikirim begitu satu respons diterima (K task pengirim berbagi antrean n request; baris laporan `n=50, in-flight 8`).
Gunanya meniru antrean gunicorn oracle (`workers × threads` request diproses, sisanya menunggu di backlog) terhadap
Karat, yang menerima semua request sekaligus dan hanya membatasi pool DB. Tanpa opsi perilaku tetap: semua n dilepas
bersamaan. `scripts/difftest.sh` dan `scripts/ci.sh` tidak mengisinya.

### Kesetaraan konkurensi (K18)

Keputusan K18 (docs/m3/handoff-keputusan.md "Adendum orchestrator 3"). Oracle melayani paling banyak gunicorn
`workers × threads` request serentak (`oracle/compose.yaml`: `--workers=2 --threads=4` = 8); Karat bawaan memakai pool
MariaDB 16 koneksi per site (`karat_db::DEFAULT_MAX_CONNECTIONS`), jadi pada uji paralel lebih banyak transaksi
berjalan bersamaan dan gelombang pertama yang berebut gap kunci baru menghasilkan lebih banyak deadlock (Gerbang 3:
eksperimen SQL murni C = 8 → 7 deadlock, C = 16 → 15). Ini setelan deployment yang disetarakan, bukan deviasi
perilaku, jadi tidak ada baris DEV.

- `karat serve --db-max-connections N`, env `KARAT_DB_MAX_CONNECTIONS` (`crates/karat-cli/src/main.rs`, diteruskan ke
  `AppConfig::db_max_connections`). Tanpa env: 16. Nilai bukan bilangan bulat u32 atau 0 ditolak saat start (exit 2,
  `PoolSizeError`); nilai dicatat di log start (`ukuran pool MariaDB per site`).
- `scripts/difftest.sh` mengisi `KARAT_DB_MAX_CONNECTIONS` sebelum `karat serve` bila pemanggil tidak mengisinya:
  `workers × threads` dari baris perintah gunicorn container `backend` (`docker compose top backend`, hanya baca),
  cadangan konstanta `ORACLE_CONCURRENCY_DEFAULT=8` dengan peringatan bila tidak terbaca. Baris `pool DB Karat: N
  koneksi per site (K18)` di keluaran. Tahap difftest `scripts/ci.sh` ikut karena menyalakan Karat lewat script ini.
- **Satu request memegang paling banyak satu koneksi pool site** (RF2-1), jadi pool kecil hanya membuat request
  menunggu, tidak macet. Diperiksa 10 Des 2026 (S15): transaksi request `ctx.db` (`karat_core::Tx`, koneksi diambil
  saat statement pertama dan dilepas saat commit/rollback); bacaan konfigurasi M3-D5 (`karat_db::detached::sql`,
  `karat_auth::user::get_user_info_detached`, `karat_perm::sql::config_rows`, guard, Document Naming Rule, default)
  memakai pool lepas terpisah (`detached::MAX_CONNECTIONS` = 4) yang tidak pernah menunggu pool site; System Settings
  dan OAuth Settings `singles::get_detached` dibaca sebelum `Ctx` dibuat dan setelah transaksi request ditutup
  (`pipeline.rs`); job after-commit (`after_commit.rs:run_ready_in`, DEV-29) berjalan setelah commit/rollback akhir
  request, masing-masing dengan `Ctx` dan transaksi sendiri secara berurutan; `Session.update` ditulis setelah respons
  (`session.rs:write_detached`) dengan transaksinya sendiri; loader meta (`karat-meta`) membaca lewat `ctx.db`
  (koneksi yang sama, K15/K19). Tidak ada jalur produksi yang membuka koneksi pool site kedua selama transaksi request
  masih terbuka.

Hasil 10 Des 2026 (S15, Karat pool 8, DB pribadi `karat_m3s15`, port 18215):

| Uji | Hasil |
| --- | --- |
| `read/`, `desk/`, `auth/` oracle hidup (tanpa pemulihan) vs Karat | 252 skenario: 238 lulus, 14 gagal. 6 di atas gerbang M3 (M4: `read/fields/edge_keywords_irregular`, `read/reportview/doctype_non_str`, `read/reportview/update_non_str_keys`; M5: `read/filter_shape/between_non_ascii`, `read/perm/if_owner_shared`, `read/perm/website_shared`). 8 noise data oracle hidup: `desk/list_view`, `desk/savedocs` (172 baris `tabKT Simple` e2e di oracle vs 44 di snapshot), `read/order/sort_meta` (Adendum 2), `auth/login_user_failures`, `read/perm/{admin_baseline,if_owner,limited_client,limited_v2}` (satu KT Owned e2e sisa uji tulis; setelah dihapus, `--only read/perm/ --only read/order/` tinggal `sort_meta` + 2 M5) |
| `write/` self-check `--self-check-target karat` (`DIFFTEST_RESTORE=karat`) | 89 skenario: 88 lulus; gagal `write/api/csrf_user_desk` (M4, `/desk` masih 501) |
| P1–P4 (pemanasan) | P1 50/50, P2 49/50 (1× 500 1020), P3 7/50 (43× 1020), P4 50/50 |
| P1–P4 (pemanasan, `--in-flight 8`) | P1 50/50, P2 50/50, P3 9/50, P4 50/50 |

Pembanding oracle (Gerbang 2/3, pemanasan): P1 50/50, P2 43/50 dan 50/50, P3 12/50 dan 10/50, P4 50/50. P3 rendah di
kedua sisi karena jalur token membaca `tabUser` di transaksi sebelum `getseries` (M3-D5, sama dengan upstream
`validate_api_key_secret`). Status gagal di semua run hanya status yang sama dengan oracle atau stub 501; log `karat
serve` (`target/difftest/karat-serve-18215.log` dan log tiap run paralel) tanpa `PoolTimedOut`/`timed out` dan
tanpa 500 di luar `QueryDeadlockError` uji paralel. Tidak ada kebuntuan pool.

### Keadaan dingin P1 (K19)

Keputusan K19 (penutupan K15). Diukur 10 Des 2026 (S15) terhadap Karat pribadi, pool 8, `DIFFTEST_PARALLEL_WARMUP=0`.
Setiap run menyalakan ulang `karat serve` (cache L1 kosong) dan menghapus prefix Redis DB-nya, jadi meta, hooks,
defaults, dan setelan semuanya dingin.

| Keadaan | Hasil P1 (2xx dari 50) | Rata-rata |
| --- | --- | --- |
| Karat, semua request serentak (perilaku bawaan alat) | 25, 23, 26, 23 | 24,25 |
| Karat, `--in-flight 8` (antrean setara gunicorn 2 × 4) | 43, 43, 43 | 43 |
| Karat di balik proxy pembatas 8 request (pembanding alat) | 43, 43, 43 | 43 |
| Karat, hanya meta KT Series dihangatkan lewat satu GET `getdoctype` | 50, 50 | 50 |
| Oracle (Gerbang 2) | 43, 43 | 43 |
| Gerbang 4 (10 Des 2026, HEAD `0e4b029`, jendela sama): Karat, semua request serentak | 21, 19, 24 | 21,33 |
| Gerbang 4: Karat, `--in-flight 8` | 43, 43, 43 | 43 |
| Gerbang 4: oracle (`flush_oracle_cache` sebelum tiap run) | 43, 43, 43 | 43 |

Semua kegagalan `500 QueryDeadlockError` dari 1020 (`Record has changed since last read in table 'tabSeries'`):
MariaDB dengan `innodb_snapshot_isolation` menolak `getseries … FOR UPDATE` bila transaksi sudah punya read view dan
baris `tabSeries` diubah transaksi lain yang commit sesudahnya.

- **Rekaman statement** (`KARAT_TEST_SITES=… cargo test -p karat-doc --test naming_db -- --ignored
  statement_pertama_getseries_meta_dingin`): 14 bacaan sebelum `getseries`, semuanya loader meta: `tabDocType`;
  `tabDocField`, `tabDocPerm`, `tabDocType Action`, `tabDocType Link`, `tabDocType State` per `parentfield`;
  `information_schema.tables` (daftar tabel); `tabCustom Field`; `tabProperty Setter`; `tabCustom DocPerm`; `tabDocType
  Link`/`Action`/`State` `custom = 1`; `table_rows` `information_schema.tables`.
- **Upstream** (`model/meta.py: Meta.__init__` saat `client_cache` kosong, di transaksi request):
  `Document.load_from_db` (baris DocType + lima tabel child `DOCTYPE_TABLE_FIELDS`), `process()`:
  `add_custom_fields` dan `apply_property_setters` (`database.py: table_exists` → `get_tables`, miss =
  `information_schema.tables`), `set_custom_permissions`, `add_custom_links_and_actions`, `check_if_large_table`
  (`estimate_count`, miss = `table_rows`). Miss cache lain (defaults, user permission, peta Document Naming Rule,
  daftar M3-D5) juga dibaca upstream di transaksi; Karat membacanya lewat koneksi lepas (M3-D5). Tidak ada tabel atau
  baris yang dibaca Karat tetapi tidak dibaca upstream: bacaan setara.
- **Sebab selisih 24 vs 43**: konkurensi request, bukan bacaan. Oracle memproses paling banyak 8 request; 8 pertama
  memuat meta di transaksi (7 kalah 1020), 42 sisanya mendapat meta dari `client_cache`. Karat menerima ke-50 request
  sekaligus dan memeriksa cache meta sebelum mengambil koneksi pool; semua miss, lalu memuat meta di transaksi
  masing-masing sambil antre koneksi (pool 8 hanya mengantrekan koneksi, bukan request). Dengan antrean request setara
  oracle (`--in-flight 8` atau proxy), Karat 43/50 tiga kali, sama dengan oracle.
- **Pengukuran ulang Gerbang 4** (baris "Gerbang 4" di tabel; Karat DB pribadi `karat_m3g4`, pool 8, `karat serve`
  dinyalakan ulang dan prefix Redis DB-nya dihapus tiap run; oracle setelah pemulihan, `flush_oracle_cache` tiap run):
  rata-rata Karat bawaan 21,33 < oracle 43 − 3, jadi cabang angka aturan K19 tidak terpenuhi; cabang bacaan setara
  terpenuhi (rekaman di atas, tidak berubah sejak S15), dan dengan antrean request setara oracle Karat sama persis
  (43 = 43). Semua kegagalan tetap `500 QueryDeadlockError` (1020), tanpa nama ganda.
- **Keputusan** (aturan K19): bacaan setara, jadi K15 ditutup tanpa perubahan kode. Loader meta lewat koneksi lepas
  tidak dipakai. Uji `first_statement_is_getseries_cold_meta` tetap `#[ignore]` (rekaman yang diharapkan berisi bacaan
  meta upstream).

Cara mengulang (DB pribadi `KARAT_DB=karat_x`, port sendiri, oracle tidak disentuh):

```text
cargo build -p karat-cli -p karat-difftest
bash -c 'source scripts/harness.sh; flush_karat_redis karat_x'   # tiap run, sebelum serve
KARAT_DB_MAX_CONNECTIONS=8 KARAT_BIND=127.0.0.1:<port> KARAT_SITES=var/sites-karat_x KARAT_ASSETS=var/assets \
  KARAT_APPS=var/apps target/debug/karat serve &
DIFFTEST_PARALLEL_WARMUP=0 [DIFFTEST_PARALLEL_IN_FLIGHT=8] target/debug/karat-difftest parallel --target karat \
  --variant p1 --karat-url http://127.0.0.1:<port> --karat-sites var/sites-karat_x
kill %1                                                          # run berikutnya mulai dengan cache L1 kosong
```

Terhadap oracle, P1 menulis counter `KT-` bawaan, jadi hanya di jendela `DIFFTEST_RESTORE=all` (Gerbang 4).

## Oracle efemeral (OE, M5)

Tahap S2 (docs/m5/plan.md M5-D5 d, M5-D18). Jalur tulis berisiko (DDL, user/role/permission, scheduler, `bench
backup`/`restore`) dikembangkan di salinan oracle sekali pakai, tidak pernah di oracle hidup:
`scripts/oracle-sandbox.sh`.

```text
export SANDBOX_STAGE=s02 SANDBOX_DB=karat_m5s02_oe SANDBOX_HTTP_PORT=19702 SANDBOX_REDIS_PORT=19802 \
  SANDBOX_SOCKETIO_PORT=19902
eval "$(scripts/oracle-sandbox.sh serve)"    # mencetak export DIFFTEST_ORACLE_KIND=oe, _URL, _DB, _REDIS, _FILES
scripts/oracle-sandbox.sh worker             # bench worker --queue short,default,long
eval "$(scripts/oracle-sandbox.sh socketio)" # export DIFFTEST_ORACLE_SOCKETIO=...
scripts/oracle-sandbox.sh smoke              # satu job frappe.ping (short) selesai + handshake socket.io polling
scripts/oracle-sandbox.sh heartbeat          # setiap <= 5 menit
scripts/oracle-sandbox.sh exec bench --site oracle.localhost console
scripts/oracle-sandbox.sh backup | restore <berkas di bawah kerja/sites>
scripts/oracle-sandbox.sh down [--drop]      # --drop: DROP DATABASE, DROP USER '@%' dan '@10.0.2.1', hapus kerja
```

- **Isi**: image oracle terpatok (baca saja), site `oracle.localhost` dengan `site_config.json` sendiri (tidak pernah
  salinan config oracle; `encryption_key` fixture dari config Karat tahap), DB `SANDBOX_DB` di server MariaDB 3320 dengan
  user DB bukan root (dipakai ulang bila komentar DB `snapshot:<sha>`, agen pengganti M5-D7 c), berkas site dari
  `fixtures/files.tar`, aset dari image oracle (M6 S3b), satu Redis sementara untuk cache/antrean/socketio. Direktori kerja
  bawaan `target/oe/<tahap>` (selalu di `/home`).
- **Bind**: semua layanan terikat 127.0.0.1. HTTP lewat nginx image oracle (container `<nama>-nginx`), dengan gunicorn
  `frappe.app:application` di unix socket, sama seperti oracle hidup (M6 S3b, K-M6-22; sebelumnya gunicorn langsung
  atas `application_with_statics()`); setelan worker/thread sama dengan oracle hidup (2 × 4, gthread). socket.io lewat
  `node -r bind127.js` karena `realtime/index.js` memanggil `server.listen(port)` tanpa host. `ss -ltn` diperiksa sesudah start.
- **Penjaga**: port dari env dan tabel M5-D6 (`197NN`/`198NN`/`199NN`, CI 8025/16398), `port_in_use` gagal cepat,
  regex nama DB `^karat_m5(s|g|r|v)[0-9]{2}_(oe|fx|a5[a-z]+)$` (CI `^karat_citest_a5[a-z]+$`; kelas `v` verifikator
  gerbang, K-M5-37), nama tahap `sNN`, `g<n>`, `g<n>-fix`, `g<n>-fix-<huruf>`, `rNN`, `vNN`, `ci` (G2-fix-c), nama container
  `karat-m5-<tahap>-oe-<pid>[-redis|-worker|-socketio]` dan start ditolak bila container tahap yang sama masih hidup,
  penjaga detak (container keluar bila isi `<kerja>/ctl/alive` bukan `run` atau mtime-nya > 900 detik; `down` menulis
  `stop`, bukan `docker stop`/`rm`), `--rm`, berkas buatan container dibuka `a+rwX` sebelum keluar. `serve` memegang satu
  slot `oe` `scripts/res-lock.sh` (`hold`) sampai `down`; kode 3 = slot tidak didapat (lapor ORCH).
- **Antrean**: nama antrean RQ upstream ber-namespace bench (`<bench_id>:short`,
  `frappe/utils/background_jobs.py: generate_qname`), jadi `smoke` menghitung registri `rq:finished:*:short`, bukan
  `rq:finished:short`. `smoke` meng-enqueue lewat `bench execute frappe.enqueue` dengan `enqueue_after_commit=True`:
  tanpa itu `execute` gagal mencetak nilai kembali `rq.job.Job` (`frappe/commands/utils.py: execute`, `json.dumps`).
- **apps.txt**: ditulis dari `ls -1 apps` image, seperti configurator oracle hidup (`oracle/compose.yaml`).
  `sites/apps.txt` bawaan image hanya memuat `frappe`, jadi peta modul tanpa karat_fixtures membuat insert DocType
  fixture 404 "Module … not found" (`frappe/modules/utils.py: get_module_app`). `serve` gagal bila karat_fixtures tidak
  ada di apps.txt.
- **Keluaran**: stdout `serve` dan `socketio` hanya baris `export …`; pesan kemajuan ke stderr.
- **Uji**: `scripts/oracle-sandbox.sh --self-test` (regex, port, container ganda dengan docker tiruan, bind `ss`,
  detak kedaluwarsa dan `stop` dengan Redis sementara, hitungan registri `smoke`, `bind127.js` dengan node host, nginx dari image
  oracle; tanpa slot; port uji `ST_HTTP`/`ST_REDIS` bila OE tahap sedang jalan). Terhadap image nyata
  (penutupan S2, 14 Des 2026, `karat-oracle:v16.63.1` fixture v4): `serve` pertama 55 detik (impor snapshot), ulang
  dengan DB dipakai ulang 7 detik, `worker` 2 detik, `smoke` lulus, `ss` hanya 127.0.0.1, keempat container keluar
  sendiri saat detak kedaluwarsa, `down` ±4 detik tanpa sisa. Prosedur per tahap: `docs/m5/handoff-s02.md` bagian
  "Prosedur OE terbukti".

**Realtime terhadap OE (G2-fix-c, handoff-wave2 bagian 9 butir 2).** socket.io OE berjalan di port `209NN` sendiri (M6;
M5 `199NN`). Sejak M6 S3b nginx OE juga meneruskan `/socket.io` ke sana, tetapi harness tetap memakai port itu
langsung. `DIFFTEST_ORACLE_SOCKETIO=http://127.0.0.1:<port>` (port `socketio=` dari `oracle-sandbox.sh
status`, proses dijalankan `oracle-sandbox.sh socketio`; hanya `127.0.0.1`/`localhost` port 20900-20999, hanya dengan
`DIFFTEST_ORACLE_KIND=oe`; nilai lain exit 2) membuat klien socket.io sisi OE (kedua sisi
self-check) tersambung ke port itu (`http::Target::socketio_addr`), sedangkan pemicu langkah tetap ke HTTP OE. `Host` dan
`Origin` tidak berubah (`realtime/middlewares/authenticate.js` membandingkan hostname tanpa port; `get_url` OE memakai
`webserver_host`/`webserver_port`). Tanpa port socket.io, `/socket.io` di port HTTP OE dijawab nginx 502.

## Harness M6 (tahap S3)

docs/m6/plan.md 3.2 S3 dan 2.2, M6-D5..D7, `docs/m6/interfaces.md` bagian 14. Yang tidak disebut di
sini tetap seperti bagian "Oracle efemeral (OE, M5)" dan "Target OE dan pagar oracle hidup di runner".

**OE M6.** Port HTTP/Redis/socket.io `207NN`/`208NN`/`209NN`, CI OE-1 20080/20081/20082 dan OE-2 20095/20096/20097. Rentang
M5 (`197NN`-`199NN`) dan DB `karat_m5*` ditolak runner, Playwright, dan `oracle-sandbox.sh`. DB
`^karat_m6(s|g|r|v)[0-9]{2}_(oe|fx|nsref|a[0-9][a-z]*)$` atau `^karat_citest_(a5[a-z]+|m6[a-z0-9]+)$`. Container
`karat-m6-<tahap>-…`.

```text
export SANDBOX_STAGE=s03 SANDBOX_DB=karat_m6s03_oe SANDBOX_HTTP_PORT=20703 SANDBOX_REDIS_PORT=20803 \
  SANDBOX_SOCKETIO_PORT=20903
eval "$(scripts/oracle-sandbox.sh serve [--app-mount <dir app>])"
```

- `--app-mount <dir>` memasang app Python dari host baca-saja ke bench OE (kembaran Python app contoh) tanpa membangun
  ulang image; sesudahnya `exec bench --site oracle.localhost install-app <nama>`.
- Slot `oe` terikat detak: penahan `res-lock.sh hold --heartbeat-file` melepasnya bila `<kerja>/ctl/alive` lebih tua dari
  900 detik, sama dengan aturan container. `SANDBOX_SLOT_TOKEN=<token>` memakai slot yang sudah dipegang pemanggil, dan
  `down` tidak melepas slot pinjaman itu.

**Skenario yang hanya boleh ke OE (R0B-3).** `oracle: oe` di skenario mana pun, atau `site: fresh` yang menyiratkannya. Run
terhadap oracle hidup yang memuatnya ditolak (exit 2, sebelum koneksi apa pun), bukan melewatinya diam-diam; run utuh
mengeluarkannya hanya dengan `--without-oe` yang mencetak jumlahnya. `--check` mewajibkan `oracle: oe` untuk tulisan Server
Script, `site: fresh` untuk `newsite/**`, dan `oracle: oe` dengan `isolation: shared` untuk `app/**` (K-M6-70: pemulihan
DB akan melepas app-nya). Lajur OE memakai `--list-oe`, lalu memeriksa baris `ran<TAB><nama>` di
`DIFFTEST_SUMMARY_OUT`: satu baris per skenario yang langkahnya benar-benar berjalan, lulus atau gagal.

**Baris `seed:` (K-M6-13).** Baris yang ditanam langsung ke DB **kedua sisi** sebelum skenario, untuk data yang ada di site
nyata tetapi tidak bisa dibuat lewat HTTP Karat. Bukan cara menggantikan fitur yang belum di-port, dan bukan bukti bahwa
Karat bisa membuat dokumen itu.

```yaml
isolation: reset
oracle: oe
seed:
  - table: tabServer Script
    values: { name: s1, script_type: API, api_method: s1, allow_guest: 1, script: "x = 1" }
```

- `--check` menolak `seed` tanpa `oracle: oe`/`site: fresh`, tanpa `isolation: reset`, dengan tabel di luar `SEED_TABLES`
  (`scenario.rs`; awal: `tabServer Script`), dengan `values` kosong, dan dengan nilai selain string, angka, atau null.
  Boolean Frappe ditulis `0`/`1`; `${var}` ditolak karena isi kedua sisi harus sama persis.
- Runner memeriksa ulang semuanya sebelum menulis, dan menolak sisi oracle hidup juga di dalam jendela oracle.
- Hanya INSERT, satu transaksi per sisi. Kolom yang tidak ada persis di `information_schema`, INSERT yang gagal, dan
  peringatan server (nilai terpotong atau dikonversi) menggagalkan skenario sebelum request pertama. Kolom yang tidak
  disebut mendapat bawaan tabel, jadi isi `creation`, `modified`, dan `owner` bila skenario membacanya.
- Urutan per sisi: reset DB, tanam, kosongkan cache, berkas site; lalu login, potret dbdiff "sebelum", dan langkah. Baris
  tanaman ada di kedua potret, jadi tidak muncul sebagai selisih. Self-check menanam ulang di kedua fase.
- Sesudah skenario, lulus atau gagal, `suite::drive` memulihkan kedua DB ke pristine. Pada `--full-dbdiff` segmen
  "pembersihan seed" diambil lebih dulu supaya residu skenario itu tetap dibandingkan. Pemulihan yang gagal menggagalkan
  run, dan skenario `shared` sesudahnya ditolak `TIDAK-DIJALANKAN`. Proses harness yang dimatikan paksa di tengah skenario
  tidak membersihkan apa pun. Karena itu run berikutnya memeriksa tabel `SEED_TABLES` sebelum property test dan skenario
  pertama: ada baris sisa = kedua DB dipulihkan dan catatannya dicetak, atau run ditolak (exit 2, `TIDAK-DIJALANKAN`) bila
  `DIFFTEST_RESET` tidak tersedia. Oracle hidup tidak diperiksa karena `seed:` tidak pernah ditulis ke sana.
- `write/harness/m6_seed` dan `m6_seed_after` membuktikan request pertama membaca baris tanaman walau worker OE menyimpan
  peta Server Script lama di memorinya (`frappe.client_cache`), dan bahwa baris itu hilang sesudahnya.

**`site: fresh` (M6-D11).** Skenario atas site hasil `new-site`, tanpa fixture KT; selalu `isolation: reset`. Satu run
melayani satu site, jadi skenario fresh berjalan di run sendiri:

```text
DIFFTEST_SITE=fresh DIFFTEST_RESET=all DIFFTEST_PRISTINE_DB=<DB snapshot newsite> \
  DIFFTEST_ORACLE_HOST=<site OE> DIFFTEST_KARAT_HOST=<site Karat> karat-difftest [--only-exact newsite/…]
```

- Kedua DB dipulihkan dari snapshot newsite sebelum setiap skenario, lewat mekanisme `isolation: reset`.
- Ditolak: oracle hidup, `DIFFTEST_PRISTINE_DB` yang tidak diset, DB pristine yang memuat tabel `tabKT …` atau tidak punya
  `tabDocType`, reset yang tidak tersedia di salah satu sisi, property test, dan pilihan `--only` yang bukan `site: fresh`.
  Run `--site fixture` menolak skenario `site: fresh` yang terpilih.
- Run utuh ber-fixture terhadap OE atau Karat vs Karat mengeluarkan skenario fresh hanya dengan `--without-fresh`, yang
  mencetak jumlahnya (`site: fresh: <n> skenario dijalankan di lajur newsite`). Pilihan eksplisit yang menunjuk skenario
  fresh, oracle hidup, dan `--site fresh` ditolak bersama opsi itu. Lajur OE ber-fixture memakainya; kelengkapan lajur
  tetap diperiksa dari `--list-oe` dan baris `ran`. Skenario `scenarios/app/*` butuh app demo terpasang, jadi lajur lain
  mengeluarkannya dengan `--without app/`; pelaksananya lajur `app` (`scripts/demo-parity.sh`, K-M6-70).
- Run fresh tanpa `--only` memilih semua skenario fresh dan mencetak jumlah skenario lain yang bukan bagiannya.
- `fixtures/files.tar` tidak dipakai; berkas site hanya dipulihkan bila `DIFFTEST_FILES_TAR` diset.
- `harness.sh: ensure_pristine_db` mengisi DB pristine dari snapshot fixture, jadi bukan untuk DB snapshot newsite.

**Sink SMTP.** `${smtp_host}` dan `${smtp_port}` diisi per run dari `DIFFTEST_SMTP_HOST` dan `DIFFTEST_SMTP_PORT`, sama di
kedua sisi karena tersimpan di `tabEmail Account` dan ikut dibandingkan. Hanya alamat loopback atau jaringan privat dan
port >= 1024. Skenario yang memakainya tanpa sink dilaporkan `TIDAK-DIJALANKAN` (gagal). `--check` dan `gen --check`
menolak `smtp_server`/`smtp_port` literal; yang boleh hanya variabel itu, nilai kosong, dan alamat mati (port 9 atau host
`*.invalid`).

Servernya `karat-difftest smtp-sink --listen IP:PORT [--listen ...] --out FILE`. `scripts/difftest.sh` membukanya di gateway
jaringan docker bawaan (`bridge`) saja, yang terjangkau dari container (oracle hidup dan OE) dan dari Karat di host. Bukan
di gateway jaringan oracle: alamat itu IP klien di mata oracle hidup, jadi masker `<CLIENT_IP>` mengenai `smtp_server` di sisi
oracle saja (K-M6-110). Email yang
diterima dicatat dan tidak pernah diteruskan. Isi dialog menentukan penolakannya: `AUTH PLAIN` hanya menerima sandi
`Karat#Sink1`, penerima berawalan `refuse` dijawab 550, pesan di atas 1 MiB dijawab 552, dan `MAIL` kedua tanpa `RSET`
dijawab 503. Sandi tidak dicatat, tetapi tautan ber-token di isi email ikut tercatat: simpan `--out` di direktori run,
bukan di repo.

`scripts/difftest.sh` menyalakan dan mematikan sink sendiri (`DIFFTEST_SINK_PORT`, catatan
`target/difftest/smtp-sink-<port>.jsonl`): port 20083 untuk self-check, 20084 untuk oracle vs Karat, dan di `ci.sh` 20083
untuk OE-1 serta 20085 untuk OE-2, karena rantai OE-2 berjalan serentak dengan tahap `difftest`. `DIFFTEST_SINK_PORT=0`
mematikannya; sink pemanggil dipakai bila `DIFFTEST_SMTP_PORT` sudah diisi. Run paralel lain memakai port miliknya. Port yang
terpakai dicatat dan hanya menggagalkan skenario yang membutuhkan sink. Diuji `scripts/ci-parallel-test.sh` kasus 14x.

### Email (`expect_mail`)

```yaml
- name: minta tautan reset
  request: { method: POST, path: /api/method/frappe.core.doctype.user.user.reset_password, json: { user: "${user}" } }
  expect_mail: { count: 1 }            # settle_ms: batas tunggu, bawaan 5000, paling besar 15000
  expect_same: [status, body, mail]    # atau mail[0].headers, mail[0].text, ...
  capture:
    link: { path: "mail[0].text", regex: '(http\S+update-password\S+)', secret: RESET_LINK }
```

Sesudah respons, runner menunggu antrean job kedua sisi kosong, lalu membaca catatan sink. Setiap sisi wajib mengirim tepat
`count` email; `count: 0` berarti tidak boleh ada email. Tunggunya berhenti begitu syarat itu terpenuhi, jadi `settle_ms`
hanya batas atas. Hanya untuk `isolation: reset`, dan butuh `DIFFTEST_SMTP_LOG`.

`mail[i]` berisi `envelope` (`user` = nama login AUTH, `from`, `params`, `rcpt`), `headers` (nama dan nilai, urutan asli),
`structure` (jenis dan header tiap bagian MIME), `text`, `html`, dan `attachments` (`filename`, `type`, `content`). Header
dan isi sudah didekode.
Urutan `mail` menurut penerima, lalu subjek, bukan urutan tiba. `--check` menolak indeks di luar `count`, field yang tidak
ada di daftar itu, dan `expect_mail` yang hanya membandingkan `$len`, `$keys`, atau `bare_newlines`. Saat run, path `mail`
yang kosong di kedua sisi (misalnya `mail[0].headers.subject`, padahal namanya `Subject`) menggagalkan langkah;
`bare_newlines` boleh kosong.

- **Pembagian sisi**: host di header `X-Frappe-Site`. Port diabaikan, jadi alamat permintaan dan alamat site satu sisi
  dikenali sebagai sisi yang sama. Email tanpa header itu, atau dari host lain, menggagalkan langkah.
- **Email yang tidak diharapkan**: email yang tiba sesudah langkahnya, atau dikirim langkah tanpa `expect_mail`, menggagalkan
  langkah berikutnya yang ber-`expect_mail` atau akhir skenario. Skenario tanpa satu pun `expect_mail` tidak memeriksa sink.
- **Masker** (`mime_norm::mask`): `Date`, bagian lokal `Message-Id`, boundary, angka `SIZE`, dan token tautan (`key`,
  `_signature`, `login_token`, `token`). Token diganti panjang dan jenis karakternya (`<TOKEN 56 hex>`), jadi token kosong
  atau terpotong tetap terlihat. `Date` menjadi `<DATE -0000>` dengan zona aslinya; tanggal yang bentuknya lain, harinya
  salah, atau lebih dari satu jam dari jam harness dibiarkan, jadi terlihat berbeda. `capture` membaca nilai sebelum masker.
- **Yang tidak dibandingkan**: lipatan baris header, bentuk encoded word, dan ukuran `SIZE`. Bentuk byte pesan dijaga golden
  S11a di `crates/karat-email`. Email berbaris LF tanpa CR terlihat sebagai `bare_newlines`, dan batas penutup yang hilang
  sebagai `closed: false`.
- Pesan galat hanya memuat penerima, subjek, dan pengirim.

Uji: `runner::tests::expect_mail_compares_emails_of_both_sides`, `late_email_fails_the_scenario`,
`smtp_sink::tests::emails_are_split_by_site`, dan uji `mime_norm`.

**Skenario harness** `scenarios/write/harness/m6_*`: `m6_table_born` dan pasangannya `m6_table_born_after` (tabel dan
sequence lahir, lalu di-`DROP` reset), `m6_ddl_snapshot` (E4), `m6_repeat` (`--repeat`).

## Target OE dan pagar oracle hidup di runner (M5, tahap S3)

docs/m5/plan.md M5-D18 h butir 1-3, M5-D5 l. Pelengkap bagian "Oracle efemeral" (sandbox milik S2).

- **Pagar oracle hidup**: reset DB, `FLUSHALL` `redis-cache`, dan pemulihan berkas sisi oracle hidup (DB tanpa awalan
  `karat_`, atau pengosong cache/berkas lewat `docker compose`) hanya berjalan bila proses membawa token jendela aktif
  (`KARAT_ORACLE_WINDOW`, `fsrestore::inside_oracle_window`). Di luar jendela skenario `isolation: reset` dilaporkan
  `TIDAK-DIJALANKAN` tanpa request apa pun (`main.rs:reset_setup`, `runner.rs:live_oracle_fence` di
  `Runner::reset_side`, `oracle_jobs::flush_oracle_cache`).
- **Pagar cakupan oracle hidup** (K-M5-8, K-M5-14, M5-D21; penutupan S3 14 Des 2026): tanpa token jendela, run yang
  memilih skenario di bawah `write/`, `desk/`, atau `auth/` (termasuk run tanpa `--only`, mis. `--milestone M4` atau
  `make difftest-self`) ditolak seluruhnya terhadap oracle hidup sebelum kunci oracle dan sebelum request apa pun
  (exit 2, galat `TIDAK-DIJALANKAN: pagar oracle hidup (M5-D21, K-M5-8)` yang menyebut cara menjalankan `--only read/`).
  `read/` dan `www/` tetap boleh; skenario `isolation: reset`/`ddl: true` di dalamnya dicetak di awal run dan tetap
  dilaporkan `TIDAK-DIJALANKAN` (gagal, tanpa request). `--only www/` ikut memilih `write/www/*` (substring), jadi untuk
  www/ pakai `--only-exact`. OE (`DIFFTEST_ORACLE_KIND=oe`), self-check Karat vs Karat, dan proses ber-token jendela
  (`ci.sh full`, agen gerbang) tidak terkena. Property (`--property-only`, `--property-password`) tidak menjalankan
  skenario terpilih, jadi tidak dipagari. `scripts/difftest.sh` memanggil `karat-difftest --fence-check ARG...`
  (penilaian pilihan yang sama, tanpa kunci dan request) sebelum pemulihan, penjaga counter, dan menyalakan Karat.
  Kode: `main.rs:live_scope_fence`; uji `live_oracle_scope_fence_write_desk_auth` dan `tests/live_fence.rs`
  (biner terhadap oracle tiruan yang menghitung koneksi: ditolak = 0 koneksi; `--only read/` dan token jendela =
  request terkirim).

```text
scripts/difftest.sh --self-check --only read/            # oracle hidup di luar jendela: boleh
scripts/difftest.sh --self-check --only-exact write/x    # ditolak (exit 2); pakai OE atau Karat vs Karat
```

- **Target OE** (`DIFFTEST_ORACLE_KIND=oe`, dicetak `scripts/oracle-sandbox.sh serve`): wajib `DIFFTEST_ORACLE_DB`
  (DB `karat_m5<s|g|r>NN_oe`), `DIFFTEST_ORACLE_REDIS=127.0.0.1:198NN`, `DIFFTEST_ORACLE_FILES=<direktori site OE>`, dan
  `DIFFTEST_ORACLE_URL` di port `197NN`; DB, proyek compose (`DIFFTEST_ORACLE_COMPOSE=karat-oracle`), Redis, dan port
  oracle hidup ditolak (exit 2), variabel OE tanpa `kind=oe` juga. Kind `oe`: tanpa kunci oracle bersama dan penjaga
  counter/seed; antrean RQ lewat TCP (`EVAL_RO` dengan isi yang sama); reset cache = hapus semua kunci
  selain `rq:*` (cache dan antrean OE berbagi satu Redis); `fs_check` dan pemulihan berkas di `DIFFTEST_ORACLE_FILES`;
  `encryption_key` dari `site_config.json` OE. `scripts/difftest.sh` dengan `DIFFTEST_ORACLE_KIND=oe` tidak menyentuh
  oracle hidup (`DIFFTEST_RESTORE=all` hanya memulihkan DB Karat; reset sisi OE oleh runner; pool Karat 4).

```text
eval "$(scripts/oracle-sandbox.sh serve)"
DIFFTEST_RESET=all DIFFTEST_PRISTINE_DB=karat_m5s03_pristine scripts/difftest.sh --self-check --only-exact write/x
```

- **Antrean job (O3, W5)**: probe antrean oracle hidup memakai satu `redis-cli` persisten di `redis-queue` (`EVAL_RO`,
  baca saja; 135 ms -> 0,2-0,5 ms per pembacaan) dengan jalan kembali probe lama (`DIFFTEST_ORACLE_JOBS=docker`, atau
  otomatis bila proses persisten mati/macet; dicatat di log). Memo "antrean idle" sah sampai interaksi berikutnya
  dengan server (request langkah, realtime, login/logout, reset). Antrean job Karat (`jobs_karat.rs`, diisi S10)
  ditunggu serentak dan wajib idle juga.
- **Rincian waktu (W7)**: baris skenario `=> LULUS (2,3 dtk)`; ringkasan TSV (`DIFFTEST_SUMMARY_OUT`, juga untuk
  self-check di CI) memuat `jobs_wait_count`, `jobs_wait_seconds`, `jobs_memo_hits`, `jobs_fallback_reads`,
  `reset_count`, `reset_seconds`, `end_pause_seconds`, `full_dbdiff_seconds`, `property_seconds`; `DIFFTEST_TIMING_OUT`
  `scripts/difftest.sh` mencatat waktu `restore-oracle`/`restore-karat`. Statistik lintas run:
  `python3 -I scripts/report/ci-stats.py --milestone M5 --full-only`.

## Langkah berisiko dan `ddl` (M5, tahap S3)

docs/m5/plan.md M5-D5 c, customize.md H-C1/H-C3. `karat-difftest --check` (`scenario.rs:step_risks`, pemeriksaan
statis path dan argumen request):

- `ddl: true` wajib `isolation: reset` (semua milestone), kecuali di `scenarios/app/**`.
- Di `scenarios/app/**`, langkah DDL dan Customize Form cukup ber-`ddl: true` (K-M6-82). DB-nya dipulihkan di awal lajur,
  dan `scripts/demo-parity.sh` membandingkan skema serta isi penuh sesudah semua skenario. Langkah lain yang hanya boleh di
  `reset` tetap ditolak di sana.
- Langkah DDL wajib `ddl: true`: tulis Custom Field atau DocType, Property Setter dengan properti kolom (`fieldtype`,
  `length`, `precision`, `default`, `unique`, `search_index`, `not_nullable`) atau properti tak terbaca, method dokumen
  `save_customization`/`reset_to_defaults`/`trim_table`, `custom_field.rename_fieldname` (POST).
- DocType yang selalu DDL dan DocType yang hanya boleh di `reset` adalah data sejak M6 S3:
  `crates/karat-difftest/data/{ddl,reset-only}-doctypes.txt`, satu DocType per baris, urut, komentar `#`. Tahap pemakai
  menambah barisnya lewat `scripts/commit-own.sh --patch`. Pemuat menolak daftar kosong, ganda, tidak urut, spasi di
  tepi, dan DocType yang ada di kedua daftar.
- Bentuk request yang dikenali: `/api/resource/…`, `/api/method/…`, padanannya di `/api/v1` dan `/api/v2` (termasuk
  `/api/v2/method/<DocType>/<method>`), dan `cmd=` di path mana pun (`guard.rs: api_route`, M6 S3).
- Langkah yang hanya boleh di `isolation: reset` atau jendela gerbang (ditolak di `shared` untuk milestone >= M5;
  sebelum M5 dicatat sebagai warisan): tulis User, Role, Has Role, User Permission, Custom DocPerm, DocPerm, Scheduled
  Job Type, System/Website Settings, Tag, Customize Form, Session Default Settings, Property Setter lain;
  `permission_manager.{add,update,remove,reset}`, `activate_scheduler`, `execute_event`, `skip_next_execution`,
  `clear_error_logs`, `mark_all_as_read`, `notification_log.mark_as_read`, `set_seen_value`, `user.clear_session`,
  `switch_theme`, `update_password`/`change_password`/`reset_password`/`bulk_add_roles`/`bulk_remove_roles` (POST),
  `set_session_default_values`, `add_tag`/`add_tags` dengan Tag selain seed `kt*`, `as`/login `user_nosettings` dan
  `user_lockout`. Penguncian login dan rate limit tidak terdeteksi statis (penjaga runtime M5-D21). Sejak M6 S3 juga
  penulisan counter langsung: Document Naming Rule dan method dokumen `update_series_start`.
- Skenario `ddl: true` ber-`isolation: reset` mendapat langkah laporan `dbdiff (skema)`: selisih skema DB tiap sisi terhadap DB pristine
  (`schema::SchemaDump::diff`, A = pristine) dibaca sesudah langkah dan dibandingkan baris per baris. dbdiff isi
  skenario ddl mengambil isi "sebelum" dari DB pristine untuk tabel yang masih sama dengan pristine saat dbdiff mulai, dan
  dari salinan yang dibaca saat itu untuk tabel yang sudah berbeda (mis. `tabUser` sesudah login). Tidak ada lagi
  transaksi snapshot untuk skenario ddl, jadi tabel yang dibangun ulang `ALGORITHM=COPY` di tengah skenario tetap
  terbandingkan (C-M5-2 baris 1, E4 review G4 M5; `runner::DdlSnapshot`, skenario `write/harness/m6_ddl_snapshot`).
- Tabel atau sequence yang lahir atau hilang selama skenario dibandingkan sebagai daftar (`dbdiff::table_lifecycle`, baris
  `lahir X`/`hilang X`), jadi DocType yang tabelnya hanya ada di satu sisi menggagalkan dbdiff walau belum berisi baris;
  baris tabel yang lahir dibandingkan sebagai `added`.
- Sejak G4-fix-h (K-M5-73 a, review G4 G4E-1) kolom dan tabel yang hanya ada di satu sisi selisih membawa definisi dan
  posisinya: `kolom `tabX`.`c` hanya di B, posisi <n> sesudah `<kolom>`: <tipe> [NOT] NULL default=<v> …` dan
  `tabel `tabX` hanya di B` diikuti setiap baris skema tabelnya (`schema::delta_lines`), jadi kolom baru oracle dan
  Karat yang beda tipe, NULL, default, atau posisinya tidak lagi tampak sama. Urutan relatif kolom bersama juga
  dilaporkan bila himpunan kolom beda. Kasus nyata: `rename_column` upstream
  (`frappe/database/mariadb/database.py:rename_column`) hanya memakai `get_column_type`, jadi NOT NULL/DEFAULT kolom
  Int hilang di oracle (DEV-49); skenario `write/custom_field/rename_fieldname` kini memakai kolom Data sekali pakai
  `custom_e2e_dev` supaya tanpa residu.

## Helper E2E dan mode laporan `@M5` (M5, tahap S3)

- Setiap test spec M5 memakai `{ tag: '@M5' }`. Sampai penutupan M5, selama `KARAT_MILESTONE` < M5,
  `e2e/scripts/run-tagged.sh` menjalankan `TARGET=karat` dua kali: `--grep-invert @M5` bergerbang lalu `--grep @M5
  --pass-with-no-tests` laporan (baris `e2e-karat:m5 laporan rc=<n>` di `target/ci/history.tsv`, batas log H9
  `h9-m5-mark.txt`); `TARGET=oracle` selalu bergerbang untuk semua spec (M5-D3). **S26b** (penutupan M5) menaikkan
  bawaan gerbang `scripts/ci.sh`, `scripts/e2e-karat.sh`, dan `e2e/scripts/run-tagged.sh` ke M5 dan menghapus cabang
  mode laporan itu beserta batas log H9 `@M5`: satu run bergerbang untuk semua spec di kedua target, apa pun
  `KARAT_MILESTONE`, dan H9 memindai seluruh log proses A, B, dan worker (diuji `scripts/ci-e2e-report-test.sh` kasus
  1 dan 3).
- `e2e/tests/helpers.ts`: `requireRestoredRun(reason?)` (langkah penulis data admin: Karat/OE lolos, oracle hidup
  `oracle.localhost:8020` wajib token jendela aktif, di luar jendela `test.skip`, `CI=1` tanpa token = galat);
  `secondBrowser(browser, user, url = KARAT_URL_B)`; `eventually(fn, { timeout: 2000, interval: 50, label })` (latensi
  ke annotation `eventually`); `waitListLoaded(page, doctype)`; `allowSocketIo404()` (hanya OE tanpa proksi
  socket.io); `oeWithoutSocketIo()` (benar bila `E2E_TARGET_KIND=oe` tanpa `E2E_OE_SOCKETIO_PORT`; kelonggaran galat
  socket.io dan lewatan langkah realtime hanya berlaku di sini); `dbQuery(sql)` (hanya `TARGET=karat`, SELECT, DB
  `E2E_KARAT_DB`).
- OE sebagai target Playwright: `TARGET=oracle E2E_TARGET_KIND=oe ORACLE_URL=http://oracle.localhost:<197NN>`, ditambah
  `E2E_OE_SOCKETIO_PORT=<199NN>` (port `SANDBOX_SOCKETIO_PORT` sesudah `scripts/oracle-sandbox.sh socketio`) untuk
  spec realtime: `login()` memasang `routeOeSocketIo` yang meneruskan polling dan websocket `/socket.io` ke proses
  socketio OE dengan header `Origin` dan `X-Frappe-Site-Name` seperti blok nginx frontend oracle (S24 `28390e7`; wajib
  untuk `desk-timeline*.spec.ts` dan langkah e `desk-user-role`). `desk-realtime.spec.ts` (M1) tetap tidak untuk OE:
  websocket yang di-route tidak memicu `page.on("websocket")`. Di oracle hidup proksi tidak dipakai (nginx 8020).
- Laporan JSON (`E2E_JSON_REPORT`, diisi ci.sh) dipetakan `scripts/ci-acceptance-map.tsv` ke baris
  `acceptance:<n> <ok|GAGAL|belum ada> <metrik>` (`scripts/report/ci-stats.py acceptance`).

## Worker Karat dan antrean job (M5, tahap S10)

Sejak commit peralihan S10 (M5-D9 g) bawaan `KARAT_JOBS_BACKEND` adalah `redis`: `frappe.enqueue` di Karat mendorong
job ke antrean Redis `redis_queue` site (dev/CI = Redis Karat 6320, kunci `<db>|karat:jobs:*`, model kunci
`docs/m5/jobs.md` 7.2) dan `karat worker` menjalankannya sesudah respons, seperti worker RQ oracle.

- `scripts/difftest.sh` menyalakan satu `karat worker` (`ALLOW_KARAT_DEV=1`, `KARAT_SITES` dan `KARAT_APPS` sama
  dengan `karat serve`) bila backend run itu `redis`; log worker ditambahkan ke log serve yang sama dengan `O_APPEND`,
  jadi baris `Karat M1:` dari job ikut atribusi H5 (`--karat-log`). Worker dihentikan (`SIGTERM`, shutdown hangat)
  bersama `karat serve` di trap EXIT.
- `scripts/e2e-karat.sh` menyalakan satu worker untuk DB dan sites proses A/B; lognya `karat-worker.log` ikut H9
  seperti log A/B (batas `@M5` dihapus S26b).
- `KARAT_JOBS_BACKEND=inline` (DEV-29) tetap bisa dipilih untuk satu run: tanpa worker, job berjalan di proses request
  sebelum respons, dan probe antrean Karat selalu nol.
- **W5** (`crates/karat-difftest/src/jobs_karat.rs`, M5-D4): `KaratJobsProbe` sisi Karat dipilih dari
  `KARAT_JOBS_BACKEND` proses `karat-difftest` (bawaan sama dengan `karat_jobs::JobsBackend::parse`). Untuk `redis`,
  `RedisKaratJobs` membaca `LLEN <db>|karat:jobs:q:{short,default,long}` ditambah `ZCARD
  <db>|karat:jobs:started:{short,default,long}` (job antre + dipegang worker) dalam satu `EVAL_RO` di Redis Karat
  (`redis_cache` config site, hanya `127.0.0.1`/`localhost`, prefix DB sisi Karat saja; ci.md 6.1 butir 10).
  Konfigurasi yang tidak terbaca menggagalkan run dengan pesan (bukan dianggap nol). Penantian `settle` dan sebelum
  dbdiff penuh menunggu antrean RQ oracle dan antrean Karat serentak (`tokio::join!`), masing-masing dua pembacaan nol
  berturut-turut; memo idle O3 berlaku untuk keduanya. Ringkasan run mencetak baris `tunggu antrean job: ...`.
- Job berantai (job yang meng-enqueue job lain, mis. `delete_bulk` -> `delete_dynamic_links` per dokumen): job yang
  sedang dijalankan terhitung di `started:*` sampai `finish` (ack sesudah commit job), lalu worker menjalankan antrean
  after-commit job yang mendorong job anak (`worker.rs`). Jeda antara ack induk dan dorongan anak hanya beberapa
  panggilan Redis di proses yang sama, jauh di bawah jeda 200 ms antara dua pembacaan nol; upstream mendorong job anak
  saat `frappe.db.commit()` di dalam job, sebelum job selesai (sisa risiko dicatat di `docs/m5/handoff-s10.md`). Bukti:
  `write/harness/settle_job_karat`.
- Error Log job gagal (`execute_job`: `frappe.log_error(title=method_name)`) membawa `metadata` `background_job`;
  `scenarios/write/dbdiff.yaml` `tabError Log` memasker nilai yang acak atau khas proses (`job_id`, `queue`
  `<bench_id>:<antrean>`, `kwargs.site`, dan `job_name`/`kwargs.method` yang di oracle berupa repr fungsi `<function
  ... at 0x...>` untuk `frappe.enqueue(<fungsi>)`); `method`, `kwargs.job_name`, `kwargs.kwargs`, dan `user` tetap
  dibandingkan. Bukti: `write/bulk/submit_missing_doc_error_log`.
- Skenario dengan job (`write/delete/*`, `write/bulk/*`, `write/desk/workspace_widgets_admin`, `write/harness/settle_job*`)
  dijalankan di OE dengan `scripts/oracle-sandbox.sh worker` (tanpa worker OE, penantian antrean oracle habis waktu).

## Uji bolak-balik

Tahap S4 (H10, M3-D13 butir 4, docs/m3/suite.md 2.6); diperluas M5 S2 (customize.md H-C4/H-C5, M5-D18).
`scripts/roundtrip.sh <db> [--copy]`:

1. skema `information_schema` (TABLES, COLUMNS, STATISTICS, tanpa nama DB) DB sumber dibandingkan dengan skema DB
   oracle sesudah suite yang sama (H-C5; bawaan `oracle_db_name`, atau `ROUNDTRIP_SCHEMA_BASE=<db>|pristine`): DDL
   skenario Karat wajib sama dengan DDL Frappe, bukan dilarang. Beda terhadap pristine dicatat informatif
   (`schema-pristine.diff`);
2. tabel yang checksum-nya berbeda dari pristine menentukan DocType yang dicek (`changed.txt`);
3. Redis sementara `karat-rt-[<ROUNDTRIP_STAGE>-]<pid>-redis` (redis:7.2, `--rm`, 127.0.0.1:16380-16389, M5-D6). Penjaga
   detak seperti `scripts/oracle-sandbox.sh`: container berhenti sendiri bila isi berkas penjaga bukan `run` (trap
   menghapusnya) atau mtime-nya > 900 detik (skrip menyentuhnya tiap 60 detik), lalu terhapus oleh `--rm`;
4. container `…-migrate` (`--rm`, image oracle) dengan direktori sites sementara (`apps.txt`, config, site
   `rt.localhost` dengan `logs`, `locks`, `private/files`, `public/files`): lebih dulu **schema-noop** (H-C4:
   `MariaDBTable(dt).validate(); alter()` untuk semua DocType non-Single non-virtual dengan `frappe.db.sql_ddl` direkam
   tanpa dieksekusi, transaksi di-rollback; lulus bila tidak ada DDL dan tidak ada galat, `schema-noop.json`), lalu
   `bench --site rt.localhost migrate`, lalu `get_doc` + `as_dict()` setiap dokumen DocType yang berubah (child lewat
   induk, Single lewat `tabSingles`, Version dan Deleted Document juga `json.loads(data)`, di-rollback), lalu file buatan
   container dibuka `a+rwX`;
5. skema sesudah migrate harus sama dengan sebelum. Isi data sesudah migrate tidak dibandingkan.

Jaringan `--network host` (DB lewat 127.0.0.1:3320), bukan jaringan compose oracle (`ROUNDTRIP_NETWORK=compose` untuk
cara pilot). Tanpa `--copy` DB asli ikut dimigrate dan skrip menolak bila masih ada koneksi lain ke DB itu
(`kill_idle_connections`): hentikan Karat dulu. `--copy` memigrate salinan `<db>_rt<pid>` lalu membuangnya. Log di
`ROUNDTRIP_LOG_DIR` (bawaan `target/roundtrip/<waktu>/`): `roundtrip.log`, `migrate.log`, `schema-*.tsv`, `*.diff`,
`get_doc.json`, `schema-noop.json`. 8 Des 2026 (salinan DB pribadi berisi tulisan Karat): migrate 16 detik, skema identik 6.989 baris,
`get_doc` 26 dokumen tanpa gagal.

## Acceptance 5: backup dan restore dua arah (M5, tahap S22)

`scripts/acceptance5.sh [--ci]` (SPEC.md:562, docs/m5/plan.md M5-D2 butir 5, docs/m5/cli.md 7.4) membuktikan bahwa
backup Frappe asli dipulihkan Karat dan backup Karat dipulihkan Frappe asli, tanpa menyentuh oracle hidup. Sisi Frappe
adalah OE tahap (`scripts/oracle-sandbox.sh`, image oracle terpatok); semua DB di server MariaDB oracle (3320):

| DB | Isi |
| --- | --- |
| `<awalan>_a5o` | DB site OE `oracle.localhost` (`SANDBOX_DB`): pristine v5 dari snapshot, lalu `bench restore` backup OE sendiri (arah 1), lalu `bench restore` backup Karat (arah 2) |
| `<awalan>_a5k` | DB site Karat `karat.localhost` (direktori sites sendiri di `target/a5/<tahap>-work`): `karat restore` backup OE, lalu ditulis Karat |
| `<awalan>_a5b` | DB site OE `a5b.localhost`: `bench restore` backup `bench backup` atas `_a5k` (arah 2) |

Awalan: `karat_citest` (`--ci`: OE tahap `ci`, Karat 8024, OE 8025, Redis OE 16398, port tetap M5-D6) atau `A5_DB`
tahap (`karat_m5<s|g|r|v>NN`, dengan `A5_STAGE`, `A5_KARAT_PORT`, `A5_OE_HTTP_PORT`, `A5_OE_REDIS_PORT`). Langkah:

1. OE `serve`, `bench backup --with-files` (backup Frappe asli atas pristine v5).
2. Oracle -> Karat: `karat restore` ke `_a5k` dan, serentak, `bench restore` backup yang sama ke `_a5o` (tanpa
   `--force`, stdin `/dev/null`: tanpa prompt). Lulus bila `CHECKSUM TABLE` semua tabel sama kecuali `tabSingles`,
   `tabSingles` sama kecuali System Settings `enable_scheduler`/`modified`/`modified_by` (ditulis ulang
   `toggle_scheduler` setiap restore, cli.md 3.3 butir 5.7), `karat-difftest schema --against` dan
   `karat-difftest dbdiff` (dbdiff penuh) sama, manifest berkas Karat = OE = `fixtures/files-v4.sha256`. Lalu
   `karat serve` atas `_a5k`: login Administrator password lama, `getdoc` `kt5-customized-1` (Custom Field),
   `frappe.client.get_password` KT Types `ktt-001` sama dengan jawaban OE, token `user_limited`, unduh
   `/private/files/kt4-private.txt` (sha256 fixture).
3. Karat menulis lewat HTTP: `save_customization` +1 Custom Field Data di KT Customize, dokumen KT Customize ber-nama
   hash dengan nilai field itu, User ber-password (login User itu), `upload_file` privat terlampir. Log `karat serve`
   wajib tanpa baris `Karat M1:` (H5).
4. Karat -> oracle: `karat backup --with-files` atas `_a5k` dan `bench backup` atas DB yang sama (site OE
   `a5k.localhost`); blok metadata header ketiga dump sama (`version = 16.63.1`). Serentak `bench restore` backup Karat
   (dengan berkas) ke `_a5o` dan backup bench ke `_a5b`, tanpa prompt. Lulus bila `_a5o` = `_a5b` dan `_a5k` = `_a5o`
   (CHECKSUM + aturan `tabSingles`), skema dan dbdiff `_a5o` vs `_a5b` sama, manifest berkas Karat = OE (memuat berkas
   unggahan), `bench migrate` atas `_a5o` tanpa perubahan skema, dan `get_doc` + `as_dict()` semua dokumen DocType
   yang tabelnya diubah Karat (logika `rt_check.py` uji bolak-balik; baris anak berinduk bukan DocType, mis.
   DefaultValue `parenttype = '__default'`, dilewati dan dicatat `skipped`) ditambah dokumen tulisan Karat,
   `check_password` User baru, isi berkas unggahan, dan field kustom di meta.
5. Uji negatif (cli.md 3.7) `karat restore` ke `_a5k` dan `bench restore` ke `_a5b`: backup partial (`karat backup
   --include ToDo`), header `version = 16.99.0`, berkas tanpa `__Auth`; masing-masing exit 1 dengan pesan upstream yang
   sama dan DB tujuan tidak berubah.
6. Pembersihan di trap EXIT (juga saat gagal; sisa run terputus dibersihkan di awal, pola
   `backup_restore::round_trip_db`): `karat serve`, `oracle-sandbox.sh down --drop`, DB `_a5k`/`_a5b` dan semua user
   MariaDB bernama sama, Redis Karat `<_a5k>|*`, direktori kerja. `A5_KEEP=1` membiarkan semuanya.

Kunci bersama oracle hidup tidak diambil: `karat-difftest dbdiff` hanya membandingkan dua DB uji, jadi
`KARAT_ORACLE_LOCK` diarahkan ke berkas di direktori kerja dan tahap tidak menunggu jendela eksklusif tahap difftest.
Log di `A5_LOG_DIR` (bawaan `target/a5/<tahap>-<waktu>/`): `acceptance5.log`, keluaran setiap restore/backup,
`checksum-*.tsv`, `*.diff`, `dbdiff-*.txt`, `files-*.txt`, `header-*.txt`, `oe-get_doc.log`, `neg-*.log`. Baris terakhir
`acceptance:5<TAB><ok|GAGAL><TAB><metrik>` dibaca `scripts/report/ci-stats.py` lewat `scripts/ci-acceptance-map.tsv`.

Di CI: tahap latar `backup-rt` (`scripts/ci.sh`, bagian `full`, berpasangan dengan `difftest` lewat `pair_of`, O8;
`prepare_pair` membangun karat-cli dan karat-difftest). Diuji `scripts/ci-parallel-test.sh` kasus 11
(`CI_PARALLEL_A5_REAL=1` menjalankan skrip asli dengan tahap latar tiruan berbeban CPU). 19 Des 2026 (OE s22, HEAD
`9b54d52`): 239 detik (serve + impor snapshot 68, arah 1 76, arah 2 76, migrate + `get_doc` 10, negatif 3), 344 tabel.

## Tahap CI difftest sejak M3

`scripts/ci.sh difftest` (docs/m3/plan.md S4). Selalu: pulihkan oracle + DB pristine, self-check (reset berurutan).
Bila `KARAT_MILESTONE` ≥ M3 (dinaikkan Gerbang 4): pulihkan oracle dan `karat_difftest` lagi, oracle vs Karat (dbdiff
skenario `write/**`; dbdiff penuh tepat setelah skenario bergerbang, K17), uji paralel P1-P4 terhadap oracle dan Karat
(P1 bergerbang), Karat dihentikan, lalu `scripts/roundtrip.sh karat_difftest`. Karat tahap ini berjalan dengan pool
DB = request serentak oracle (K18, diisi `scripts/difftest.sh`). Baris tambahan `target/ci/history.tsv`:
`difftest:parallel-<varian>-<target>` dan `difftest:roundtrip`. Di bawah M3: self-check lalu oracle vs Karat seperti M2.

Sejak M4 (tahap S3, M4-D3, M4-D4 a, M4-D21):

- Tahap yang menulis atau memulihkan oracle (`e2e-oracle`, `difftest`, `difftest-self`) berjalan di jendela eksklusif
  oracle; `scripts/ci.sh` membukanya sendiri (`oracle_window_begin ci-<stempel>`) bila belum di dalam jendela, dan
  menutupnya di akhir.
- `stage_difftest` diakhiri langkah akhir jendela (`finalize_oracle`): `restore_oracle` (DB snapshot dan berkas
  `fixtures/files.tar`), `fixtures/verify-v<n>.sql` terbaru dengan "TOTAL DIFF" 0, counter oracle sama dengan DB
  pristine snapshot (`karat-difftest counters`), dan berkas site sama dengan `fixtures/files-v4.sha256`
  (`verify_files`). Tahap lain yang menulis oracle tanpa penutup itu (mis. `ci.sh e2e-oracle` saja) diikuti tahap
  `oracle-final` otomatis.
- Run oracle vs Karat menulis `DIFFTEST_SUMMARY_OUT=$logdir/difftest-summary.tsv`. Baris history tambahan:
  `difftest:self-check`, `difftest:oracle-vs-karat`, `difftest:roundtrip`, `difftest:oracle-final` (dengan durasi),
  `difftest:di-atas-gerbang` `<lulus>/<jumlah> lulus (tidak bergerbang)` (skenario di atas gerbang, setiap gerbang),
  `difftest:d4-log` `<laporan|tegas> N baris` (mode dari keadaan run: kunci `d4_mode` ringkasan, cadangan baris
  `log Karat:` di log; `GAGAL H5 mati` di gerbang ≥ M4 bila atribusi mati, `mati` di bawahnya; review G4 C-2),
  `difftest:ringkasan` `tidak ada` (ringkasan tidak ditulis; gagal di gerbang ≥ M4), dan `difftest:5xx`.
  `e2e-karat` menulis `e2e-karat:h9` (`<h9_mode> N isu`) dari `target/e2e-karat/m4-report.txt` (S4), atau
  `e2e-karat:ringkasan` `tidak ada` bila ringkasan tidak ada (gagal di gerbang ≥ M4 walau Playwright lulus).
- Baris history lain sejak penutupan M4 (S18, H8, review G4 C-2): `gerbang` `<milestone> <tahap…>` sekali per run
  (stempel penutupan dicocokkan dengan gerbangnya, mis. `M4 oracle rust e2e-oracle audit difftest e2e-karat`),
  `rust:uji-db` `dilewati (<alasan>)` bila uji integrasi DB tidak dijalankan (gagal di run `full` gerbang ≥ M4
  kecuali `KARAT_CI_ALLOW_NO_DB_TESTS=1`), dan `rust:m4-docs` (baris terakhir `scripts/check-m4-docs.sh`, atau
  `GAGAL`). Cabang mode laporan `@M4` (`difftest:m4`, `e2e-karat:m4`, `--grep @M4` dengan exit diabaikan di
  `e2e/scripts/run-tagged.sh`) dihapus S18: bawaan gerbang `scripts/ci.sh` saat itu M4, dan semua spec bergerbang.
  Bawaan gerbang M5 sejak S26b (cabang `@M5` juga dihapus, lihat bagian "Helper E2E dan mode laporan `@M5`").
- Gerbang < M4: `KARAT_STUB_REPORT=1` diekspor (aturan registri 7–9 hanya dicetak), H5 dan H9 hanya mencetak.
  Gerbang ≥ M4: `KARAT_STUB_REPORT` dihapus dari env, `GAGAL D4-LOG` dan H9 tegas. Butir H9 log proses B
  (`/socket.io` dan getdoc) hanya berlaku bila run memilih `desk-realtime-two.spec.ts`: run `scripts/e2e-karat.sh`
  berargumen (`--grep …`) diperiksa dengan `npx playwright test --list`, dan bila spec itu tidak terpilih butir log B
  dilewati (`h9_b_skipped 1` di `m4-report.txt`, review G3 E-4); run tanpa argumen (CI) selalu tegas.
- `e2e-oracle` dan `e2e-karat` mengekspor `E2E_SUBMITTABLE="KT Submittable"`; `e2e-oracle` memakai `CI=1` dan, bila dari
  `full`, memulihkan oracle lebih dulu.
- Disk (M4-D24): `scripts/prune-target.sh` hanya dengan `CI_PRUNE=1`. Agen tahap menjalankan `ci.sh rust` dengan DB
  dan port pribadi: `KARAT_CI_DB`, `KARAT_CI_SITES_DIR`, `KARAT_CI_SMOKE_PORT`, `KARAT_CI_SMOKE_SITES`.
- Perbaikan `set -e` (S3): tahap dulu dijalankan sebagai `if ( set -euo pipefail; stage_x ) …`. Bash mengabaikan
  `set -e` di seluruh perintah yang dievaluasi sebagai kondisi, termasuk di dalam subshell itu, jadi tahap hanya gagal
  bila perintah terakhirnya gagal (contoh: `cargo test --workspace` gagal di tengah `stage_rust`, smoke ping lulus,
  tahap tercatat `ok`). Sejak S3 subshell tahap dijalankan di luar kondisi (`run_stage`), begitu juga
  `finalize_oracle` di `stage_difftest`. Pemindaian 25 run terakhir `target/ci/` tidak menemukan tahap `rust`/`audit`
  yang tertutupi bug ini.
- Tahap paralel (K-G2-10, K-G3-6): urutan `full` adalah `oracle rust e2e-oracle audit difftest e2e-karat`, dan dua
  pasangan berjalan bersamaan (`run_pair`, `pair_of`): `e2e-oracle` di latar belakang selama `rust`, dan `e2e-karat`
  (DB `karat_dev`, port 8021/8023) di latar belakang selama `difftest`. Log dan baris history tetap per tahap,
  kegagalan salah satunya menggagalkan CI, dan `CI_SERIAL=1` kembali serial penuh. Uji runner:
  `scripts/ci-parallel-test.sh` (dijalankan tahap `rust`).
- Sinyal (review G3 E-2): setiap tahap berjalan di process group sendiri (`start_group`, stdin `/dev/null`). Saat
  `ci.sh` keluar (EXIT, INT → 130, TERM → 143), `close_window` mengirim SIGTERM ke seluruh process group tahap yang
  masih hidup, menunggu paling lama `CI_KILL_GRACE` detik (bawaan 10), lalu SIGKILL; Playwright, `karat serve`, dan
  `karat-difftest` tidak menjadi yatim, lalu jendela oracle dilepas.

## Konkurensi sisi A/B (O4, M5 tahap S3b)

Tahap S3b (docs/m5/plan.md bagian 3.2 S3b, M5-D4, docs/m5/ci.md 6.1 butir 9 dan 7.5; serah terima
docs/m5/handoff-s03b.md). Di oracle vs Karat, isi setiap tahap per skenario dijalankan serentak di kedua sisi
(`tokio::join!` di runtime `current_thread`, jadi I/O kedua sisi saling menyela):

- reset `isolation: reset`: pemeriksaan tanpa efek kedua sisi dulu (konfigurasi sisi, pagar oracle hidup M5-D18 h;
  satu gagal = tidak ada sisi yang direset), antrean job oracle dan Karat ditunggu idle sekali, lalu DB, cache, dan
  berkas tiap sisi dipulihkan serentak lewat koneksi admin sendiri;
- login setup, snapshot dbdiff "sebelum", request setiap langkah (termasuk langkah `realtime`: socket, `subscribe`,
  pemicu, dan jeda per sisi), akhir dbdiff (tunggu antrean sekali lalu `Snapshot::finish` serentak), logout teardown,
  dan sesi property.

Yang tidak berubah: batas antartahap dan antarlangkah tetap serial, jadi urutan request per sisi, atribusi log D-4 H5
per langkah (ekor log dibaca sebelum dan sesudah langkah, sesudah kedua sisi selesai), memo antrean O3, `db_check`,
`fs_check`, dan seluruh perbandingan sama seperti sebelumnya. Kegagalan satu sisi tidak menutupi sisi lain: galat
kirim atau galat reset kedua sisi dilaporkan (jalur lama berhenti di sisi A). dbdiff akhir skenario `ddl: true` tetap
berurutan (snapshot skema dan pristine). Self-check selalu berurutan: satu oracle melayani kedua sisinya, dan login
paralel Administrator ke oracle yang sama bisa 500.

Jalan kembali: `DIFFTEST_SERIAL_SIDES=1` (atau `karat-difftest --serial-sides`) mengembalikan perilaku berurutan lama
persis (sisi A dikirim dan dijawab dulu, lalu sisi B; satu koneksi admin reset). Mode yang benar-benar berjalan
dicetak `sisi A/B: ...` di awal dan akhir run, ditulis ke ringkasan `DIFFTEST_SUMMARY_OUT` (`sides_mode`
`serentak`/`berurutan`/`self-check`, `concurrent_steps`), dan dicatat `scripts/ci.sh` sebagai baris history
`difftest:sisi <mode> <n> langkah serentak` (ditandai `(DIFFTEST_SERIAL_SIDES=…)` bila datang dari env).

Uji: `cargo test -p karat-difftest --test runner_o4` (server tiruan yang menahan request ke-n sampai sisi lain
menerima request ke-n: O4 saling melihat di login, langkah, dan logout, jalur berurutan tidak; urutan request per sisi
sama di kedua mode; galat kedua sisi dilaporkan; beda yang disuntik terdeteksi) dan `runner::tests::o4_*` (korpus
laporan identik di kedua mode, atribusi H5 saat sisi oracle ditahan 300 ms, reset dulu lalu urutan per sisi,
self-check tetap berurutan). Gerbang flake: `--repeat 3` dengan O4 dan dengan `DIFFTEST_SERIAL_SIDES=1` terhadap OE +
Karat pribadi di tahap (langkah realtime tidak bisa terhadap OE, lihat handoff-s03b), lalu `desk/realtime` dan
`desk/limited` `--repeat 3` di jendela G2 sebelum angka CI otoritatif.

Tahap CI terkait (S3b): langkah latar `rust-db` (O8, M5-D4) dan `rust-cli` (S17 M6) menjalankan uji DB berat
`CI_HEAVY_DB_TESTS` dan `CI_HEAVY_CLI_TESTS` bersamaan dengan `difftest`; tahap `rust` menjalankan `cargo test
--workspace --lib --bins --test <semua uji lain>`, uji berat yang langkahnya tidak ikut run, lalu `--doc`
(`heavy_test_plan`, tanpa uji yang terlewat). Tahap latar mencatat durasinya sendiri `latar:<tahap>`. `ROUNDTRIP_SCHEMA_BASE` dari env ditolak `scripts/ci.sh` kecuali
`KARAT_CI_ALLOW_ROUNDTRIP_SCHEMA_BASE=1`, yang dicatat `difftest:roundtrip-base` (G1B-5).

## Binary Karat profil `ciopt` (O2b, M5 tahap G2-fix-c)

docs/m5/plan.md M5-D4 (jalur bersyarat dipicu G2), docs/m5/ci.md 7.3, handoff-wave2 bagian 6, K-M5-38/K-M5-40.
`[profile.ciopt]` di `Cargo.toml`: turunan `dev` (override paket dev ikut terwaris), `opt-level = 2`,
`debug-assertions` dan `overflow-checks` tetap aktif (perilaku panik dan cek overflow sama dengan binary uji),
`incremental = false`; keluaran `${CARGO_TARGET_DIR:-target}/ciopt/karat`.

- `scripts/difftest.sh --ciopt-build`: `nice -n 19 cargo build --profile ciopt -p karat-cli` (`KARAT_CIOPT_JOBS`,
  bawaan `CARGO_BUILD_JOBS` lalu 2), lalu stamp `ciopt/karat.stamp` (`rev=` HEAD saat build mulai, `sha256=` binary,
  `secs=` lama build).
- `KARAT_CI_PROFILE=ciopt`: tanpa `KARAT_NO_BUILD=1` difftest.sh membangun sendiri; dengan `KARAT_NO_BUILD=1` binary
  dipakai hanya bila segar (`ciopt_stale_reason`): stamp ada, rev stamp = HEAD, sha256 binary = stamp, dan tidak ada
  sumber di baris pertama dep-info Cargo `ciopt/karat.d` maupun `Cargo.toml`, `Cargo.lock`, `crates/*/Cargo.toml`
  yang lebih baru dari stamp atau hilang. Binary basi = exit 2 sebelum kunci oracle, pemulihan, dan Karat.
- `scripts/ci.sh full` (bawaan `ciopt`; tahap lain bawaan `dev`, `KARAT_CI_PROFILE=dev` untuk jalan kembali): build
  ciopt berjalan di latar selama self-check (self-check tidak memakai Karat), oracle vs Karat menunggu build lalu
  memakai binary itu; baris `difftest:profil ciopt <ok|GAGAL> tunggu <n>s` berdurasi lama build. Gagal build = gagal
  tahap. e2e-karat tetap `target/debug/karat` (tahap latar yang mulai bersamaan dengan self-check). `prune-target.sh`
  ikut memangkas `target/ciopt`.
- Uji: `scripts/ci-parallel-test.sh` kasus 10.

## Penghalang log H5 (O5, M5 tahap G3-fix-h)

K-M5-58, ADR 0009 "Usulan O5" dan "Pengukuran O5", docs/m5/ci.md 7.5b; serah terima docs/m5/handoff-g3fixh.md. Dulu
akhir setiap skenario oracle vs Karat ber-`--karat-log` menunggu jeda tetap `END_PAUSE` 200 ms supaya baris D-4 yang
ditulis sesudah respons terakhir (after-response, siklus request yang tetap berjalan sesudah 504, job worker) masih
terbaca untuk skenario itu: 131,8 dtk per run `full` di G3, dan baris yang datang sesudah 200 ms tetap salah skenario.

- **Karat** (`crates/karat-http/src/log_barrier.rs`, `pipeline::handle`): dengan env `KARAT_LOG_BARRIER=1` (tanpa env
  header diabaikan seluruhnya), request ber-header `X-Karat-Log-Barrier: <id>` (1-128 karakter `[A-Za-z0-9._:-]`)
  menunggu semua task terdaftar `karat_http::tasks` (siklus request lain, after-response) selesai, paling lama
  `tasks::DRAIN_TIMEOUT` 30 dtk, lalu menulis satu baris log JSON `fields.message = "penghalang log"`,
  `fields.log_barrier = <id>`, `fields.idle`, `fields.pending` sebelum siklusnya sendiri didaftarkan dan dijawab. Log
  satu proses ditulis sinkron dan berurutan (stdout ber-`LineWriter`), jadi saat respons penanda tiba semua baris task
  sebelumnya sudah ada di berkas. Penanda juga menunggu bus invalidasi (`karat_db::Sites::sync_buses`, paling lama
  5 dtk) dan mencatat hasilnya di `fields.bus`: semua pesan `<db>|karat:invalidate` yang terbit sebelum penanda sudah
  mengosongkan cache proses itu (K-M6-111).
- **Sesudah reset** (`runner.rs: Runner::settle_karat_cache`, K-M6-111): setiap reset sisi Karat diakhiri satu request
  penanda, sebelum login skenario. `PUBLISH` dijawab Redis begitu pesan diantar, jadi tanpa ini login yang menyusul bisa
  memakai System Settings sebelum reset. Penanda yang gagal membuat skenario tidak dijalankan (`reset karat: …`). Tanpa
  penghalang log: jeda `END_PAUSE`.
- **Sebelum membaca DB dan sebelum reset** (`runner.rs: Runner::wait_after_response`, K-M6-134): `Session.update` menulis
  `tabUser.last_active` dan `tabSessions` sesudah respons terkirim, dan antrean job tidak memuatnya. Setiap tunggu antrean
  (`settle`, selisih akhir dbdiff, reset) karena itu didahului dua tunggu. Oracle: tidak ada koneksi web yang masih
  bekerja di DB-nya (`db.rs: busy_connections`, `information_schema.PROCESSLIST`, user selain milik runner), karena Frappe
  menutup koneksi request sesudah semua `after_response`. Koneksi `Sleep` yang diam 2 dtk atau lebih tidak dihitung:
  exception yang lolos ke gunicorn (500 HTML) melewati `frappe.destroy` dan meninggalkan koneksinya terbuka. Karat: satu request penanda. Batas `reset_jobs_settle` (60 dtk); lewat
  batas = `oracle_web_idle: …` dan skenario gagal. Runner harus memakai user DB dengan hak PROCESS (root), kalau tidak
  koneksi web tidak terlihat.
- **Sebelum langkah yang dapat menulis** (`runner.rs: Runner::settle_before_write`, K-M6-139): langkah selain GET, HEAD,
  dan OPTIONS baru dikirim sesudah koneksi web oracle dari request sebelumnya selesai, di ketiga jalur kirim (serentak,
  berurutan, dan perekaman self-check). Tanpa itu, tulisan sesudah respons (`Session.update` ke `tabUser`) dapat
  bertabrakan dengan `UPDATE tabUser` langkah berikutnya, dan Frappe menjawab 500 `QueryDeadlockError` (1020) menurut
  beban mesin. Koneksi job tidak ditunggu: Frappe membuka satu koneksi per request sebelum responsnya, jadi hanya
  koneksi yang sudah ada saat tunggu dimulai yang mungkin milik request, dan koneksi yang tersisa saat langkah dikirim
  dicatat sebagai milik job. Job yang tersambung selama request terakhir tidak dapat dibedakan, jadi bila antrean job
  tidak kosong tunggunya berhenti sesudah 2 dtk. **Skenario `ddl: true`** juga menunggu antrean job oracle kosong sebelum
  langkah itu (K-M6-146): job dari langkah sebelumnya yang masih jalan saat tabel atau metadata diubah dapat gagal atau
  menulis metadata lama ke Redis. Tunggu ini tidak pernah menggagalkan langkah. Biayanya dicetak
  (`wait before writing steps`) dan ada di ringkasan TSV: `step_settle_count`, `step_settle_seconds`.
- **Harness** (`logattr.rs`, `runner.rs: Runner::log_barrier`): di akhir skenario `GET /api/method/ping` (Guest,
  tanpa efek samping, tidak membatalkan memo O3) ber-header itu dikirim ke sisi Karat, ekor log dibaca, dan baris
  penanda id itu dicari. Lalu job worker: sesudah penanda tidak ada siklus request yang bisa meng-enqueue lagi, jadi
  satu pembacaan antrean Karat (`jobs_karat`, antre + `started`) bernilai nol cukup (job pindah dari antrean ke
  `started` secara atomik di `lua/dequeue.lua`, dan worker menulis baris galatnya sebelum ack); bila tidak nol,
  tunggu idle biasa (dua pembacaan nol, batas `jobs_settle`). Memo idle O3 yang masih sah melewati pembacaan ini.
  Sisa ekor log diatribusikan ke langkah terakhir seperti sebelumnya.
- **Gagal tertutup**: baris penanda yang tidak ada (`karat serve` tanpa `KARAT_LOG_BARRIER=1`, `RUST_LOG` di atas
  `info`, `--karat-log` bukan log proses itu), `idle=false`, `bus=false`, request penanda yang gagal, atau antrean job
  yang tidak idle menjadi baris `GAGAL D4-LOG [sesudah langkah]: penghalang log <id>: … (O5, K-M5-58)` di langkah terakhir
  skenario bergerbang di gerbang ≥ M4 (juga langkah DEV), `D4-LOG (laporan) …` di luar itu; harness lalu jatuh ke jeda
  `END_PAUSE` sebelum membaca sisa log.
- **Asumsi memo O3 sesudah penanda (review G4 4.5 E1)**: memo idle O3 yang masih sah melewati pembacaan antrean
  sesudah penanda. Ini benar selama **tidak ada task after-response yang meng-enqueue job**: memo hanya dibatalkan
  interaksi harness (`Runner::touch`), sedangkan task after-response berjalan sesudah respons terakhir, jadi job yang
  di-enqueue-nya sesudah memo diambil tidak akan terbaca dan baris D-4 job itu jatuh ke skenario berikutnya. Di HEAD
  G4-fix-h task after-response Karat hanya `Session.update` (`karat_http::spawn_after_response` dari
  `pipeline::handle` dan `karat-realtime` `server.rs`), tanpa enqueue; `commit_after_response` getdoc berjalan sebelum
  respons (`karat-desk` `form/load.rs`), dan `deferred_insert` View Log hanya `RPUSH insert_queue_for_*` di dalam
  request, bukan job. Port yang menambah enqueue after-response (mis. M6) wajib membatalkan memo O3 di
  `Runner::log_barrier` (atau tidak memakai memo di sana) dan menambah uji seperti `runner::tests::o5_*`.
- **Tetap `END_PAUSE`**: skenario ber-langkah `realtime` (handler socket.io Karat tidak terdaftar di `tasks`; penanda
  tetap dikirim, lalu jeda 200 ms), dan seluruh run dengan `DIFFTEST_LOG_BARRIER=0` (jalan kembali, perilaku lama
  persis). Uji paralel dan property test tetap tanpa atribusi.
- **Ringkasan**: baris W7 `rincian waktu (W7): … END_PAUSE <n> dtk, penghalang log O5 <n> kali <n> dtk (<n> gagal)`;
  kunci TSV `log_barrier_count`, `log_barrier_seconds`, `log_barrier_failures` (`end_pause_seconds` kini hanya jeda
  yang benar-benar dijalankan).
- **Uji**: `karat-http` `log_barrier::tests` (baris D-4 task sesudah respons 300 ms selalu mendahului baris penanda;
  batas tunggu lewat = `idle=false`; header hanya dengan env), `karat-difftest` `logattr::tests::o5_marker_line`,
  `marker_contract_with_karat_http`, dan `runner::tests::o5_*`: Karat tiruan menulis baris D-4 500 ms sesudah respons
  dari task terdaftar atau 400 ms dari "worker" yang terlihat di antrean; dengan penghalang barisnya milik skenario
  pemicu dan skenario berikutnya bersih, dengan `END_PAUSE` baris yang sama jatuh ke skenario berikutnya (bukti uji
  menangkap kelas galat ini); server tanpa penanda, `idle=false`, dan server mati gagal tegas (laporan di atas gerbang
  atau gerbang < M4), langkah DEV ikut gagal.

## Cache worker oracle dan penjaga tengah malam (M5, tahap G4-fix-h)

K-M5-74 (review G4 G4E-3, G4E-5; gladi G4 G4-B), serah terima `docs/m5/handoff-g4fixh.md`. `boot.telemetry_site_age`
(`frappe/utils/telemetry/__init__.py:site_age`, `@site_cache` ttl 12 jam) dan cache `@site_cache` lain hidup per proses
worker gunicorn oracle, jadi worker yang hangat dari hari sebelumnya memberi umur site basi sesudah 00.00 WIB.
`frappe.clear_cache()` dan `bench clear-cache` hanya mengosongkan proses pemanggil.

- **Pembersih** `oracle/scripts/oracle_cache_clear.sh [--target live|oe] [--delay DTK] [--check-only]` (+
  `oracle_cache_clear.py`, dijalankan `env/bin/python` di container backend): `frappe.cache_manager.clear_global_cache`
  -> `clear_doctype_cache` -> `ClientCache.erase_persistent_caches` (`frappe/utils/redis_wrapper.py`) menerbitkan
  `clear_persistent_cache`; thread invalidator setiap worker (`run_invalidator_thread`) mengosongkan `_SITE_CACHE`.
  Tanpa tulisan DB (`frappe.db.rollback()` sebelum `frappe.destroy()`; checksum semua tabel OE sama sebelum/sesudah).
  Sebelum siaran dan sesudah jeda (bawaan 3 dtk, `ORACLE_CACHE_CLEAR_DELAY`) setiap worker gunicorn dipetakan (socket
  `/proc/<pid>/fd` + `/proc/net/tcp{,6}`) ke klien `CLIENT LIST TYPE pubsub` Redis; worker tanpa pelanggan (thread
  invalidator mati) = GAGAL exit 1. Worker tanpa koneksi Redis dianggap `tanpa-cache` (segar) hanya bila thread-nya baru
  satu, yaitu belum pernah melayani request (M6, C-M5-2 #16). Target `live` hanya di jendela oracle
  shell itu (`require_oracle_window`, exit 2 `TIDAK-DIJALANKAN` di luar jendela).
- **`scripts/difftest.sh`** (`oracle_cache_step`): sebelum self-check oracle dan sebelum oracle vs Karat terhadap
  oracle hidup di jendela; di luar jendela dilewati dengan catatan, OE dan self-check Karat tidak. Gagal = exit 2.
  `DIFFTEST_ORACLE_CACHE_CLEAR=0` melewatinya (pengembangan). Waktunya baris W7 `oracle-cache` (±4 dtk).
- **Probe OE** `oracle/scripts/oracle_cache_probe.py` (hanya OE, menolak tanpa `/oe-ctl/alive`; login menulis DB):
  `telemetry_site_age` per worker lewat `GET /desk` dengan `HDEL <db>|bootinfo Administrator` per request, worker
  diidentifikasi dari selisih tick `/proc`. Bukti OE: sesudah `creation` Administrator digeser -1 hari kedua worker
  tetap basi (16), sesudah pembersih keduanya segar (17); dengan `--delay 0` segar < 1 dtk.
- **Redis cache yang restart (M6 S3, C-M5-2 #16)**: soket worker putus, dan sesudah lebih dari 10 percobaan gagal thread
  invalidasinya mati (`redis_wrapper.py: ClientCache._exception_handler`). Yang dikosongkan saat itu hanya
  `ClientCache.cache`; `_SITE_CACHE` tetap basi, dan tanpa soket worker itu dulu dilaporkan `tanpa-cache` (lulus). Sekarang
  pembersih gagal; satu-satunya pemulihan adalah me-restart gunicorn oracle, jadi di jendela gerbang. Uji OE:
  `SANDBOX_STAGE=<tahap> oracle/scripts/oracle_cache_clear_test.sh` (±1 menit, memakai `oracle-sandbox.sh redis-restart`;
  sesudahnya worker OE itu tidak layak dipakai lagi sampai `serve` ulang).
- **Penjaga tengah malam** (`scripts/ci.sh` `midnight_guard`, `scripts/report/ci-stats.py midnight`): `ci.sh full`
  menolak mulai sebelum jendela oracle bila proyeksi self-check atau oracle vs Karat melewati 00.00 WIB. Proyeksi =
  offset p95 (nearest rank) dari 10 run `full` terakhir milestone itu di `target/ci/history.tsv` (baris
  `difftest:offset <bagian> mulai <n> selesai <n>`, atau diturunkan dari durasi tahap run lama), margin 300 dtk.
  Saat self-check dan oracle vs Karat mulai, bagian itu diperiksa ulang (`[now, now + durasi p95 + margin]`).
  Tolak = status 75, baris `guard:midnight must be rerun …`, baris bagian/tahap `must be rerun`, baris akhir
  `total must be rerun` (bila tidak ada FAILED lain). `KARAT_CI_MIDNIGHT_GUARD=off` (pengembangan) mencatat `override`
  dan baris `total invalid`. Uji: `ci-stats.py --self-test` (jam palsu), `scripts/ci-parallel-test.sh` kasus 12.

## Self-check

`--self-check` menjalankan setiap langkah dua kali ke oracle (sisi A lalu B) dengan dua sesi terpisah.
Lulus berarti payload benar terhadap oracle dan normalisasinya menyamakan semua yang memang acak (nama,
timestamp, sid). `--repeat 2` menguji determinisme antar run. Skenario harus tahan terhadap keadaan oracle:
self-check biasanya jalan tanpa pemulihan, terhadap oracle hidup yang berisi data riset dan e2e. Langkah baca
setelah langkah tulis tetap stabil karena sisi A dan B membaca keadaan yang sama (tulisan langkah itu sudah
terjadi di keduanya).

Hasil 7 Des 2026 terhadap oracle hidup: 26 skenario, 73 langkah (termasuk `read/lifecycle_*` dari tahap
S1), semua lulus, juga dengan `--repeat 2`. Penutupan M1 (tahap S9): 53 skenario, 310 langkah, self-check lulus
semua; oracle vs Karat lulus untuk semua skenario M1 (skenario M2/M3 `read/as_user_*`, `read/getpage_guest_not_found`,
`read/lifecycle_type_errors`, `write/insert_simple_mandatory` dilaporkan di luar gerbang). Angka per run ada di
`docs/gate1.md` dan `target/ci/history.tsv`.

## Data fixture (snapshot v5)

**Snapshot sejak G1 M5 (14 Desember 2026).** Image oracle `karat-oracle:v16.63.1` label `karat.fixture-hash`
`4787cfecbdb580c0` (v4 disimpan sebagai `karat-oracle:v16.63.1-v4`, label `32b8cad38f699454`); `fixtures/snapshot.sql.gz`
sha256 `44ce63ff9e64473818ac5e8a327012140d799aa3e9a3c91b7f04f39d75eddb91`; `fixtures/files.tar` dan
`fixtures/files-v4.sha256` tidak berubah (sha256 `c972d331…`, 6 berkas); manifest DB pristine
`fixtures/pristine-v5.sums` (344 tabel). Diverifikasi `verify-v5.sql` = 0 di DB oracle dan DB Karat, login pertama
`user_sysmgr`/`user_follow`/`user_nonotif` hanya menulis `tabActivity Log` dan `tabUser` (sama dengan `user_limited`,
K-M5-11), rincian di `docs/m5/handoff-wave1.md` bagian "Progres jendela". DB dan berkas site pribadi v5:
`FORCE=1 KARAT_DB=<db> KARAT_SITES_DIR=var/sites-<db> scripts/karat-env.sh`.

Fixture v5 (docs/m5/plan.md U1 F1-F12 dan tahap S4) ada di app `karat_fixtures` sejak gelombang 1 M5: modul baru `Karat Fixtures V5` (`oracle/apps/karat_fixtures/karat_fixtures/karat_fixtures_v5/doctype/*`, JSON
`creation` 2026-12-14 12:00, semua bernama hash, controller `pass`) dan `seed.py:seed_v5` (patch
`karat_fixtures.patches.seed_v5` untuk `bench migrate`, `setup.after_install` untuk site baru), dibuat jendela G1 dengan
prosedur `docs/m5/handoff-s04.md` bagian 4. Isi
diverifikasi `fixtures/verify-v5.sql` (132 cek: 92 cek v1-v4 dengan harapan `verify-v4.sql`, empat cek v2 seluruh tabel
kini juga mengecualikan baris v5, ditambah 40 cek v5; `TOTAL DIFF` harus 0). Fixture v5 tidak menambah berkas di disk
(lampiran Communication = URL remote), jadi `fixtures/files.tar` dan `fixtures/files-v4.sha256` tetap. Uji kering S4
(image kandidat, DB `karat_m5s04_fx` dari snapshot v4) lulus dua kali independen dengan `TOTAL DIFF 0`, Error Log baru
0, `files.tar` identik byte dengan v4, dan `counter-doctypes.txt` tetap 19 DocType.

Aturan yang dijaga: seed v1-v4, User Permission, counter `tabSeries` (`""` 12, `KT-` 2, `KT-SER-2026-` 3, `KTS-` 7),
sequence, dan counter DNR (`kt-rule-naming`, `kt4-dnr-*`) tidak disentuh; tidak ada seri, DNR, atau autoincrement
baru; tanpa `scheduler_events`, Email Account, perubahan nilai System Settings, atau Tag baru. Satu-satunya dokumen
baru di DocType v1-v4 adalah KT Types `kt5-badtoken` (nama Prompt). Nama seed berawalan `kt5-`, kecuali yang namanya
ditentukan upstream (User, Role, Role Profile, Notification Settings, Custom Field `<dt>-<fieldname>`, Property Setter
`<dt>-<field>-<property>`, Module Def). `creation` seed tetap (2 Des 2026 jam 0-13). Baris efek samping upstream
(Comment Assigned/Assignment Completed/Shared/Attachment, DocShare, DefaultValue `time_zone`) diganti nama `kt5-comment-*`,
`kt5-share-*`, `kt5-default-*` dan bertimestamp 2 Des 2026 jam 23 (`fix_v5_side_rows`); child ikut timestamp induk
(`fix_v5_children`). Nama baris child (KT Customize Row, Has Role, Communication Link, ...) tetap hash. Yang tetap
bertimestamp waktu pasang: Contact empat user v5 (job `create_contact`) dan baris yang ditulis ulang setiap `bench
migrate`.

| DocType / data | Baris | Isi dan gunanya |
| --- | --- | --- |
| KT Customize `kt5-cust-1..3` + KT Customize Row | 3 + 3 | F1, acceptance 1 (Customize Form pada DocType khusus, bukan KT Simple): Data `title`/`code`, Int, Currency `precision` 3, Select `Open/Closed`, Link KT Simple, Check, Date, Small Text, Text Editor, Table. `kt5-cust-1` dan `-2` ber-`code` sama `KT5-DUP` (unique gagal), `kt5-cust-1.description` 175 karakter (ubah ke Data gagal). DocPerm KT User read/write/create/report |
| KT Customized `kt5-customized-1..3` + KT Customized Row | 3 + 1 | F2, kustomisasi bawaan untuk jalur baca meta gabungan tanpa DDL di uji. Custom Field `custom_note` (Data, `in_list_view`, sesudah `title`), `custom_score` (Int, `search_index`, kolom `int(11)` + index `custom_score_index`), `custom_grade` (Select `A/B/C`), `KT Customized Row-custom_row_note` (Data). Property Setter: label `title` = "Judul Kustom", `description` hidden, `category` reqd, options `status` + `Custom`, default `status` = Active (kolom ber-default `'Active'`), DocType `field_order` (JSON seperti Customize Form), `search_fields` = `category,status`, `sort_field` = `title`, `sort_order` = ASC, `title_field` = `category`; semua `is_system_generated` 0. DocPerm KT User read/write/create/report |
| KT Perm Target `kt5-permtarget-1..2` | 2 | F5 (+ F10 tanpa `track_changes`): DocPerm hanya System Manager (permlevel 0 penuh, permlevel 1 read/write untuk `secret`), Link KT Simple; skenario Role Permission Manager `isolation: reset` |
| KT Timeline `kt5-timeline-1`, `kt5-timeline-2` | 2 | F8/F10 (`track_changes`, field `assigned_to` Link User). `kt5-timeline-1`: Comment `kt5-cmt-html` (HTML Quill, `user_limited`), `kt5-cmt-markdown` (Administrator), `kt5-cmt-published` (`published` 1), Like `kt5-cmt-like` + `_liked_by` `user_limited`; ToDo `kt5-todo-1` Open (`user_limited`, `assigned_to` dan `_assign`), `-2` Closed (`user_perm`), `-3` Cancelled (Administrator) beserta Comment Assigned/Assignment Completed; DocShare `everyone`; Version `kt5-version-1` (stage) dan `-2` (title, `user_limited`); Document Follow `kt5-follow-1` (`user_follow`). `kt5-timeline-2` (milik `user_limited`): Communication `kt5-comm-1` (Email Received, Communication Link ke `kt5-timeline-1`, File `kt5-file-comm-1` URL remote `kt5-surat.txt`), `kt5-comm-2` (Sent, balasan), `kt5-comm-3` (Automated Message). Dipilih DocType baru, bukan KT Simple: DocShare `everyone` di KT Simple akan menambah dokumen ke daftar dan opsi Link `user_perm` |
| KT Queued Submit `kt5-queued-1` | 1 | F12: submittable `queue_in_background` (Submission Queue), draf |
| KT Types `kt5-badtoken` | 1 | F7: kolom `password` `*****`, baris `__Auth` terenkripsi key Fernet lain: `frappe.client.get_password` 417 (InvalidToken, "Encryption key is invalid!") tanpa menulis |
| User `user_sysmgr@example.com` | 1 | F3: System Manager + KT User, API key `ktsysmgrkey0001:ktsysmgrsec0001`; cabang non-Administrator Permission Manager dan Customize Form. Login pertama dan `/desk` tidak menulis selain sesi, Activity Log, dan kolom login `tabUser` (sama dengan `user_limited`) |
| User `user_lockout@example.com` | 1 | F6: KT User tanpa API key; hanya skenario `isolation: reset` dan jendela (penguncian login, `change_password`; M5-D5 c) |
| User `user_follow@example.com`, `user_nonotif@example.com` | 2 | F9: `user_follow` `document_follow_notify` 1 (Daily) dan semua `follow_*_documents` 1; `user_nonotif` Notification Settings `enabled` 0. Keduanya KT User |
| Notification Settings empat user v5 | 4 | Dibuat `User.after_insert` (timestamp = user), supaya `/desk` pertama tidak menulis (beda dengan `user_nosettings`) |
| Role `KT Manager`, `KT Custom Role` | 2 | F4: `desk_access` 1, tanpa user dan DocPerm; `KT Custom Role` `is_custom` 1 |
| Role Profile `KT Profile`, User Group `kt5-group`, Session Default | 1 + 1 + 1 | F11: profil ber-role KT User; grup ber-anggota `user_limited` dan `user_follow`; baris `kt5-session-default-1` (`KT Simple`) di Single Session Default Settings (`get_session_default_values` tidak lagi `"[]"`; `clear_session_defaults` saat logout) |

## Data fixture (snapshot v4)

Fixture v4 (docs/m4/plan.md U1 dan tahap S2) ada di app `karat_fixtures` sejak gelombang 1 M4: modul baru `Karat
Fixtures V4` (`oracle/apps/karat_fixtures/karat_fixtures/karat_fixtures_v4/doctype/*`, JSON `creation` 2026-12-11
12:00), dokumen `Sidebar` standar `KT Sidebar` (`karat_fixtures/sidebar/kt_sidebar`), dan `seed.py:seed_v4`
(dipanggil patch `karat_fixtures.patches.seed_v4` untuk `bench migrate` dan `setup.after_install` untuk site baru).
**`fixtures/snapshot.sql.gz` = snapshot v4 sejak jendela G1 (11 Des 2026)**: image oracle dibangun ulang (label
`karat.fixture-hash` `32b8cad38f699454`), `bench migrate` menjalankan patch `seed_v4`, lalu `FORCE=1 scripts/snapshot.sh`
menulis `fixtures/snapshot.sql.gz`, `fixtures/files.tar` (6 berkas, sha256
`c972d3312c392185b7abf2b9eab05056b924954c36a7f656ae60cb11fc4ff6ef`, identik byte dengan uji kering S2), dan
`fixtures/files-v4.sha256` (prosedur `docs/m4/handoff-s02.md` bagian 4; catatan gerbang di
`docs/m4/handoff-wave1.md`). Semua DB pribadi dipulihkan ulang dengan
`FORCE=1 KARAT_DB=<db> KARAT_SITES_DIR=var/sites-<db> scripts/karat-env.sh` (DB dan berkas site v4). Isi diverifikasi `fixtures/verify-v4.sql` (92 cek: 49 cek v1-v3 dengan harapan yang
sama seperti `verify-v3.sql`, kini mengecualikan baris v4 dan baris runtime ber-`creation` >= 2026-12-09, ditambah
43 cek v4; `TOTAL DIFF` harus 0) dan berkas di disk oleh `fixtures/files-v4.sha256`
(`scripts/harness.sh:verify_files`). Uji kering S2 (image kandidat, DB `karat_m4s02_fx`) lulus dua kali independen
dengan `TOTAL DIFF 0` dan `files.tar` identik byte.

Aturan yang dijaga: seed v1-v3, User Permission `user_perm`, counter `tabSeries` (`""` 12, `KT-` 2, `KT-SER-2026-` 3,
`KTS-` 7), sequence `kt_autoinc_id_seq`, dan DNR `kt-rule-naming` tidak disentuh. Semua DocType baru bernama hash
(kecuali `KT Json Name` `format:KTJ-{payload}` tanpa `#` dan Single `KT Single V4`), jadi tidak ada counter baru.
Nama seed berawalan `kt4-`, kecuali dokumen yang namanya ditentukan upstream (Workspace = label, Custom Workspace =
workspace, List View Settings = DocType, Website Route Meta = route, Tag, Notification Settings = user, Module Def).
`creation` seed tetap (1 Des 2026 jam 18-23). Baris efek samping upstream (File lampiran remote, Comment, DocShare,
Tag Link, layer Custom Sidebar dan Dock, DefaultValue `time_zone`) diganti nama dan timestamp-nya oleh
`fix_v4_side_rows`, child yang ditambahkan hook upstream ikut timestamp induknya (`fix_v4_children`), lalu cache site
dikosongkan (`frappe.clear_cache`: cache `dock_layers` dan dokumen masih memegang nama hash lama). Yang tetap
bertimestamp waktu pasang: Contact `User Perm2`/`User NoSettings` (job `create_contact` sesudah commit, seperti user
v2) dan baris yang ditulis ulang setiap `bench migrate` (workspace Flow, Installed Application, Patch Log).

| DocType / data | Baris | Isi dan gunanya |
| --- | --- | --- |
| KT Restricted `kt4-restricted-1` | 1 | DocPerm hanya System Manager: bukti negatif `user_limited` (sidebar, awesomebar, `getdoctype` 403, `search_link`, `doctype_subscribe` ditolak; menggantikan `KT Admin Only` realtime) |
| KT Attach `kt4-attach-1` (draft), `kt4-attach-2` (submitted, `user_limited`) + KT Attach Row | 2 + 1 | Submittable, `track_changes`, `max_attachments = 3` (`kt4-attach-1` tepat 3 lampiran), `protect_attached_files`; field `attach` (Attach, `allow_on_submit`, URL remote), `attach_image`, `notes` Text Editor, `simple` Link KT Simple, `restricted` Link KT Restricted, `tree` Link KT Tree, `masked_amount` Currency `mask=1`, child `file` Attach. KT User semua hak termasuk submit/cancel/amend |
| KT Attach Public `kt4-attach-public-1` | 1 | `make_attachments_public = 1`, tanpa batas lampiran |
| KT Sub Hash `kt4-subhash-1` (draft), `-2` (submitted, `user_limited`) | 2 | Kembaran KT Submittable bernama hash (DocPerm KT User sama): E2E submit/cancel di oracle hidup tanpa menggeser `KTS-` (bawaan `E2E_SUBMITTABLE` sesudah G1, M4-D4 c) |
| KT Sub NoSubmit `kt4-nosubmit-1..3` | 3 | Submittable, KT User tanpa submit/cancel/amend (Submit ditolak di form dan bulk) |
| KT Link V4 `kt4-link-1` (enabled), `kt4-link-2` (disabled) + KT Link V4 Row | 2 + 2 | `image_field = image`, `show_title_field_in_link`, `search_fields = title`, field `enabled`; Link `any_simple` dan `any_simple_ro` (`read_only`) ber-`ignore_user_permissions`, child Table dan Table MultiSelect dengan Link ber-flag, `titled` ber-`link_filters` (`name != kt-titled-3`), Link ke KT Submittable dan ke dirinya. List View Settings `KT Link V4`: `disable_count`, `disable_comment_count` |
| KT Owned Export `kt4-ownexp-admin-1`, `kt4-ownexp-limited-1` | 2 | KT User `if_owner` + `export` |
| KT Read Only `kt4-readonly-1` | 1 | `read_only = 1` (tanpa `list_update`), KT User read/report |
| KT Validate `kt4-validate-1` | 1 | Di-share read ke `user_limited` (DocShare `kt4-share-*` + Comment `Shared`), tanpa menyentuh seed v3 |
| KT Simple `kt4-simple-tag-1..3` | 3 | `_user_tags` (`kt4-tag-a`, `kt4-tag-b`), ToDo `kt4-todo-1` (Administrator) dan `kt4-todo-2` (`user_website`, Website User) |
| KT Rule V4, KT Rule Err, KT Rule Col, KT Rule Comma + DNR `kt4-dnr-*` | 0 + 7 | Kondisi DNR atas field Table, JSON (nilai dict/repr), Datetime dengan prioritas berbeda (F5); `docstatus > "0"` (F6, TypeError); field `Category` berhuruf besar dan `a,b` (F7). Kondisi yang ditolak validasi upstream ditulis lewat db. Counter semua 0; tanpa seed (skenario `isolation: reset`) |
| KT Time Parent + KT Time Row, KT V4 Misc, KT Json Name, KT Search Parent + KT Search Row | 0 | F8 (`kt_simple` bertipe Time, child default `:KT Simple`), F9 (label NULL, `fetch_from` Single, default `:KT Single`, Link KT UUID), F10 (`format:KTJ-{payload}` JSON), F11 (child `in_global_search`) |
| KT Single V4 | 1 | Diisi hanya lewat `set_single_value` (`title`, `count`; tanpa baris `name`/`modified` di `tabSingles`, F12) |
| File `kt4-file-*` + folder `Home/kt4-folder` | 8 + 1 | Berkas di disk (`fixtures/files.tar`): `kt4-public.txt` dan `kt4-private.txt` terlampir ke `kt4-attach-1`, `kt4-restricted.txt` privat terlampir ke `kt4-restricted-1`, `kt4-admin-only.txt` privat tanpa lampiran milik Administrator, `kt4-limited.txt` privat milik `user_limited`, `kt4-pixel.png` (PNG 1x1, folder `Home/kt4-folder`); `kt4-file-remote-1/2` lampiran URL remote dari field `attach` |
| User `user_perm2@example.com` | 1 | KT User, User Permission KT Submittable `KTS-00004` dan KT Titled `kt-titled-1` (semua DocType), `block_modules` Website, `time_zone` Asia/Makassar, layer Custom Sidebar `KT Sidebar` (relabel, hidden, pindah, baris `added`) dan Dock (urutan ulang). Notification Settings ada (timestamp tetap). Variasi izin M4 memakai user ini, bukan `user_perm` |
| User `user_nosettings@example.com` | 1 | KT User tanpa Notification Settings (induk dan child dihapus sesudah dibuat). `GET /desk` pertamanya menyisipkan dan meng-commit Notification Settings (`boot.py:get_notification_settings`), jadi hanya dipakai di skenario `isolation: reset` atau jendela (M4-D4 g) |
| Workspace `KT Workspace`, `KT Workspace Charts`, `KT Role Workspace`, `KT Private-user_limited@example.com` | 4 | Publik dengan shortcut (`stats_filter`, DocType), kartu (link `dependencies`, Error Log, Report), quick list, Number Card, Custom HTML Block ber-role; chart hanya di `KT Workspace Charts` (membukanya menulis Dashboard Settings, M4-D4 b); ber-role KT User; privat milik `user_limited` (membuat Module Def `Private` dan layer sidebar `user_limited`) |
| Sidebar `KT Sidebar` (modul Karat Fixtures) | 16 item | Item DocType, Report, Page, Workspace, Dashboard, URL, Section Break, Spacer, `hidden`, `is_default_module`, `filters`, DocType modul lain (KT Link V4, ToDo). Modul `Karat Fixtures V4` (21 DocType) sengaja tanpa dokumen Sidebar (jalur terhitung) |
| Custom Sidebar `kt4-layer-1..4`, Dock `kt4-dock-1..2`, Custom Workspace `Email`/`Printing` | 4 + 2 + 2 | Layer situs `KT Sidebar` (relabel KT Simple, sembunyikan ToDo), layer `user_perm2`, layer `user_limited` dari workspace privat; Dock situs menyembunyikan Geo, Dock `user_perm2` mengurutkan ulang; Custom Workspace `Printing` Hidden dan `Email` ikon + `override_sequence` |
| Report `kt4-report-admin`/`-limited`/`-norole`, Custom Role `kt4-custom-role` | 3 + 1 | Report Builder non-standar KT Simple: ber-role KT User, milik `user_limited` (role dari DocPerm), tanpa role (Custom Role memberi KT User) |
| Number Card `kt4-card-*`, Dashboard Chart `kt4-chart-*`, Dashboard `kt4-dashboard` | 2 + 2 + 1 | Document Type atas KT Simple (terlihat `user_limited`) dan Error Log (tersaring) |
| Custom HTML Block `kt4-html-user`/`-admin`, Custom Icon `kt4-icon-stroke`/`-plain` | 2 + 2 | Blok ber-role KT User dan System Manager; SVG lucide dengan `stroke` dan SVG tanpa `stroke` (`id`/`width`/`height`) |
| Letter Head `kt4-letter-head`, Web Form `kt4-web-form` | 1 + 1 | Letter Head non-default; Web Form terbit `key_required`, `allow_edit` |
| Website Route Meta `me` | 1 | Meta tag `description` (W1) |

Pemulihan berkas (H3): setiap pemulihan DB ikut mengosongkan `public/files` dan `private/files` site lalu mengekstrak
`fixtures/files.tar` (tanpa tar: hanya mengosongkan). Sisi Karat: `scripts/karat-env.sh` langkah 5 dan
`scripts/harness.sh:reset_karat_files`; sisi oracle: `restore_oracle` -> `reset_oracle_files` (`docker compose exec -u
frappe backend`, hanya di jendela pemulihan); Rust: `karat_difftest::fsrestore::reset_files`. `fixtures/files.tar`
dibuat `FORCE=1 scripts/snapshot.sh` secara deterministik (`--sort=name --mtime=@0 --owner=0 --group=0 --numeric-owner
--format=gnu`, mode dinormalkan, tanpa `.temp-*`). `KARAT_FILES_TAR`/`KARAT_FILES_SHA` menimpa path tar dan daftar sha
(uji kering). Sejak G1 tar ada, jadi setiap pemulihan mengembalikan keenam berkas F4; sebelum G1 pemulihan hanya
mengosongkan kedua direktori (isi v3).

## Data fixture (snapshot v3)

`fixtures/snapshot.sql.gz` = DB site oracle setelah app `karat_fixtures` terpasang. Snapshot v2 (8 Des 2026, docs/m2/plan.md
M2-D13, tahap S2) menambah DocType dan seed M2 lewat `oracle/apps/karat_fixtures/karat_fixtures/seed.py:seed_v2`
(dipanggil `after_install` untuk site baru dan patch `karat_fixtures.patches.seed_v2` untuk `bench migrate`; kedua jalur
memberi isi sama). Snapshot v3 (8 Des 2026, docs/m3/plan.md M3-D16, tahap M3 S2) menambah DocType dan seed M3 lewat
`seed.py:seed_v3` (patch `karat_fixtures.patches.seed_v3`) tanpa menyentuh data v1/v2. Isi diverifikasi
`fixtures/verify-v3.sql` (49 cek: sidik data v1, sidik MD5 data seed v2 dari snapshot v2, counter `tabSeries`, meta dan
seed v3; baris `TOTAL DIFF` harus 0; berlaku untuk oracle hidup dan DB yang dipulihkan dari snapshot).
`fixtures/verify-v2.sql` hanya berlaku untuk snapshot v2 (jumlah KT Types dan DocShare KT Owned bertambah di v3). Semua
DocType uji tanpa logika controller (`pass`).

| DocType / data | Baris | Isi dan gunanya |
| --- | --- | --- |
| KT Simple `kt-simple-seed-1..3` | 3 | Tidak berubah dari v1 (Alpha/Beta/Gamma, qty 1/2/3). Skenario M1 membatasi diri ke `kt-simple-seed-%` |
| KT Simple `kt-m2-001..040` | 40 | Filter operator: qty -5..2147483647, rate 0/1e-9/1234567.123456789/-1, status `Open`/`Closed`/`""`/NULL (10 masing-masing), `posting_date` NULL dan tanggal batas (1999-12-31, 2024-02-29, 2099-12-31), `user` NULL/Administrator/kedua user uji/Guest, `notes` NULL/`""`/HTML, `secret_note` (permlevel 1) 22 terisi; judul dengan `%`, `_`, `\`, kutip, beda huruf (`Alpha`/`alpha`/`ALPHA`), aksen, CJK, emoji, `<b>`, spasi tepi, tab, 140 karakter |
| KT Types `ktt-001..060` + KT Types Tag (90) | 60 | Semua fieldtype DocField kecuali Long Int; NULL vs `""` vs 0 per fieldtype; Datetime/Time bermikrodetik dan tengah malam; Dynamic Link (KT Simple, User, DocType, KT Tree); Table MultiSelect 0-3 baris; `hidden_amount` permlevel 2 (hanya System Manager); `masked_note` `mask=1` (System Manager punya hak `mask`); Password terisi di 6 baris; Attach URL di 12 baris (membuat File + Comment `Attachment`). `sort_field = posting_dt ASC` (unik per baris), `title_field`, `show_title_field_in_link`, `search_fields = title,kind`, autoname Prompt. KT User: read/report/export permlevel 0 |
| KT Tree `tree-root`, `tree-a..c`, `tree-x-n` | 12 | `is_tree` 3 tingkat (1 akar, 3 grup, 8 daun), `lft/rgt/old_parent` ditulis langsung tanpa controller NestedSet; KT User read/report |
| KT Parent `KTP-00001..00012` + KT Child | 12 + 25 | `simple` = seed-1/seed-2/seed-3/`kt-m2-001..003`/NULL, 0-4 baris anak (qty 0.5, 1e-9, -2, 3, 10, 0) |
| KT Submittable `KTS-00001..00007`, `KTS-00007-1` | 8 | Draft 3, submitted 3, cancelled 1 (`KTS-00007`), amended draft 1 |
| KT Series | 5 | `KT-SER-2026-00001..3` (`KT-SER-.YYYY.-`), `KT-0001..2` (`KT-.####`); Custom DocPerm: KT User hanya `read` |
| KT Single | 1 | Semua field terisi (`PT Karat Fixture`, 25, 1, 1234.5, 2026-01-01) |
| KT Owned `kto-{admin,limited,perm}-1..3` | 9 | KT User hanya `if_owner` read/write/create/delete; `kto-admin-1` di-share read ke `user_limited`, `kto-admin-2` ke `everyone` |
| KT Public `ktpub-1..3` | 3 | DocPerm Guest read (jalur positif Guest) |
| User | +2 | `user_website@example.com` (Website User, tanpa role) dan `user_disabled@example.com` (KT User, `enabled = 0`), password `Karat#Test1` |
| API key | 3 | `api_key`/`api_secret`: `user_limited` `ktlimitedkey001`/`ktlimitedsec001`, `user_perm` `ktpermkey000001`/`ktpermsec000001`, `user_disabled` `ktdisabledkey01`/`ktdisabledsec01`. Secret terenkripsi Fernet dengan `encryption_key` tetap `a2FyYXQtZml4dHVyZS12Mi1lbmNyeXB0aW9uLWtleSE=` di `site_config.json` oracle |
| User Permission `user_perm` | +4 | KT Simple `kt-simple-seed-3` `applicable_for = KT Parent`; KT Simple `kt-m2-002` `is_default`; KT Tree `tree-a` (dengan turunan) dan `tree-c` (`hide_descendants`). UP v1 (KT Simple `kt-simple-seed-1`, semua DocType) tetap |

Tambahan fixture v3 (DocType baru modul Karat Fixtures, JSON dengan `creation` 2026-12-08 12:00):

| DocType / data | Baris | Isi dan gunanya |
| --- | --- | --- |
| KT Validate `ktv-seed-1` (draft, Administrator), `ktv-seed-2` (submitted, `user_limited`) + KT Validate Row (3) + KT Validate Tag (2) | 2 | Submittable, `track_changes = 1`, autoname hash, `title_field = title`. Field: `kt_simple` Link KT Simple (default user lewat DefaultValue global), `simple_title` (`fetch_from kt_simple.title`), `simple_status` (`fetch_if_empty`), `simple_notes` Data dan `simple_notes_text` Small Text (`fetch_from kt_simple.notes`, sumber Text Editor), `posting_date` Date `Today`, `posting_dt` Datetime `now`, `start_time` Time `Now`, `duration`, `requested_by` Link User `__user`, `rate` Currency `:KT Simple`, `priority` Select `Low/Medium/High` tanpa default, `code` Data dan `fixed_on` Date `set_only_once`, `qty` Float `non_negative`, `ratio` Float `precision 2` (kolom `decimal(21,2)`), `currency` Link Currency + `price` Currency `options currency`, `big_count` Int `length 12` (`bigint`), `raw_html` Small Text `ignore_xss_filter`, `markdown` Markdown Editor, Data `email`/`person_name`/`phone`/`website`/`iban` (opsi Email/Name/Phone/URL/IBAN), `titled` Link KT Titled, `remarks` Small Text `allow_on_submit`, `level1_note` permlevel 1 (KT User read/write), `level2_note` permlevel 2 (tanpa DocPerm KT User), `masked_note` `mask=1` (KT User tanpa hak `mask`), `items` Table KT Validate Row, `tags` Table MultiSelect dan `fixed_tags` Table `set_only_once` (KT Validate Tag), `amended_from`. Child KT Validate Row: `item` reqd, `simple` Link KT Simple, `simple_title` (`fetch_from simple.title`), `qty` Int `:KT Simple` (dari `parent_doc.kt_simple`), `rate` `non_negative`, `note` `allow_on_submit`, `row_secret` permlevel 1, `row_level2` permlevel 2, `row_masked` `mask=1`. KT User: permlevel 0 penuh termasuk submit/cancel/amend (tanpa `mask`), permlevel 1 read/write |
| KT Titled `kt-titled-1..3` | 3 | `show_title_field_in_link = 1` (Titled One/Two/Three), target Link `KT Validate.titled` |
| KT Disable `kt-disable-1` (`disabled` 0), `kt-disable-2` (`disabled` 1) | 2 | Field `disabled` untuk pesan "You can disable" saat hapus ditahan link |
| KT Ref Doc + KT Ref Doc Item | 0 | Submittable; `ref_sub` Link dan child `sub` Link ke KT Submittable, `ref_disable` Link KT Disable (cancel ditahan link, cek link saat hapus). Tanpa seed: skenario membuat datanya sendiri |
| KT AutoInc `1`, `2` | 2 | `autoincrement`, kolom `name bigint`, sequence `kt_autoinc_id_seq` (nextval berikutnya 3 di snapshot) |
| KT UUID `01a231e7-bee8-7000-8000-000000000001`, `01a231e7-c2d0-7000-8000-000000000002` | 2 | autoname `UUID`, kolom `name uuid` (MariaDB) |
| KT Format | 0 | `format:KTF-{YYYY}-{category}-{code}` (`category` Select `Alpha/Beta` tanpa default, `code` reqd); tanpa `{#}`, jadi tidak menyentuh counter `""` |
| KT Rule + Document Naming Rule `kt-rule-naming` | 0 + 1 | KT Rule autoname hash, `category` Select `Rule/Plain` (default opsi pertama `Rule`). Aturan: prefix `KTR-`, 4 digit, prioritas 1, kondisi `category = Rule`, counter 0 di snapshot; `Plain` jatuh ke hash |
| KT Owned `kto-admin-4` | +1 | Milik Administrator, DocShare `write` (read 1, write 1) ke `user_limited` |
| KT Types `ktt-shared-1` | +1 | `masked_note` "rahasia bersama", `hidden_amount` 4321.5, DocShare `write` ke `user_limited` (restore mask dan reset permlevel 2 saat user_limited menyimpan) |
| Comment `Shared` | +2 | Efek `DocShare.after_insert` untuk dua share di atas |
| DefaultValue global `kt_simple` | 1 | `kt-simple-seed-2` (parent `__default`): default `:KT Simple` dan default user Link `kt_simple`; ikut `sysdefaults` boot |

`creation` setiap dokumen seed unik dan tetap (1 Des 2026, satu jam per DocType; v3 jam 10-17), jadi urutan default
(`creation desc`) deterministik. Penghitung `tabSeries` tidak berubah di v3: `KTS-` 7, `KT-` 2, `KT-SER-2026-` 3, dan
`""` 12 (dipakai autoname `format:KTP-{#####}`, perilaku upstream `model/naming.py:_format_autoname`). Pembatas
skenario M2: `kt-simple-seed-%`, `kt-m2-%`, `ktt-0%` (`ktt-%` sejak v3 juga memuat `ktt-shared-1`), dan nama DocType KT
lainnya; data riset/e2e di oracle hidup hanya dokumen berjudul/bernama `research-`/`e2e-`. Efek v3 pada perilaku baca
v2: `user_limited` kini punya hak write tingkat DocType atas KT Owned dan KT Types lewat share
(`frappe.share.get_shared`), dan boot Administrator `can_submit` memuat KT Validate dan KT Ref Doc.

Mengubah fixture berarti mengubah oracle; prosedurnya di `docs/m2/infra.md` 5.3 (jendela eksklusif). Lapis fixture
image dibangun dengan `DOCKER_BUILDKIT=0 oracle/build.sh` di server ini (lihat koreksi di infra.md 5.3).

## Property test (M2-D15)

Acceptance M2 "1.000 kombinasi filter valid menghasilkan baris yang sama dengan oracle". Kode
`crates/karat-difftest/src/property.rs`, spesifikasi `scenarios/property/filters.yaml` (bukan skenario: `load_all`
melewati `scenarios/property/`). `karat-difftest --property N` menjalankannya di proses yang sama tepat sebelum
skenario, jadi lewat `scripts/difftest.sh` ia berjalan tepat setelah pemulihan DB (data riset/e2e oracle hidup tidak
ikut karena `restrict`).

- **Katalog** (deterministik): dari DB oracle (`--oracle-db`, wajib) saat mulai. Keluarga tipe tiap field dari
  `tabDocField`/`tabCustom Field` (field standar seperti `model/__init__.py:default_fields`): teks, angka bulat
  (Int/Check), angka pecahan (Float/Currency/Percent/Rating/Duration), Date, Datetime, Time, dan pohon (`name` DocType
  nested set atau Link ke DocType ber-`lft`/`rgt`). Kumpulan nilai `SELECT DISTINCT <f> ... WHERE <restrict> ORDER BY
  <f> LIMIT 40` (protokol teks), ditambah nilai tepi per keluarga (`""`, `0`, `-1`, `2147483647`, `1e-9`, tanggal
  batas, `23:59:59.999999`, ...).
- **Kasus** (`proptest`, `TestRunner` dengan RNG ChaCha dan seed yang selalu dicetak; urutan kasus hanya bergantung
  seed dan katalog): user (bobot spesifikasi: Administrator 60, `user_limited` 20, `user_perm` 20) × endpoint ×
  DocType × 0–4 kondisi setelah `restrict` × `or_filters` (30%, 1–2 kondisi) × `fields` (`name` + 1–4) ×
  `order_by` (selalu diakhiri `name`, jadi deterministik) × `start`/`limit` (termasuk 0 = tanpa batas). Bentuk
  filter: list 3 elemen, list 4 elemen `[dt, f, op, v]`, atau dict (`{f: v}` untuk `=`, `{f: [op, v]}`; kembali ke list
  bila field ganda). Operator per keluarga dari `database/operator_map.py:OPERATOR_MAP` (teks: `= != like "not like"
  in "not in" is < > <= >=`; angka: perbandingan termasuk `=<`/`=>`, `in`, `between`, `is`, aritmetika `+ - * /`;
  tanggal: perbandingan, `between`, `is`, `in`, `timespan`; Time; pohon: lima operator `NestedSetHierarchy`, `=`,
  `in`, `is`). Tanpa `regex`/`ilike` (MariaDB menolak, 1064) dan tanpa `*`. Nilai `like` diturunkan dari kumpulan
  nilai (awalan, potongan, akhiran, `_`) dan pola tepi (`%\%%`, `%\_%`). `in` teks kadang berupa teks berkoma.
- **Endpoint**: `GET /api/method/frappe.client.get_list`, `QUERY /api/method/frappe.desk.reportview.get` (form seperti
  Desk, kolom kadang `` `tabDT`.`f` ``), `QUERY /api/resource/<dt>` (body JSON), `GET /api/v2/document/<dt>` (tanpa
  `or_filters`: kondisinya dirender sebagai grup `or` bersarang `[..., "and", [a, "or", b]]`, semantik sama).
- **Pembanding**: setiap kasus = satu langkah `expect_same: [status, body, raw]` yang dijalankan runner biasa
  (normalisasi dan diff sama dengan skenario) lewat sesi tetap per user (login sekali per sisi, normalisasi direset
  per kasus). Kasus yang di oracle bukan 200 tidak sah: tidak dihitung, ringkasan 10 pertama dicetak, `PERINGATAN`
  bila > 5% dan gagal bila > 20%. Undian berhenti pada N kasus sah atau 130% N.
- **Kegagalan**: 20 pertama dicetak (ringkasan + 6 baris selisih). Kegagalan dikelompokkan menurut penyebab
  (`failure_signature`: status kedua sisi, path selisih pertama tanpa indeks, baris `body.exception`), dan ringkasan
  akhir mencetak 12 kelompok terbesar dengan contoh kasusnya. Kasus pertama dari 6 kelompok pertama diperkecil
  (shrinking proptest yang mempertahankan kelompok yang sama, paling banyak `max_shrink_iters` langkah, kasus tidak
  sah dianggap lulus) lalu dicetak sebagai skenario YAML siap tempel (berkepala `# DIHASILKAN`, nama
  `read/property_<seed>_<n>`; aturan "setiap bug jadi skenario"). Ulang persis dengan `--property N --seed HEX`.
- **Tanggal**: `timespan` bergantung hari ini (sama di kedua sisi pada saat yang sama); kasusnya dilewati (dihitung
  "dilewati") bila run dimulai dua menit di sekitar tengah malam Asia/Jakarta.
- **Gerbang**: `milestone` spesifikasi (M2) dinilai seperti skenario: dengan `--milestone M1` kegagalan oracle vs
  Karat dicetak `GAGAL (di luar milestone gerbang…)` dan tidak menentukan exit code; self-check selalu menentukan.

Contoh: `DIFFTEST_ORACLE_DB=mysql://root:karat-oracle@127.0.0.1:3320/<db> target/debug/karat-difftest
--self-check --property 200 --repeat 2 --property-only`. Hasil 8 Des 2026 terhadap oracle hidup: 1.000 kasus (seed
bawaan dan acak) lulus, tidak sah 0,8–1,3% (v2 nested set di grup `or` 417, aritmetika di `or_filters` 500), ±25 detik.

Terhadap Karat milik tahap (DB pribadi, tanpa memulihkan oracle; restrict membuat data riset/e2e oracle hidup tidak
ikut): `target/debug/karat-difftest --property 300 --property-only --milestone M2 --karat-url
http://127.0.0.1:181NN --karat-sites var/sites-karat_m2sNN` dengan `DIFFTEST_ORACLE_DB` seperti di atas. Ringkasan
"kelompok kegagalan" menunjuk tahap yang belum selesai (mis. `NotImplementedError: Karat M1: method
frappe.client.get_list` = S11, `reportview untuk user selain Administrator` = S9).

## Generator matriks

`cargo run -q -p karat-difftest -- gen` (`crates/karat-difftest/src/gen.rs`) membaca semua spesifikasi di
`crates/karat-difftest/matrix/` (`--matrix FILE`, boleh diulang, memilih sebagian); jenisnya dari key `kind`
(`filter` bila tidak ada, atau `meta`), dan dua spesifikasi tidak boleh menulis ke direktori yang sama.

**Meta semua DocType** (`read-meta.yaml`, `kind: meta`, tahap S14): daftar `doctypes` = semua baris `tabDocType`
snapshot (355 sejak snapshot v3; 344 di v2), dibagi rata berurutan ke `parts` file. `scenarios/read/meta/getdoctype_all_{1..4}` (satu langkah
`frappe.desk.form.load.getdoctype` per DocType: `get_meta_bundle` dengan aset, dashboard, template, `masked_fields`) dan
`read/meta/meta_v2_all` (`GET /api/v2/doctype/<dt>/meta`), semuanya Administrator dan `expect_same: [status, body,
raw]`. Bila snapshot berubah, bangun ulang daftar dari DB yang dipulihkan (perintah di kepala spesifikasi). File
tulisan tangan di `read/meta/` tidak disentuh.

**Matriks filter** (`read-filter.yaml`; target fieldtype → DocType, field, `restrict`, kolom; entri `files`
→ operator, target, user opsional, nilai) menulis `scenarios/read/filter/<op>_<target>[_<user>].yaml` (maksimal
40 file, plan M2 bagian 5) berkepala `# DIHASILKAN: karat-difftest gen; jangan diedit`. Setiap nilai menjadi tiga
langkah: `reportview.get` (mode `db_query_compat`, filter 4 elemen gaya Desk), `frappe.client.get_list`, dan `GET
/api/resource/<dt>` (qb, filter 3 elemen), semuanya `expect_same: [status, body, raw]` dan dibatasi `restrict`. YAML
ditulis ringkas (blok untuk key, flow JSON untuk nilai) lalu di-parse ulang dan dibandingkan ketat dengan nilai asal;
hasil juga divalidasi seperti `--check`. `gen` menghapus file `# DIHASILKAN` yang tidak lagi dibangkitkan (file
tulisan tangan tidak disentuh); `gen --check` hanya membandingkan. Mengubah matriks: edit spesifikasi, jalankan `gen`,
self-check `--only read/filter/ --repeat 2`, commit spesifikasi dan hasil bersama. `timespan` tidak ada di matriks
(hasilnya bergantung tanggal; diuji property test).

## Milestone gerbang dan deviasi

- `milestone` skenario (default M1) adalah milestone yang mewajibkan skenario itu lulus terhadap Karat.
  Dengan `--milestone M2` (tahap CI `difftest`, variabel `KARAT_MILESTONE`, bawaan M2 sejak penutupan M2),
  skenario M3 ke atas tetap dijalankan dan kegagalannya dicetak `GAGAL (di luar milestone gerbang…)`, tetapi tidak
  menggagalkan tahap. Gerbang yang sama menentukan apakah kegagalan property test oracle vs Karat menggagalkan tahap. Self-check selalu mewajibkan semua skenario.
- Dengan gerbang, oracle vs Karat menjalankan semua skenario bergerbang lebih dulu, lalu skenario di atas gerbang
  (urutan path di dalam tiap kelompok tetap; `main.rs:gating_first`, Gerbang 3). Alasannya, skenario di atas gerbang
  yang gagal terhadap Karat dapat meninggalkan tulisan yang hanya ada di oracle. Contohnya `write/api/csrf_user_desk`
  (M4): `GET /desk` user_limited mengisi `tabUser.last_known_versions` dan membuat KT Owned hanya di oracle, sehingga
  dbdiff skenario M3 sesudahnya yang menyentuh baris user_limited ikut gagal. Tidak ada skenario yang dilewati.
  Kelompok di atas gerbang juga diurutkan stabil menurut milestone (M3 sebelum M4), sehingga pada gerbang M2 skenario
  M3 tidak berjalan sesudah `csrf_user_desk`. Tulisan itu tetap terlihat di dbdiff penuh setelah suite (Gerbang 3:
  `docs/m3/handoff-wave3.md` bagian 1 dan 9).
- Langkah dengan `deviation: DEV-n` yang berbeda dilaporkan `DEV`, tidak `FAIL`, kecuali selisihnya di
  `error_shape`, body pada langkah `HEAD`, atau kesalahan penulisan langkah (path, `unordered_keys` yang menunjuk
  array). Self-check (`--self-check`) tidak memaafkan selisih apa pun: langkah ber-`deviation` wajib identik di
  kedua sisi oracle.
- `--check` memeriksa rujukan: harus ada baris tabel `| DEV-n |` di `docs/deviations.md` (sekadar disebut di teks
  tidak cukup) yang tidak `**Dicabut`. Baris yang menyebut `` `error_shape` `` (deviasi teks error ADR 0002, saat
  ini DEV-23 Tier B) mewajibkan path `error_shape` utuh di `expect_same`; sebaliknya `error_shape` pada langkah
  ber-`deviation` hanya boleh dengan deviasi seperti itu. Aturan ini berlaku untuk DEV yang ditambah M2
  (DEV-18..DEV-23) tanpa perubahan harness: baris deviasi yang menghendakinya cukup menyebut `` `error_shape` ``.
- `ignore: [{ path, deviation }]` (perbaikan review M2 RULE2-0/RULE2-2) untuk ketidakdeterministikan oracle yang
  terbukti di satu key: setelah `capture`, key itu dibuang dari body KEDUA sisi dan member JSON-nya dipotong dari teks
  `raw` (beserta komanya; spasi, escape, dan urutan key lain tetap dibandingkan byte demi byte), di semua mode
  termasuk self-check. Sisa langkah dibandingkan ketat: selisih lain tetap `FAIL`, berbeda dengan `deviation` yang
  memaafkan seluruh langkah. Path wajib berakar `body` dan berakhir di key objek (`[*]` boleh di tengah, `$keys`/`$len`
  tidak), bukan langkah `HEAD`; `--check` mewajibkan baris `DEV-n` yang dirujuk ada, tidak dicabut, dan menyebut path
  itu persis dalam backtick. Rujukannya ikut dicetak `--check` (`skenario#langkah ignore <path>`). Pemakai saat ini:
  `read/meta/meta_v2_links` (`body.data.links[*].added`, DEV-22).
- `--check` mencetak penghitung `read/**` (acceptance M2: ≥150 file dengan milestone ≤ M2, ≥100 tulisan tangan;
  plan U5): jumlah file per milestone dan berapa yang dibangkitkan (file berawalan `# DIHASILKAN`), lalu kumulatif
  ≤ Mn dengan jumlah tulisan tangan. Ringkasan run mencetak baris yang sama ditambah jumlah yang lulus (skenario
  unik; dengan `--repeat`, lulus berarti lulus di semua putaran). Juga dicetak daftar langkah per `DEV-n`.
- Skenario tidak boleh dihapus, dilonggarkan, atau di-skip supaya hijau (SPEC "Aturan suite").

## Suite M2 (`read/**`, tahap S14)

Acceptance M2 butir 1 (plan U5, M2-D14): `read/**` 203 file; 201 bermilestone ≤ M2 (155 tulisan tangan, 46
dibangkitkan `karat-difftest gen`), 2 bermilestone M5 (`read/perm/if_owner_shared`, `read/perm/website_shared`,
di luar gerbang). Penghitung per milestone dicetak `--check` dan ringkasan run.

| Direktori | File | Isi |
| --- | --- | --- |
| `read/` (datar) | 37 | 29 M1 dan 8 M2 lama (`as_user_*`, `getpage_guest_not_found`, `lifecycle_type_errors`, `query_*`, `reportview_parent_doctype`, `valid_columns_special`) |
| `read/fields/`, `agg/`, `order/`, `child/` | 8, 6, 6, 7 | Mesin query: bentuk field, fungsi, label, agregat, urutan, child (S6) |
| `read/filter_shape/` | 10 | Bentuk filter, bersarang, Tier B (S7) |
| `read/filter/` | 40 (dibangkitkan) | Matriks operator × fieldtype × jalur (S10) |
| `read/perm/` | 29 (2 M5) | Permission per user (S9) |
| `read/rest_v1/`, `rest_v2/`, `client/`, `paging/`, `guest/` | 10, 12, 8, 4, 5 | REST v1/v2, `frappe.client`, paging, Guest (S11) |
| `read/meta/` | 11 (6 dibangkitkan) | `getdoctype` per user, v2 meta per user (tulisan tangan); `getdoctype_all_{1..4}`, `meta_v2_all`, `meta_v2_links` semua 355 DocType (S14; dibangkitkan ulang untuk snapshot v3) |
| `read/token/`, `read/state/` | 4, 2 | Token/Basic (S12), state Redis (S13) |
| `read/reportview/` | 4 | `compress` semua fieldtype, `DISALLOWED_PARAMS`, argumen `execute` (alias paging, `run` falsy), `get_count` (S14) |

Hasil 8 Des 2026 (S14):

- Self-check `scripts/difftest.sh --self-check --repeat 2 --property 200`: 494 run skenario (2 × 247), 4.948 langkah,
  semua PASS; property 2 × 200 kasus lulus (8 menit 19 detik, harness tanpa optimasi).
- `KARAT_MILESTONE=M2 scripts/ci.sh difftest` (self-check + pemulihan + oracle vs Karat, property 200/1.000) untuk
  `fbf5a24` dan `4f1a9b9`: LULUS (`target/ci/history.tsv`). Oracle vs Karat 247 skenario, 244 lulus, 3 gagal di
  luar gerbang (`write/insert_simple_mandatory` M3 dan dua `read/perm` M5); `read/**` ≤ M2 201/201 lulus; 22–23 langkah `DEV` (DEV-23 11, DEV-22 8–9 dari 17
  tergantung worker oracle, DEV-19 2, DEV-9 1); property 1.000 kasus seed bawaan `6b61726174` lulus, tidak sah 1,3%.
- Property 1.000 kasus seed acak `000000000034a03918ef20dd0bdc58e1` terhadap Karat tahap (`karat_m2s14`, tanpa
  memulihkan oracle): 1.000/1.000 lulus, tidak sah 1,3%, 17 detik.

**Waktu tahap CI `difftest`** (gaps G7, plan bagian 9): diukur dari penanda di `target/ci/<stamp>/difftest.log`.

| Bagian | `fbf5a24` (harness tanpa optimasi) | `4f1a9b9` (harness opt-level 2) |
| --- | --- | --- |
| Self-check property 200 (termasuk cek build) | 9 dtk | 6 dtk |
| Self-check 247 skenario | 251 dtk | 165 dtk |
| Pemulihan DB oracle + `FLUSHALL` | 38 dtk | 67 dtk |
| Pemulihan DB Karat + Redis + build + start | 29 dtk | 50 dtk (build ulang Karat 21 dtk) |
| Property 1.000 kasus oracle vs Karat | 33 dtk | 31 dtk |
| Oracle vs Karat 247 skenario | 291 dtk | 175 dtk |
| **Total tahap** | **653 dtk** | **494 dtk** |

Sebelum skenario meta semua DocType (`2b7c47c`, suite 237 skenario): 551 dtk. Respons `getdoctype`/v2 meta yang
besar membuat harness tanpa optimasi menghabiskan ±14 detik CPU per 86 langkah untuk parse, normalisasi, dan
perbandingan; profil dev kini memberi `opt-level = 2` untuk `karat-difftest`, `regex-automata`, `serde_json`, dan
`indexmap` (`Cargo.toml`), menjadi ±1,5 detik. Pemulihan DB oracle berkisar 38–67 detik antar run.

### Perbaikan review M2

Skenario baru dari temuan review M2 (aturan SPEC "setiap bug menjadi skenario baru sebelum diperbaiki"); self-check
terhadap oracle hidup lulus, dan oracle vs Karat dijalankan tanpa pemulihan terhadap DB pribadi:

| Skenario | Milestone | Temuan | Isi |
| --- | --- | --- | --- |
| `read/filter_shape/between_non_ascii` | M5 | RULE2-1, QRY2-6, SEC2-1 | `between` non-ASCII (Guest, KT Public, v1/v2): oracle 417 `is not a valid date string` / 500 `ParserError`; Karat dulu panik (500 HTML), kini D-4 S-QUERY-05 sampai dateutil di-port |
| `read/client/null_values` | M2 | QRY2-1 | `get_value` as_dict 0 kolom NULL dan `get_single_value` field kosong (v1/v2): body `{}` tanpa `message`/`data` |
| `auth/authorization_source_pattern` | M2 | RULE2-5 | `Frappe-Authorization-Source` gagal pola (titik, backtick, `;`, kutip; token dan Basic): satu pesan `Invalid DocType`; lolos pola tetapi tidak ada: dua pesan `not found` |
| `read/reportview/update_non_str_keys` | M4 | RULE2-3 | `update` berkey int/None/bool di `reportview.get` (`compress` `keys`) dan `get_list` (`"1"`/`"null"`/`"true"`); Karat D-4 S-QUERY-09 |
| `read/rest_v2/list_big_limits` | M2 | RULE2-4 | v2 `limit`/`start` di atas 2^64-1 (teks dan `1e20`, juga `start` dengan `limit=-1` = `MAX_LIMIT`): 500 `ProgrammingError`; batas 2^64-2 dan i64 max 200 |
| `read/reportview/doctype_non_str` | M4 | RULE2-8 | `doctype` reportview int/bool/float/list (token user_limited): oracle 403 atau 500 per tipe; Karat D-4 S-QUERY-03 |
| `read/perm/has_permission_falsy_name` | M2 | PERM-1, SEC2-3 | `frappe.client.has_permission` docname falsy (`""`, JSON `0`/`false`/`0.0`) cek tingkat DocType atau Single `meta.name` seperti `if doc:`; teks `"0"` dan JSON `true` truthy (404) |

## Suite M1

Payload persis seperti Desk v16.63.1: dari HAR (`docs/desk-contract.md`) dan, untuk `savedocs` update yang
tidak ada di HAR, ditangkap Playwright terhadap oracle 7 Des 2026 (insert membawa `qty` angka; update membawa
dokumen hasil `getdoc` + `__last_sync_on` + `__unsaved`). Header XHR Desk: `Accept: application/json`,
`X-Frappe-CMD: ""`, `X-Requested-With: XMLHttpRequest`, `X-Frappe-Doctype` bila ada, `Origin` pada POST/QUERY.
Tanpa kunjungan `/desk` sesi belum punya token CSRF, sehingga POST lolos tanpa header token
(`auth.py: HTTPRequest.validate_csrf_token`); alur CSRF diuji bersama boot `/desk` di tahap boot.

| Skenario | Isi |
| --- | --- |
| `desk/login` | Request Guest pertama (cookie Guest), `POST login` form `cmd=login` seperti `/login` (dedup `user_lang`), sesi langsung dipakai |
| `desk/login_json` | Login JSON tanpa cookie (lima cookie termasuk `user_lang`) |
| `desk/login_failed` | Password salah, user tidak ada, password kosong (401, `WWW-Authenticate`, tanpa cookie), Guest ditolak 403 |
| `desk/logout` | `POST logout` tanpa body seperti `desk.js`, cookie hapus (multiset) dan jar kosong, lalu 403 |
| `desk/list_view` | `getdoctype`, `get_list_settings`, `get_list` List Filter, `QUERY reportview.get`, `QUERY user_settings.save` ×2, `get_count` (HAR #115-#129) |
| `desk/form_new` | `getdoctype`, `getdoc name=new` |
| `desk/savedocs` | Insert, `getdoc`, update qty 3→5, `getdoc` dengan Version; `db_check` `tabKT Simple` dan `tabVersion` setelah insert dan update |
| `desk/savedocs_values` | Koersi dan default (qty string, rate float, `status` `""`, owner/docstatus/`__newname` klien diabaikan, Link huruf kecil dikanonisasi), dua update dengan Version Int/Currency/Date/Link/Select/Text Editor, rate presisi tinggi (respons in-memory vs DB `decimal(21,9)`), `db_check` dibatasi `name`/`docname` (tahap S8) |
| `desk/savedocs_numbers` | Teks angka yang diterima `float()`/`int()` Python: digit full-width, Arab-Indik, Devanagari, `_`, spasi Unicode (insert dan update dengan Version); `inf`/`nan`/`-Infinity` ditolak 500 `MySQLdb.ProgrammingError` tanpa tulisan (temuan review DOC-3, DOC-1) |
| `desk/savedocs_errors` | Mandatory, Select, Link, panjang Data dan Int, `modified` basi atau hilang, `owner`/`creation` set-once, dokumen tidak ada 404, action tak dikenal `KeyError`, `__islocal` tanpa name, tanpa doctype/action, GET 403; tanpa tulisan (tahap S8) |
| `desk/savedocs_strip` | `str.strip()` Python juga memangkas `\x1c`-`\x1f`: title hanya kontrol `MandatoryError`, Select dipangkas sebelum dicocokkan, `int()` tidak memangkasnya (temuan review DOC-4) |
| `desk/savedocs_datetime_types` | `get_datetime` nilai bukan teks: `modified` int/dict `TimestampMismatchError`, list `TypeError` 500, `creation` bool `CannotChangeConstantError` (temuan review DOC-6) |
| `desk/savedocs_link_types` | Link bukan `str \| int` `AssertionError` 500 dengan `str()` Python (float, list/dict bersarang), bool/int tetap dicari, list kosong dilewati; `doctype` huruf kecil `ImportError` (temuan review DOC-7, DOC-2) |
| `desk/savedocs_shadow_keys` | Key klien yang menutupi method `Document` atau event `run_method` (`is_new`, `get_valid_dict`, `as_dict`, `validate`, `onload`, ...): `TypeError` 500 di posisi panggilan upstream, error validasi lebih awal tetap menang, nama khusus insert/update tidak dipanggil di jalur lain (temuan review DOC-9) |
| `desk/after_desk_load` | `get_session_default_values`, `getpage desktop`, `get_notification_logs` |
| `desk/route_history` | `route_history.deferred_insert` seperti Desk (`router_history.js`, 10 detik setelah route list), varian list/JSON/GET, `TypeError`, `orjson.JSONDecodeError`, `AttributeError`, `FrappeTypeError` union pydantic; `db_check` `tabRoute History` (tanpa tulisan DB) (tahap S9) |
| `read/ping` | Guest, cookie Guest |
| `auth/login_variants` | `/api/v1/method/login` tanpa `cmd` tidak login, GET login, `administrator` huruf kecil, `cmd=login` di path lain, email Administrator 401, `pwd` kosong, batas 512 code point, sesi lama tetap hidup setelah login gagal (tahap S2) |
| `auth/session_expired` | sid tak dikenal: `session_expired: 1` + cookie Guest dan enam hapus, 401 `SessionExpired` untuk method non-guest, parameter `sid` mengalahkan cookie, sid sah lewat parameter |
| `auth/logout_guest` | Logout tanpa sesi (dengan dan tanpa cookie Guest), GET logout 403 |
| `auth/csrf` | POST tanpa token sebelum `/desk` lolos; token dari HTML `/desk`; header/form/JSON; GET dan QUERY lolos; POST/PUT/DELETE/PATCH ditolak 400; Origin/Referer host sama tidak cukup; login ulang dengan token `None`. Baru bisa lulus terhadap Karat setelah `/desk` ada (tahap www/boot) |
| `read/getdoctype` | KT Simple dengan dan tanpa `with_parent`, DocType tidak ada (404) |
| `read/getdoc` | Seed, `name=new`, dokumen tidak ada |
| `read/getdoc_variants` | Single KT Single (`idx` string), nama beda huruf, `name`/`doctype` kosong atau hilang, POST (tahap S8) |
| `read/getdoc_name_types` | `name` body JSON melewati validasi pydantic `str \| int`: float pecahan, float di luar int64, list, dict, null 417 `FrappeTypeError`; float bulat dan `false` menjadi int; int negatif (int positif bisa cocok numerik dengan nama hash di DB, diuji `karat-desk/tests/misc_db.rs`) (temuan review DOC-10) |
| `read/getdoc_doctype_case` | `doctype` beda huruf atau spasi di akhir: `ImportError` `import_controller` (kelas) atau `load_doctype_module` (modul), sebelum dokumen dibaca (temuan review DOC-2) |
| `read/reportview_get` | Body list view dengan filter seed, hasil kosong |
| `read/get_count` | Seed dengan `limit` 1001 dan `limit` = jumlah (Cache-Control `private`) |
| `read/get_list` | List Filter seperti Desk, KT Simple tak terkompresi |
| `read/reportview_filters` | Operator filter `= != like "not like" in "not in" is > < >= <= =< => between` (IFNULL compat, `None`, `in` berkoma, `not in []`, between `creation` diperluas ke akhir hari), dict dan list 3/4 elemen, `or_filters`, `get_count` berfilter (tahap S7) |
| `read/reportview_options` | `start`/`page_length`/`limit`, offset tanpa limit, `order_by` absen/kosong/multi kolom/alias, `distinct` dan `group_by` dengan `_comment_count`, `fields` `*`/kosong, body JSON, `filters=""`, GET |
| `read/reportview_errors` | `DataError` field/filter, filter bersarang 404, `KeyError`/`AttributeError`/`ValueError` Python, `PermissionError` ORDER BY, fungsi SQL dan injeksi ORDER BY 417, `TypeError` limit dan kwarg asing, `JSONDecodeError`, DocType tidak ada, PATCH 403 |
| `read/reportview_big_ints` | `start`/`page_length` dengan `_`, digit Unicode, 2^63 dan 2^64-1; filter `qty` 2^63..2^64-1 (`<`, `in`, `=`, `!=`) dan `get_list` `limit_page_length` 2^64-1 (temuan review QRY-3, QRY-5) |
| `read/get_list_settings`, `read/session_default_values`, `read/notification_logs`, `read/getpage_desktop` | Satu langkah masing-masing |
| `read/getpage_variants` | `getpage` 14 Page snapshot lain (klasik dengan js/css/HTML, `Frappe UI`, type kosong, hook `page_js` `setup-wizard`), nama beda huruf besar, Page tidak ada 404, nama kosong, tanpa `name` 500 `TypeError` (tahap S6) |
| `read/misc_guest` | Guest: `get_session_default_values`/`get_notification_logs` 403, `getpage` ber-role 403 `{"403":1}`, `getpage notifications` (tanpa Has Role) 200, `route_history.deferred_insert` 403 |
| `read/notification_logs_variants`, `read/session_default_values_variants` | Tanpa argumen, `read`, `limit=0`, tipe salah 417, POST; argumen asing dibuang |
| `read/getpage_guest_not_found` (M2) | Page tidak ada sebagai Guest: 403 dari `permissions.py:handle_does_not_exist_error` (butuh mesin permission) |
| `read/reportview_parent_doctype` (M2) | Navbar Item dengan `parent_doctype` Navbar Settings: `reportview.get`/`get_list` memberi field child menurut permission parent, `get_count`, dan kontrol tanpa `parent_doctype`. Karat M1 menjawab D-4 (S-QUERY-01, temuan review QRY-2) |
| `read/as_user_limited`, `read/as_user_perm` (M2) | Login harness sebagai user uji lain; User Permission membatasi list ke seed-1, `getdoc` seed-2 403 |
| `read/lifecycle_*` | Siklus request `app.py` (method HTTP, method tak dikenal, `form_dict`, body error); ditulis tahap S1 |
| `read/lifecycle_body_depth` | Body JSON 128, 200, 1024 tingkat diterima `orjson.loads`, 1025 `DataError` (temuan review RF2-6) |
| `write/insert_simple_mandatory` (M3) | Contoh SPEC lampiran C lewat `/api/resource` |
| `www/login`, `www/login_redirect` | `/login` Guest (HTML `raw` byte demi byte, `Link`, cookie Guest), `/` Guest, HEAD; sudah login: 301 `/desk`, `redirect-to` relatif/asing/non-ASCII (tahap S3) |
| `www/desk_guest` | `/desk` dan `/desk/*` tanpa sesi: 301 `/login?redirect-to=` (`quote_plus` path ter-decode), POST |
| `www/desk_boot` | `/desk` Administrator (tahap S5): boot segar lalu boot dari cache oracle, `/desk/kt-simple`, form baru; header shell, cookie, `boot` lengkap (urutan key, tipe), `db_check` `tabUser.last_known_versions` (gaps C6), `shell` (DEV-9 Flow launcher) |
| `www/website_script`, `www/website_script_admin` | `/website_script.js` Guest dan Administrator: `Cache-Control: public`, tanpa cookie |
| `www/redirects` | Rewrite nginx (slash akhir, `.html`, `index.html`, juga `/api` POST) dan hook `website_redirects` (`/app*`, `/apps`) |
| `www/assets` | `/assets/**`: MIME, `ETag`, `Last-Modified`, Range 206/416, 304, 404, 405, header keamanan nginx |

Aturan untuk penulis skenario:

- Data uji yang ditulis ke oracle hanya KT Simple berjudul `e2e-…` atau `research-…`.
- Password salah dipakai pada `user_limited`, bukan Administrator: System Settings oracle mengunci akun
  setelah 10 kegagalan beruntun (`allow_consecutive_login_attempts`).
- Langkah tanpa filter (list Desk `filters=[]`, `get_count`) hanya sama oracle vs Karat bila kedua DB baru
  dipulihkan. Variasi berfilter seed (`read/`) stabil di keadaan apa pun.
- Setiap bug yang ditemukan menjadi skenario baru sebelum diperbaiki.
- Ganti user per langkah dengan header `Authorization: token <key>:<secret>` hanya bila sesi langkah itu Guest:
  `auth.py:validate_api_key_secret` memanggil `set_user` hanya untuk `login_manager.user` Guest, jadi token di
  skenario ber-`as` login berjalan sebagai user sesi. Pakai skenario tanpa `as`, atau tulis `Cookie: ""` (atau
  `Cookie: sid=Guest`) di langkah token: sejak K-G1-5 respons langkah ber-`Cookie` eksplisit tidak mengubah jar,
  jadi langkah sesudahnya tetap berjalan sebagai user skenario. Langkah token tanpa `Cookie` eksplisit membawa jar
  dan memperbaruinya seperti browser.

## Batasan yang diketahui

- Boot `/desk` diuji untuk Administrator (`www/desk_boot`) dan, sejak S6b (M4-D6), user non-Administrator
  (`desk/boot_user_limited`, `desk/boot_user_perm`). Key yang upstream ambil dari cache `bootinfo` (mis.
  `server_date` basi melewati tengah malam) hanya terlihat bila cache oracle basi.
- Format teks angka di luar beda int/float hanya terlihat di `raw`.
- `_server_messages` hanya di-parse di tingkat atas body.
- `read/meta/meta_v2_links` (DEV-22): worker oracle yang membangun FormMeta DocType ber-`links` (`getdoctype` pertama
  setelah `FLUSHALL`, yaitu setelah pemulihan) mengirim `links[*].added` di v2 meta selama paling lama 600 detik (TTL
  L1 `ClientCache`), worker lain tidak. Sampai perbaikan review M2 RULE2-0 langkahnya ber-`deviation: DEV-22`, sehingga
  self-check dalam 10 menit setelah run berpemulihan gagal acak (CI 20261208T012356Z) dan selisih lain di 17 v2 meta
  itu ikut dimaafkan. Kini hanya `body.data.links[*].added` yang dibuang (`ignore`), jadi self-check deterministik
  tanpa jeda dan sisa v2 meta dibandingkan ketat.
