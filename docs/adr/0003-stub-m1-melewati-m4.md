# ADR 0003: Stub M1 yang dijadwalkan melewati M4

Status: **diterima, B+ (E-15); dikonfirmasi user di Gate 2, 13 Desember 2026** ([docs/m4/report.md](../m4/report.md)
bagian 14): E-15 dan E-21 diterima user, dan ke-13 pengecualian biaya bernama (bagian "Pengecualian biaya bernama")
disetujui. Diputuskan 8 Desember 2026 atas delegasi user ("yang M3 pilihkan yang terbaik"):
panel juri independen (lensa kesetaraan dan lensa biaya) sama-sama memilih arah B tetapi menolak syarat dan hitungan
versi draft, lalu sintesis menetapkan B yang diperketat (B+; `docs/m3/decisions.md` bagian "Catatan keputusan
8 Desember 2026"). SPEC.md hanya diubah user (`docs/spec-errata.md:4`), jadi bunyi acceptance baru dituangkan sebagai
errata **E-15** di `docs/spec-errata.md` (ditulis tahap S16 M3, `3a302f9`). Sampai Gate 2 status E-15 **"menunggu
keputusan user"**, sama seperti errata E-1..E-14 (E-11..E-14 ditulis S16 bersama E-15, M3-D15), dan tidak memblokir
M3 maupun M4; sejak 13 Desember 2026 E-14 dan E-15 **diterima user (Gate 2)**. Pengecualian biaya bernama (bagian
"Pengecualian biaya bernama") disetujui user di Gate 2, 13 Desember 2026. Sebelumnya: diterima sementara, opsi B (8 Desember 2026, default
orchestrator atas arahan "lanjutkan development"; `docs/m3/plan.md` U6). Draft 8 Desember 2026. Asal: temuan review
M1 RULE-DOC-6.

## Keadaan akhir M4 (penutupan, S18)

Ditulis tahap S18 (penutupan M4, 13 Desember 2026; K-G4-7). Registri di HEAD penutupan memenuhi keempat syarat E-15
menurut pemeriksa mesin; persetujuan bunyi E-15, E-21, U4a, dan U4b tetap milik user di Gate 2, jadi laporan Gate 2
semula menyatakan acceptance 3 **lulus bersyarat** (K-G4-5; `docs/m4/report.md` bagian 2, dicek
`scripts/check-m4-docs.sh`). Di Gate 2 (13 Desember 2026) user memutuskan keempatnya, sehingga acceptance 3 **lulus**
(`docs/m4/report.md` bagian 2 dan 14).

- **Registri**: 67 baris (penutupan M3: 82). M4 menghapus 28 baris (S-BOOT-01..13, S-BOOT-22, S-BOOT-26, S-DESK-01,
  S-DOC-09, S-HTTP-03, S-HTTP-04, S-HTTP-08, S-HTTP-20, S-MISC-02, S-RT-01, S-RT-02, S-WWW-01, S-WWW-04, S-WWW-07,
  S-WWW-10) dan menambah 13 (S-AUTH-15, S-BOOT-27..30, S-DESK-02..07, S-HTTP-23, S-WWW-12).
- **Syarat (1)**: tidak ada baris ber-"Dihapus di" M4 atau lebih awal dan tidak ada baris campuran
  (`KARAT_STUB_GATE=M4 cargo test -p karat-cli --test stub_registry`, aturan 6). Skrip hitung bagian Lampiran: 67 baris,
  65 lewat M4, 0 campuran, 0 token M3; dua baris yang skrip itu golongkan "semua <= M4" adalah baris permanen E-21
  (S-WWW-12, S-QUERY-07) yang tidak memuat token milestone (skrip ditulis sebelum E-21).
- **Syarat (2)**: setiap baris berjangkar `SPEC.md:<n>` di rentang sah, D-12, `Permanen (SPEC.md:73|74|460)` (E-21,
  enam baris: S-WWW-02, S-WWW-12, S-QUERY-07, S-QUERY-08, S-DOC-08, S-PERM-01), atau menjadi pengecualian biaya bernama
  (13 baris di bagian "Pengecualian biaya bernama": tiga asal M3 dan sepuluh usulan U4b). Aturan 7 tegas sejak gerbang
  M4: 0 pelanggaran.
- **Syarat (3)**: kelas guard di kolom "Kelas" `docs/stubs.md` (sumber kebenaran tunggal sejak bootstrap M4; tabel
  "Registri yang bertahan melewati M4" di bawah hanya catatan historis): D-4 57, diam 6, D-4+diam 4. Aturan 8 dan 9
  tegas: 0 pelanggaran.
- **Syarat (4)** (tafsir E-18): gladi resik G4 `KARAT_MILESTONE=M4 scripts/ci.sh full` lulus (`20261212T195456Z`):
  501 Karat 9 (semuanya skenario M5 di luar gerbang), 5xx khusus Karat 0, nol baris `Karat M1:` di skenario bergerbang
  (H5) dan di kedua log E2E (H9); 5xx tiruan oracle 534 langkah di 143 skenario (`docs/m4/handoff-wave4.md` bagian 6).
  Tiga run penutupan untuk `ede91dd`: `20261213T062100Z`, `20261213T070415Z`, `20261213T074624Z`, semuanya lulus dengan
  501 Karat 9 (M5 di luar gerbang), 5xx khusus Karat 0, 5xx tiruan oracle 545 langkah di 145 skenario (534/143 G4
  ditambah 11 langkah `read/file/run_doc_method_file` dan `_admin` dari G4-fix), H5 dan H9 tegas.
- **U4a**: S-WWW-04 (top bar) dihapus G3 (K-W3-5) dan footer/web block S-WWW-02 di-port S14; sisa S-WWW-02 (pemilih
  bahasa M7 `SPEC.md:80`, Web Template kustom dan sidebar portal `Permanen (SPEC.md:74)`) berjangkar. Keduanya tidak
  menjadi pengecualian.
- **Diputuskan Gate 2 (13 Desember 2026)**: E-15, E-21, U4a, U4b, dan ke-13 pengecualian biaya bernama disetujui user
  (status "Usulan …, disetujui Gate 2 (13 Des 2026)" di tabel bawah; `docs/m4/report.md` bagian 14). Tidak ada baris
  yang ditolak, jadi tidak ada port tambahan karena keputusan ini (perkiraan biaya penolakan `docs/m4/plan.md` U4b).

## Konteks

SPEC bertentangan dengan dirinya sendiri:

- `SPEC.md:542` ("M4: Desk untuk user biasa"): "Dikerjakan: FR-DESK-1 sampai 6 dengan permission penuh, FR-API-6
  sampai 8, FR-RT, controller File, dan **penghapusan semua stub M1**."
- `SPEC.md:548` (acceptance M4): "`docs/stubs.md` tidak lagi memuat stub dari M1."
- Sebaliknya SPEC sendiri menahan sebagian stub itu melewati M4: daftar "Ditunda ke M7" (`SPEC.md:77-83`: terjemahan
  `:80`, OAuth/social login/LDAP/2FA `:81`, rename `:82`, virtual `:83`), FR-JOB di M5 (`SPEC.md:363`), spike Q1 di M6
  (`SPEC.md:45`), dan tabel "Controller inti yang di-port" (`SPEC.md:404-412`).

Draft ADR ini (ditulis di `f2b5088`) menyebut 90 baris registri dan 26 stub M1 (milestone paling awal, hanya asal
M1). Angka itu benar saat draft ditulis, tetapi basi karena registri berubah sepanjang M2 (baris dihapus dan
ditambah; 83 baris di `c3af727`, dasar rencana M3), dan aturannya diganti: E-15 berlaku untuk **semua** baris
registri, apa pun asal barisnya. Hitungan mesin dengan aturan "ada bagian > M4" (token `M<n>` di kolom "Dihapus di",
rujukan keputusan seperti `M3-D4` tidak dihitung; frasa "Saat app ..." dihitung > M4) memakai skrip di bagian
"Lampiran: skrip hitung" (dari akar repo; skrip disalin ke berkas sementara, bukan ke repo):

```sh
awk '/^```python$/{f=1; next} /^```$/{f=0} f' docs/adr/0003-stub-m1-melewati-m4.md > "${TMPDIR:-/tmp}/hitung_stub.py"
git show <rev>:docs/stubs.md | python3 -I "${TMPDIR:-/tmp}/hitung_stub.py" -                 # ringkasan
git show <rev>:docs/stubs.md | python3 -I "${TMPDIR:-/tmp}/hitung_stub.py" - --proyeksi-m3   # proyeksi
git show <rev>:docs/stubs.md | python3 -I "${TMPDIR:-/tmp}/hitung_stub.py" - --rinci         # daftar per kelas
# padanan tanpa skrip (mencetak: total, lewat M4, campuran, masih memuat M3):
git show <rev>:docs/stubs.md | python3 -I -c '
import re, sys
dih = [l.rstrip().strip("|").split(" | ")[-1] for l in sys.stdin if l.startswith("| S-")]
tok = lambda d: [int(m) for m in re.findall(r"\bM(\d)\b(?!-D)", d)]
lewat = [d for d in dih if "Saat app" in d or any(m > 4 for m in tok(d))]
print(len(dih), len(lewat), sum(any(m <= 4 for m in tok(d)) for d in lewat), sum(3 in tok(d) for d in dih))'
```

| Keadaan registri | Baris | Ada bagian > M4 | Murni > M4 | Campuran (juga ≤ M4) | Semua ≤ M4 | Masih memuat M3 |
| --- | --- | --- | --- | --- | --- | --- |
| `f2b5088` (draft ADR ini, aturan baru diterapkan surut) | 90 | 34 | 27 | 7 | 56 | 11 |
| `c3af727` (dasar rencana M3, plan bagian 4) | 83 | 48 | 42 | 6 | 35 | 13 |
| `5fb0110` (8 Des 2026, gelombang 2 berjalan) | 88 | 56 | 49 | 7 | 32 | 9 |
| `7918d37` (8 Des 2026, Gerbang 2 berjalan; S-DOC-01 dihapus di `dbb2351`) | 87 | 55 | 49 | 6 | 32 | 8 |
| Proyeksi penutupan M3 (`--proyeksi-m3`: baris ber-M3 dihapus menurut plan bagian 4, S-AUTH-09 → M6, tambah S-HTTP-21 dan S-DESK-01) | 82 | **55** | 51 | 4 (S-BOOT-22, S-QUERY-03, S-DOC-12, S-PERM-01) | 27 | 0 |
| `e641409` (10 Des 2026, penutupan M3 S16/K8: S-DOC-04 dihapus, sisanya ke S-DOC-16; S-AUTH-09 → M6), tanpa `--proyeksi-m3` | 82 | **55** | 51 | 4 (S-BOOT-22, S-QUERY-03, S-DOC-12, S-PERM-01) | 27 | **0** |
| `0e4b029` (10 Des 2026, HEAD penutupan M3 Gerbang 4; `docs/stubs.md` sama dengan `e81ebc1`), `--rinci` | 82 | **55** | 51 | 4 (S-BOOT-22, S-QUERY-03, S-DOC-12, S-PERM-01) | 27 | **0** |
| Penutupan M4 (S18, 13 Des 2026; registri sesudah G4), `--rinci` | 67 | **65** | 65 | 0 | 2 (S-WWW-12, S-QUERY-07: `Permanen (SPEC.md:74\|460)`, E-21; skrip tidak mengenal bentuk permanen) | **0** |

Proyeksi 82 baris sama dengan hitungan `docs/m3/plan.md` bagian 4. Tabel di bagian "Registri yang bertahan melewati
M4" memuat 55 baris proyeksi itu. S16 menjalankan ulang skrip lampiran saat penutupan M3 (tanpa `--proyeksi-m3`,
dengan `--rinci`) di `e641409`: hitungan dan himpunan 55 baris sama dengan proyeksi, jadi tabel itu tidak bergeser
(hanya kolom bukti S-AUTH-09, S-DOC-12, dan S-DOC-16 dimutakhirkan). Gerbang 4 mengulangnya untuk HEAD penutupan
(`0e4b029`): hitungan dan himpunan 55 baris tetap sama.

### Koreksi terhadap draft

- **Klaim draft "tidak ada yang mengubah data diam-diam" keliru.** Di luar guard-nya, empat baris berbeda tanpa D-4:
  S-HTTP-08 (`log_api_requests` diabaikan, API Request Log tidak ditulis), S-HTTP-12 (5xx tidak menulis Error Log),
  S-MISC-04 (antrean `deferred_insert` tidak pernah sampai ke DB), dan S-AUTH-03 (`LoginAttemptTracker` tidak pernah
  mengunci). Baris lain yang juga "diam di luar guard" dicatat di kolom kelas guard tabel.
- **Klaim draft "dampaknya kecil karena guard-nya keadaan default site" keliru**, dan syarat "identik untuk site
  default" dibuang. `web_block` menjawab D-4 bila Website Settings berisi footer, copyright, dan sejenisnya
  (`crates/karat-desk/src/www/env.rs:595-611`), sehingga `/login` menjadi 501. Padahal halaman login masuk scope
  (`SPEC.md:74`) dan FR-DESK-1 ada di M4 (`SPEC.md:349`).
- **"Menyebut FR penahan" bersifat swa-acuan.** S-WWW-02/04/05/09/10, S-HTTP-08, dan S-BOOT-26 bertanda M5 tanpa FR
  SPEC. Penahan harus berupa jangkar SPEC `path:baris`, bukan label di registri sendiri.
- **Daftar silsilah tidak dipakai lagi.** Klausul "baris hasil pemecahan stub M1 (S-DOC-12..20, S-HTTP-21) tetap
  dihitung stub asal M1" sudah melewatkan S-DESK-01 (turunan S-HTTP-02). E-15 berlaku untuk semua baris, jadi daftar
  silsilah tidak perlu.

## Opsi

### A. Majukan semua baris yang melewati M4 ke M4 atau lebih awal

Port terjemahan (katalog `.mo`, `tabTranslation`, `_()` di template dan pesan), LoginAttemptTracker, Error Log/API
Request Log, render website lengkap (footer, navbar, BeautifulSoup), Workflow di form meta, print style, migrate,
job scheduler minimal, dan mesin `change_log` ke M2-M4.

- Plus: acceptance M4 SPEC terpenuhi apa adanya.
- Minus: menarik FR yang SPEC tempatkan di M5-M7 (FR-JOB, FR-AUTH-7, FR-DESK-7/11/13, FR-CLI, terjemahan) ke depan
  Gate 2, sehingga SPEC bertentangan dengan dirinya sendiri dengan cara lain. Perkiraan tambahan kasar 1,5-2,5 H
  (gate1.md bagian 9: M5 sendiri diperkirakan 2-3 H) sebelum Gate 2, padahal Gate 2 dimaksudkan menilai Desk user
  biasa. Melanggar "Mengerjakan milestone berikutnya sebelum acceptance milestone berjalan terpenuhi" (CLAUDE.md:101).

### B. Ubah bunyi acceptance M4 (keputusan user, SPEC diubah user)

Bunyi draft: "`docs/stubs.md` tidak lagi memuat stub M1 yang kolom 'Dihapus di'-nya ≤ M4; stub M1 yang ditahan FR
milestone berikutnya tercatat dengan FR penahannya dan guard yang tetap fail-closed." Atau: "... tidak lagi memuat stub
M1 yang terlihat oleh Desk user biasa pada site default."

- Plus: sesuai alokasi FR SPEC; Gate 2 menilai hal yang dimaksud (Desk user biasa); tidak ada kerja yang dimajukan.
- Minus: butuh perubahan SPEC oleh user. Versi draft punya cacat (bagian "Koreksi terhadap draft"), yang diperbaiki
  B+.

### C. Pindahkan stub yang disengaja jangka panjang ke `docs/deviations.md`

Stub yang ditunda oleh keputusan SPEC (terjemahan identitas S-WWW-03/S-BOOT-14/S-MISC-05) atau D-12 (S-META-06/07,
S-HTTP-02) dicatat sebagai DEV dengan tanggal cabut, sisanya tetap stub.

- Plus: memenuhi bunyi acceptance tanpa mengubah SPEC.
- Minus: deviasi dimaksudkan untuk perbedaan yang disengaja dan permanen; memindahkan stub yang jelas akan di-port
  hanya untuk lolos acceptance adalah "memindahkan diam-diam" yang dikhawatirkan temuan RULE-DOC-6. Tidak menyelesaikan
  stub M5 (FR-JOB, FR-AUTH-7, website).

### D. Biarkan, laporkan di Gate 2

Acceptance M4 ditandai gagal untuk semua baris yang melewati M4 dan dijelaskan di laporan Gate 2.

- Plus: tanpa kerja sekarang.
- Minus: acceptance mengikat dibiarkan gagal dengan sadar; keputusan dipindah ke Gate 2 saat biaya mengubah arah lebih
  mahal.

## Keputusan: B+ (E-15)

Opsi B diperketat, dituangkan sebagai errata E-15 untuk `SPEC.md:542/548`; SPEC.md tidak diubah agen. Aturannya
berlaku untuk semua baris registri, apa pun asal barisnya, jadi tidak perlu daftar silsilah. Acceptance M4 lulus bila:

1. tidak ada baris yang kolom 'Dihapus di'-nya memuat milestone <= M4, dan bagian <= M4 dari baris campuran sudah
   dipecah atau dihapus;
2. setiap baris tersisa menyebut jangkar SPEC penahannya sebagai path:baris (FR + milestone > M4, daftar 'Ditunda ke
   M7' SPEC.md:79-83, Q1/D9, D-12, atau tabel controller SPEC.md:404-412); baris tanpa jangkar hanya boleh bertahan
   sebagai pengecualian biaya bernama di ADR 0003, yang diputuskan di Gate 2;
3. setiap baris diberi kelas guard: fail-closed D-4, atau 'diam di luar guard' yang dicantumkan sebagai risiko
   diterima. Syarat 'identik untuk site default' dibuang;
4. E2E user_limited M4 dan difftest desk/ nol 5xx (termasuk 501) dan nol log 'Karat M1:'.

Penegakan:

- `crates/karat-cli/tests/stub_registry.rs` mewajibkan kolom "Dihapus di" memuat token `M<n>` atau "Saat app"
  (handoff K8, `06ccbc1`; sebelumnya uji M1 hanya memeriksa komentar `STUB` dan kolom Lokasi). Dengan env
  `KARAT_STUB_GATE=M<n>` (akan diset `scripts/ci.sh` saat penutupan milestone), uji gagal bila ada baris yang memuat
  milestone ≤ n. Uji ini akan menegakkan butir 5 acceptance M3 dan syarat (1) di Gate 2.
- Syarat (4) memakai penghitung yang sudah ada (`e2e/tests/helpers.ts:10` mencatat setiap respons ≥ 500), ditambah
  pemeriksaan log `karat serve` tanpa baris `Karat M1:` (rencana M4).
- Rencana M4 mencatat dua pemecahan di batas M4: S-BOOT-22 dan S-QUERY-03 (S-DOC-12 dan S-PERM-01 sudah dipecah per
  DocType di kolomnya).

## Aturan umum M5: D-4 sebelum commit tengah (K-M5-52, diperluas K-M5-70)

Ditambahkan S24 (M5 gelombang 4) atas keputusan ORCH K-M5-52 (`docs/m5/decisions.md`), dari temuan review G3 G3B-1 dan
G3B-2 (`docs/m5/review-g3.md` lensa B). Diperluas S26a (M5 gelombang 5, pemilik berkas) atas keputusan ORCH K-M5-70
sesudah review G4 (`docs/m5/review-g4.md` G4B-1, G4B-2; bagian "Perluasan K-M5-70" di bawah).

D-4 berarti fail-closed: permintaan ditolak **tanpa menulis data** (definisi kelas di bagian berikut). Upstream punya
jalur yang meng-commit di tengah request, dan sesudah commit itu rollback tidak lagi membatalkan apa pun:

- J1 (`docs/m5/users.md` bagian 6): `frappe/sessions.py:delete_session` memanggil `frappe.db.commit(chain=True)`, dan
  hook controller User tidak dibungkus `_disable_transaction_control` (`frappe/model/document.py` 1955-1968). Jalur ini
  dilewati `frappe/sessions.py:clear_sessions`/`logout_user` dari `User.validate` (`check_enable_disable`),
  `frappe/utils/password.py:update_password` (`logout_all_sessions`), dan `user_type` yang berubah;
- `frappe/auth.py:LoginManager.login_as` (`start_session` meng-commit sesi baru);
- DDL (`Database.sql_ddl`, commit implisit MariaDB).

Di Karat titik-titik itu adalah `karat_db::commit_and_chain` (`karat-auth/src/session.rs:delete_session_hash`),
`start_session`, dan `karat-meta/src/schema.rs:updatedb`. D-4 yang baru jatuh **sesudah** salah satunya melanggar
definisi D-4: request dijawab 501, tetapi tulisan sebelum commit (sandi baru, sesi yang dihapus, kolom baru) tetap
tersimpan. G3B-2 adalah contohnya: Security Alert ganti sandi D-4 sesudah `clear_sessions`, sehingga sandi berganti dan
sesi terhapus walau responsnya 501.

**Aturan.** Di setiap jalur yang memuat commit tengah, setiap syarat D-4 yang bisa jatuh di request yang sama
diperiksa **sebelum commit pertama**. Bila syarat itu hanya bisa diketahui sesudah commit, prasyarat yang lebih kasar
dan tidak bergantung pada data yang ditulis (mis. "Email Account keluar ada") dipakai lebih awal. Pemeriksaan awal juga
tidak boleh membuka oracle enumerasi: respons D-4 untuk setiap nilai masukan sama, ada atau tidaknya user yang dituju
(G3B-1, CWE-204, `frappe/core/doctype/user/user.py:reset_password` 1415-1442; baris S-AUTH-13 "tanpa enumerasi").
Aturan ini tidak menambah perilaku baru di jalur yang tidak D-4: upstream yang sukses tetap ditiru dengan commit
tengahnya.

Penegakan:

- G3-fix-u (`9c608b7`) memindahkan syarat D-4 S-AUTH-13 ke awal `reset_password` (`account.rs:password_reset_mail_d4`),
  syarat Security Alert ke `User.validate` sebelum `check_enable_disable` dan ke `set_new_password` sebelum
  `_update_password` (`karat_doc::user::update::security_alert_d4`), email selamat datang ke insert sebelum
  `_update_password` (`welcome_mail_d4`), dan User Type non-standar S-DOC-08 ke endpoint `update_password` sebelum
  `_update_password` (`karat_doc::user::validate::user_type_d4_precheck`). Uji DB `g3fixu_*` membandingkan isi
  `__Auth` dan `tabSessions` sebelum dan sesudah 501.
- Sapuan titik commit tengah kode produksi: `docs/m5/handoff-g3fixu.md` bagian "Sapuan D-4 sesudah commit tengah".
  Perintah admin S22 (`set-admin-password --logout-all-sessions`, `add-system-manager`) mematuhinya
  (`docs/m5/handoff-s22.md` bagian "Notice" butir 1).
- Review G4 lensa B memeriksa aturan ini untuk setiap controller dan perintah M5 yang memuat commit tengah.
- Sisa yang tercatat di gelombang 4 (`docs/m5/handoff-s24.md` bagian "Isu terbuka"; K-M5-63 b), keduanya **sudah
  diperbaiki G4-fix-u** (`3416072`, gelombang 5): (1) endpoint `update_password` sesudah `login_as`: D-4 S-AUTH-14 di
  `get_default_path` (`karat-auth/src/apps.rs:app_permission`) dan `get_home_page` (`karat-auth/src/home.rs`) jatuh
  sesudah commit `start_session`; kini fungsi syarat murni `karat_auth::apps::hooks_d4_precheck`,
  `karat_auth::home::hooks_d4_precheck`, dan `karat_auth::hooks::trigger_d4_precheck` diperiksa sebelum commit
  `Session.start` (`karat_auth::login::session_creation_d4_precheck`, `login_as_d4_precheck`). (2) `getdoc` Error Log
  meng-commit `seen=1` di `onload` (`karat-doc/src/error_log.rs`) sebelum `get_docinfo` bisa jatuh ke D-4 S-DESK-09;
  kini `karat_doc::error_log::onload_commits` dan `karat_desk::form::docinfo::get_docinfo_d4_precheck` diperiksa
  `getdoc` sebelum `run_onload`.

### Perluasan K-M5-70 (sesudah review G4, 20 Desember 2026)

Review G4 (G4B-1, G4B-2) menemukan bahwa pagar lifecycle **berbasis konfigurasi** S-DOC-08 (D-4 karena site punya
konfigurasi yang menjalankan kode upstream yang belum di-port saat dokumen disimpan atau di-`db_set`) juga bisa jatuh
sesudah commit tengah atau membuka enumerasi user. Keputusan ORCH K-M5-70 memperluas aturan di atas:

**Aturan (diperluas).** "D-4 di jalur yang memuat commit tengah (J1/`clear_sessions`, `start_session`/`login_as`,
`commit_and_chain`, DDL) diperiksa sebelum commit pertama" dan "tanpa enumerasi" berlaku juga untuk pagar lifecycle
S-DOC-08 berbasis konfigurasi, yaitu:

- Notification, Webhook, Server Script, dan Automation Flow atas DocType User (`after_hooks` `run_method`, termasuk
  `db_set` yang memicu `on_change`);
- Notification standar "Error Log" yang di-enable (jalur `log_error` yang meng-insert Error Log);
- User Type non-standar (pagar global `GUARD_SQL`);
- Activity Log (`frappe/core/doctype/activity_log/feed.py:login_feed`/`logout_feed`, `add_authentication_log`);
- tulisan sampingan simpan User (K-M5-84, review G4 bagian 6 VP-1, VP-2, VP-SK-1): Notification Settings
  (`frappe/desk/doctype/notification_settings/notification_settings.py:toggle_notifications`), DocShare
  (`User.share_with_self` -> `frappe/share.py:add_docshare`), Comment "Shared" (`DocShare.after_insert`), Version
  (`Document.save_version`), dan File beserta Error Log (`frappe/core/doctype/file/utils.py:attach_files_to_document`,
  `extract_images_from_html` lewat `_extract_images_from_text_editor`).

Pagar itu tidak bergantung pada dokumen yang ditulis, jadi bisa diperiksa lebih dulu tanpa dokumen ("prapemeriksaan
tanpa dokumen"). Untuk jalur tanpa enumerasi (`reset_password`), prapemeriksaan tidak boleh bergantung pada user yang
dituju: respons untuk user ada, tidak ada, nonaktif, dan Administrator sama (D-4 yang sama sebelum lookup user, atau
respons generik upstream bila prapemeriksaan lolos; CWE-204).

Penegakan (G4-fix-u, gelombang 5; rincian dan tabel sapuan titik commit tengah di `docs/m5/handoff-g4fixu.md` bagian
"Sapuan D-4 sesudah commit tengah", menggantikan tabel `handoff-g3fixu.md` untuk pagar ini):

- Primitif prapemeriksaan tanpa dokumen: `karat_doc::guard::precheck_save` (status controller dan semua sumber
  `GUARD_SQL`) dan `karat_doc::dispatch::precheck_db_set` (`before_change`/`on_change` dalam urutan `run_method`).
- `reset_password` (`frappe/core/doctype/user/user.py:reset_password` 1415-1442):
  `crates/karat-desk/src/user_admin/account.rs:reset_password_d4_precheck` sesudah rate limit dan sebelum
  `get_user_doc` (pagar `db_set` User, S-AUTH-13, insert Error Log), `ce6bc47`.
- Endpoint `update_password` (`user.py:update_password` 1130-1181): `account.rs:update_password_d4_precheck` sebelum
  `_update_password` dan `clear_sessions(force=True)` (pagar simpan User `reset_user_data`, insert Version, insert
  Activity Log, lalu `login_as_d4_precheck` bila `login_as` akan jalan), `3416072`.
- Login, `impersonate`, `login_as`, dan logout (`frappe/auth.py:LoginManager.post_login`/`login_as`,
  `frappe/sessions.py:Session.start`/`delete_session`): `karat_auth::login::session_creation_d4_precheck` dengan
  `karat_auth::hooks::trigger_d4_precheck` dan `karat_auth::feed::login_feed_d4_precheck` (pagar Activity Log lewat
  `karat_doc::activity_log::precheck_authentication_log`) sebelum commit `Session.start`, dan sebelum commit
  `delete_session` untuk logout, `3416072` dan `3bf847b` (K-M5-75: sesi yatim G4B-2 (b) diperbaiki di M5, tanpa baris
  M6 di `docs/m5/gaps.md`).
- Error Log dari hook `has_permission` app yang gagal (`frappe/apps.py:get_apps`, M6 S6, V-A1):
  `karat_auth::apps::hooks_d4_precheck` memanggil `karat_sdk::error_log::precheck` sebelum commit `Session.start`,
  `delete_session`, dan `_update_password`, hanya bila ada hook yang bisa gagal dan user-nya mencapai `get_apps`. Akibat
  yang diterima: dengan Notification, Webhook, atau Automation Flow aktif atas Error Log, jalur itu 501 walau hook-nya
  berhasil, sampai S-DOC-08 di-port untuk Error Log. Bukti: `error_log_guarded_before_session` (`app_min`), `fb6399a3`.
- `getdoc` Error Log: `get_docinfo_d4_precheck` sebelum commit `seen=1` (butir (2) di atas).
- Jalur simpan User (K-M5-84; `frappe/core/doctype/user/user.py`), titik commit: (T1) `User.validate` ->
  `check_enable_disable` -> `logout_user` -> `frappe/sessions.py:delete_session`; (T2) `on_update` -> `set_new_password`
  -> `_update_password` -> `clear_sessions`; (T3) `on_update` dengan `user_type` berubah -> `clear_sessions(force=True)`;
  (T4) endpoint `update_password`: `_update_password` lalu simpan `reset_user_data`. Tulisan sampingan di atas diperiksa
  `karat_doc::user::side_writes::precheck` di `User.validate` sebelum `check_enable_disable` (bila simpan itu bisa
  mencapai T1-T3) dan di `update_password_d4_precheck` sebelum `_update_password` (T4, jalur `old_password` dan `key`);
  `savedocs` User memeriksa `get_docinfo_d4_precheck` sebelum simpan. Bukti uji DB `karat-desk --test
  g4fixu_user_save_side_writes_db` (gagal dengan kode lama, lulus sesudahnya) dan skenario OE
  `write/user/save_side_writes_guard_s_doc_08` (`milestone: M6`); tabel sapuan di `docs/m5/handoff-g4fixu.md` bagian
  "Sapuan jalur simpan User umum".
- Bukti: uji DB `karat-desk --test g4fixu_account_db` (`g4fixu_reset_password_guard_s_doc_08`,
  `g4fixu_update_password_guard_s_doc_08_before_commit`, `g4fixu_getdoc_error_log_d4_before_seen_commit`) dan
  `g4fixu_login_activity_log_db`, masing-masing gagal dengan kode lama dan lulus sesudahnya; sisi oracle lewat
  skenario OE `write/user/reset_password_guard_s_doc_08` dan `write/user/update_password_guard_s_doc_08`
  (`milestone: M6`, karena Karat belum bisa membuat Notification lewat HTTP; pola K-M5-64).
- Pemeriksaan ulang sesudah perbaikan (review G4 bagian 4.4 butir B6 dan B8) diisi agen gladi ulang G4 dan S26b di
  laporan M5 (`docs/m5/report.md` bagian 7).

## Registri yang bertahan melewati M4

55 baris proyeksi penutupan M3 (bagian Konteks). Kelas guard menyatakan apa yang terjadi bila guard tidak terpenuhi:
**D-4** = fail-closed (501 D-4, atau error lain yang menolak permintaan tanpa menulis data, disebut di kolom bukti);
**diam** = perilaku berbeda tanpa error, dicantumkan sebagai risiko diterima. Tanda status: **tanpa jangkar, masuk
rencana M4** (dikerjakan atau dijadikan fail-closed di M4), **dinilai di rencana M4** (tanpa jangkar; rencana M4
memilih: port, DEV, atau usul pengecualian bernama ke user di Gate 2), **pengecualian biaya bernama** (bagian
berikut), **pecah di batas M4** (baris campuran). Bukti merujuk kolom Guard/Perilaku baris itu di `docs/stubs.md`
kecuali disebut lain.

**Sejak M4 tabel ini catatan historis penutupan M3.** Sumber kebenaran kelas guard adalah kolom "Kelas" `docs/stubs.md`
(M4-D13 a; nilai awal disalin dari kolom "Kelas guard" di bawah oleh bootstrap ORCH, dikoreksi S14), dan sumber
kebenaran jangkar adalah kolom "Dihapus di" registri. Keduanya ditegakkan `crates/karat-cli/tests/stub_registry.rs`
aturan 7–9 (tegas sejak gerbang M4; laporan `KARAT_STUB_REPORT=1` sebelumnya). Setiap ID di tabel ini wajib ada di
registri atau bertanda "baris dihapus" (aturan 7, temuan review G2 A-3). Status per baris ditambahkan miring oleh tahap
M4 yang mengubahnya.

| ID | Jangkar SPEC | Kelas guard (penutupan M3; kini kolom "Kelas") | Bukti dan status |
| --- | --- | --- | --- |
| S-HTTP-02 | `SPEC.md:385` (FR-SDK-3, M6 menurut `:381`); method controller `SPEC.md:404-412` | D-4 | Hanya path tak terdaftar. Method yang dipakai Desk user biasa (FR-DESK-1..6, `SPEC.md:349-354`) keluar di M4 dan diuji syarat (4) |
| S-HTTP-05 | `SPEC.md:397` (FR-CLI-10 `set-maintenance-mode`, M5); `SPEC.md:399` (FR-CLI-12, M6) | D-4 (503 `SessionStopped`, bukan 501) | Di luar guard mode baca-saja `allow_reads_during_maintenance` ditolak; tidak ada data ditulis. *Status M6 gel. 3: baris dihapus S18: `karat serve` menahan site yang tertinggal dari binary atau yang migrate-nya belum selesai (FR-CLI-12, `crates/karat-cli/src/serve_versions.rs`)* |
| S-HTTP-08 | — | diam | `log_api_requests=1` tidak menulis API Request Log. **Tanpa jangkar, masuk rencana M4**: dijadikan fail-closed bila `log_api_requests=1` (preseden S-HTTP-13). *Status gel. 3: baris dihapus S14 (port `api/__init__.py:handle` 47-56: `log_api_requests` mengantrekan API Request Log lewat `deferred_insert`; perpindahan ke DB tetap S-MISC-04 M5)* |
| S-HTTP-12 | `SPEC.md:411` (controller Error Log, M5); `SPEC.md:368` (FR-JOB-2, M5) | diam | 5xx tidak menulis Error Log/snapshot. Di gerbang tidak terjangkau karena syarat (4) nol 5xx. *Status M5 gel. 2: baris dihapus S9 (`app.py:handle_exception` -> `utils/error.py:log_error_snapshot` di-port: 5xx, atau semua galat bila `developer_mode`, mengantrekan Error Log ke `insert_queue_for_Error Log` lewat `deferred_insert`; `skip_error_log` dilewati)* |
| S-HTTP-13 | rate limit: `SPEC.md:330` (FR-AUTH-7, M5 menurut `:320`); CORS, `monitor`, logger, replica: — | D-4 (`rate_limit`) dan diam (CORS lebih ketat, `X-Frappe-Request-Id`, logger, `read_from_replica`) | Config oracle tanpa key itu. Bagian CORS/monitor/logger/replica **dinilai di rencana M4**. *Status gel. 3 (S14): dipecah. CORS di-port (`karat-http/src/cors.rs`, skenario `www/cors_well_known`); `monitor`, `enable_frappe_logger`, dan `read_from_replica` truthy kini D-4 lalu diusulkan sebagai pengecualian biaya bernama (U4b); `rate_limit` berjangkar M5 `SPEC.md:330`; kelas kini `D-4`* |
| S-HTTP-18 | `SPEC.md:385` (FR-SDK-3, M6) | D-4 | Isi discovery D-4, cek role nyata; tidak dipakai Desk |
| S-HTTP-19 | — (MCP tidak disebut SPEC; keputusan user M2 U4 `docs/m2/decisions.md:25`, errata E-5) | D-4 | `/api/v2/mcp`. **Dinilai di rencana M4** (DEV non-goal atau pengecualian). *Status gel. 3 (S14): pengecualian biaya bernama (U4b), usulan M4, disetujui Gate 2 (13 Des 2026)* |
| S-HTTP-21 | rename `SPEC.md:82` (M7); `add_comment` `SPEC.md:411` (Comment, M5); method controller `SPEC.md:404-412` (M6); `as_csv`: — | D-4 | Dibuat S13. `as_csv` = penundaan tepi FR-API-1 (`SPEC.md:336`, M3), **dinilai di rencana M4** dan dilaporkan di "Beda dari SPEC" laporan M3 |
| S-WWW-02 | — (halaman login masuk scope `SPEC.md:74`; FR-DESK-1 M4 `SPEC.md:349`) | D-4 | Footer Website Settings berisi → `/login` 501 (`env.rs:595-611`). **Tanpa jangkar, masuk rencana M4**. *Status gel. 3 (S14, U4a): footer `Standard Footer` di-port penuh (render template + port BeautifulSoup, golden oracle); baris dipersempit ke Standard Navbar (`show_language_picker`, terjemahan M7 `SPEC.md:80`) dan Web Template kustom/`show_sidebar` (`Permanen (SPEC.md:74)`)* |
| S-WWW-03 | `SPEC.md:80` (terjemahan, M7) | diam | Bahasa selain `en`: HTML tetap Inggris, dicatat `WARN`; tanpa tulisan data |
| S-WWW-04 | — (`SPEC.md:74`, `:349`) | D-4 | `top_bar_items`/`footer_items` berisi → `/login` D-4. **Tanpa jangkar, masuk rencana M4**. *Status gel. 3: baris dihapus G3 (K-W3-5): `modify_header_footer_items` di-port S14 (`www/env.rs`, U4a), titik panggil `www/settings.rs:header_footer_items` dipasang G3 dari `docs/m4/handoff-s14.md` bagian "U4a"* |
| S-WWW-05 | — | D-4 | Hook `website_context` app terpasang (frappe dan fixture tidak mendefinisikan). **Dinilai di rencana M4**. *Status gel. 1: "Saat app" D-12 (S7)* |
| S-WWW-09 | — | D-4 | Pola redirect Python yang tidak didukung crate `regex`. **Dinilai di rencana M4**. *Status gel. 1–3: pengecualian biaya bernama (U4b; teks baris S7, tabel S14), usulan M4, disetujui Gate 2 (13 Des 2026). Status M5 gel. 4: baris dihapus S23 (`dd4c576`, U3 K-M5-39): regex Python redirect di-port (`karat_core::pyre` = CPython `re/_parser.py:parse`/`parse_template`, diterjemahkan ke `fancy-regex`; `website/path_resolver.py:resolve_redirect` dengan `re.match` dan `$` Python di `karat-desk/src/www/redirect.rs`); sisa pola di luar subset menjadi baris baru S-WWW-13 (D-4, M7 hardening `SPEC.md:577`)* |
| S-WWW-10 | — | D-4 | Website Route Meta ada. **Dinilai di rencana M4**. *Status gel. 1: baris dihapus S7 (`c4d1eb2`): Website Route Meta di-port (`www/template_page.rs`)* |
| S-WWW-11 | `SPEC.md:81` (social login, LDAP, M7) | D-4 | Snapshot tanpa Social Login Key aktif, LDAP 0 |
| S-BOOT-14 | `SPEC.md:80` | D-4 | Guard per key `__messages` (`crates/karat-desk/src/boot/snapshot.rs:recorded`, sejak S6b `7ac5474`; S-BOOT-01 dihapus): bagian `boot-guard.sql` berubah → `/desk` D-4 *Status M6: baris dihapus, `__messages` dihitung (K-M6-116).* |
| S-BOOT-16 | `SPEC.md:361` (FR-DESK-13, M6) | D-4 | Guard per key `print_css` (`boot/snapshot.rs`, sejak S6b `7ac5474`: Print Settings, Print Style, source `standard.css`). *Status M6 gel. 4: baris dihapus S14: `print_css` dihitung dari Print Settings, Print Style, dan `templates/styles/standard.css` app terakhir (`boot.py:load_print_css`, `www/printview.py:get_print_style`; `crates/karat-desk/src/print/mod.rs:boot_css`)* |
| S-BOOT-18 | `SPEC.md:367-369` (FR-JOB, M5 menurut `:363`) | diam | `has_app_updates` selalu `false`; Karat tanpa job update-check, snapshot oracle juga `false`. *Status gel. 3: baris dihapus S20 (`sessions.py:get` -> `utils/change_log.py:has_app_update_notifications`: `SISMEMBER changelog-update-user-set` dibaca dari Redis, `f2f2e94`; job `utils/change_log.py:check_for_update` NoOp terjaga S-JOB-02 seperti oracle yang scheduler-nya mati, C19)* |
| S-BOOT-19 | `SPEC.md:390` (FR-CLI-3 migrate, M6 menurut `:381`) | D-4 | `change_log` versi berbeda D-4. Kolom registri menulis M5, jangkar SPEC-nya M6. *Status gel. 3 (S14): kolom "Dihapus di" diperbaiki ke M6 `SPEC.md:390`* |
| S-BOOT-22 | M4: `SPEC.md:354` (FR-DESK-6); hook app lain: `SPEC.md:383` (FR-SDK-1, M6); setup wizard, Frappe Cloud, Pulse: — | D-4 | **Pecah di batas M4**; bagian tanpa jangkar **dinilai di rencana M4**. *Status G2: baris dihapus S6b (`5ddd310`); bagian M4 nyata, sisanya S-BOOT-27..30 (baris di bawah)* |
| S-BOOT-27 | `SPEC.md:389` (FR-CLI-2 `new-site`, M6) | D-4 | Dari pemecahan S-BOOT-22 (S6b `5ddd310`): setup wizard belum selesai dan `desktop:home_page` kosong; snapshot setup selesai. *Status M6 gel. 3: baris dihapus S7b: boot sebelum setup wizard selesai di-port (`boot.py:get_bootinfo`, `add_home_page`: `setup_wizard_url`, `setup_wizard_requires`, `home_page` `desktop` bila default-nya kosong; `crates/karat-desk/src/boot/`)* |
| S-BOOT-28 | `SPEC.md:383` (FR-SDK-1, M6) | D-4 | S-BOOT-22 (S6b `5ddd310`) menambah hook `extend_bootinfo`/`boot_session`/`filters_config` app selain frappe; manifest frappe dan fixture tanpa hook itu |
| S-BOOT-29 | — (integrasi vendor Frappe Cloud/Pulse ber-config) | D-4 | Dari pemecahan S-BOOT-22 (S6b `5ddd310`). **Pengecualian biaya bernama** (U4b), disetujui user di Gate 2 (13 Des 2026); config oracle tanpa key itu |
| S-BOOT-30 | `SPEC.md:577` (hardening, M7) | D-4 | Baru S6b `5ddd310` (K-G2-5, dicatat G2): Custom Icon dengan subset DTD internal (`<!DOCTYPE svg [...]>`) dijawab D-4 di `boot/custom_icon.rs:to_symbol`/`get_symbols`, karena expat dan `roxmltree` berbeda memproses entitas, ATTLIST, dan normalisasi atribut. Tidak tercapai lewat `CustomIcon.validate` (`sanitize_svg`/nh3 membuang DOCTYPE, diperiksa di container oracle); hanya lewat tulis DB langsung |
| S-BOOT-26 | — (`/desk` FR-DESK-1, M4 `SPEC.md:349`) | D-4 (501; error DB 500) | `SessionBootFailed` tidak dibungkus. **Tanpa jangkar, masuk rencana M4**. *Status gel. 1: baris dihapus S7 (`c4d1eb2`): `SessionBootFailed` dibungkus (`www/desk.rs:session_boot`)* |
| S-META-02 | `SPEC.md:369` (FR-JOB-3, M5) | diam | `sync_user_settings` tidak ada: setelan yang belum tersinkron hilang saat kunci DB di Redis Karat dikosongkan. *Status gel. 3: baris dihapus S20 (job `model/utils/user_settings.py:sync_user_settings` di-port `karat-meta/src/user_settings.rs`, `1991dc8`, dijadwalkan scheduler S20)* |
| S-META-05 | `SPEC.md:359` (FR-DESK-11, M6) | D-4 | Snapshot 0 Workflow. *Status M6 gel. 4: baris dihapus S15: `__workflow_docs` dibaca dari Workflow aktif dan Workflow State-nya (`desk/form/meta.py:FormMeta.load_workflows`; `crates/karat-meta/src/workflow.rs:workflow_docs`)* |
| S-META-06 | D-12 (`docs/m1/decisions.md:23`); `SPEC.md:383` (FR-SDK-1, M6) | D-4 | Modul dashboard di luar registry Rust |
| S-META-07 | D-12 (`docs/m1/decisions.md:23`); `SPEC.md:383` | D-4 | `form_grid_templates` di luar registry Rust |
| S-META-08 | `SPEC.md:389-390` (FR-CLI-2/3, M6) | D-4 (`DoesNotExistError`, bukan 501) | Hanya saat install/migrate. *Status gel. 3 (S14): kolom "Dihapus di" diperbaiki ke M6 `SPEC.md:389-390`. Status M6 gel. 1: baris dihapus S5: special DocType dibaca dari JSON paket saat `in_install` (`frappe/model/meta.py:load_doctype_from_file`, `crates/karat-meta/src/loader.rs`)* |
| S-META-09 | — (tepi FR-META, M1/M2) | D-4 | Teks Date/Datetime/Time non-ISO (`dateutil`). **Dinilai di rencana M4** bersama S-QUERY-05 dan S-DOC-15. *Status gel. 3 (S14): pengecualian biaya bernama (U4b, keluarga `dateutil` dan bagian `sqlparse.format`), usulan M4, disetujui Gate 2 (13 Des 2026). Status M5 gel. 4: baris dihapus S23 (U3 K-M5-39): bagian `dateutil` di `66ba740` (`dateutil/parser/_parser.py` 2.9.0.post0 di-port ke `karat_core::dateutil`, pemanggil `frappe/model/base_document.py:cast` di `karat-core/src/cast.rs` dan `karat-meta/src/loader.rs`), bagian `sqlparse.format` di `2d166a1` (sqlparse 0.6.0 di-port ke `karat_core::sqlparse`, `frappe/database/database.py:_sanitize_column` di `karat-doc/src/naming/rule.rs:sanitize_column`)* |
| S-QUERY-03 | M4: `SPEC.md:352` (FR-DESK-4); virtual: `SPEC.md:83` (M7) | D-4 | **Pecah di batas M4** |
| S-QUERY-04 | `SPEC.md:83` (virtual, M7) | D-4 | Snapshot tanpa DocType virtual yang dibaca alur M2 |
| S-QUERY-05 | — (tepi FR-DB-3, M2 `SPEC.md:285`) | D-4 | `between` non-ISO (`dateutil`). **Dinilai di rencana M4** bersama S-DOC-15. *Status gel. 3 (S14): pengecualian biaya bernama (U4b, keluarga `dateutil`), usulan M4, disetujui Gate 2 (13 Des 2026). Status M5 gel. 4: baris dihapus S23 (`66ba740`, U3 K-M5-39): `frappe/utils/data.py:convert_type_for_between_filters` lewat `karat_core::dateutil` (`karat-db/src/query/dates.rs`, `dbutil.rs`); skenario `read/filter_shape/between_non_ascii` lulus OE vs Karat* |
| S-QUERY-06 | D-12 (`docs/m1/decisions.md:23`) | D-4 (`KeyError` seperti upstream tanpa hook, bukan 501) | Manifest frappe/fixture tanpa `filters_config` |
| S-QUERY-07 | `SPEC.md:460` (NFR-1: SQL tidak dirangkai dari input) | D-4 | Jangkar permanen; kandidat DEV saat dinilai. *Status gel. 3 (S14): `Permanen (SPEC.md:460)` (NFR-1, E-21)* |
| S-QUERY-08 | bagian (2): `SPEC.md:460` (NFR-1); bagian (1): — | D-4 | Bagian (1) (`doctype` dict di filter) **dinilai di rencana M4**. *Status gel. 3 (S14): bagian (2) `Permanen (SPEC.md:460)` (E-21); bagian (1) pengecualian biaya bernama (U4b), usulan M4, disetujui Gate 2 (13 Des 2026)* |
| S-AUTH-03 | `SPEC.md:330` (FR-AUTH-7, M5) | diam | `LoginAttemptTracker` tidak pernah mengunci (risiko keamanan diterima sampai M5). *Status M5 gel. 1: baris dihapus S8 (`225712f`): `LoginAttemptTracker` per IP dan per user di-port (`crates/karat-auth/src/tracker.rs`, urutan `login.rs:authenticate` = `auth.py:LoginManager.authenticate`)* |
| S-AUTH-09 | `SPEC.md:45` (Q1, `safe_eval` kondisi Notification); `SPEC.md:412` (Email Queue, M6) | D-4 | Notification aktif untuk User → login D-4. Teks guard lama ("`tabNotification` kosong") salah: snapshot punya 2 Notification nonaktif (Error Log, Integration Request); baris ditulis ulang S16 (`e641409`) |
| S-AUTH-10 | `SPEC.md:369` (FR-JOB-3, M5) | diam | Sesi kedaluwarsa dihapus saat dipakai lagi; `setup_boot_cache` tidak dibangun. *Status gel. 3: baris dihapus S20 (job `sessions.py:clear_expired_sessions` dan `desk/notifications.py:clear_notifications` di-port, `f2f2e94`; `setup_boot_cache` tanpa pembaca di Karat, kalimatnya dibuang)* |
| S-AUTH-11 | `SPEC.md:81` (2FA, M7) | D-4 | `enable_two_factor_auth` = 0 |
| S-AUTH-12 | `SPEC.md:81` (OAuth provider, M7) | D-4 | `tabOAuth Bearer Token` kosong |
| S-AUTH-13 | email: `SPEC.md:370` (FR-JOB-4, M6), `SPEC.md:412`; setup wizard: — | D-4 | Bagian setup wizard **dinilai di rencana M4**. *Status gel. 3 (S14): setup wizard berjangkar FR-CLI-2 M6 `SPEC.md:389`. Status M6 gel. 4: baris dihapus S12: email reset, selamat datang, Security Alert, dan tautan login dikirim lewat Email Queue (`user.py:send_login_mail`, `password_reset_mail`, `www/login.py:_generate_temporary_login_link`; `crates/karat-doc/src/user/mail.rs`, `crates/karat-desk/src/user_admin/login_link.rs`), email galat setup wizard diabaikan (DEV-98)* |
| S-AUTH-14 | `SPEC.md:383` (FR-SDK-1, M6); D-12 | D-4 | Hook kode app selain frappe. *Status gel. 3 (S14, K-G1-6): jangkar M6 `SPEC.md:383` dan D-12; jalur ikon App Desktop tetap di S-DESK-05 (e) (kode `nav/desktop_icons.rs`, jangkar "Saat app" D-12 yang sama), tidak digabung* |
| S-MISC-01 | `SPEC.md:80` (terjemahan) | D-4 | Ekor "baris tanpa `ref_doctype`" (M5): **tanpa jangkar, masuk rencana M4**. *Status gel. 3 (S14): ekor di-port (`frappe.scrub(None)` = `""` lewat `cstr`, bukan AttributeError: label `"Default None"`, diperiksa di oracle); sisa terjemahan M7 `SPEC.md:80`* *Status M6: baris dihapus, labelnya memakai kamus S-DESK-07 (K-M6-116).* |
| S-MISC-04 | `SPEC.md:369` (FR-JOB-3 scheduler, M5) | diam (antrean `deferred_insert` tidak pernah sampai DB) dan D-4 (`insert_record`) | Oracle juga scheduler mati; risiko diterima. *Status gel. 3: baris dihapus S20 (`deferred_insert.py:save_to_db` dan `insert_record` di-port `karat-desk/src/deferred_insert.rs`, `f2f2e94`; Redis tidak terjangkau saat `deferred_insert` = `insert_record` per catatan)* |
| S-MISC-05 | `SPEC.md:80` | diam | Pesan respons tetap Inggris untuk bahasa selain `en`, dicatat `WARN`. *Status gel. 3 (S14): kelas dikoreksi ke `D-4+diam` (pola tanggal Babel locale lain dan direktif strftime lain dijawab D-4)* |
| S-DOC-08 | D9 `SPEC.md:34`; Q1 `SPEC.md:45`; Workflow `SPEC.md:359` (M6); controller `SPEC.md:411-412` | D-4 | Pagar `GUARD_SQL` per DocType |
| S-DOC-10 | `SPEC.md:355` (FR-DESK-7, M5) | D-4 | Dokumen dengan Comment/Communication di `docinfo` |
| S-DOC-12 | `SPEC.md:410-412` (controller M4/M5/M6); Virtual DocType `SPEC.md:83` (M7) | D-4 | Campuran: bagian M4 (File) wajib hilang di M4; bagian M5/M6 per tabel controller. Sejak `dbb2351` juga memuat sisa jalur baca S-DOC-01 (DocType `DocType`, DocType/child table virtual, `getdoc` DocType tidak dikenal = `ImportError` 500 seperti oracle, `onload`); kolom "Dihapus di" menyebut M7 (`SPEC.md:83`) untuk bagian virtual sejak `e641409` (K8) |
| S-DOC-13 | — (tepi FR-DOC-3/FR-DOC-10, M3) | D-4 | Phone terisi. **Pengecualian biaya bernama**. Fieldtype Phone tidak dipakai DocType inti frappe (`grep '"fieldtype": "Phone"'` di JSON inti = 0) |
| S-DOC-14 | `SPEC.md:45` (Q1, spike M6) | D-4 | Code Python/PythonExpression terisi |
| S-DOC-15 | — (tepi FR-DOC-3/FR-DOC-10, M3) | D-4 | Teks tanggal/waktu non-ISO dan timedelta di jalur tulis. **Pengecualian biaya bernama**. *Status M5 gel. 4: baris dihapus S23 (`66ba740`, U3 K-M5-39): `frappe/utils/data.py:getdate`/`get_datetime`/`get_timedelta` lewat `karat_core::dateutil` di jalur tulis (`karat-doc/src/{validate,format}.rs`); sisa offset zona berpecahan detik menjadi baris baru S-DOC-22 (D-4, M7 hardening `SPEC.md:577`)* |
| S-DOC-16 | `SPEC.md:83` (virtual, M7) | D-4 | Field dan child table virtual; Link ke DocType virtual (pindahan sisa S-DOC-04, `e641409`) |
| S-DOC-18 | `SPEC.md:367` (FR-JOB-1, M5) | diam | Lock `check_if_locked` tidak diperiksa; Karat tidak membuat lock, satu site satu server (Q3 `SPEC.md:47`). *Status gel. 3 (S14, K-G1-6): kelas dikoreksi ke `D-4+diam` (cabang `queue_in_background` `savedocs` Submit dan `form.save.cancel` dijawab D-4; lock tidak diperiksa tetap diam). Status gel. 3: baris dihapus S20 (Submission Queue di-port `karat-doc/src/submission_queue.rs`, `1f991d5`: `Document.queue_action`, `check_if_locked`/`lock`/`unlock`, `execute_action`, `get_latest_submissions`, `unlock_doc`; `savedocs` Submit, `form.save.cancel`, dan aksi massal submit meng-antre bila DocType ber-`queue_in_background` dan scheduler aktif)* |
| S-DOC-19 | `SPEC.md:355` (FR-DESK-7, M5) | D-4 | `follow_created_documents` truthy. *Status M5 gel. 2: baris dihapus S14: `model/document.py:insert` memanggil `frappe/desk/form/document_follow.py:_follow_document` (`crates/karat-doc/src/collab/follow.rs:follow_document`, dipanggil `lifecycle.rs:insert_with`)* |
| S-DOC-20 | — (tepi FR-DOC-10, M3) | D-4 | Angka di luar i64. **Pengecualian biaya bernama** |
| S-PERM-01 | per DocType `SPEC.md:410-412`; Workflow Action `SPEC.md:359`; virtual `SPEC.md:83` | D-4 | Campuran: bagian M4 (Comment/File/Contact/Address, Dashboard/Number Card/Workspace/Dock) wajib hilang di M4 |
| S-PERM-02 | `SPEC.md:45` (Q1) | D-4 | Snapshot 0 Server Script. *Status M6 gel. 1: baris dihapus S2 (U11 opsi A′): Server Script Permission Query aktif dijawab 403 `ServerScriptNotEnabled` seperti Frappe dengan `server_script_enabled` mati (`crates/karat-perm/src/hooks/mod.rs:permission_query_gate`, DEV-4)* |

Ringkasan: 9 baris "diam" (S-HTTP-08, S-HTTP-12, S-WWW-03, S-BOOT-18, S-META-02, S-AUTH-03, S-AUTH-10, S-MISC-05,
S-DOC-18) dan 2 baris campuran D-4/diam (S-HTTP-13, S-MISC-04) dicantumkan sebagai risiko diterima. Baris lain D-4.

## Pengecualian biaya bernama

Baris tanpa jangkar SPEC yang diusulkan tetap melewati M4 karena biaya port tidak sebanding dengan dampaknya. Semuanya
fail-closed D-4 dan berlabel jujur di kolom "Dihapus di" registri, yang wajib menyebut frasa "pengecualian biaya
bernama" (sinkron dua arah dengan tabel ini, `stub_registry` aturan 7). Tiga baris pertama adalah penundaan proyek atas
tepi FR yang SPEC tempatkan di M3 (bukan penempatan SPEC) dan dilaporkan di bagian "Beda dari SPEC" laporan M3. Sisanya
usulan rencana M4 (U4b, `docs/m4/decisions.md`), dicatat S14 di gelombang 3. **User memutuskan di Gate 2** apakah
masing-masing diterima sebagai pengecualian atau harus di-port; baris yang ditolak di-port (perkiraan biaya di
`docs/m4/plan.md` U4b). **Keputusan Gate 2 (13 Desember 2026): ke-13 baris disetujui user** (`docs/m4/report.md`
bagian 14); pengecualian baru sesudah Gate 2 butuh keputusan user tersendiri. Untuk baris yang hanya sebagian menjadi pengecualian, kolom "Isi" menyebut bagiannya; bagian
lain baris itu tetap berjangkar SPEC.

**Status M5 (S26a, 20 Desember 2026):** 10 baris aktif (S-DOC-13, S-DOC-20, S-QUERY-08, S-HTTP-13, S-HTTP-19,
S-HTTP-21, S-DESK-03, S-DESK-06, S-BOOT-29, dan S-DOC-21 yang disetujui user 16 Des 2026, U4 a, K-M5-42). Empat baris
ber-"Dihapus di" M5 (S-DOC-15, S-META-09, S-QUERY-05, S-WWW-09) di-port S23 (U3, K-M5-39) dan tetap di tabel bertanda
"baris dihapus" sebagai riwayat; pemeriksa mesin hanya menghitung baris aktif (`stub_registry.rs:marked_as_removed`,
`scripts/check-m5-docs.sh:removed_row`, G4A-3, K-M5-78).

Satu ID per baris (pengurai `stub_registry`: sel pertama harus satu ID stub).

| ID | Isi | Alasan biaya | Status |
| --- | --- | --- | --- |
| S-DOC-13 | Fieldtype Phone terisi (`phonenumbers`) | Butuh metadata libphonenumber; tidak ada DocType inti frappe yang memakai Phone | Usulan M3, disetujui Gate 2 (13 Des 2026) |
| S-DOC-15 | Teks tanggal/waktu non-ISO (`dateutil.parser.parse`) dan timedelta di jalur tulis | Port parser `dateutil` beserta kuirk "hari ini"; Desk dan klien API mengirim ISO | Usulan M3, disetujui Gate 2 (13 Des 2026); "Dihapus di" M5 (U3, K-M5-39). *Status M5 gel. 4: baris dihapus S23 (`66ba740`)* |
| S-DOC-20 | Angka di luar i64 untuk Int/Check/Long Int dan JSON | Butuh aritmetika bilangan besar ala `int` Python di seluruh pipa nilai | Usulan M3, disetujui Gate 2 (13 Des 2026) |
| S-META-09 | Keluarga `dateutil` (Property Setter dan nilai Single `Date`/`Datetime`/`Time` non-ISO, kondisi Document Naming Rule atas Time) dan bagian `sqlparse.format` (nama field kondisi Document Naming Rule) | `dateutil` ±1.500–2.500 baris bersama S-QUERY-05 dan S-DOC-15; `sqlparse` butuh tokenizer SQL Python | Usulan M4 (U4b), disetujui Gate 2 (13 Des 2026); "Dihapus di" M5 (U3, K-M5-39). *Status M5 gel. 4: baris dihapus S23 (`66ba740` bagian `dateutil`, `2d166a1` bagian `sqlparse.format`)* |
| S-QUERY-05 | Keluarga `dateutil`: teks `between` non-ISO | Satu port `dateutil` dengan S-META-09 dan S-DOC-15; Desk dan klien API mengirim ISO | Usulan M4 (U4b), disetujui Gate 2 (13 Des 2026); "Dihapus di" M5 (U3, K-M5-39). *Status M5 gel. 4: baris dihapus S23 (`66ba740`)* |
| S-QUERY-08 | Bagian (1): `doctype` dict di filter empat elemen (bagian (2) `Permanen (SPEC.md:460)`) | Masukan eksotis yang upstream sendiri jawab dengan `TypeError`/1054 sesudah query `tabDocType` ber-filter dict | Usulan M4 (U4b), disetujui Gate 2 (13 Des 2026) |
| S-WWW-09 | Pola Website Route Redirect bergaya regex Python di luar crate `regex` | ±200 baris dan dependency baru `fancy-regex`; semantik `$`/`re.match` tetap berbeda; modul website non-goal (`SPEC.md:74`) | Usulan M4 (U4b), disetujui Gate 2 (13 Des 2026); "Dihapus di" M5 (U3, K-M5-39). *Status M5 gel. 4: baris dihapus S23 (`dd4c576`); sisa pola di luar subset `pyre` menjadi S-WWW-13 (berjangkar M7 hardening `SPEC.md:577`, bukan pengecualian)* |
| S-HTTP-13 | Bagian `monitor`, `enable_frappe_logger`, `read_from_replica` truthy di config (dijawab D-4 sejak S14; `rate_limit` berjangkar M5 `SPEC.md:330`, CORS di-port) | Log transaksi `monitor.json.log`, logger `frappe.web`, dan koneksi replika ±150 baris tanpa efek HTTP selain `X-Frappe-Request-Id`; config oracle tanpa key itu | Usulan M4 (U4b), disetujui Gate 2 (13 Des 2026) |
| S-HTTP-19 | Server MCP `/api/v2/mcp` (`frappe/mcp`, `enable_mcp`) | Tidak disebut SPEC (E-5, keputusan user M2 U4); protokol MCP belum diukur | Usulan M4 (U4b), disetujui Gate 2 (13 Des 2026) |
| S-HTTP-21 | Bagian (c): `frappe.get_doc` dengan `name` bukan str/int/None (jangkar FR-API-1 M3 `SPEC.md:336` bukan jangkar sah E-15); bagian lain berjangkar M5–M7 | ±50 baris peniruan `TypeError`/kunci dict Python | Usulan M4 (U4b), disetujui Gate 2 (13 Des 2026); teks baris diterapkan G3 dari handoff S14 (baris multi-pemilik) |
| S-DESK-03 | Bagian (1): ekspor Excel `export_query` dan `export_in_background` (bagian (2), masukan CSV eksotis, berjangkar M7 hardening `SPEC.md:577`, K-G3-2) | Penulis XLSX ±800 baris | Usulan M4 (U4b), disetujui Gate 2 (13 Des 2026); baris dibuat S9, dipersempit G3-fix (K-G3-2). *Status M6 S37: bagian ekspor Excel TERPENUHI (penulis XLSX ditulis, DEV-103); `export_in_background` tetap D-4* |
| S-DESK-06 | Daftar ≥ 64 item bertipe campuran (timsort `merge_at` CPython) | ±400 baris peniruan urutan timsort untuk perbandingan lintas tipe | Usulan M4 (U4b), disetujui Gate 2 (13 Des 2026); baris dibuat S9 |
| S-BOOT-29 | Integrasi vendor Frappe Cloud/Pulse ber-config (dari pemecahan S-BOOT-22) | ±300 baris integrasi vendor; config oracle tanpa key itu | Usulan M4 (U4b), disetujui Gate 2 (13 Des 2026) |
| S-DOC-21 | Hapus User: kaskade `User.on_trash` (`user.py` 640-720) ke DocType M6/M7 (Event, Communication, OAuth Authorization Code, Token Cache, Workflow Action, List Filter, Custom Sidebar, Dock, Note Seen By) dan cek antrean RQ `long` (`validate_no_pending_owner_sweep`); `clear_cache(user)` dan penolakan `STANDARD_USERS` nyata | ±0,6–0,9 ribu baris, sebagian besar menyentuh DocType yang SPEC tempatkan di M6/M7; `SPEC.md:411` mendaftar User di M5 tanpa membedakan hapus | Disetujui user 16 Des 2026 (U4 a, K-M5-42, M5 S17). *M6 S1: "Dihapus di" menjadi M7 `SPEC.md:577` lewat E-29 (U8, K-M6-3); bagian Workflow Action M6 S15* |

U4a (S-WWW-02 footer/web block dan S-WWW-04 top bar) tidak menjadi pengecualian: keputusan U4a memindahkan keduanya ke
port oleh S14 di gelombang 3.

## Akibat

- `docs/stubs.md`: pembukaannya (baris 9-12, rujukan "ADR 0003 draft" dan "26 baris M1") diganti aturan E-15 oleh S16
  (`e641409`).
  Baris baru yang dijadwalkan setelah M4 wajib menyebut jangkar SPEC `path:baris` di kolom "Dihapus di".
- Tidak ada baris yang dipindah ke `docs/deviations.md` atau dijadwal ulang hanya untuk memenuhi acceptance M4.
- `docs/m3/decisions.md` U6 dan `docs/m3/plan.md` U6 merujuk aturan ini, bukan klausul silsilah.
- Tindak lanjut kode dan dokumen: `docs/m3/handoff-keputusan.md` (E-15 dan `stub_registry.rs` oleh S16, rencana M4).
- Tidak ada perubahan D1–D14 dan tidak ada jawaban Q1–Q5.

## Lampiran: skrip hitung

Skrip acuan tabel hitungan di bagian Konteks dan kriteria selesai handoff K8/K9. Disimpan di ADR ini supaya bisa
dijalankan dari repo tanpa menambah kode ke `scripts/`; cara menyalinnya ada di blok perintah bagian Konteks. Bila
kelak dipindah ke `scripts/` (usul ORCH/S16), isi blok ini diganti rujukan ke berkas itu.

```python
"""Hitung baris docs/stubs.md yang bertahan melewati M4 (aturan E-15 / ADR 0003: "ada bagian > M4").

Pemakaian (dari akar repo, setelah disalin dari ADR 0003 bagian "Lampiran: skrip hitung"):
  git show <rev>:docs/stubs.md | python3 -I hitung_stub.py - [--proyeksi-m3] [--rinci]

Aturan per baris (kolom terakhir "Dihapus di"):
- token milestone diambil dengan regex \\bM(\\d)\\b(?!-D) (rujukan keputusan "M3-D4" bukan milestone; "M5/M6" dan
  "M4–M6" menghasilkan kedua token);
- frasa "Saat app ..." (D-12, tanpa milestone) dihitung > M4;
- "lewat M4": ada token > 4 atau frasa "Saat app";
- "campuran": lewat M4 dan juga punya token <= 4 (bagian <= M4 wajib dipecah atau dihapus, syarat (1) E-15);
- "<= M4": selain itu.

--proyeksi-m3 menerapkan pemetaan docs/m3/plan.md bagian 4 dengan keputusan U2 8 Des 2026 ke registri: baris yang
masih memuat token M3 dihapus (12 baris asal, sisanya sudah dipecah ke ID penerus), kecuali S-AUTH-09 yang ditulis
ulang ke M6; S-HTTP-21 (M7/M5/M6) dan S-DESK-01 (M4) ditambahkan bila belum ada.
"""
import re
import sys

PENERUS = {
    "S-AUTH-09": "M6 (Notification evaluate_alert: safe_eval Q1; Email Queue)",
    "S-HTTP-21": "M7 (rename), M5 (add_comment), M6 (method controller); as_csv = penundaan tepi FR-API-1",
    "S-DESK-01": "M4 (aksi list Desk; runner M3-D4/DEV-29)",
}


def rows(stream):
    out = []
    for no, line in enumerate(stream, 1):
        if not line.startswith("| S-"):
            continue
        cells = [c.strip() for c in line.rstrip("\n").strip().strip("|").split(" | ")]
        out.append((no, cells[0], cells[-1]))
    return out


def proyeksi(rs):
    out = []
    ada = {r[1] for r in rs}
    for no, sid, dih in rs:
        if sid in PENERUS:
            out.append((no, sid, PENERUS[sid]))
        elif re.search(r"\bM3\b(?!-D)", dih):
            continue
        else:
            out.append((no, sid, dih))
    for sid in ("S-HTTP-21", "S-DESK-01"):
        if sid not in ada:
            out.append((0, sid, PENERUS[sid]))
    return out


def klasifikasi(dihapus):
    toks = [int(t) for t in re.findall(r"\bM(\d)\b(?!-D)", dihapus)]
    lewat = bool(re.search(r"\bSaat app\b", dihapus, re.I)) or any(t > 4 for t in toks)
    if lewat and any(t <= 4 for t in toks):
        return "campuran"
    return "lewat" if lewat else "le_m4"


def main():
    src = sys.stdin if sys.argv[1] == "-" else open(sys.argv[1], encoding="utf-8")
    rs = rows(src)
    if "--proyeksi-m3" in sys.argv:
        rs = proyeksi(rs)
    kelas = {"lewat": [], "campuran": [], "le_m4": []}
    for no, sid, dih in rs:
        kelas[klasifikasi(dih)].append((no, sid, dih))
    m3 = [r[1] for r in rs if re.search(r"\bM3\b(?!-D)", r[2])]
    campuran = ", ".join(r[1] for r in kelas["campuran"])
    print(f"total baris: {len(rs)}")
    print(f"lewat M4 (ada bagian > M4): {len(kelas['lewat']) + len(kelas['campuran'])}")
    print(f"  murni > M4: {len(kelas['lewat'])}")
    print(f"  campuran (juga punya bagian <= M4): {len(kelas['campuran'])} ({campuran})")
    print(f"semua bagian <= M4: {len(kelas['le_m4'])}")
    print(f"masih memuat token M3: {len(m3)} ({', '.join(m3)})")
    if "--rinci" in sys.argv:
        for k in ("lewat", "campuran", "le_m4"):
            print(f"\n[{k}]")
            for no, sid, dih in kelas[k]:
                print(f"  {no}\t{sid}\t{dih[:110]}")


if __name__ == "__main__":
    main()
```
