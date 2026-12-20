# M5: rencana implementasi

Draft rencana untuk SPEC "M5: kustomisasi dan kolaborasi" (`SPEC.md:552-562`), disusun 13 Des 2026 dari delapan catatan
riset `docs/m5/{timeline,customize,users,jobs,auth,cli,acceptance,ci}.md` dan kritik [gaps.md](gaps.md), di atas HEAD
`10a376d` (kode = `ede91dd`; commit stempel M4 `9f123c9`). Format mengikuti [docs/m4/plan.md](../m4/plan.md).

Status dokumen: **diterima** (14 Des 2026; revisi 1, commit `481c844`, diterima orchestrator, K-M5-1 di "Riwayat
revisi"). Pola M2–M4 berlaku: atas arahan "lanjutkan
development", orchestrator memakai kolom "Usulan" bagian 1 sebagai default, dan user boleh mengubahnya kapan saja.
Sesudah diterima, tahap S1 menyalin bagian 2 ke `docs/m5/decisions.md` (format `docs/m4/decisions.md`) dan menulis
`docs/m5/interfaces.md`. Sejak itu dokumen ini menjadi acuan urutan kerja dan kepemilikan file; perubahan sesudahnya
dicatat di `decisions.md`, dengan entri riwayat revisi di sini.

Lingkup "Dikerjakan" (`SPEC.md:554`): FR-DESK-7 sampai 9, FR-DB-8, FR-JOB-1 sampai 3, FR-AUTH-6 dan 7, controller inti
kelompok M5 (`SPEC.md:411`: User, Role, Has Role, Custom DocPerm, User Permission, DocShare, Custom Field, Property
Setter, Customize Form, Comment, ToDo, Tag, Error Log, Scheduled Job Type), serta FR-CLI-5, 9, dan 10. Ditambah:

- keputusan Gate 2 (`docs/m4/decisions.md` K-GATE2-1..16): DEV-46 di awal M5, port `active_sessions`/My Settings
  (K-G2-8), anggaran CI 45 menit dengan tugas optimasi;
- 25 baris `docs/stubs.md` yang ditahan `KARAT_STUB_GATE=M5` (bagian 4);
- carry-over M4 (bagian 7).

Sampai M5 site tetap dibuat oracle (`SPEC.md:133`); `karat new-site` baru M6.

### Riwayat revisi

- **13 Des 2026, draft awal**: disusun dari delapan catatan riset dan `gaps.md`. Konflik C1–C20 diputus di bagian 2–4
  (C1 S14 pemilik DocShare; C2 dan C16 M5-D9; C3 S9; C4 DEV-37 diperluas; C5 S6 port sendiri; C6 `/update-password` M5
  di S18; C7 Tag baru hanya `reset`; C8 alokasi ID bagian 4.2 dan 6; C9–C11 M5-D18; C12 enkripsi dan partial di M5;
  C13 U8; C14 S7 pemanggil pertama `clear_doctype_cache`; C15 U8; C17 dialog Change Password; C18 kedua jalur; C19
  NoOp terjaga S-BOOT-18; C20 S-HTTP-05 baris terdaftar). Celah G1–G12 diberi pemilik: G1 dan G4 S9, G2 S7, G3 U3 dan
  S23, G5 U4, G6 M5-D9 dan S7, G7 S24, G8 setiap tahap dan S26, G9 U5, G10 U9, G11 bootstrap ORCH, G12 U2.
- **13 Des 2026, revisi 1** (review independen tiga lensa atas draft awal). Setiap isu diverifikasi sebelum diterapkan:
  ke source `reference/frappe` v16.63.1, kode HEAD `10a376d`, dan keadaan host (`ss -ltn`, `docker ps`, `free -m`).
  Status dokumen tetap draft.
  - **Lensa kelengkapan acceptance dan registri** (verdict "siap dengan perbaikan").
    - Diterapkan:
      - A1: pagar `doc_events` ToDo/Contact/DocShare di S7.
      - A2: `add_seen`/`add_viewed` pindah ke S7.
      - A3: `set_seen_value` dan `get_names_for_mentions` di S19; nama `bulk_add_roles`/`bulk_remove_roles` di S17.
      - A4 dan A5: uji acceptance 3 didesain ulang (jeda > L, bukti pengalihan, I2 per slot); digabung dengan F2.
      - A6: `crates/karat-http/tests/perm_two_appstate.rs` milik S7, dengan hunk dari S15/S17/S18.
      - A7: pemeriksa dokumen mode kerangka sampai S26b (opsi b).
      - A8: `dev_smoke.rs` di S20.
      - A9: S14 bergantung pada S10.
      - A11: method Submission Queue.
      - A12: Permission Log Property Setter.
      - A13: data laporan dari mesin; pengukuran O3/O7 dilakukan terhadap OE dan DB pribadi, karena agen tahap tidak
        boleh menjalankan `ci.sh full`.
      - A14: cek CHANGELOG/upstream-map dan perluasan cakupan `todo_registry`.
      - A15: port CI tetap untuk `backup-rt`.
      - A16: U8 a–d menunggu user.
    - Diterapkan dengan koreksi: A10. FR-CLI-1 ada di `SPEC.md:388`; `:381` adalah judul bagian ber-M6. Peta 7b memberi
      `388` milestone M5.
  - **Lensa kelayakan dan keselamatan kerja paralel** (verdict "belum siap").
    - Diterapkan:
      - F-B1: pagar oracle hidup di harness dan target OE eksplisit, sebagai isi commit pertama S2/S3.
      - F-M1: mode `worker` dan `socketio` untuk OE; syarat G3 diperjelas.
      - F-M3: penjaga OE berbasis detak.
      - F-M4: penanda `.dirty` untuk jendela.
      - F-M5: bagian 9 "Sumber daya host"; batas 7 agen ditegakkan, termasuk `G<n>-fix`.
      - F-M6: O4 wajib, dikerjakan tahap baru S3b di gelombang 2.
      - F-M8: kerangka lintas tahap di S1.
      - F-M10: `KARAT_JOBS_BACKEND`.
      - F-M11: S24 tidak memegang jendela.
      - F-M12: langkah spec yang menulis seed.
      - F-m1, F-m3, F-m5, F-m6, F-m7, F-m8 (opsi a), F-m9, dan F-m10 (opsi mode laporan).
    - Diterapkan dengan koreksi:
      - F-M2: bind 127.0.0.1 lewat gunicorn di atas pembungkus `application_with_statics`. `frappe.app:application`
        polos tidak melayani `/assets`, padahal Desk di OE membutuhkannya.
      - F-M7: review pembuka pindah ke pra-gelombang dan S1 dipersingkat menjadi ≤ 1,5 jam. S8 tetap mengambil slot S1
        sesudah S1 selesai, tanpa tumpang tindih, supaya batas 7 agen F-M5 terjaga.
      - F-M9: worktree hanya untuk build dan uji; commit tetap dari working tree utama, karena `commit-own.sh` belum
        diuji di worktree.
      - F-m4: nilai tengah terkalibrasi dihitung ulang dengan ukuran revisi ini.
    - Ditolak sebagian: F-m2, untuk port `backup-rt` CI 19799/19899. Diganti port A15 (8024/8025/16398) supaya rentang
      agen dan CI terpisah; sisa F-m2 diterapkan.
  - **Lensa kesetiaan ke upstream dan oracle** (verdict "siap dengan perbaikan").
    - Diterapkan:
      - F1: `get_open_count` menghitung tautan tanpa cek izin; baris U5 K11 ditambahkan dan gaps G2 dikoreksi.
      - F2: digabung dengan A4/A5; U8 b memakai semantik gabung upstream.
      - F3: DEV-52 dialokasikan; DEV-53 baru untuk scheduler cadangan.
      - F4: `run_scheduled_job` saat maintenance menulis Error Log; jobs.md dikoreksi.
      - F5: escape default = `frappe.db.escape` mysqlclient; customize.md dikoreksi.
      - F6: aturan Int dan semantik `sql_ddl`.
      - F7: Error Log 5xx selalu ditunda.
      - F8: `karat restore` = `frappe.clear_cache()`.
      - F9: `LPUSH` global search segera, dengan fallback.
  - Tidak ada isu yang ditolak utuh. Catatan koreksi ditambahkan di `gaps.md`, `jobs.md`, `customize.md`, dan
    `acceptance.md`.

- **14 Des 2026, diterima** (keputusan orchestrator awal M5, dicatat Bootstrap ORCH bagian A di workflow
  `wf_85420bf3-f50`; S1 menyalinnya ke `docs/m5/decisions.md`). Isi dokumen di luar baris status, entri ini, dan kolom
  "Status putusan" bagian 1 tidak berubah.
  - **K-M5-1**: rencana revisi 1 (commit `481c844`) DITERIMA. Bagian 1:
    - U1 dan U3–U8 memakai kolom "Usulan" atas delegasi user (pola M2–M4);
    - U2/Q2 memakai default SPEC (tanpa pilot, DocType fixture KT);
    - U3: port `dateutil`/`sqlparse`/regex tetap di M5; ORCH membawa opsi jadwal ulang ke user di G2 bila proyeksi
      milestone > 9 H;
    - U5: fail-safe K1–K4 (DEV-46 diperluas, DEV-48, DEV-49, DEV-50) dan tiru K5–K11 (K11 `get_open_count` = kandidat
      GHSA);
    - U8 a–d diterima (errata E-22 ditulis S26).
  - **K-M5-2**: U9 dijawab user 14 Des 2026. Karat open source berlisensi MIT dan repo GitHub tetap publik
    ([ADR 0007](../adr/0007-open-source-mit.md), commit `60c4855`; `LICENSE` dan `README.md` sudah ada). Push dilanjutkan
    ORCH di titik gerbang; agen tidak pernah push. Draf GHSA DEV-25/42/45/46 dilaporkan user segera. Akibatnya, karena
    repo publik, agen tidak boleh menulis rahasia nyata, data pribadi, alamat email, atau IP publik host ke repo, dan
    alat biaya `scripts/report/` tidak memuat nilai lokal tertanam.
  - **K-M5-3** (Gate 2, `docs/m4/decisions.md` bagian "Keputusan Gate 2", `docs/m4/report.md` bagian 14): DEV-46
    dikerjakan S1 di awal M5; anggaran `ci.sh full` 45 menit (revisi M4-D3); K-G2-8 `active_sessions`/My Settings di-port
    di M5 (S18); inventaris notice pihak ketiga ADR 0006 yang belum tercatat (gunicorn, nginx, MarkupSafe, PyPika) menjadi
    butir S1.

- **14 Des 2026, keputusan ORCH sesudah gelombang 1** (dicatat agen "ORCH pasca-gelombang 1" di workflow
  `wf_af18f0f5-f41`; rincian, rujukan temuan, dan handoff di `docs/m5/decisions.md` bagian "Keputusan ORCH sesudah
  gelombang 1 (14 Des 2026)"). Isi dokumen di luar entri ini berubah hanya di bagian 9 "Sumber daya host" dan "Mulai
  dari tree bersih", M5-D24, butir bootstrap `res-lock.sh` bagian 3.2, dan baris risiko RAM bagian 10 (K-M5-4), serta
  butir baru "Uji DB dan kunci cache bersama" di bagian 9 (K-M5-9).
  - **K-M5-4**: kriteria memori `scripts/res-lock.sh` diganti. Lama: swap terpakai < 6 GiB. Baru: `MemAvailable`
    ≥ 3 GiB dan laju swap-in ≤ 512 halaman/detik (selisih `pswpin` `/proc/vmstat` dalam sampel 2 detik). Swap terpakai
    hanya dicetak. Alasannya, swap host terisi 7,5 dari 8 GiB oleh halaman dingin layanan lama dengan swap-in ±4
    halaman/detik, sehingga slot OE dan Playwright tertahan sepanjang gelombang 1 tanpa thrash. Ambang tetap tidak bisa
    diubah lewat env.
  - **K-M5-5**: `scripts/check-m4-docs.sh` membaca angka registri dan status `CLAUDE.md` pada commit stempel M4
    `9f123c9` sesudah laporan M4 punya bagian "## 14. Keputusan Gate 2", supaya baris DEV/stub M5 tidak menggagalkan
    tahap `rust` `ci.sh`.
  - **K-M5-6**: R0A-2 (filter LIKE dan `order_by` atas field ber-mask) fail-safe; DEV-45 diperluas; dikerjakan G1-fix.
  - **K-M5-7**: R0A-5 (`docinfo_update` membawa isi Comment ke room dokumen) ditiru; perluasan risiko K-GATE2-8, tanpa
    DEV; S14 meniru.
  - **K-M5-8**: pemilik R0B-1 (`get_events`) S19, R0B-2 (`get_notification_info`) S14, R0B-3 (Manage Dock/Edit Sidebar)
    S24; `savedocs` ke `run_onload_dispatch` S17; `Atom::Tuple` dan paritas timeout `get_open_count` G1-fix; pagar
    oracle hidup untuk `write/`, `desk/`, `auth/`, normalisasi `Retry-After` (M5-D18 h), dan rumus seed penjaga counter
    `e2e/tests/global-setup.ts` (M5-D21) S3 di penutupan gelombang 1.
  - **K-M5-9**: aturan A9 review pembuka (bagian 9 "Uji DB dan kunci cache bersama"): uji DB yang menulis atau
    menghapus kunci cache bersama memakai prefix acak per uji atau berjalan serial, dan tidak mengisi Redis dari
    transaksi yang belum commit.
  - **K-M5-10**: `karat_zxcvbn::zxcvbn` mengembalikan `Result<Strength, ZxcvbnError>`; G1 memperbarui `interfaces.md`.
  - **K-M5-11**: tafsir M5-D5 h (S4): login pertama user v5 boleh menulis jejak yang sama dengan `user_limited` v1.
  - **K-M5-12**: baris `owners.tsv` tambahan di tengah gelombang 1 dikonfirmasi; tabel diregenerasi sesudah G1.
  - **K-M5-13**: usulan teks DEV-29, DEV-46 `get_open_count`, guard S-MISC-01/S-DOC-10/S-DOC-18, dan daftar
    S-HTTP-02/S-DOC-08/12/16 dari handoff S4–S8 diterapkan G1.
  - **K-M5-14**: insiden oracle hidup S7 (14 Des ±08.01–08.12 WIB) dibersihkan pemulihan G1; pencegahannya pagar
    K-M5-8 di S3.

- **14 Des 2026 malam, keputusan ORCH sesudah review G1** (dicatat agen "ORCH pra-gelombang 2" di workflow
  `wf_fdc86ea9-766`; rincian dan rujukan temuan di `docs/m5/decisions.md` bagian "Keputusan ORCH sesudah review G1 (14
  Des 2026 malam)", temuan di [review-g1.md](review-g1.md)). K-M5-15..19 diputuskan di G1 dan hanya dicatat di
  `decisions.md`. Isi dokumen di luar entri ini berubah hanya di tabel U5 baris K1 (K-M5-23), M5-D11 (d) dan syarat
  selesai S16 (K-M5-24).
  - **K-M5-20**: temuan G1 terikat waktu dikerjakan sebagai integrasi kecil ORCH sebelum gelombang 2 (pola K-G2-1 M4):
    G1E-1 (DocType fixture v5 Plain), G1B-2 + G1B-4 (pagar E2E `isLiveOracle`/`requireRestoredRun`, `dbQuery`), G1B-3
    (penjaga detak OE kebal env), G1C-1 (siklus `InlinePending`), G1A-3 + G1D-4 (`interfaces.md`).
  - **K-M5-21**: sisa temuan G1 dibagi G1-fix (keamanan dan paritas: R0A-2/K-M5-6, G1D-1, G1D-2, G1D-3, verifikasi OE
    `find_by_credentials`) dan G1-fix-b (harness, registri, port kecil: `Atom::Tuple`, tabel probe, `country_info`,
    G1A-1, G1A-2, G1B-1, G1C-2, G1C-3, G1D-5, G1E-2, G1E-3, dokumen kecil), paralel dengan gelombang 2; baris
    `owners.tsv` tanpa path milik tahap gelombang 2 (M5-D22 c).
  - **K-M5-22**: S10 meniru uji semantik G1C-1 untuk `RedisJobQueue` dan menangani catatan review-g1 bagian 4.4 S10.
  - **K-M5-23**: S14 menambah `remove_attach` ke baris DEV-46; S3b menangani `ROUNDTRIP_SCHEMA_BASE` (G1B-5); ORCH
    menambah `remove_attach` ke tabel U5 K1.
  - **K-M5-24**: kewajiban M5-D11 (d) (pemanggil pertama `clear_doctype_cache` di jalur tulis, C14) pindah ke S16.
  - **K-M5-25**: `remove_attach` masuk draf GHSA DEV-46 (luar repo); enumerasi timing login kandidat hardening M7.
  - **K-M5-26**: notice filelock dikoreksi (versi 4.2.12, MIT) di bagian yang ada.
  - **K-M5-27**: tabel Unicode `karat-zxcvbn` dibangkitkan terpisah dari CPython oracle; konsolidasi dengan S13 dinilai
    di G2.
  - **K-M5-28**: penjaga seed mencakup seed v5 di luar `tabKT*`; `seed-docs.txt` dibangkitkan ulang dari DB pristine v5.
  - **K-M5-29**: tafsir K-M5-11 mencakup `tabUser.last_known_versions` dari `/desk` pertama user v5.

- **15 Des 2026 malam, keputusan ORCH sesudah review G2** (dicatat agen "ORCH pra-gelombang 3" di workflow
  `wf_a27a395f-ba5`; rincian dan rujukan temuan di `docs/m5/decisions.md` bagian "Keputusan ORCH sesudah review G2 (15
  Des 2026 malam)", temuan di [review-g2.md](review-g2.md)). Isi dokumen di luar entri ini berubah hanya di bagian 3.1
  butir gelombang 3 (K-M5-30), rincian S20 butir "Spec" dan bagian 5.2–5.3 nama spec S20 (K-M5-35), dan bagian 6 baris
  DEV-55..57.
  - **K-M5-30**: semua temuan review G2 (13 ditambah G2A-4) jalur M5, diperbaiki tiga agen paralel dengan gelombang 3
    tanpa integrasi kode ORCH lebih dulu: G2-fix (keamanan dan paritas), G2-fix-b (schema dan antrean), G2-fix-c (CI
    dan harness, jalur bersyarat M5-D4); baris `owners.tsv` tanpa path milik S16..S21 (M5-D22 c); maksimal 6 agen
    serentak di workflow.
  - **K-M5-31**: G2D-1 (major): L1 meta dimuat lewat koneksi lepas autocommit dengan epoch ganda, tanpa `tx.rs`
    (S21); cadangan stamp epoch tingkat request lalu M5-D11 (e); DEV-55; uji revoke serentak di
    `perm_two_appstate.rs`; race cache user/role diperiksa S17.
  - **K-M5-32**: G2E-1 (major) dan G2E-2 bug Karat, tiru upstream (Check Single di-cast; `parent_label` `^`
    startswith).
  - **K-M5-33**: mask memperhalus K-M5-6: GROUP BY, DISTINCT, filter, agregat tetap `PermissionError`; ORDER BY atas
    field ber-mask diganti diam-diam ke urutan bawaan upstream; DEV-45 diperluas.
  - **K-M5-34**: G2B-1 tiru 1067; G2A-1 dan G2A-2 diperbaiki (after-commit sebelum ack, AfterRollback di jalur ulang);
    G2A-3 tiru Error Log deferred; G2A-4 diterima (minor); G2C-1 opsi (a) DEV-46; `todo.rs:add` tetap tiru; login
    U+001C-U+001F tiru `str.strip()`.
  - **K-M5-35**: permintaan lintas tahap ke S16..S21; spec S20 bernama `desk-jobs-scheduler.spec.ts`.
  - **K-M5-36**: G2D-1 sisi upstream dan perluasan DEV-45 masuk draf GHSA ORCH di luar repo.
  - **K-M5-37**: konsolidasi tabel Unicode ke M7; kalimat bahasa subjek Notification Log di S-MISC-05 oleh S24; OE
    verifikator gerbang kelas `v` sesudah G2-fix-c.
  - **K-M5-38**: CI M5-D4 opsi A draft ADR 0009 dijalankan (O2b, `scheduled_job_type_stop`); G3 mengukur ulang; O5
    bila proyeksi G3 masih > 45 menit; O6 atau anggaran hanya keputusan user.

Acceptance M5 yang dikejar (`SPEC.md:556-562`; definisi mesin di M5-D2, peta uji di bagian 5.3):

1. **Customize Form** (`SPEC.md:558`): Admin menambah Custom Field lewat Customize Form; field muncul di form dan
   nilainya tersimpan, termasuk di proses Karat kedua tanpa restart.
2. **User dan role** (`SPEC.md:559`): Admin membuat user dan role lewat Desk, dan permission-nya langsung berlaku
   (tafsir mesin U8 d).
3. **Dua scheduler** (`SPEC.md:560`): dengan dua proses scheduler aktif, job terjadwal jalan tepat sekali per jadwal
   (tafsir mesin U8 b).
4. **Timeline** (`SPEC.md:561`): comment dan assignment muncul di timeline; tag di sidebar form dan list view (E-22,
   U8 a).
5. **Backup silang** (`SPEC.md:562`): backup buatan oracle bisa di-restore ke Karat, dan backup buatan Karat bisa
   di-restore ke Frappe asli dari image oracle (tafsir U8 c).
6. **DoD CLAUDE.md** (cek mesin di M5-D23):
   - `KARAT_MILESTONE=M5 scripts/ci.sh full` lulus tiga kali berturut-turut untuk HEAD kode akhir, masing-masing ≤ 45
     menit (K-GATE2-12). Commit stempel sesudahnya hanya menyentuh `docs/`, `CHANGELOG.md`, dan `CLAUDE.md`, lalu
     `scripts/ci.sh rust` dijalankan untuk HEAD akhir;
   - `docs/stubs.md` tanpa baris ber-"Dihapus di" ≤ M5 (aturan 1–9 dan 7b); `docs/deviations.md` dan
     `docs/upstream-map.md` mutakhir;
   - `CHANGELOG.md` bagian M5; tanpa `TODO` tanpa nomor issue (`crates/karat-cli/tests/todo_registry.rs`);
   - laporan `docs/m5/report.md` (yang selesai, yang berbeda dari SPEC, pertanyaan; bagian 11), diperiksa
     `scripts/check-m5-docs.sh --final`.
- **16 Des 2026, keputusan user atas pertanyaan G2** (dicatat orchestrator; rincian di `docs/m5/decisions.md` K-M5-39..42).
  Isi dokumen di luar entri ini berubah hanya di kolom status U3 dan U4 bagian 1.
  - **K-M5-39**: U3 tetap di M5 (S23, gelombang 4).
  - **K-M5-40**: CI M5-D4 opsi A ADR 0009; bila proyeksi G3 masih > 45 menit, user ditanya lagi.
  - **K-M5-41**: data `crates/karat-zxcvbn/data/` berlisensi terpisah dengan atribusi, kode tetap MIT (K-M5-18 final).
  - **K-M5-42**: U4 a (S-DOC-21) dan U4 b (jangkar M6) disetujui.
- **19 Des 2026, keputusan ORCH sesudah Gerbang 3 dan review G3** (dicatat agen "ORCH pasca-G3" di workflow
  `wf_d6bd5f78-f07`; rincian dan rujukan temuan di `docs/m5/decisions.md` bagian "Keputusan ORCH sesudah Gerbang 3 dan
  review G3 (19 Des 2026)", temuan di [review-g3.md](review-g3.md)). Isi dokumen di luar entri ini berubah hanya di
  bagian 3.1 butir gelombang 4 (K-M5-47) dan bagian 6 baris DEV-45 dan DEV-51 (K-M5-49, K-M5-53).
  - **K-M5-47**: keempat major review G3 tidak menahan gelombang 4 tetapi wajib mendarat sebelum G4; G3-fix dipecah
    tiga lajur G3-fix-u (akun dan Desk), G3-fix-j (CLI, scheduler, core), G3-fix-h (harness dan CI); gelombang 4 =
    S22..S25 ditambah ketiga lajur, paling banyak 2 agen serentak, urutan antrean G3-fix-u, G3-fix-j, S23, G3-fix-h,
    S22 (sesudah G3-fix-j), S25, S24 (terakhir).
  - **K-M5-48**: G3C-2 jalur M5; subset markdown2 dilebarkan dengan korpus emas sehingga teks polos tidak pernah memicu
    D-4 S-DESK-09; detektor di jalur tulis ditolak.
  - **K-M5-49**: `get_next` atas `sort_field` ber-mask atau permlevel tak terbaca diganti diam-diam ke `creation`
    (perluasan DEV-45, bukan DEV baru).
  - **K-M5-50**: cache `users_for_mentions`/`user_groups` ditiru, tanpa DEV.
  - **K-M5-51**: G3A-2 opsi (a), langkah `write/customize/validation_errors` dipecah; tanpa aturan dbdiff baru, tanpa DEV.
  - **K-M5-52**: D-4 S-AUTH-13 di awal `reset_password` (tanpa enumerasi) dan D-4 Security Alert sebelum commit tengah
    apa pun; aturan umum "D-4 di jalur bercommit tengah diperiksa sebelum commit pertama" (ADR 0003 oleh S24, butir
    review G4, perintah admin S22); tanpa fixture v6.
  - **K-M5-53**: pagar slot scheduler diserahkan ke G3-fix-j dengan semantik upstream; G3E-1..3 di G3-fix-j; pengerasan
    sinyal dan direktori 0700 tanpa DEV kecuali terlihat.
  - **K-M5-54**: pemilik K-M5-45 (a)-(c) G3-fix-u, (d) G3-fix-h, (e) G3-fix-j (hunk `sha2`); `fancy-regex` karat-desk
    ke S23.
  - **K-M5-55**: ronde pemanasan P1 (`0862187`) diterima sebagai penegasan keadaan tunak.
  - **K-M5-56**: butir unchecked dan catatan review G3 bagian 4.4-4.5 dirute ke G4, S25, M6/M7, atau laporan.
  - **K-M5-57**: GHSA sisi upstream G3C-1 sebagai perluasan draf DEV-45 di luar repo.
  - **K-M5-58**: O5 dikerjakan G3-fix-h; opsi B/C tetap menunggu user; U3 dibawa lagi hanya bila S23 > 1,5x perkiraan.
  - **K-M5-59**: `scripts/heavy.sh` wajib untuk perintah berat (scope systemd dan kunci giliran bersama).
  - **K-M5-60** (keputusan user 19 Des): anggaran CI gerbang M5 (M5-D4) 55 menit, opsi C ADR 0009; O6 tidak diambil.
  - **K-M5-61**: S22 dan S24 selesai; sisa integrasi (patch `admin_db`, teks 10 baris registri M5, uji
    `perm_two_appstate`, Notice) ke G4; `ee76b51` diterima.
  - **K-M5-62**: S23 > 2x perkiraan (< 3x), dilaporkan ke user sebagai informasi; port tidak dibatalkan.
  - **K-M5-63**: tautan/gambar markdown S-DESK-09, dua sisa D-4 K-M5-52, `cint` panjang (S-DOC-20) ke G4-fix gelombang 5.
  - **K-M5-64**: tanpa fixture v6; persiapan per sisi di difftest menjadi celah harness M6.
  - **K-M5-65**: DEV-57 untuk `set-config -p`; `started_ids` M6; refaktor penjaga A9 M7.
  - **K-M5-66**: G4 partial (gladi M5 gagal oleh G4-A/G4-B, waktu 44,9 menit); review G4 jalan; G4-A isolasi dbdiff
    skenario ber-DEV dan G4-B `clear_cache` oracle plus penjaga tengah malam di G4-fix; gladi ulang G4 sebelum S26b.
- **20 Des 2026, keputusan ORCH sesudah review G4** (dicatat agen "ORCH pasca-G4" di workflow `wf_abcae2f0-6ad`;
  rincian dan rujukan temuan di `docs/m5/decisions.md` bagian "Keputusan ORCH sesudah review G4 (20 Des 2026)", temuan di
  [review-g4.md](review-g4.md): 23 temuan, 0 blocker, 8 major). Isi dokumen di luar entri ini berubah hanya di bagian 1
  rincian U5 baris K12 (K-M5-71), bagian 3.1 butir gelombang 5 (K-M5-79), dan bagian 6 (DEV-58 baru, DEV-57 diperluas,
  catatan DEV-45 G4B-3, teks DEV-49).
  - **K-M5-67**: semua major dan minor review G4 menjadi prasyarat gladi ulang G4; perubahan kode sesudah gladi ulang
    memaksa gladi diulang (merevisi K-M5-66 butir 6).
  - **K-M5-68**: S-WWW-13 dipilah ulang ke M5 (G4A-1 = G4D-1, G4D-2): pemeriksaan saat simpan dengan batas yang sama,
    subset `(?i)`/grup dalam pengulangan kosong/batas ukuran diperluas, cache per versi, baris hasil migrasi tetap D-4
    dengan peringatan log dan teks jujur, skenario `write/` baru.
  - **K-M5-69**: G4B-3 kanonikalisasi `sort_field` `get_next` (identifier MariaDB), G4B-1 prapemeriksaan tanpa
    enumerasi mencakup guard User `db_set` dan guard Error Log insert, G4B-2 (a) D-4 S-DOC-08 sebelum commit
    `clear_sessions`.
  - **K-M5-70**: aturan K-M5-52 mencakup pagar lifecycle S-DOC-08 berbasis konfigurasi; teks ADR 0003 oleh S26a.
  - **K-M5-71**: U5 K12 fail-safe `add_comment` lewat `run_doc_method` (DEV-58).
  - **K-M5-72**: cabang `disable_signup` `sign_up` di-port; cabang aktif D-4 S-HTTP-02 berjangkar M6 `SPEC.md:412`.
  - **K-M5-73**: isolasi G4-A hanya opt-in eksplisit sesudah dbdiff skema skenario membandingkan definisi dan posisi
    kolom (merevisi K-M5-66 butir 2).
  - **K-M5-74**: pemicu G4-B `clear_global_cache()`/`clear_doctype_cache()` + verifikasi worker, sebelum self-check dan
    oracle vs Karat; penjaga tengah malam tolak-mulai tanpa waktu tunggu (merevisi K-M5-66 butir 3).
  - **K-M5-75**: G4B-2 (b) sesi yatim login User Type non-standar ke G4-fix-u bila <= ±1 jam, selebihnya M6.
  - **K-M5-76**: penanda job backup di `karat:jobs:*` (merevisi K-M5-65 b), `set-config -p` fail-closed dan DEV-57
    diperluas (merevisi K-M5-65 a), prompt sandi per site dan fallback stdin.
  - **K-M5-77**: pemanasan P1 sisi Karat, putusan memori M5d, aturan 7b `SPEC.md:381`, `stage_e2e-karat` tanpa JSON,
    `ci.md` 55 menit, `login_lockout` langkah 20.
  - **K-M5-78**: S26a: hitungan pengecualian aktif, `--final` dengan `git diff` sungguhan, `check_history` per target,
    teks ADR 0003, catatan 4.5 dan butir unchecked 4.4 ke laporan.
  - **K-M5-79**: lajur G4-fix-h, G4-fix-u, G4-fix-j dan antrean gelombang 5; owners dengan pengecualian `!`.
  - **K-M5-80**: GHSA: draf 10 dikoreksi, draf 11 untuk `Document.add_comment` (di luar repo).
  - **K-M5-81**: jejak `tabUser` reviewer B dipulihkan pemulihan pembuka gladi ulang G4.
- **20 Des 2026, keputusan ORCH sesudah gladi ulang G4** (dicatat agen "ORCH pasca-gladi" di workflow
  `wf_16c9fdbc-076`; rincian di `docs/m5/decisions.md` bagian "Keputusan ORCH sesudah gladi ulang G4 (20 Des 2026)",
  hasil gladi di `docs/m5/handoff-wave4.md` bagian 13). Isi dokumen di luar entri ini berubah hanya di bagian 3.1 butir
  gelombang 5 (kalimat gelombang 5b).
  - **K-M5-82**: gladi ulang G4 partial; gladi ulang ke-2 (paling banyak tiga run) sesudah gelombang 5b, S26b sesudah
    gladi ulang ke-2 lulus; G4-C opsi (a) `settle` Contact di `write/user/self_settings` langkah 6 (merevisi K-M5-66
    butir 4) dan ras upstream `create_contact` sebagai calon laporan bug; batas waktu tahap latar `ci.sh` dan
    `DIFFTEST_ORACLE_CACHE_CLEAR=0` tidak sah (G4-fix-h); hunk `cint` `validate.rs`/`settings.rs` (G4-fix-j); hunk
    `bridge.rs` `3bf847b` disahkan; Document Naming Rule tetap M6; tafsir K-M5-68 dan K-M5-71 dikonfirmasi; deps dan
    notice fancy-regex/pyre; `youthful_noyce` dan bench S26b; pembersihan orchestrator.
  - **K-M5-83**: verifikasi adversarial dua lensa (P akun/Desk/keamanan, W website/core/CLI/harness) dengan skeptis,
    aturan rute tetap (blocker/major wajib, minor kecuali > 2 jam dan bukan keamanan, REFUTED dibuang), lajur menurut
    area; temuan di `review-g4.md` bagian 6 dan K-M5-84 dan seterusnya.
- **20 Des 2026, rute verifikasi gelombang 5** (dicatat agen "ORCH catat verifikasi" di workflow `wf_16c9fdbc-076`;
  temuan di [review-g4.md](review-g4.md) bagian 6, rute di `docs/m5/decisions.md` bagian "Rute verifikasi gelombang 5
  (20 Des 2026)"). Isi dokumen di luar entri ini tidak berubah.
  - Verifikasi K-M5-83: 32 butir dan 9 temuan CONFIRMED (0 blocker, 3 major keamanan, 6 minor); tidak ada yang ke M6/M7.
  - **K-M5-84**: VP-1, VP-2, VP-SK-1 ke G4-fix-u. Prapemeriksaan tulisan sampingan simpan User (Version, DocShare,
    Notification Settings) sebelum titik commit pertama (`logout_user`, `_update_password`, `clear_sessions` karena
    `user_type` berubah, dan `reset_user_data`). Teks ADR 0003 "Perluasan K-M5-70" dan S-DOC-08 dikoreksi.
  - **K-M5-85**: VW-1 (regresi), VW-2, VW-3 ke G4-fix-j (regex redirect, WARN batas backtrack); K-M5-82 (g)
    diperhalus.
  - **K-M5-86**: VW-4 jalur baca Single Int D-4 S-DOC-20 (G4-fix-j).
  - **K-M5-87**: VW-5 `set-config -p` dict berkunci non-str dan DEV-57 (G4-fix-j).
  - **K-M5-88**: VW-6 keabsahan siklus M5d (G4-fix-h).
  - **K-M5-89**: ketiga lajur aktif sebelum gladi ulang ke-2, catatan S26b, larangan `FLUSHALL` berlaku juga untuk
    Redis OE, dan sisa pembersihan manual.

## 0. Ringkasan

- **27 tahap dalam 5 gelombang** (S1–S26 ditambah S3b), ditambah bootstrap ORCH dan review pembuka pra-gelombang, empat
  gerbang integrasi (G1–G4), dan tag perbaikan G5 di penutupan.
  - Pra-gelombang: bootstrap `-s ORCH` (dokumen, `docs/m5/owners.tsv`, bawaan `commit-own.sh`, alat laporan, semafor
    sumber daya host, pembersihan sisa riset G11, daftar periksa review pembuka) paralel dengan dua reviewer review
    pembuka (baca saja).
  - Gelombang 1, fondasi: S1 kontrak, kerangka lintas tahap, DEV-46, O2, dan verifikasi review pembuka (≤ 1,5 jam); S2
    harness DDL, pemulihan cepat, dan OE (commit pertama: pagar oracle hidup); S3 harness runner, target OE, CI, dan
    helper E2E; S4 fixture v5; S5 kontrak antrean dan kerangka CLI; S6 zxcvbn dan kebijakan password; S7 infrastruktur
    dokumen dan cache; S8 auth II (mulai di slot S1 sesudah S1 selesai).
  - G1: jendela eksklusif fixture v5, verifikasi O1 di DB oracle, pengukuran waktu CI, review lima lensa.
  - Gelombang 2, inti: S9 Error Log, global search, dan Settings; S10 antrean Redis dan worker; S11 cron dan Scheduled
    Job Type; S12 schema sync dan DDL; S13 validasi DocType; S14 timeline I (DocShare, ToDo, notifikasi, follow); S15
    users I (metode baca, Permission Manager); S3b optimasi CI O4 (konkurensi sisi A/B).
  - Gelombang 3, fitur acceptance: S16 Customize Form (acceptance 1); S17 controller User; S18 User Permission, akun,
    dan My Settings (acceptance 2); S19 timeline II (acceptance 4); S20 scheduler dan job terjadwal (acceptance 3); S21
    backup, restore, dan mode baca-saja.
  - Gelombang 4: S22 perintah admin, `/backups`, dan uji acceptance 5; S23 `dateutil`/`sqlparse`/regex (U3); S24
    integrasi acceptance dan registri; S25 persiapan bench.
  - G4: gladi resik `KARAT_MILESTONE=M5 scripts/ci.sh full`. Gelombang 5: S26 penutupan (S26a paralel dengan G4-fix,
    lalu S26b dengan perbaikan bertag G5).
- **Jalur kritis** (acceptance 2, rantai terpanjang; gaps bagian 5): S1 kontrak + S5 `ctx.enqueue` + S7 (onload lewat
  registri, child virtual, Permission Log umum, invalidasi cache) + S6 zxcvbn + S8 `ignore_save_passwords` → G1
  (fixture v5) → S9 global search dan `log_error` ‖ S10 antrean ‖ S14 `add_docshare` ‖ S15 Permission Manager → G2 →
  S17 controller User → S18 akun dan spec `desk-user-role` → G3 → S24 → G4 → S26.
  - Cabang lain: S12 dan S13 → S16 (acceptance 1); S5 → S10 dan S11 → S20 (acceptance 3); S5 → S21 → S22 (acceptance
    5); S14 → S19 (acceptance 4).
  - Semua alur Desk admin bergantung pada global search sisi request (User, Contact, ToDo ber-field global search; gaps
    G1) dan `get_open_count` (form User; gaps G2); keduanya dipindah ke gelombang 1–2.
- **Perkiraan ukuran** (bagian 8): produksi mentah ±31–43 ribu baris. Tumpang tindih antar-catatan sudah dikurangi;
  revisi 1 menambah S3b, pagar dan mode OE, serta memindah sebagian pekerjaan dari S19 ke S7.
  - Terkoreksi faktor ±1,3: **±40–56 ribu**.
  - Nilai tengah terkalibrasi realisasi M4 (batas bawah mentah × 1,76, batas atas × 1,37): ±55–59 ribu.
  - Uji ±19–25 ribu; ±125–140 skenario baru; 10 spec Playwright; tiga uji multi-proses (acceptance 3, acceptance 5,
    `karat dev`).
- **Perkiraan waktu**: laju M4 ±5,8 ribu baris produksi per H (sudah termasuk gerbang dan review) memberi ±6,9–9,6 H.
  - Ditambah ±0,5–0,8 H: jendela fixture v5, jendela G3/G4 3–5 jam, verifikasi DDL, OE, uji acceptance 3 dan 5, dan CI
    45 menit.
  - Total **±7,4–10,4 H**, dengan nilai tengah terkalibrasi M4 **±10,4 H**: ±42–59 jam aktif, ±3–5,5 hari kalender
    termasuk jeda batas pemakaian 5 jam.
  - Biaya setara API ±$1.950–2.750 ($46 per jam aktif, M4).
  - Terhadap proyeksi laporan M4 (5,1–10,1 H): ujung atas dan nilai tengah terkalibrasi sedikit di atas rentang.
  - Terhadap revisi Gate 1 (3–4 H): 1,85–3,5×; nilai tengah terkalibrasi melewati 3× batas bawah (9 H).
  - Ambang CLAUDE.md berlaku per FR (bagian 8). Di tingkat milestone, angka ini sinyal yang dilaporkan bersama
    realisasi; ORCH membawa U3 ke user di G2 bila proyeksi > 9 H (bagian 1).
- **Keputusan yang menentukan bentuk rencana**:
  - U1 fixture v5 (satu jendela di G1): tanpa itu jalur baca meta gabungan, cabang non-Administrator, timeline seed,
    Submission Queue, dan uji izin langsung-berlaku hanya teruji lewat OE atau skenario `reset`.
  - U3 `dateutil`/`sqlparse`/regex di-port sesuai jadwal Gate 2: menambah S23 (±1,7–2,8 ribu baris).
  - U7 FR-CLI-1 (`karat worker`, `karat schedule`) ditarik ke M5 untuk acceptance 3.
  - U8 tafsir acceptance: E-22 (tag), acceptance 3 per slot, acceptance 5 lewat container image oracle, "langsung
    berlaku" ≤ 2 detik.
  - M5-D9: semua `frappe.enqueue` lewat antrean Redis nyata (C2); DEV-29 menyempit ke callback after-commit; skenario
    M3/M4 yang menyentuh job dijalankan ulang dengan worker Karat.
  - M5-D4: optimasi CI wajib sejak gelombang 1 (O1, O2, O3, O7, kerangka O8; W5 bersama worker S10). O4 wajib di
    gelombang 2 (S3b), karena proyeksi set wajib ±45,0 menit sudah di tepi anggaran.
  - M5-D5: alur tulis admin (DDL, User/Role, scheduler, backup) hanya di jendela gerbang, skenario `reset` di CI, atau
    oracle efemeral (OE); oracle hidup tidak boleh bergeser. Harness menolak memulihkan, me-reset, atau mem-flush oracle
    hidup di luar jendela (M5-D18 h), dan penanda `.dirty` menahan oracle yang belum dipulihkan (M5-D5 k).
  - M5-D18: satu pemilik harness per area per gelombang (C9, C10, C11).

## 1. Keputusan yang ditunggu dari user

Butir di bawah mengubah oracle (fixture v5), menyentuh Q1–Q5, menambah dependency berat atau biner eksternal, menjadwal
ulang baris registri sesudah Gate 2 (K-GATE2-6: pengecualian baru butuh keputusan user), mengubah tafsir SPEC, atau
menyentuh keamanan. Agen tidak memutuskannya sendiri. Pola M2–M4: orchestrator memakai kolom "Usulan" sebagai default
atas delegasi dan mencatatnya sebagai keputusan kerja; user dapat mengubahnya kapan saja, dan perubahan dicatat di
`docs/m5/decisions.md` beserta tahap yang terdampak. Butir yang memerlukan putusan final user sebelum penutupan
(U3, U4, U8 a–d, U9) berlabel "usulan, menunggu user" di registri dan laporan sampai dijawab.

Keputusan lama yang masih terbuka dan tidak diulang: E-1..E-13 (menunggu user sejak M1–M3), pengiriman draf GHSA
DEV-25/42/45/46 oleh user (K-GATE2-11), dan tindakan manual K-G4-6. Tidak ada butir yang mengubah D1–D14. Q1, Q3, dan
Q5 tetap default SPEC; Q2 di U2; Q4 (repo privat) ikut terbuka lewat U9.

| # | Pertanyaan | Usulan | Bila ditolak | Status putusan (14 Des 2026) |
| --- | --- | --- | --- | --- |
| U1 | **Fixture v5** (gabungan permintaan enam riset, acceptance.md 5.3.1; modul `Karat Fixtures V5`, seed `kt5-*`): F1 `KT Customize` + child `KT Customize Row` (DocType khusus acceptance 1, data bernilai ganda dan teks > 140 karakter); F2 `KT Customized` dengan kustomisasi bawaan (Custom Field Data `in_list_view`, Int `search_index`, Select, Custom Field di child; Property Setter label, `hidden`, `reqd`, `options`, `default`, `field_order`, properti DocType); F3 `user_sysmgr@example.com` (System Manager + KT User, API key); F4 Role `KT Manager` dan `KT Custom Role` (`is_custom`); F5 `KT Perm Target` (permlevel 0/1, Link KT Simple); F6 `user_lockout@example.com`; F7 KT Types `kt5-badtoken` (token Fernet dari key lain); F8 `kt5-timeline-1`/`-2` (Comment HTML/markdown/published milik `user_limited`, Like, ToDo Open/Closed/Cancelled, DocShare everyone, Version, Communication + lampiran bukan PDF); F9 `user_follow@example.com` dan satu user ber-Notification Settings `enabled` 0; F10 DocType ber-field `assigned_to` dan DocType tanpa `track_changes`; F11 Role Profile `KT Profile`, Session Default `KT Simple`, User Group ber-anggota; F12 `KT Queued Submit` (`queue_in_background`). Uji kering di image kandidat lebih dulu, lalu satu jendela eksklusif 45–60 menit di G1 | Setuju. DocType, seed, counter, User Permission, dan DNR v1–v4 tidak diubah; semua DocType v5 bernama hash; tanpa `scheduler_events` di `hooks.py` (migrate oracle akan menyisipkan SJT tanpa padanan Rust); tanpa Email Account (jalur `OutgoingEmailError` adalah keadaan yang diuji); System Settings tetap; tanpa Tag baru (`kt4-tag-a/b` cukup); setiap user baru diberi Notification Settings kecuali yang sengaja tanpa, dan G1 memverifikasi login pertama user v5 tidak menulis selain sesi dan Activity Log | Jalur baca meta gabungan dan timeline seed hanya teruji di skenario `reset` atau OE; acceptance 1 memakai KT Simple (DDL mengganggu skenario lain, semuanya `reset`); cabang non-Administrator Permission Manager, follow, penguncian, `InvalidToken`, dan Submission Queue tanpa skenario oracle (uji unit/DB saja; S-DOC-18 butuh keputusan jadwal ulang); bench T11/T12 ditunda ke M6 | Usulan diterima ORCH atas delegasi user (K-M5-1, pola M2–M4) |
| U2 | **Q2 (pilot)**: `SPEC.md:705` menyarankan Q2 dijawab sebelum M5 (gaps G12) | Default SPEC: tidak ada pilot; semua uji memakai DocType fixture generik KT | Bila user menyebut pilot: prioritas M5 ditinjau lewat draft ADR (fitur yang dipakai pilot didahulukan), kebutuhan fixture tambahan ditimbang sebelum G1 | Default SPEC (K-M5-1): tanpa pilot; semua uji memakai DocType fixture generik KT |
| U3 | **Empat pengecualian biaya bernama ber-"Dihapus di" M5** yang disetujui Gate 2 tetapi tanpa pemilik riset (gaps G3): keluarga `dateutil` (S-META-09, S-QUERY-05, S-DOC-15), `sqlparse.format` (bagian S-META-09), dan regex Python redirect (S-WWW-09). Dua skenario `milestone: M5` sudah menunggu (`read/filter_shape/between_non_ascii`, `write/naming/review_dnr_sanitize_column_upper`) | Port di M5 sesuai jadwal Gate 2 (S23, gelombang 4): subset `dateutil.parser.parse` yang dicapai jalur Frappe, subset `sqlparse.format` untuk `sanitize_column`, dan `fancy-regex` dengan peniruan `re.match` dan `$` Python (U6). Korpus emas dibangkitkan di container oracle. ORCH membawa opsi jadwal ulang ke user di G2 bila proyeksi milestone > 9 H (bagian 8), dan kapan pun S23 melewati 1,5× perkiraan internalnya; sambil menunggu, sisa masukan dijawab detektor D-4 fail-closed | User menjadwal ulang keempat baris ke M7 (`SPEC.md:577`) beserta kedua skenario (label `milestone: M7`). `docs/stubs.md` melarang menjadwal ulang hanya demi gerbang, jadi tanpa keputusan user gerbang registri M5 gagal di empat baris. Hemat ±1,7–2,8 ribu baris dan dependency `fancy-regex` | Usulan diterima ORCH atas delegasi user (K-M5-1): port tetap di M5 (S23); ORCH membawa opsi jadwal ulang ke user di G2 bila proyeksi milestone > 9 H. **Diputuskan user 16 Des 2026 (K-M5-39): tetap di M5 (S23, gelombang 4).** |
| U4 | **Registri sesudah Gate 2** (K-GATE2-6, gaps G5): (a) **hapus User** (`User.on_trash` menyeret ToDo, Event, OAuth, Token Cache, Workflow Action, List Filter, Custom Sidebar, Dock, Note, User Invitation, dan cek antrean RQ `long`; `SPEC.md:411` mendaftar User di M5, jadi D-4 butuh jangkar baru); (b) **Attachment Queue** (S-DOC-17, S-PERM-01) dan **widget Custom Workspace** (S-DESK-05 b) ber-token M5 padahal tidak ada di tabel controller M5 SPEC | (a) Pengecualian biaya bernama baru S-DOC-21 (D-4 fail-closed, "Dihapus di" M6, label "hapus User menyeret DocType M6/M7"), dicatat di ADR 0003 dengan label "usulan M5, menunggu user"; rename User tetap S-HTTP-21 (a) M7 `SPEC.md:82`. (b) Jangkar ulang ke M6 `SPEC.md:412` dengan alasan tertulis di baris registri dan laporan. `impersonate` di-port di S17 (biaya kecil), jadi tidak perlu pengecualian | (a) Port hapus User di S17 (+±0,6–0,9 ribu baris; cascade ke DocType M6/M7 menjadi D-4 di dalamnya). (b) Port Attachment Queue (±300–500 baris, S9) dan widget Custom Workspace (±200–400 baris, S7) | Usulan diterima ORCH atas delegasi user (K-M5-1). **Diputuskan user 16 Des 2026 (K-M5-42): (a) dan (b) disetujui; S-DOC-21 berlabel "disetujui user".** |
| U5 | **Keamanan: tiru atau fail-safe** (gaps G9; preseden DEV-25/42/45/46). Rincian per butir di tabel di bawah | Fail-safe untuk perilaku yang membuka akses atau menulis tanpa izin (K1–K4: DEV-46 diperluas, DEV-48, DEV-49, DEV-50); tiru untuk kebocoran metadata/konfigurasi dan perilaku fungsional (K5–K11), dicatat sebagai temuan; semua kandidat masuk draf GHSA ORCH di luar repo | Butir yang ditolak ditiru (atau sebaliknya); penanda `deviation:` di skenario terkait dihapus atau ditambah; kandidat GHSA tetap dicatat | Usulan diterima ORCH atas delegasi user (K-M5-1): fail-safe K1–K4 (DEV-46 diperluas, DEV-48, DEV-49, DEV-50), tiru K5–K11; K11 `get_open_count` kandidat GHSA |
| U6 | **Dependency berat dan biner eksternal** | Setuju: (a) biner `mariadb-dump`/`mysqldump`, `mariadb`/`mysql`, `tar`, dan `gpg` sebagai prasyarat runtime `karat backup`/`restore` (D-CLI-1: format identik dengan bench, terbukti dua arah [H]/[C]); bagian baru "Biner eksternal" di `docs/deps.md`, diperiksa `karat doctor` di M6. (b) Crate `rpassword` (prompt tanpa echo) dan `fancy-regex` (hanya bila U3 diterima). (c) Tanpa crate `zxcvbn`, `cron`/`croner`, markdown, atau tabel Unicode: port sendiri dengan data terbangkit dari container oracle (daftar frekuensi zxcvbn ±800 KB JSON, `pytz.common_timezones`, predikat Unicode CPython, korpus croniter/markdown2/`get_definition`/`dateutil`, manifest `dir()` kelas controller), sha256 tercatat, notice per ADR 0006 (zxcvbn-python dan Dropbox, croniter, markdown2, pytz, python-dateutil, sqlparse); `redis` tetap tanpa fitur `script` (Lua lewat `EVAL`/`EVALSHA` mentah) | (a) Dump dan impor SQL ditulis sendiri (+±2–4 ribu baris, risiko escape biner/JSON/float dan sequence) atau acceptance 5 tidak tercapai di M5. (b) Tanpa `rpassword`, `set-admin-password` tanpa argumen di TTY ditolak dengan pesan (DEV kecil); tanpa `fancy-regex`, S-WWW-09 kembali ke U3. (c) Crate pihak ketiga hanya bila lolos property test terhadap oracle (crate `zxcvbn` crates.io ditolak riset auth: tahun acuan, backreference, tipe keluaran) | Usulan diterima ORCH atas delegasi user (K-M5-1) |
| U7 | **FR-CLI-1 `karat worker` dan `karat schedule` ditarik ke M5** (SPEC menaruhnya di M6: judul bagian `SPEC.md:381`, butir `:388`; jobs P1, acceptance Q-6) | Ya: acceptance 3 butuh dua proses scheduler, harness butuh worker terpisah seperti topologi oracle (`bench worker`), dan `karat dev` (FR-CLI-5) merangkai komponen yang sama. Dicatat di "Beda dari SPEC" laporan | Acceptance 3 diuji dengan dua proses `karat dev` (web + worker + scheduler per proses, port berbeda); harness difftest/E2E memakai `karat dev` tanpa scheduler sebagai worker; FR-CLI-1 tetap M6 | Usulan diterima ORCH atas delegasi user (K-M5-1) |
| U8 | **Errata dan tafsir acceptance** (gaps C7, C13, C15; acceptance Q-4, Q-5, Q-7): (a) **E-22**: acceptance 4 menjadi "Comment dan assignment muncul di timeline form; tag muncul di sidebar form (bagian Tags) dan list view" (upstream tidak pernah menaruh tag di timeline: `add_tag` tanpa Comment/Version [O]); (b) acceptance 3 "tepat sekali per jadwal" = untuk setiap (Scheduled Job Type, slot) paling banyak satu enqueue dan paling banyak satu Scheduled Job Log; di jendela stabil (ada pemimpin sah) setiap slot grid dieksekusi tepat sekali, kecuali slot yang digabung seperti upstream karena job slot sebelumnya masih antre atau berjalan (dedup `scheduled_job\|\|<name>`, `scheduled_job_type.py:71-88`; tercatat di log scheduler); di jendela pengalihan pemimpin paling banyak satu enqueue gabungan (`last_execution` diisi saat Start, `scheduled_job_type.py:126-144`, `:176-187`); definisi mesin di M5-D2 (3); pengulangan at-least-once (DEV-47) diuji terpisah sebagai FR-JOB-2; (c) acceptance 5 "restore ke oracle" = `bench restore` di container sekali pakai dari image oracle terpatok (Frappe dan app identik), bukan oracle hidup; kesamaan `encryption_key` sumber dan target adalah prasyarat lingkungan (bench tidak membaca `site_config_backup.json` [S V8], Karat meniru); (d) acceptance 2 "langsung berlaku" = grant dan revoke terlihat di proses Karat lain ≤ 2 detik tanpa login ulang atau restart, dan sudah benar di request pertama untuk cache Redis (role, User Permission) | E-22 ditulis S26 ke `docs/spec-errata.md`; (b)–(d) dicatat sebagai tafsir di M5-D2 dan bagian "Beda dari SPEC" laporan (nomor E-23 dicadangkan bila user ingin tafsir itu sebagai errata); selama belum dijawab, laporan menulis status acceptance 2/3/5 "lulus menurut tafsir U8 b–d, menunggu user" (M5-D23 a) | (a) Acceptance 4 butir tag tidak bisa lulus terhadap oracle; meniru "tag di timeline" butuh DEV (tidak diusulkan). (b) Re-queue at-least-once dimatikan untuk job terjadwal (DEV-47 dipersempit). (c) Restore ke oracle hidup di jendela gerbang (+2–3 menit jendela eksklusif per run, risiko oracle rusak), atau key sumber disalin otomatis (DEV baru). (d) Pemeriksaan epoch meta sinkron per request (biaya NFR-2 dicatat) supaya request pertama juga benar untuk Custom DocPerm | Usulan a–d diterima ORCH atas delegasi user (K-M5-1); E-22 ditulis S26. Putusan final user sebelum penutupan masih ditunggu (paragraf pembuka bagian ini; M5-D23 a) |
| U9 | **Push, visibilitas repo, dan alat laporan** (K-GATE2-15, gaps G10, ci W8) | Tidak ada push sampai user mengonfirmasi visibilitas repo (Q4 default privat). Selama itu DoD "CI untuk commit yang di-push" dipenuhi `ci.sh full` lokal untuk HEAD yang tercatat di `target/ci/history.tsv` (ADR 0001); ORCH mem-push sesudah konfirmasi (hook `pre-push`). Alat biaya `cost.py`/`loc.py` dipindah bootstrap ORCH ke `scripts/report/` tanpa nilai lokal tertanam (sesi, path, dan batas milestone lewat argumen; harga dari berkas yang diisi saat laporan); alat tidak memuat atau menyalin transkrip | Agen tidak pernah push. Bila alat tetap di luar repo: risiko scratch terhapus sebelum penutupan (K-G4-6 memasukkan scratch M4 ke daftar hapus), algoritma ditulis ulang dari `docs/m4/handoff-s18.md` | **Dijawab user 14 Des 2026** (K-M5-2): Karat open source berlisensi MIT, repo GitHub tetap publik (ADR 0007, commit `60c4855`). Push dilanjutkan ORCH di titik gerbang; agen tidak pernah push. GHSA DEV-25/42/45/46 dilaporkan user segera. Alat biaya di `scripts/report/` tanpa nilai lokal tertanam. Jawaban ini menggantikan kalimat "tidak ada push sampai user mengonfirmasi" di kolom Usulan |

Rincian U5 (usulan per butir; tahap pemilik dan bukti):

| # | Perilaku upstream | Usulan | Tahap | Bukti |
| --- | --- | --- | --- | --- |
| K1 | `delete_doc` dengan nama bukan str: MariaDB membandingkan kolom teks `name` dengan angka, `0`/`false` cocok dengan hampir semua nama hash, lalu hapus massal tanpa cek izin selain baris pertama dan tanpa Deleted Document. Jalur: `delete_items` (langsung dan job `delete_bulk`), `frappe.client.delete`, elemen list `delete_doc_json`; varian `remove_encrypted_password` dan `assign_to.remove`/`remove_multiple`/`set_status` dengan nama int; `frappe.desk.form.utils.remove_attach` dengan `fid` int/bool (`frappe.delete_doc('File', fid)`; G1A-2, K-M5-23: di OE `fid=0` menghapus 17 dari 24 File; Karat sudah fail-safe lewat `name_comparable` di `crates/karat-desk/src/file_api.rs:remove_attach`) | DEV-46 diperluas: nama bukan str pada DocType ber-`name` teks diperlakukan sebagai dokumen tidak ada, tanpa query; int tetap sah untuk DocType autoincrement; `DELETE __Auth` mengikat bentuk teks | S1, S14 (lokasi `remove_attach` di baris DEV-46: S14; skenario: G1-fix-b) | auth 2.8 dan 7.1, gaps V12 [O-DB]; review-g1 G1A-2 [OE] |
| K2 | `get_tagged_docs` (izin tingkat DocType lalu `LIKE` mentah) dan `get_documents_for_tag` (PQC Tag Link tingkat DocType) membocorkan nama dan judul dokumen yang ditolak User Permission/`if_owner` | DEV-50 fail-safe: hasil disaring kondisi izin daftar atau `has_permission(read)` per baris; bentuk respons tetap | S19 | timeline K-1, K-2 [O] |
| K3 | Customize Form: `run_doc_method` hanya menuntut `read`; `save_customization`, `reset_layout`, `trim_table` bisa menghapus Property Setter, mengubah link/action/state custom, dan men-DROP kolom yatim tanpa `write` | DEV-48 fail-safe: method yang menulis menuntut `write` Customize Form sebelum langkah pertama | S16 | customize 6.1 butir 1 [S] |
| K4 | `rename_fieldname`: fieldname baru tidak divalidasi lalu disisipkan ke `ALTER TABLE … CHANGE COLUMN` (injeksi DDL oleh System Manager) | Port di M5 dengan DEV-49: `validate_column_name` sebelum DDL | S16 | customize 6.1 butir 5 [P] |
| K5 | `get_perm_info`/`get_all_roles` tanpa cek izin: semua user login membaca matriks DocPerm role apa pun | Tiru (RoleEditor Desk memanggilnya); kandidat GHSA | S15 | users J8 [O] |
| K6 | RQ Worker (dan DocType virtual lain lewat `reportview`) terbaca semua user login | Tidak di-port di M5 (S-QUERY-04 M7 tetap; Karat 501 untuk semua); bila kelak di-port: fail-safe; kandidat GHSA | – | jobs 6.3 [O] |
| K7 | `/backups/<ts>-site_config_backup.json` bisa diunduh System Manager (memuat `db_password`, `encryption_key`); `get_backup_encryption_key` lewat GET menulis `site_config.json` | Tiru (fitur upstream, hanya System Manager); catatan keamanan di laporan | S22 | cli 6 butir 10–11 [S] |
| K8 | `notify_mentions` tanpa cek izin baca penerima (judul dan isi comment terkirim lewat Notification Log) | Tiru; dicatat di risiko laporan | S19 | timeline K-3 |
| K9 | `get_fields_label`, `get_link_filters_from_doc_without_customisations`, dan `get_scheduler_status` membuka metadata atau status ke semua user login | Tiru | S16, S11 | customize 2.1, jobs 2.5 [O] |
| K10 | Pembatas login: tracker IP bersama, kunci tidak terbuka oleh login sukses, pesan "account locked" juga untuk IP | Tiru (perilaku fungsional) | S8 | auth 6 |
| K11 | `get_open_count` (`desk/notifications.py:241-438`): izin hanya diperiksa atas dokumen induk (`get_lazy_doc(check_permission=True)`); jumlah dokumen tertaut dihitung `frappe.get_all` tanpa cek izin (`get_doc_count`, batas 100), sehingga user melihat jumlah dokumen yang tidak boleh dibacanya | Tiru (metadata jumlah, bukan isi; form User, SJT, Error Log, dan ToDo memanggilnya); kandidat GHSA | S7 | review revisi 1 F1 [S]; [O] token `user_limited` atas User miliknya: Activity Log `count` 45, sedangkan `reportview.get_count` Activity Log ditolak |
| K12 | `Document.add_comment` (`model/document.py` 2066-2087) whitelisted, dipanggil lewat `run_doc_method` dan REST `execute_doc_method` dengan izin read saja (`handler.py:run_doc_method`): pembaca memalsukan `comment_type` (mis. Shared, Assigned), `comment_email`, dan `comment_by`, karena Comment di-insert `ignore_permissions` dengan nilai dari klien (beda dengan `desk/form/utils.py:add_comment` yang memaksa user sesi); cabang ini dibuka K-M5-45 (a) sebagai tiru tanpa putusan U5 (review G4 G4B-4) | DEV-58 fail-safe (K-M5-71, ORCH pasca-G4 20 Des 2026): untuk pemanggil selain Administrator `comment_email` = user sesi, `comment_by` milik user sesi, dan `comment_type` selain "Comment" ditolak sebelum tulisan, di semua pintu (satu titik `ops.rs:add_comment_method`); kandidat GHSA (draf 11, K-M5-80) | G4-fix-u | review-g4 G4B-4 [OE `v92`: KT Series read-only `user_limited`, Comment Shared/Administrator tersimpan di kedua sisi] |

## 2. Usulan keputusan M5

Format mengikuti `docs/m4/decisions.md`. Keputusan M1 D-2..D-14, M2-D*, M3-D*, dan M4-D1..D24 beserta K-G1..K-G4 dan
K-GATE2-1..16 tetap berlaku kecuali diubah di sini. M4-D5, M4-D21, dan M4-D22 (kerja paralel, kunci oracle, file
bersama) diganti M5-D6, M5-D21, dan M5-D22. Bagian ini memuat semua keputusan orchestrator; yang menunggu user ada di
bagian 1.

| ID | Keputusan |
| --- | --- |
| M5-D1 | **Kontrak.** S1 menulis `docs/m5/decisions.md` (bagian 2 yang diterima, alokasi ID bagian 4.2 dan 6) dan `docs/m5/interfaces.md`, berisi signature semua antarmuka lintas tahap beserta penyedianya. **Kerangka lintas tahap gelombang 1** (S1, commit kedua ≤ 1 jam sesudah mulai, tanpa perubahan perilaku; pola M4 S1 `docs/m4/plan.md:327-331`): varian `AfterCommit::{Enqueue(JobEnvelope), Invalidate(..)}` beserta lengannya di kedua runner (`karat-core`, `karat-http`), yang memanggil fungsi di modul baru milik tahap penyedia (`karat-http/src/after_commit_jobs.rs` S5, `after_commit_cache.rs` S7; bawaan no-op/D-4); tipe `karat_core::jobs::{EnqueueRequest, QueueName, JobEnvelope, JobInfo, JobQueue}` dan `Ctx::enqueue` (bawaan D-4); `JobSpec`, `Registry::job`/`get_job` (kosong), dan `MethodSpec::rate_limit: Option<RateLimit>` (bawaan `None`); metode bawaan `DocController::{init, perm_log_options, db_insert}`; kerangka `karat_doc::virtuals`; `DocFlags::ignore_save_passwords` (diabaikan). Sesudahnya S5, S7, dan S8 hanya mengisi badan di modul miliknya. (a) Antrean (S5): `karat_core::jobs::{EnqueueRequest, QueueName, JobEnvelope, JobInfo, JobQueue}` (bridge seperti `RealtimeSink`), `Ctx::enqueue(EnqueueRequest) -> FrappeResult<Option<JobId>>` (langkah 1–13 jobs 2.1), varian baru `AfterCommit::Enqueue(JobEnvelope)` (`AfterCommit::Job` tetap sebagai callback in-process, perilaku sekarang, supaya lima pemakainya tidak disentuh di gelombang 1), `RequestHead::none()` dan `Ctx::job()`, `karat_http::registry::{JobSpec, Registry::job, Registry::get_job}`, `karat_jobs::testing::drain` (antrean Inline untuk uji). (b) CLI (S5): `karat_cli::{GlobalOpts, get_sites, SiteRunner}` dan `karat_core::config::update_site_config`. (c) Dokumen (S7): `DocController::init` (padanan `__setup__`), dispatch `Event::Onload` lewat registri, `DocController::perm_log_options()`, kait `DocController::db_insert`, `karat_doc::perm_log::{insert_perm_log, PermLogOptions}`, registri child virtual dan nilai field virtual (`karat_doc::virtuals`), `karat_desk::misc::notifications::get_open_count`. (d) Cache (S7): `karat_auth::session::clear_user_cache_all`, `karat_meta::cache::{clear_doctype_cache, clear_global_cache}` dengan pengulangan after-commit/after-rollback, `SiteCache::clear_site`, varian `Invalidate::{UserCache, DoctypeCache}`, daftar pola persisten Karat. (e) Auth (S6, S8): `karat_zxcvbn::zxcvbn`, `karat_auth::password_policy::{test_password_strength, handle_password_test_fail}`, `karat_auth::tracker`, `karat_http::registry::RateLimit` di `MethodSpec`, `DocFlags::ignore_save_passwords`, `karat_doc::password::get_password`, `karat_auth::password::update_password(ctx, user, pwd, logout_all_sessions)`. (f) Harness (S2, S3): `karat_difftest::schema::{SchemaDump, SchemaDelta}`, `dbdiff::{plan_reset, TableAction}`, subperintah `karat-difftest reset-db` dan `schema`, field skenario `ddl: bool` dan langkah `dbdiff (skema)`, trait `KaratJobsProbe`, helper E2E `requireRestoredRun`, `secondBrowser`, `eventually`, `waitListLoaded`, `scripts/oracle-sandbox.sh {serve,worker,socketio,exec,backup,restore,heartbeat,down}`, target OE runner (`DIFFTEST_ORACLE_KIND=oe` beserta `DIFFTEST_ORACLE_DB`/`_REDIS`/`_FILES`, M5-D18 h), `KARAT_JOBS_BACKEND={inline,redis}` (S5, dibalik S10; M5-D9 g), semafor `scripts/res-lock.sh` (bootstrap ORCH). (g) Antarmuka gelombang 2 dikunci S1 **sebagai teks** di `interfaces.md`, tanpa kode, karena path-nya milik tahap penyedia: `karat_doc::error_log::log_error` (S9), `karat_doc::global_search::update_global_search` (S9), `karat_doc::share::add_docshare` (S14), `karat_doc::collab::notification::enqueue_create_notification` dan `collab::follow::follow_document` (S14), `karat_db::schema::{get_definition, DbTable, sql_ddl}` dan `karat_meta::schema::updatedb` (S12), `karat_doc::doctype_validate::validate_fields_for_doctype` (S13). Tahap penyedia meng-commit signature di commit pertamanya (≤ 30 menit, M5-D7 a); badan sementara memakai jalur D-4 baris stub yang ada. Tahap lain tidak mengubah signature tanpa ORCH. Sesudah S1 selesai `interfaces.md` milik ORCH; setiap gerbang mencocokkannya dengan HEAD dan memperbaikinya lewat commit `-s G<n>` (pelajaran K16) |
| M5-D2 | **Definisi acceptance yang bisa diuji mesin.** Semua spec di bawah lulus untuk `TARGET=oracle` dan `TARGET=karat` di `ci.sh full`, dengan nol respons ≥ 500, nol error console di luar daftar izin spec, dan nol baris `Karat M1:` di log semua proses Karat (A 8021, B 8023, worker; H5/H9). (1) `desk-customize.spec.ts` langkah a–e (acceptance.md 5.1): Administrator di proses A menambah field Data dan Int ke `KT Customize` lewat form builder, alert "<DocType> updated", dokumen baru menyimpan nilai dan nilainya tetap sesudah reload; `user_limited` di proses B (`KARAT_URL_B`) melihat field baru tanpa restart dan menyimpannya; negatif: `user_limited` ditolak di Customize Form. Di oracle langkah a–d hanya di run berpemulihan. Pendamping: `write/customize/*` (`ddl: true`, `reset`) dengan dbdiff skema = 0, `read/customize/*` di oracle hidup atas seed F2, dan langkah skema `scripts/roundtrip.sh` terhadap skema oracle sesudah suite. (2) `desk-user-role.spec.ts` langkah a–f (Role baru lewat Quick Entry, aturan Role Permission Manager, user baru lewat Desk dengan password lewat dialog Change Password (C17), login di proses B, grant dan revoke `read` serta cabut role baru dengan `eventually(2000 ms)` dan latensi dicatat, User Permission lewat realtime `update_user_permissions`, nonaktifkan user memutus sesi B) dan `desk-my-settings.spec.ts` (K-G2-8). Pendamping: uji integrasi dua `AppState` `crates/karat-http/tests/perm_two_appstate.rs` (pola `karat-realtime/tests/two_process.rs`, prefix site per tes; milik S7, kasus S15/S17/S18 lewat hunk). Uji ini membuktikan request pertama benar untuk role (simpan User yang menambah/mencabut Has Role, `Role.disabled`) dan User Permission, dan benar sesudah pesan invalidasi untuk Custom DocPerm (`permission_manager.add/update/remove`, latensi dicatat). Latensi E2E dicatat dengan cap waktu sisi server (commit di A, request di B) dan hanya otoritatif di jendela gerbang atau CI (M5-D11 e); skenario `write/user/*`, `write/role/*`, `write/perm_manager/*`, `write/user_permission/*` (`reset`) dan `read/user/*`, `read/perm_manager/*` (shared). (3) Uji hitam `crates/karat-cli/tests/scheduler_two_procs.rs` di tahap `rust`: DB pribadi dari pristine, `scheduler_tick_interval: 1`, `karat scheduler enable`, SJT Cron `* * * * * */2` `frappe.deferred_insert.save_to_db` `create_log` 1, dua `karat schedule` + satu `karat worker`, durasi 40 detik; `SIGSTOP` pemimpin di detik 8 dan `SIGCONT` di detik 22 (jeda > L + 2 × tick dengan L = 10 detik, sehingga pengalihan benar-benar terjadi). Pemeriksa wajib membuktikan lima hal. **I0 pengalihan**: nilai `<db>\|karat:sched:leader` berpindah ke token proses kedua dalam ≤ L + tick sesudah `SIGSTOP` (dibaca dari Redis dan log); proses kedua meng-enqueue ≥ 1 slot selama jeda; sesudah `SIGCONT` proses lama mencatat kehilangan lease dan tidak meng-enqueue slot yang sudah di-enqueue penggantinya (skrip `enqueue_scheduled` memeriksa ulang token lease secara atomik sebelum enqueue; slot atomik menjadi pagar kedua). **I1**: per (SJT, slot) ≤ 1 enqueue dan ≤ 1 eksekusi, dinilai dari pasangan `job_id`+`slot` di log worker; jumlah SJL = jumlah slot unik tereksekusi (bukan `creation` per grid 2 detik). **I2**: untuk setiap slot grid di [t0 + 2 dtk, t_stop) dan [t_takeover + tick, t_end − 2 dtk], tepat satu baris log worker `job selesai slot=<s>` dan tepat satu SJL `Complete`, kecuali slot yang tercatat digabung karena dedup upstream (job slot sebelumnya masih antre/berjalan; U8 b); di jendela [t_stop, t_takeover + tick) paling banyak satu enqueue gabungan; slot yang hilang tanpa catatan gabung = gagal. **I3**: nol eksekusi ganda sesudah `SIGCONT`. **I4**: `karat scheduler disable` → nol log baru dalam 5 detik. Ditambah uji `FixedClock` deterministik di `karat-jobs`, termasuk "pemimpin lama bangun sesudah lease diambil" (split-brain), difftest semantik SJT terhadap oracle, dan satu `execute_event` berpemulihan di jendela G2 sebagai pembanding efek job. Hasil otoritatif berasal dari tahap `rust` `ci.sh full`, yang berpasangan dengan e2e-oracle, bukan dari host kosong. (4) `desk-timeline.spec.ts` dan `desk-timeline-two.spec.ts`: comment lewat Quill muncul di timeline A dan B tanpa reload; mengetik `@` di kotak komentar (`get_names_for_mentions`); assign ke `user_limited` dengan notifikasi dan ToDo; membuka panel lonceng (`set_seen_value`); tag `kt4-tag-a` di sidebar dan list view tetapi tidak di timeline; like dan hapus comment. Aman di oracle hidup (dokumen `e2e-` ber-nama hash, Tag seed), kecuali langkah lonceng dan `mark_all_as_read`, yang menulis Notification Settings/Log user seed dan karena itu memanggil `requireRestoredRun()` (M5-D5 c). Pendamping `write/timeline/*`, `read/timeline/*`, `desk/realtime/timeline_*`. (5) `scripts/acceptance5.sh` di tahap CI `backup-rt` (O8; port CI tetap M5-D6): arah oracle → Karat: OE `bench backup --with-files` atas DB dari pristine v5 → `karat restore` ke DB `_a5k` dan `bench restore` OE ke DB `_a5o`; dbdiff penuh dan skema `_a5k` = `_a5o` (aturan `tabSingles` `enable_scheduler`/`modified`), manifest berkas sama, `karat serve` atas `_a5k` lulus login password lama, `getdoc` dokumen ber-Custom Field, `get_password` field terenkripsi, unduh berkas privat (sha256). Arah Karat → oracle: Karat menulis di `_a5k` (`save_customization` +1 field, User ber-password, unggah berkas, dokumen hash), lalu `karat backup --with-files` dan OE `bench backup` atas DB yang sama; keduanya di-`bench restore` di OE (tanpa prompt, header `version = 16.63.1`); dbdiff dan skema sama, `bench migrate` atas hasil restore backup Karat tanpa perubahan skema, `get_doc` semua dokumen tabel yang berubah lulus. Uji negatif: partial, versi header lebih tinggi, tanpa `__Auth`. (6) DoD: tiga run gerbang M5 berturut-turut ≤ 45 menit per run untuk HEAD kode akhir, `check-m5-docs.sh --final`, `todo_registry`, registri tanpa token ≤ M5 |
| M5-D3 | **Gerbang CI.** `KARAT_MILESTONE` bawaan tetap M4 sampai S26b, dan ketegasan mengikuti nilainya (M4-D3). Bila < M5: skenario `milestone: M5` dijalankan tanpa menentukan exit code (perilaku `karat-difftest --milestone` yang ada); spec `@M5` untuk `TARGET=karat` dalam mode laporan (`run-tagged.sh` dipulihkan S3: `--grep-invert @M5` bergerbang, `--grep @M5` laporan, baris `e2e-karat:m5 laporan` di `history.tsv`); `KARAT_STUB_GATE` = M4. `TARGET=oracle` selalu bergerbang untuk semua spec, dan langkah yang menulis data admin memakai `requireRestoredRun()`. Bila ≥ M5: semua spec `@M5` bergerbang di kedua target; `KARAT_STUB_GATE=M5` (aturan 6 menolak token M5, aturan 7b menolak jangkar ke butir milestone ≤ gerbang); H5 `GAGAL D4-LOG` dan H9 tegas untuk semua log proses Karat termasuk worker; `scripts/check-m5-docs.sh` di tahap `rust` (`check-m4-docs.sh --final` tetap jalan). Selama `docs/m5/report.md` belum ada (gladi G4), pemeriksa berjalan dalam **mode kerangka**: `--self-test`, struktur, angka registri, aturan 7b, dan cek CHANGELOG/upstream-map yang sudah bisa diperiksa, dengan baris `rust:check-m5-docs kerangka` di `history.tsv`; mode itu ditolak `--final` dan oleh S26b (M5-D23 a). W4 (dbdiff MyISAM, S2) berjalan dalam mode laporan (`difftest:myisam laporan`) sampai G2, lalu bergerbang sesudah aturan Error Log S9 masuk. Setiap test spec M5 memakai `{ tag: '@M5' }`. **Gerbang flake** sejak G2: skenario M5 `--self-check --repeat 3` berpemulihan dan spec `@M5` `--repeat-each=3` di kedua target; hasil yang berbeda antar-ulangan menjadi isu pemilik dan wajib selesai sebelum gerbang berikutnya, diperbaiki di harness tanpa melonggarkan perbandingan (pola K29/K31). Bagian Karat-saja (`TARGET=karat --repeat-each=3`, self-check Karat-vs-Karat, uji acceptance 3) dijalankan agen gerbang di luar kunci eksklusif; hanya sisi oracle yang dijalankan di dalam jendela (bagian 3.3). Gladi resik `KARAT_MILESTONE=M5 scripts/ci.sh full` di G4; S26b hanya mengganti nilai bawaan dan menghapus cabang mode laporan `@M5`. Uji acceptance 3 (tahap `rust`) dan acceptance 5 (tahap `backup-rt`) bergerbang begitu masuk, karena fitur dan ujinya masuk bersama |
| M5-D4 | **Anggaran CI 45 menit dan optimasi** (K-GATE2-12, ci.md 7). Setiap run gerbang ≤ 45 menit, dinilai terhadap run terlama dari tiga run penutupan, bukan rata-rata. Proyeksi riset: tanpa optimasi ±55 menit; O1–O3 + O7 ±45,0 (43–48), sudah di tepi anggaran sebelum skenario shared/realtime M5 dirinci; + O4 ±40,8. **Set wajib** (O1, O2, O3, O7, dan kerangka O8 di gelombang 1; O4 di gelombang 2 oleh S3b; W5 bersama worker S10; tahap `backup-rt` bersama S22), masing-masing dengan uji negatif yang membuktikan perbandingan tidak melonggar: O1 (S2) pemulihan cepat sadar-skema dari DB pristine untuk `restore_oracle`/`restore_karat_db` dengan cadangan impor penuh (`restore:cadangan <alasan>` di `history.tsv`) dan manifest `fixtures/pristine-v<n>.sums` yang dicek di awal run dan di `finalize_oracle`; O2 (S1) opt-level 3 untuk dependency kripto dan opt-level 2 untuk `karat-auth` di `[profile.dev]` (sasaran login debug ≤ 70 ms dari 292 ms); O3 (S3) probe antrean oracle persisten lewat `EVAL_RO` + memo idle sampai request berikutnya (`JOBS_IDLE_GAP` 200 ms tidak diubah); O7 (S3) `prepare_pair` tanpa salin ulang aset bila penanda cocok dan `karat_dev` lewat O1; O8 (kerangka S3, tahap S22) `run_pair` digeneralisasi menjadi satu tahap depan + N tahap latar, `backup-rt` berpasangan dengan `difftest`; W5 (S10) `karat_jobs_idle` serentak dengan tunggu job oracle; W4 (S2) celah dbdiff MyISAM ditutup sebelum skenario Error Log masuk; W7 (S3) rincian waktu baru dan `scripts/report/ci-stats.py`; O4 (S3b) konkurensi sisi A/B oracle vs Karat dengan `DIFFTEST_SERIAL_SIDES=1` sebagai jalan kembali, uji negatif atribusi, dan gerbang flake `--repeat 3` sebelum menjadi bawaan. G1 menghitung ulang proyeksi dengan W7 per skenario (termasuk ±65–80 skenario shared dan realtime baru) dan mengukur tahap `rust`. Bila `rust` > `e2e-oracle`, uji DB berat (`backup_restore`, `scheduler_two_procs`, `schema_db`) dipindah S3b ke tahap latar O8 yang berpasangan dengan `difftest`. **Bersyarat**: bila proyeksi G2 dengan O4 > 42 menit, `G2-fix-c` (gelombang 3) menyiapkan O2b profil Cargo `ciopt` dan ORCH menulis draft ADR O6 di G2 (bukan G4); O5 penghalang log pengganti `END_PAUSE` hanya bila sesudah O4/O2b masih > 45 menit, selain itu M7. **Cadangan**: O6 oracle kedua untuk self-check hanya lewat draft ADR dan keputusan user (RAM dan disk root bersama layanan produksi). Opsi yang melonggarkan (ci.md 6.2: self-check parsial, jeda realtime dipendekkan tanpa bukti, kasus property dikurangi, segmen dbdiff dilewati, sesi login dibagi) dilarang. Setiap gerbang mengukur dengan `ci-stats.py` (total, per tahap, per direktori) terhadap tabel proyeksi dan mencatatnya di handoff gelombang |
| M5-D5 | **Aturan oracle.** (a) Satu jendela fixture v5 di G1 (U1); restart, rebuild, dan pemulihan hanya di jendela gerbang. Langkah terakhir setiap jendela dan setiap `ci.sh full`: pemulihan (O1, cadangan impor penuh), pemulihan berkas, `fixtures/verify-v5.sql` = 0, `tabSeries`/counter Document Naming Rule/sequence sama dengan snapshot, `files-v5.sha256` cocok, `karat-difftest reset-db --verify-only` lulus; baru kunci jendela dilepas. (b) Oracle hidup: counter tidak boleh bergeser; dokumen baru hanya di DocType bernama hash dengan nama/judul `e2e-${uniq}-…` atau `research-m5-…`; seed, Single, DocType, User, Role, Has Role, User Permission, Custom DocPerm, Custom Field, Property Setter, System Settings, Website Settings, dan Tag (`autoname` Prompt) tidak ditulis; Error Log `e2e-` boleh dibuat bila dihapus bersama Deleted Document-nya (tabel MyISAM). (c) Hanya di jendela gerbang atau skenario `isolation: reset` di CI: DDL (Custom Field, Property Setter yang mengubah kolom, simpan Customize Form, `trim_table`, `rename_fieldname`), tulisan User/Role/Has Role/User Permission/Custom DocPerm dan `permission_manager.*`, scheduler (`activate_scheduler`, `execute_event`, `skip_next_execution`, simpan SJT), `clear_error_logs` (TRUNCATE), `mark_all_as_read`, `notification_log.mark_as_read`, `set_seen_value` (lonceng; menulis Notification Settings user sesi dengan `update_modified=False`, `notification_settings.py:190-195`), `clear_session`/Sign Out sesi lain (bisa memutus sesi agen lain; kuota 10/jam per IP bersama), `switch_theme`, `set_session_default_values`, System/Website Settings, penguncian login dan rate limit (tracker IP `10.0.2.1` bersama semua agen; kuota `reset_password` 3/jam), `change_password`/`update_password` sukses, Tag baru, `user_nosettings` dan `user_lockout`. `karat-difftest --check` (S3) menolak skenario `shared` yang memuat langkah tersebut (perluasan M4-D21 d). (d) Pengembangan alur di (c) memakai oracle efemeral (OE, `scripts/oracle-sandbox.sh`: image oracle terpatok, DB pribadi, Redis sementara), tidak pernah oracle hidup. (e) Redis oracle hanya disentuh pemulihan di jendela; probe antrean tetap baca saja (`EVAL_RO`). (f) `bench backup`/`restore` tidak dijalankan di oracle hidup (hanya di OE). (g) M4-D4 b–g tetap (workspace ber-chart, `E2E_SUBMITTABLE` hash, berkas unik, `@rate_limit`, `user_nosettings`). (h) User v5 (`user_sysmgr`, `user_follow`) dipakai di oracle hidup hanya bila G1 membuktikan login pertamanya tidak menulis selain sesi dan Activity Log. (i) Spec yang menulis data admin memanggil `requireRestoredRun()` dan dilewati di oracle hidup di luar run berpemulihan. (j) Penjaga counter dan seed diperluas (M5-D21). (k) **Penanda kotor**: `oracle_window_begin` menulis `$ORACLE_LOCK.dirty` (label, waktu) sebelum tulisan pertama, dan penanda hanya dihapus langkah akhir (a). Selama `.dirty` ada, `oracle_lock_shared` dan `acquire_shared` karat-difftest gagal walau penahan kunci sudah mati (umur maksimum 4 jam); ORCH dan agen gerbang yang melanjutkan memeriksa `.dirty` lebih dulu dan memulai dari langkah pemulihan. (l) Harness menolak memulihkan, me-reset, atau mem-flush oracle hidup di luar jendela (M5-D18 h) |
| M5-D6 | **Kerja paralel.** Port Karat tahap `193NN`, proses Karat kedua `194NN`, OE tahap `197NN` (HTTP), `198NN` (Redis sementara), dan `199NN` (socket.io); gerbang G<n>: Karat `195N0`, proses kedua `195N5`, OE `1979N`/`1989N`/`1999N`; reviewer `196NN` (NN = nomor gerbang × 10 + lensa; review pembuka `19601`, `19602`), proses Karat kedua reviewer `196NN + 50` (`19651`–`19695`), OE reviewer `1977L`/`1987L`/`1997L` (L = lensa 1–5; reviewer satu gerbang hidup bersamaan, beda gerbang tidak). S3b memakai NN 27 (port `19327`, DB `karat_m5s27`). Port tetap CI di luar 8020–8023: tahap `backup-rt` Karat `8024`, OE HTTP `8025`, Redis OE `16398`; Redis sandbox `roundtrip.sh` hanya `16380`–`16389` (sisa `karat-m4-s02-fx-redis` di `16380` dibersihkan bootstrap); Redis uji kering S4 `19804`. DB tahap `karat_m5sNN` (OE `karat_m5sNN_oe`, uji acceptance 5 `karat_m5sNN_a5*`, scheduler `karat_m5sNN_sched`), gerbang `karat_m5gN`, reviewer `karat_m5rNN`; `var/sites-karat_m5sNN`. Instans pribadi (serve, worker, schedule) memakai `KARAT_DB_MAX_CONNECTIONS=4`. Agen gerbang menjalankan sampler `Threads_connected` per 10 detik selama gelombang (maks < 120; MariaDB 3320 dipakai bersama oracle, `max_connections` 151). `Max_used_connections` tidak dipakai karena kumulatif sejak server start. Setiap skrip yang menyalakan server memeriksa `port_in_use` dan hanya memakai port dari tabel ini (pelajaran tiga insiden port riset M5). Commit hanya lewat `scripts/commit-own.sh`; bawaan skrip diubah ke `docs/m5/owners.tsv` oleh bootstrap ORCH (uji di `commit-own-test.sh`; `COMMIT_OWN_OWNERS` tetap untuk uji). Tahap gerbang `G1`..`G5`, `G<n>-fix`, `G<n>-fix-<huruf>` (mis. `G2-fix-c` untuk O4), dan `ORCH` tersedia; ORCH meregenerasi `owners.tsv` di setiap gerbang |
| M5-D7 | **Ketahanan terhadap pemutusan agen** (batas pemakaian 5 jam memutus empat workflow M4). (a) Commit pertama ≤ 30 menit sesudah mulai (handoff dan signature; commit wajib yang lebih besar, yaitu kerangka S1 dan pagar S2/S3, ≤ 1 jam), lalu per FR atau kelompok skenario paling lambat setiap ±40 menit kerja (pemutusan M4 terjadi 43–95 menit sesudah gelombang mulai); tidak ada WIP besar yang tidak bisa direkonstruksi dari handoff. (b) Setiap tahap membuat `docs/m5/handoff-sNN.md` dalam 30 menit pertama dengan bagian "Progres" (daftar butir dengan hash commit), diperbarui di commit yang sama dengan butirnya. (c) Agen pengganti dengan label yang sama membaca "Progres" dan `git log`, lalu melanjutkan; penyiapan idempoten (DB yang sudah ada dipakai ulang, `karat-env.sh` tanpa `FORCE`, OE dimulai ulang dengan DB yang sama). (d) Agen gerbang menulis bagian "Progres jendela" di `docs/m5/handoff-wave<N>.md` sebelum dan sesudah setiap langkah; agen pengganti yang menemukan jendela setengah jalan (atau penanda `.dirty`, M5-D5 k) memulai lagi dari langkah pemulihan (idempoten). (e) Perintah panjang (`ci.sh full`, gerbang flake, uji acceptance 3/5) dijalankan di latar dengan log di `target/ci/`, supaya agen pengganti bisa membaca hasilnya. (f) ORCH mencatat ID task, jeda, dan resume di `docs/m5/handoff-keputusan.md` (pola K-W3-9). (g) Tree selalu terkompilasi, edit per hunk, karantina WIP, dan worktree build: bagian 9 "Commit dan koordinasi" |
| M5-D8 | **Pembersihan.** Setiap tahap membersihkan miliknya sebelum selesai (bagian 9). Penghapusan yang ditolak izin (scratch, direktori target, `docker stop`) dilaporkan di bagian "Lingkungan" handoff tanpa mencari jalan pintas; ORCH atau agen gerbang membersihkannya di gerbang saat tidak ada agen tahap yang hidup, dan sisanya masuk "Tindakan manual user" laporan. Container sementara memakai penjaga detak (M5-D18): `down` menulis `stop` ke berkas kendali, bukan `rm`/`docker stop`, jadi tidak bergantung pada izin yang ditolak; cek bersih ORCH mensyaratkan `docker ps --filter name=karat-m` kosong selain container oracle dan `karat-redis`. Bootstrap ORCH mencoba membersihkan container sisa M4 `karat-m4-s02-fx-redis` (K-G4-6) dan sisa riset M5 (gaps G11: `var/sites-karat_m5r5`, `var/sites-karat_m5r6`, `target/m5r8-pbk`, container `karat-m5r6-rt`/`-redis` dan `karat-m5r7-oe`/`-redis`, tiga kunci RQ di Redis Karat DB 2 lewat `DEL` per kunci, scratch `m5-plan/cli/rt/` yang memuat `encryption_key` oracle). Rahasia tidak pernah disalin ke repo atau handoff |
| M5-D9 | **Antrean, worker, dan scheduler** (FR-JOB-1..3; jobs.md; gaps C2, C11, C15, C16, G6, V1, V2). (a) Semua `frappe.enqueue` lewat `ctx.enqueue` ke antrean Redis nyata, termasuk `make_notification_logs`, `create_contact`, `rebuild_for_doctype`, dan empat pemakai DEV-29 sekarang (`delete_dynamic_links` after-commit; `delete_bulk`, `_bulk_action`, `update_last_synced_on` langsung). DEV-29 menyempit ke callback `frappe.db.after_commit` in-process (`File._delete_file_on_disk`). (b) Semantik `enqueue` meniru upstream: dedup `job_id` dan `_check_queue_size` diperiksa saat dipanggil, juga untuk `enqueue_after_commit`; push after-commit tanpa cek ulang dan `job_id` sama menimpa hash (V1); `now=True` sinkron di transaksi pemanggil; `QueueOverloaded` 503; Redis antrean tidak terjangkau = galat, bukan fail-open. (c) Worker at-least-once (SPEC FR-JOB-2): lease/visibility timeout (`job_visibility_timeout` 60 detik), heartbeat, reaper yang mengantre ulang job yang ditinggalkan sampai `job_max_attempts` 3 lalu `failed` "AbandonedJobError" dengan Error Log (DEV-47; upstream at-most-once); ack segera sesudah commit; retry in-process deadlock/lock-wait/`RetryBackgroundJobError` maks 5 dengan jeda `retry + 1` detik; Ctx job tanpa request (`RequestHead::none()`), user peng-enqueue; job gagal menulis Error Log `background_job` (DEV-37 diperluas). (d) Scheduler: lease pemimpin per site di Redis (`SET NX PX`, `L = max(3 × tick, 10 detik)`, diperpanjang bila token sendiri) + slot atomik per SJT lewat Lua. Skrip `enqueue_scheduled` memeriksa ulang token lease secara atomik sebelum enqueue, jadi pemimpin lama yang bangun sesudah lease diambil tidak meng-enqueue (slot atomik menjadi pagar kedua). Beda dari upstream yang diminta SPEC (FR-JOB-3 `SPEC.md:369`, acceptance 3): `bench schedule` kedua pada bench yang sama keluar segera karena FileLock non-blocking (`utils/scheduler.py:35-53`), sedangkan `karat schedule` kedua hidup sebagai cadangan dengan lease (DEV-53, bagian "Beda dari SPEC" laporan). Celah duplikat upstream (tick membaca `last_execution` basi) tidak ditiru, tetapi slot yang terlambat digabung seperti upstream (`last_execution` diisi saat Start, dedup `scheduled_job\|\|<name>`). Method `scheduler_events` berstatus Unported dilewati dengan WARN sekali per proses (S-JOB-01). `CroniterBadDateError` dicatat lalu lanjut ke SJT berikutnya (DEV-52); upstream menghentikan sisa SJT site pada tick itu, dengan urutan acak (`scheduler.py:111-150`). (e) Kunci `<db>\|karat:jobs:*` dan `<db>\|karat:sched:*` berada di Redis `redis_queue` (dev/CI = 6320, sama dengan cache) dan masuk daftar pola persisten Karat, sehingga `clear_site_cache` (`frappe.clear_cache()` penuh), `karat clear-cache`, dan `karat restore` tidak menghapusnya; hanya `flush_karat_redis <db>` yang menghapus. Uji integrasi "clear-cache tidak menghapus antrean". Produksi: Redis `redis_queue` terpisah `noeviction` (dokumentasi, `karat doctor` M6); enqueue saat Redis OOM = galat. (f) `karat worker` dan `karat schedule` (U7), `karat dev` = serve + worker + scheduler satu proses (FR-CLI-5), `karat scheduler enable/disable/pause/resume/status` (pemilik S20, menyelesaikan C11). `worker`, `schedule`, dan `dev` menolak site ber-`db_name` ∈ {`karat_dev`, `karat_difftest`, `karat_citest`} kecuali `ALLOW_KARAT_DEV=1` (pola `restore_karat_db`), dan mencetak daftar site di baris log pertama. (g) Harness: `scripts/difftest.sh` dan `scripts/e2e-karat.sh` menyalakan `karat worker` untuk DB yang sama (log masuk atribusi H5 dan H9); scheduler tidak pernah jalan di harness biasa (`enable_scheduler` 0 di snapshot). Peralihan backend: `KARAT_JOBS_BACKEND={inline,redis}`, bawaan `inline` (eksekusi in-process sesudah commit, perilaku DEV-29 sekarang) sampai satu commit peralihan S10. Commit itu membalik bawaan ke `redis`, memperbarui `difftest.sh`/`e2e-karat.sh`, dan diumumkan di "Progres" `handoff-s10.md`. Sejak itu skrip pribadi tahap menyalakan `karat worker` dengan `KARAT_SITES_DIR` yang sama, dan `karat serve` ber-backend `redis` mencetak WARN sekali bila tidak ada heartbeat worker untuk site-nya dalam 30 detik |
| M5-D10 | **Schema sync dan Customize Form** (FR-DB-8, FR-DESK-8; customize.md). (a) `karat-db/src/schema/` tanpa ketergantungan ke `karat-meta`: `type_map`, `get_definition` (UUID lewat lookup; Int → `int(11)`, `length` > 11 → `bigint(20)`, `length` < 11 → `int(<length>)` (`schema.py:445-466`); decimal yang bisa dikonfigurasi; varchar min 64; `Duration`/`Rating` tetap), `DbColumn::definition`, `build_for_alter_table`, `DBTable.validate`, `MariaDBTable.alter` (empat ALTER berurutan, `get_column_index` termasuk index gabungan), `run_alter` (1062, 1292), `rename_column` (hanya tipe kolom; NOT NULL dan DEFAULT hilang seperti upstream), `drop_columns`. (b) Semua DDL lewat satu `sql_ddl`: padanan `commit()` (`database.py:1224-1244`: COMMIT, transaksi baru, antrean after-rollback dibuang, cache nilai per transaksi dikosongkan, after-commit termasuk enqueue dan invalidasi dijalankan) lalu DDL, tanpa commit eksplisit sesudah DDL (`database.py:471-478`); `updatedb` meng-commit di akhir (`mysqlclient.py:492-508`); urutan statement sama dengan upstream karena commit di tengah request menentukan apa yang tersisa sesudah galat (Custom Field yatim ditiru); escape default = port `frappe.db.escape` konektor bawaan v16 (`frappe/database/mariadb/mysqlclient.py:273-289`; `use_mysqlclient` bawaan 1, `database/__init__.py:78-94`): escape string MySQL, backtick diawali backslash, `%` → `%%` (tetap literal di DEFAULT karena DDL dijalankan tanpa parameter), nilai falsy → `''`; fieldname selalu lewat `validate_column_name` sebelum DDL. (c) `DbTable.create` D-4 (S-META-10, FR-DESK-10 M6). (d) Validasi DocType (`validate_fields` 30 pemeriksaan) di modul bersama yang dipakai ulang M6; predikat Unicode Python dari tabel CPython terbangkit; `check_fieldname_conflicts` dari manifest `dir()` kelas controller. (e) Customize Form, Custom Field, dan Property Setter `Ported` dengan pembagian izin upstream per langkah, kecuali DEV-48 (U5 K3); `rename_fieldname` di-port dengan DEV-49; `label`/Translation D-4 (S-DESK-08); `rebuild_for_doctype` lewat antrean (S9). (f) Spec DDL di `e2e-karat` memakai DocType `KT Customize` (F1) dan tabelnya dipulihkan reset sadar-skema sesudahnya |
| M5-D11 | **Cache dan "langsung berlaku"** (gaps V5, V6, C14, risiko 4; users 2.8; customize 6.4). (a) Pembuangan cache dipanggil di titik upstream (sebelum commit) **dan diulang sesudah commit dan sesudah rollback** lewat varian after-commit (`Invalidate::UserCache`, `Invalidate::DoctypeCache`), sehingga proses lain yang mengisi ulang di sela itu tidak menyimpan nilai basi (bukan DEV: tidak terlihat selain lebih segar; preseden B7). (b) Fungsi baru: `clear_user_cache_all` (padanan `clear_user_cache(None)`), `clear_global_cache`, `clear_site_cache` (padanan `frappe.clear_cache()`: semua `<db>\|*` kecuali pola persisten; tidak pernah `FLUSHALL`). (c) L1 meta per proses: subscriber pub/sub yang tersambung ulang membuang seluruh L1 (pesan yang hilang tidak membuat meta basi selamanya), ditambah TTL L1 600 detik dan batas 1.024 kunci seperti `ClientCache` upstream. (d) S7 menyediakan uji integrasi dua `AppState`; pemanggil pertama `clear_doctype_cache` di jalur tulis (C14) adalah S16 (K-M5-24, 14 Des 2026; semula S7). (e) Bila uji acceptance 2 menunjukkan revoke lintas proses > 2 detik karena pub/sub tertunda, batas tidak dilonggarkan: ditambah pemeriksaan epoch sinkron per request dengan biaya NFR-2 tercatat (keputusan ORCH di gerbang). Latensi diukur dengan cap waktu sisi server (commit di A, request di B) dan hanya otoritatif di jendela gerbang atau CI tanpa agen tahap; di tingkat tahap angkanya informatif karena beban host |
| M5-D12 | **User, Role, Permission** (FR-DESK-9; users.md). Controller User, Role, Has Role, Custom DocPerm, User Permission `Ported`; Contact `Ported` sempit (job `create_contact`; handler `doc_events` Google Contacts no-op bersyarat di S7). `DocFlags::ignore_save_passwords` (S8) dan kait `DocController::init` (S7) wajib sebelum User dipromosikan (ADR 0004 varian D+). `getdoc` menjalankan `onload` lewat registri dan memeriksa izin sebelum D-4 child virtual (403 seperti oracle). `User.active_sessions` lewat registri child virtual kecil (bukan Virtual DocType umum; K-G2-8), diabaikan saat simpan. Permission Log umum lewat `DocController::perm_log_options()`, sehingga tahap tidak menyunting `doc_events.rs` bersama. Sesi: `logout` user lain, `clear_sessions(force)` saat `user_type` berubah, dan commit di tengah save ditiru (J1). Email selamat datang tanpa Email Account: `_reset_password` tetap menulis kunci, alert "Please setup default outgoing Email Account…", Error Log "Unable to send new password notification" (DEV-37); ada Email Account keluar → D-4 (S-AUTH-13 diperluas). E2E memakai kedua jalur (C18): Quick Entry (jalur Error Log) dan form penuh tanpa centang Send Welcome Email. `impersonate` dan hook User Invitation di-port; hapus User per U4 a; `/update-password` di M5 (S-WWW-12 a, C6) |
| M5-D13 | **Timeline** (FR-DESK-7; timeline.md). Satu pemilik DocShare dan `frappe.share.*` (S14, C1) dengan API `add_docshare` yang dipakai `share_with_self` (S17). Notification Log lewat job `make_notification_logs` di antrean; spec memakai `eventually` untuk lonceng (job oracle asinkron). `set_seen_value` dan `get_names_for_mentions` di-port (S19). Comment `Ported` penuh; isi tipe `Comment` di docinfo lewat `frappe.utils.markdown`: jalur HTML penuh, subset `markdown2` 2.5.5 dengan extras Frappe, D-4 untuk sintaks di luar subset (S-DESK-09 M7 `SPEC.md:577`). Mention grup (User Group) di-port. Tag baru di oracle hidup tidak dibuat (C7). Email notifikasi D-4 bila Email Account keluar ada (S-JOB-03). `Version.onload` no-op `Internal(Load)`. Kebocoran tag DEV-50 (U5 K2). Bug tanpa sisi keamanan T-1..T-18 (timeline 6.1) ditiru |
| M5-D14 | **Password dan pembatasan login** (FR-AUTH-6/7; auth.md). zxcvbn-python 4.5.0 di-port sendiri ke crate `karat-zxcvbn` (C5): backreference ditulis manual, `REFERENCE_YEAR` 2017, `user_inputs` None → `"none"`, pemotongan 128, repr float Python; kesetaraan dibuktikan property test `karat-difftest --property-password N` terhadap oracle (allow_guest, baca saja). Bila kelas masukan tertentu tidak setara: D-4 untuk simpan password saat kebijakan aktif (S-AUTH-16 cadangan), tidak pernah diam. `LoginAttemptTracker` dengan urutan `authenticate` persis (password diverifikasi sebelum cek kunci, `count > max`, waktu kegagalan pertama), `SecurityException` 500 dengan `skip_error_log`. Dekorator `rate_limit` di registri method (validasi tipe → counter → binding argumen; `Retry-After`) dan `conf.rate_limit`. `ignore_save_passwords`, `frappe.client.get_password`, dan `get_decrypted_password(raise_exception=True)`. DEV-21 tetap (key tidak dibangkitkan sampai M6). Skenario penguncian dan rate limit selalu `reset` |
| M5-D15 | **CLI, backup, restore** (FR-CLI-5/9/10; cli.md). `karat-cli` menjadi lib + bin; `SiteRunner` milik S5 (Ctx latar Administrator dengan komposisi registri yang sama dengan `karat serve`), dipakai worker, schedule, dev, dan perintah admin (C11). Backup dan restore memanggil biner eksternal (U6), header ditulis Rust sebagai member gzip pertama dengan `version = 16.63.1` (versi Frappe terpatok dari `var/apps`, bukan versi Karat), dump dialirkan ke member kedua, pembaca selalu `MultiGzDecoder`; kredensial lewat `--defaults-extra-file` 0600 (DEV-51). `karat restore` meniru bench: tidak menyalin `encryption_key` (C13); `enable_scheduler` dibaca dari DB target sebelum drop (`installer.py:72-76`) dan ditulis lewat `set_single_value` (memperbarui `modified`) sesudah impor (`:115-116`); sesudah impor memanggil `clear_site_cache` (padanan `frappe.clear_cache()` di `install_app`, `installer.py:305`): semua `<db>\|*` dihapus kecuali pola persisten (`hooks.py:621-631` ditambah `karat:jobs:*`/`karat:sched:*`), kunci bersama `assets_json` ikut dihapus, dan invalidasi disiarkan; mengekstrak tar `--strip 2`; restore backup tanpa `frappe` di `installed_apps` atau `--install-app` D-4 (S-CLI-01). Backup terenkripsi (`gpg`) dan `partial-restore` di-port di M5 (C12: bagian format bench FR-CLI-9). Mode maintenance bawaan v16 = baca-saja (`START TRANSACTION READ ONLY`, tulisan → `InReadOnlyMode` 503), `SessionStopped` hanya bila `allow_reads_during_maintenance` falsy (S-HTTP-05); `read_from_replica` tetap D-4 pengecualian S-HTTP-13. `karat version` identik dengan bench; versi binary lewat `karat --version`. Restore saat `karat serve` hidup: disarankan `set-maintenance-mode on` dulu, invalidasi disiarkan |
| M5-D16 | **Error Log dan global search** (gaps C3, C4, G1; jobs 2.3; users J6). (a) Satu penulis `log_error` (S9): `method`, `reference_doctype`, `reference_name` sama dengan upstream; `error` berbentuk traceback gaya Karat, `fingerprint`, `trace_id`, dan `metadata` (`http_request` atau `background_job` dengan `job_id`, `job_name`, `queue` `<bench_id>:<queue>`, `kwargs` `sanitized_dict`, `scheduled`, `job_type`) mengikuti DEV-37 yang diperluas, tanpa DEV baru; `deferred_insert` bila `flags.read_only`, `defer_insert`, atau transaksi baca-saja (`utils/error.py:87-90`). Snapshot Error Log 5xx (S-HTTP-12) **selalu** `defer_insert=True` (`app.py:431-432`, `error.py:163-174`), jadi masuk antrean Redis `insert_queue_for_Error Log` (pola persisten) dan ke DB hanya lewat job `save_to_db`; exception ber-`skip_error_log` (`SecurityException`, `AuthenticationError`, `InReadOnlyMode`) dilewati. (b) Global search sisi request: `update_global_search` dari `run_post_save_methods` melakukan `LPUSH` ke `global_search_queue` (pola persisten) **segera**, sebelum commit (`document.py:1790-1793`, `global_search.py:444-451`; nilai dari transaksi yang di-rollback tetap antre, ditiru). Bila Redis tidak terjangkau, nilainya langsung di-`sync_value`. Dilewati bila `conf.disable_global_search`, `docstatus > 1`, `enabled` 0, atau `disabled` (`:244-288`). Bentuk dorongan mengikuti upstream untuk User, Contact, ToDo, File, Report, dan DocType yang dinyalakan lewat Customize Form; `sync_global_search` (job terjadwal 15 menit) dan `rebuild_for_doctype` nyata. Pagar `guard.rs:check_global_search` dihapus untuk jalur yang di-port. Commit pertama S9 (≤ 3 jam) memuat `update_global_search` supaya S14 (ToDo) tidak tertahan |
| M5-D17 | **Promosi controller dan controller tersembunyi** (ADR 0004 butir 8, gaps G12). Selain 14 controller `SPEC.md:411`, M5 mempromosikan: Contact (`Ported` sempit), Notification Log (`Ported`), Tag Link, Document Follow, View Log, Scheduled Job Log (`Plain`), Permission Log (`Internal`), User Session Display (child virtual), Customize Form Field (child tanpa hook), System Settings dan Website Settings (`Ported`, bagian M5 S-DOC-12), Submission Queue (S-DOC-18), Access Log (lewat `/backups`). Semuanya didaftar di laporan bagian "Beda dari SPEC" dengan alasan acceptance yang membutuhkannya. Setiap promosi disertai uji manifest (`tests/core_controllers.rs`) dan pin `fingerprints` untuk hook yang di-port |
| M5-D18 | **Harness: satu pemilik per area per gelombang** (gaps C9–C11). Gelombang 1: S2 memegang reset sadar-skema, dbdiff skema, MyISAM, pemulihan cepat, penjaga seed/counter, `scripts/oracle-sandbox.sh` (satu skrip container sekali pakai untuk OE, acceptance 5, dan uji bolak-balik; C10), dan `roundtrip.sh`; S3 memegang runner, `--check`, `ci.sh`, `difftest.sh`, `e2e-karat.sh`, `run-tagged.sh`, helper E2E, dan `ci-stats.py`. Gelombang 2: S10 menambah worker dan `karat_jobs_idle` di `difftest.sh`/`e2e-karat.sh`/`jobs_karat.rs`; S3b memegang `runner.rs` (O4). Gelombang 3–4: skrip acceptance 3 (S20), `acceptance5.sh` dan tahap `backup-rt` (S22), aturan 7b dan `check-m5-docs.sh` (S24). Port OE wajib dari env (`SANDBOX_HTTP_PORT`, `SANDBOX_REDIS_PORT`, `SANDBOX_SOCKETIO_PORT`), bukan tebakan. Mode: `serve`, `worker` (`bench worker --queue short,default,long` terhadap Redis OE yang sama), `socketio` (`node apps/frappe/socketio.js`), `exec`, `backup`, `restore`, `heartbeat`, `down`. **Bind**: semua layanan OE terikat `127.0.0.1` saja. `bench serve` tidak dipakai karena mengikat `0.0.0.0` (`app.py:542-543`); HTTP disajikan gunicorn `-b 127.0.0.1:${SANDBOX_HTTP_PORT}` atas pembungkus WSGI kecil di direktori kerja OE yang memakai `frappe.app.application_with_statics()` (melayani `/assets` dan `/files` seperti `serve`). Self-test gagal bila `ss -ltn` memuat `0.0.0.0:<port OE>`. **Penjaga detak**: container keluar bila isi `$work/ctl/alive` ≠ `run` atau mtime-nya > 900 detik; `heartbeat` = `touch` setiap ≤ 5 menit selama dipakai; `down` = menulis `stop` ke berkas itu (bukan `rm`/`docker stop`); OE milik agen yang terputus mati ≤ 15 menit. Nama container `karat-m5-<tahap>-oe-<pid>` (dan `-redis`, `-worker`, `-socketio`); skrip menolak start bila container berprefiks tahap yang sama masih hidup. Container tidak membuat `public/`/`private/` dari host, diakhiri `chmod -R a+rwX`, `--rm`. **DB**: `oracle-sandbox.sh` dan `acceptance5.sh` menolak `db_name` di luar `^karat_m5(s\|g\|r)[0-9]{2}_(oe\|fx\|a5[a-z]+)$` (CI: `^karat_citest_a5[a-z]+$`), selalu menulis `site_config.json` sendiri (pola `roundtrip.sh:214`), dan tidak pernah menyalin `site_config.json` oracle; user DB OE bukan `root`, dan pembersihan men-DROP `'<user>'@'%'` serta `'<user>'@'10.0.2.1'` (dibuat `bench restore`). **(h) Pagar oracle hidup dan target OE** (isi commit pertama S2 dan S3, ≤ 1 jam, sebelum S1/S8 menjalankan skenario `reset`): (1) `karat-difftest` menolak `reset-db`, `FLUSHALL`, dan reset berkas sisi oracle bila DB target = `oracle_db_name` atau proyek compose = `karat-oracle`, kecuali `inside_oracle_window()` benar (uji unit "tanpa token → TIDAK-DIJALANKAN"); `restore_oracle` di `harness.sh` berubah dari PERINGATAN menjadi `return 1` di luar jendela. (2) Target OE eksplisit: `DIFFTEST_ORACLE_KIND=oe` wajib disertai `DIFFTEST_ORACLE_DB=karat_m5sNN_oe`, `DIFFTEST_ORACLE_REDIS=127.0.0.1:198NN` (flush lewat TCP ke Redis OE), dan `DIFFTEST_ORACLE_FILES=<dir kerja OE>`; probe antrean OE lewat `LLEN`/`ZCARD` ke Redis OE; kind `oe` menolak DB atau proyek compose oracle hidup. (3) `requireRestoredRun()` memeriksa token jendela (`<kunci>.window`, pola `inside_oracle_window`), bukan hanya env, bila `baseURL` = `oracle.localhost:8020`. Normalisasi baru: `active_sessions` (`unordered`, masker `id`), `linked_doctypes` dan `get_users_with_role` (`unordered`), Error Log (`error`, `fingerprint`, `trace_id`, `metadata` termasuk alamat `0x…` repr fungsi), `next_execution` job Maintenance (offset per nama site), `calc_time` zxcvbn, `Retry-After` (toleransi), `User Social Login.userid`, `reset_password_key`, hash `__Auth` `encrypted=0` (pola pbkdf2), `random_string(5)` fieldname break tanpa label |
| M5-D19 | **Registri stub** (E-15, E-21, aturan 1–9 tetap). (a) Aturan baru 7b (S24): rentang `SPEC_SAH` diberi milestone butir (`329-330` M5, `355-357` M5, `358-361` M6, `363-369` M5, `370` M6, `381-402` per baris: `388` (FR-CLI-1, ditarik ke M5 lewat U7), `392`/`396`/`397` M5, sisanya M6, `411` M5, `412` M6, `552-563` M5, `564-576` M6, `577-580` M7, `77-83` M7, `34`/`45` M6/Q1, `73-74`/`460` permanen); di gerbang n rujukan hanya sah bila milestone butirnya > n (atau permanen/D-12), dengan registri uji lulus/gagal ("M6 (`SPEC.md:411`)" gagal di M5). (b) Baris milik lebih dari satu tahap dalam satu gelombang (S-DOC-12, S-HTTP-02, S-HTTP-21, S-PERM-01, S-DOC-08, S-DOC-16, S-DESK-02, S-DESK-05, S-DOC-17, S-AUTH-13) hanya disunting agen gerbang dari bagian "Registri" handoff (M5-D22). (c) Pengecualian biaya bernama baru hanya lewat U4 (keputusan user, K-GATE2-6). (d) Baris tidak dipindah ke `docs/deviations.md` hanya untuk memenuhi gerbang |
| M5-D20 | **Review adversarial per gerbang** (pola M4-D20). Satu putaran per lensa per gerbang; orchestrator menulis daftar periksa ≤ 15 butir per lensa sebelum review dimulai; reviewer bekerja ≤ 90 menit, mengembalikan daftar checked/unchecked, memakai port `196NN` (proses kedua `196NN + 50`, OE `1977L`/`1987L`/`1997L`) dan DB `karat_m5rNN`, dan tidak menulis ke oracle hidup (jalur tulis diverifikasi di OE atau oleh agen gerbang di jendela). Setiap temuan diverifikasi skeptis lalu diberi label CONFIRMED atau PLAUSIBLE; yang tidak tereproduksi ditolak. Pemilahan aturan K32: jalur M5 atau keamanan masuk M5, masukan eksotis yang sudah fail-closed masuk M7. Hanya temuan CONFIRMED kelas blocker (acceptance atau keamanan) yang memblokir gelombang berikutnya; sisanya diperbaiki `G<n>-fix` paralel dengan gelombang berikutnya. Butir unchecked dibawa sekali ke gerbang berikutnya, lalu ke laporan. **Review pembuka** (pra-gelombang, paralel dengan bootstrap ORCH; verifikasi oleh S1): dua lensa atas kode HEAD M4 (A: carry-over keamanan dan kelas nama bukan str; B: sapuan Desk E-15 dan daftar tombol M5), hasilnya `docs/m5/review-g0.md` |
| M5-D21 | **Kunci oracle dan penjaga** (pola M4-D21). Kunci bersama, jendela eksklusif, penjaga counter, dan daftar tolak `--check` tetap. Diperluas (S2): ringkasan seed memuat kolom `_liked_by`, `_comments`, `_user_tags`, `_assign` (review G4 C-3, ditarik ke M5); `karat-difftest counters` menambah jumlah Custom Field, Property Setter, User, Role, Has Role, User Permission, Custom DocPerm, dan sidik skema tabel `tabKT*` (H-C8). Ringkasan seed juga memuat `tabNotification Settings.seen` per user, jumlah Notification Log per `for_user`, `tabUser.desk_theme` user seed, dan jumlah `tabSessions` per user seed (informatif, tidak menggagalkan). OE tidak memegang kunci oracle (DB dan container sendiri) tetapi tetap memakai server MariaDB 3320 bersama |
| M5-D22 | **File bersama per gerbang** (pola M4-D22). (a) Baris registri multi-tahap (M5-D19 b) dan teks `THIRD_PARTY_NOTICES.md` ditulis tahap di bagian "Registri" dan "Notice" handoff, lalu diterapkan agen gerbang dalam satu commit `-s G<n>`. (b) Baris `docs/upstream-map.md` ditulis di bagian "Upstream map" handoff, digabung gerbang (gelombang 1–4) dan S26 (gelombang 5). (c) ORCH meregenerasi `docs/m5/owners.tsv` di setiap gerbang, hanya berisi tahap gelombang aktif ditambah `G<n>`. Path yang dimiliki tahap gelombang aktif tidak diberikan ke `G<n>-fix`: temuan di path itu ditulis sebagai permintaan di handoff tahap pemilik (masuk syarat selesainya) atau dikerjakan `G<n+1>`. (d) `docs/m5/interfaces.md` milik ORCH sesudah S1. (e) `Cargo.toml`, `Cargo.lock`, `deny.toml`, `docs/deps.md` hanya S1 di gelombang 1, lalu ORCH (permintaan lewat handoff). (f) Skrip bersama yang mungkin sedang dijalankan agen lain (bagian 9) disunting baca-ubah-`mv` di dalam `flock target/locks/<nama>.lock`: berkas working tree dibaca ulang di dalam kunci dan hanya hunk sendiri yang diterapkan |
| M5-D23 | **DoD dicek mesin.** (a) S24 menulis `scripts/check-m5-docs.sh [--final] [--self-test]` (pola `check-m4-docs.sh`): bagian wajib `docs/m5/report.md`, status acceptance 1–5, angka registri dan aturan 7b, errata E-22, ADR 0003 (pengecualian baru bila U4 a diterima), `CLAUDE.md`, isian "diisi S26b" menurut baris `Status dokumen` (draf, pra-stempel, final); dipasang di tahap `rust` bila `MILESTONE ≥ M5`. Tambahan: **mode kerangka** selama `report.md` belum ada (M5-D3; baris `rust:check-m5-docs kerangka`, ditolak `--final`); `--final` mencocokkan tiga stempel di laporan dengan tiga baris `full ok` berturut-turut di `target/ci/history.tsv` untuk rev yang sama, masing-masing ≤ 2.700 detik, `KARAT_MILESTONE=M5`, tanpa baris `rust:uji-db dilewati`, dan dengan baris `acceptance:<n> ok` untuk 1–5 di ketiga run; bagian M5 `CHANGELOG.md` memuat setiap ID FR M5 (FR-DESK-7..9, FR-DB-8, FR-JOB-1..3, FR-AUTH-6/7, FR-CLI-1 (U7), FR-CLI-5/9/10); `docs/upstream-map.md` memuat path upstream daftar gaps G8; selama U8 b–d belum dijawab, status acceptance 2/3/5 wajib ditulis "lulus menurut tafsir U8 b–d, menunggu user". (b) `todo_registry` diperluas S24 ke `oracle/scripts`, `oracle/apps/karat_fixtures`, dan `e2e/scripts`. (c) Commit stempel S26b sesudah tiga run hanya menyentuh `docs/`, `CHANGELOG.md`, dan `CLAUDE.md`; laporan mencatat `git diff --name-only <rev_ci>..HEAD`, lalu `scripts/ci.sh rust` untuk HEAD akhir |
| M5-D24 | **Disk, build, binary, memori** (pola M4-D24; disk root ±11 GB bersama Postiz, n8n, dtamu; RAM 15,9 GB dengan swap ±5,7 GB sudah terpakai sebelum M5). Memori: semafor `scripts/res-lock.sh` (OE ≤ 2 serentak, Playwright ≤ 2, build release `/mnt` eksklusif) dengan ambang available ≥ 3 GiB dan laju swap-in ≤ 512 halaman/detik (selisih `pswpin` `/proc/vmstat` dalam sampel 2 detik; swap terpakai hanya dicetak, K-M5-4 14 Des 2026 menggantikan ambang awal "swap terpakai < 6 GB"), `CARGO_BUILD_JOBS=4` bagi agen tahap, dan batas 7 agen pelaksana per gelombang termasuk `G<n>-fix` (bagian 9 "Sumber daya host"). Agen tahap tidak menjalankan `scripts/prune-target.sh` atau `cargo clean`; bila `df -h /` < 8 GB lapor ke ORCH, bila < 6 GB berhenti membangun; ORCH memangkas hanya di gerbang tanpa build berjalan. Tidak ada target dir, `target/release`, atau salinan repo di disk root; build release hanya di `/mnt/01DBBA1D2B3C1F60/karat-release` (S25, S26b). Binary yang dipakai uji panjang disalin ke scratch tahap (bila `df -h /` < 8 GB: ke `target/run-<tahap>/` di `/home`) supaya build agen lain tidak menggantinya di tengah run; salinan dihapus di akhir. Bila agen bekerja pada salinan source, `CARGO_TARGET_DIR` terpisah di bawah `/home/erpnext/karat/target/<tahap>-copy`, dihapus di akhir. Data terbangkit besar (zxcvbn ±800 KB) di-commit sekali, bukan dibangkitkan di CI |

## 3. Tahap

### 3.1 Ringkasan

Ukuran: **S** < 500 baris produksi, **M** 500–1.500, **L** 1.500–2.500, **XL** > 2.500. Uji, YAML, JSON/data terbangkit,
Python fixture, dan TS spec tidak dihitung. Angka per tahap di bagian 8.

| ID | Judul | Gelombang | Ukuran | Bergantung pada | Paralel dengan |
| --- | --- | --- | --- | --- | --- |
| ORCH | Bootstrap: dokumen M5, `owners.tsv`, bawaan `commit-own.sh`, alat laporan, semafor sumber daya (`res-lock.sh`), sisa riset, daftar periksa review pembuka | pra | S | penerimaan rencana | review pembuka (dua reviewer, baca saja) |
| S1 | Kontrak M5, kerangka lintas tahap, DEV-46, O2, dependency, verifikasi review pembuka (sasaran ≤ 1,5 jam) | 1 | S | bootstrap, review pembuka; commit pertama S2/S3 (OE dan pagar) untuk verifikasi skenario | S2–S7 |
| S2 | Harness I: pagar oracle hidup, `.dirty`, `oracle-sandbox.sh` (OE serve/worker/socketio, detak), reset sadar-skema, dbdiff skema, MyISAM, pemulihan cepat (O1), penjaga | 1 | M–L | S1 (kerangka), S3 (commit pertama: `ddl:`) | S1, S3–S8 |
| S3 | Harness II: target OE dan pagar runner, runner (`ddl:`, `--check`), O3, O7, kerangka O8, W7, mode laporan `@M5`, helper E2E, baris acceptance `history.tsv`, `ci-stats.py` | 1 | M | S1, S2 (commit pertama: `SchemaDump`) | S1, S2, S4–S8 |
| S4 | Fixture v5: app, seed, `verify-v5.sql`, uji kering, prosedur jendela G1 | 1 | M (non-Rust) | U1 | S1–S3, S5–S8 |
| S5 | Jobs I: kontrak antrean (J0), `KARAT_JOBS_BACKEND` inline, kerangka CLI dan `SiteRunner`, `update_site_config` | 1 | M | S1 (kerangka) | S1–S4, S6–S8 |
| S6 | zxcvbn (`karat-zxcvbn`), kebijakan password, `test_password_strength`, property password | 1 | L | S1 (anggota workspace) | S1–S5, S7, S8 |
| S7 | Infrastruktur dokumen dan cache: `init`, onload, child dan field virtual, `add_seen`/`add_viewed`, pagar `doc_events` DocType M5, Permission Log umum, invalidasi, uji dua `AppState`, `get_open_count` | 1 | L | S1 (kerangka) | S1–S6, S8 |
| S8 | Auth II: tracker login, `rate_limit`, `conf.rate_limit`, `ignore_save_passwords`, `get_password` | 1 (slot S1, mulai sesudah S1 selesai) | M | S1 (kerangka `RateLimit`), commit pertama S2/S3 (OE) | S2–S7 |
| S3b | CI O4: konkurensi sisi A/B oracle vs Karat, `DIFFTEST_SERIAL_SIDES`, pengukuran tahap `rust`, pemindahan uji DB berat ke tahap latar (bersyarat) | 2 | M | G1, S3 | S9–S15 |
| S9 | Error Log penuh, `log_error`, Error Log 5xx, global search, System Settings dan Website Settings | 2 | M–L | G1, S5, S7, S2 (W4) | S10–S15 |
| S10 | Jobs II: antrean Redis, worker at-least-once, `karat worker`, migrasi DEV-29, peralihan `KARAT_JOBS_BACKEND`, worker di harness | 2 | XL | G1, S5, S3 (hook `jobs_karat.rs`) | S3b, S9, S11–S15 |
| S11 | Jobs III: cron (croniter), Scheduled Job Type, Scheduled Job Log, metode scheduler | 2 | L | G1, S5, S7 (field virtual) | S9, S10, S12–S15 |
| S12 | Customize I: schema sync dan DDL (`karat-db/src/schema`, `updatedb`) | 2 | L | G1, S1, S7 (cache) | S9–S11, S13–S15 |
| S13 | Customize II: validasi DocType, predikat Unicode, manifest `dir()` | 2 (slot pertama yang kosong) | M | G1 | S9–S12, S14, S15 |
| S14 | Timeline I: DocShare dan share, ToDo dan assign, Notification Log, follow, hook `collab` | 2 | L | G1, S5, S7 (pagar `doc_events`, `add_seen`), S9 (commit pertama), S10 (`karat worker`, `KaratJobsProbe`), S1 (`name_comparable`) | S9–S13, S15 |
| S15 | Users I: metode baca, Permission Manager, Custom DocPerm, endpoint baca User Permission, query | 2 | L | G1, S7 | S9–S14 |
| S16 | Customize III: Custom Field, Property Setter, Customize Form, endpoint bantu, `rename_fieldname`, spec acceptance 1 | 3 | L | G2, S12, S13, S9 | S17–S21 |
| S17 | Users II: controller User, Role, Has Role, Contact, `impersonate`, User Invitation | 3 | L | G2, S6, S7, S8, S9, S10, S14 | S16, S18–S21 |
| S18 | Users III: User Permission, endpoint akun dan password, `/update-password`, My Settings, spec acceptance 2 | 3 | M–L | G2, S15, S17 (commit controller), S8 | S16, S17, S19–S21 |
| S19 | Timeline II: Comment penuh, mention, markdown2, docinfo, Tag, Like, `get_next`, baca notifikasi, spec acceptance 4 | 3 | L | G2, S14 | S16–S18, S20, S21 |
| S20 | Jobs IV: scheduler, `karat schedule`/`dev`/`scheduler`, job terjadwal, Submission Queue, uji acceptance 3, uji `karat dev` | 3 | L | G2, S10, S11, S9 | S16–S19, S21 |
| S21 | CLI I: backup, restore, partial-restore, enkripsi, mode baca-saja maintenance | 3 | L | G2, S5, S7, S2 (sandbox) | S16–S20 |
| S22 | CLI II: perintah admin, `/backups`, metode page backups, `acceptance5.sh`, tahap `backup-rt` | 4 | L | G3, S21, S17, S20 | S23–S25 |
| S23 | `dateutil`, `sqlparse.format`, regex Python redirect (U3) | 4 | L | G3, S9 (Website Settings) | S22, S24, S25 |
| S24 | Integrasi acceptance M5: E2E dua target, sapuan A7, aturan 7b, `check-m5-docs.sh`, audit method | 4 | M | G3, S16–S21 | S22, S23, S25 |
| S25 | Persiapan bench M5: titik T11/T12, memori M5a–M5d | 4 | S | G3, S20 | S22–S24 |
| S26 | Penutupan M5: laporan, bench resmi, tiga run, commit stempel (S26a ‖ G4-fix, lalu S26b) | 5 | S | G4, keputusan bagian 1 | G4-fix (S26a) |

Kebutuhan agen per gelombang (M4: 5–7 agen pelaksana ditambah reviewer di gerbang). Tidak ada agen tahap yang hidup
melintasi gerbang; serah terima lewat `docs/m5/handoff-sNN.md`.

- **Pra-gelombang: 3 agen**: bootstrap `-s ORCH` ditambah dua reviewer review pembuka (≤ 90 menit, baca saja, tanpa OE).
  Reviewer menulis temuan mentah ke `docs/m5/review-g0.md`.
- **Gelombang 1: 7 agen serentak** (S1–S7). S8 mengambil slot S1 sesudah S1 selesai (sasaran ≤ 1,5 jam). Batas 7 agen
  berlaku untuk semua gelombang, termasuk `G<n>-fix` (bagian 9 "Sumber daya host").
- **G1**: agen gerbang (jendela fixture v5 dengan prosedur `docs/m5/handoff-s04.md`), lalu 5 reviewer dan verifikasi.
- **Gelombang 2: 7 slot**. S9, S10, S11, S12, S14, S15, dan S3b mulai serentak. S13, lalu G1-fix, mengambil slot pertama
  yang kosong; S3b berukuran M dan biasanya selesai pertama. ORCH boleh menukar urutan S13 dan G1-fix. Temuan G1 kelas
  blocker sudah diperbaiki agen gerbang sebelum gelombang 2 mulai (M5-D20).
- **Gelombang 3: S16–S21 ditambah tiga agen perbaikan G2** (K-M5-30, pola K-M5-21): `G2-fix` (keamanan dan paritas:
  G2D-1 lebih dulu, lalu G2E-1/2, G2D-2/3, G2C-1, strip login, uji A4 sisa), `G2-fix-b` (schema dan antrean: G2B-2/1/3
  sebelum S16 menambah jalur DDL, lalu G2A-1..4, `truncate.lua`), dan `G2-fix-c` (CI dan harness: O2b `ciopt`
  karena M5-D4 dipicu G2, `scheduled_job_type_stop`, runner OE realtime dan `redis_check`, G2C-2, `oracle-sandbox.sh`,
  `karat-env.sh`, rentang port OE). Maksimal 6 agen serentak di workflow (keputusan ORCH sesudah G2; batas 7 agen bagian 9
  tetap batas atas); agen yang menunggu slot mulai begitu satu agen selesai. Semula plan
  menulis 7 agen (S16–S21 dan G2-fix) dengan `G2-fix-c` sesudah G2-fix atau satu tahap selesai.
- **Gelombang 4: S22–S25 ditambah tiga lajur perbaikan G3** (K-M5-47): `G3-fix-u` (akun dan Desk: G3B-1, G3B-2,
  G3C-2, G3C-1, G3C-3, usulan G3-fix-a `masked_fields`, K-M5-45 a-c), `G3-fix-j` (CLI, scheduler, core: G3D-1,
  G3E-1..3, G3A-1, K-M5-45 e), dan `G3-fix-h` (harness dan CI: G3A-2, K-M5-45 d, O5, usulan G3-fix-b, E11). Keempat
  major review G3 menjadi butir pertama lajurnya dan wajib mendarat sebelum G4. Paling banyak 2 agen serentak
  (permintaan user 18 Des, systemd-oomd; perintah berat lewat `scripts/heavy.sh`, K-M5-59); urutan antrean G3-fix-u,
  G3-fix-j, S23, G3-fix-h, S22 (sesudah G3-fix-j selesai, karena `restore.rs`/`mariadb.rs` dipakai `acceptance5.sh`),
  S25, S24 (terakhir, sesudah semua). Semula plan menulis 5 agen (S22–S25 dan G3-fix).
- **Gelombang 5** (K-M5-79, ORCH pasca-G4 20 Des 2026): tiga lajur perbaikan review G4 `G4-fix-h` (harness dan CI:
  K-M5-73, K-M5-74, K-M5-77), `G4-fix-u` (akun dan Desk: K-M5-69, K-M5-71, K-M5-72, K-M5-75, K-M5-63 b dan d,
  `view_log.deferred_insert` S-DOC-10), dan `G4-fix-j` (website, core, CLI: K-M5-68, K-M5-76, K-M5-63 a dan c),
  ditambah S26a (dokumen; hunk `check-m5-docs.sh` dan ADR 0003, K-M5-78). Paling banyak 2 agen serentak; G4-fix-h dan
  G4-fix-u lebih dulu, lalu G4-fix-j dan S26a mengisi slot kosong. Semua major dan minor review G4 mendarat sebelum
  gladi ulang G4 di jendela gerbang (K-M5-67); sesudah gladi ulang lulus, S26b (perbaikan integrasi kecil bertag G5).
  Semula plan menulis "S26a paralel dengan G4-fix, lalu S26b".
  Gelombang 5b (K-M5-82, K-M5-83, ORCH pasca-gladi 20 Des 2026): gladi ulang G4 partial, jadi verifikasi adversarial
  perbaikan gelombang 5 (lensa P dan W), lalu lajur G4-fix-h (G4-C `settle`, batas waktu tahap latar `ci.sh`), G4-fix-j
  (hunk `cint`), dan perbaikan hasil verifikasi menurut aturan rute K-M5-83, lalu gladi ulang ke-2 (paling banyak tiga
  run), lalu S26b.
- **Reviewer**: 2 di review pembuka, 4–5 per gerbang G1–G4.

### 3.2 Rincian tahap

Setiap tahap mengikuti alur CLAUDE.md:

1. Skenario dan spec ditulis dulu; skenario harus lulus self-check dan gagal di Karat. Setiap skenario `write/**` dan
   `desk/**` baru (shared maupun `reset`) dan setiap langkah negatif baru di `read/**` di-self-check pertama kali di OE,
   dengan dbdiff OE vs pristine yang hanya memuat dokumen `e2e-`/`research-m5-`. Sesudah itu baru boleh ke oracle hidup
   di bawah kunci bersama (pelajaran insiden seed S9 M4, `docs/m4/handoff-s09.md:131-150`).
2. Lalu kode, lalu unit test dan uji DB.
3. Tahap berakhir dengan syarat berikut:
   - `make check` dan `cargo deny check` hijau;
   - skenario miliknya hijau oracle vs Karat dengan DB pribadi (`--karat-url` ke port tahap); skenario `isolation:
     reset` dan `ddl: true` miliknya lulus terhadap OE dan diserahkan ke jendela gerbang;
   - baris stub, DEV, dan errata miliknya diperbarui; perubahan baris registri multi-tahap, notice, dan upstream map
     ditulis di handoff (M5-D22);
   - commit per FR lewat `scripts/commit-own.sh`, menyebut ID FR dan `path:fungsi` upstream;
   - bagian "Progres" handoff mutakhir (M5-D7) dan pembersihan bagian 9 dikerjakan.

"Pemilik" berarti hanya tahap itu yang mengedit path tersebut selama gelombangnya. Tahap lain yang perlu perubahan di
sana meminta lewat orchestrator, kecuali baris registrasi, baris `mod`, dan hunk yang disebut di tabel bagian 9
(`--patch`).

#### Pra-gelombang: bootstrap ORCH

- Commit `docs/m5/*.md` riset, `gaps.md`, dan dokumen ini (versi yang diterima).
- `docs/m5/owners.tsv` berisi baris pra-gelombang, gelombang 1, dan reviewer review pembuka (M5-D22 c).
- `scripts/commit-own.sh` dengan bawaan `docs/m5/owners.tsv` (M5-D6) dan kasus uji baru di `commit-own-test.sh`.
- `docs/m5/handoff-keputusan.md` (baris workflow perencanaan `wf_ce175b7a-ff8` dan sesudahnya) dan
  `docs/m5/workflows.tsv` (peta workflow → milestone untuk alat biaya; baris M0–M4 dari
  `docs/m4/handoff-keputusan.md`).
- `scripts/report/{cost.py,loc.py}` dipindah dari scratch M4 tanpa nilai lokal tertanam (U9), plus
  `scripts/report/test-cost.sh` dengan JSONL sintetis (dedupe `message.id`, kompaksi per `requestId`, titik potong,
  gabungan interval).
- Daftar periksa review pembuka (dua lensa, ≤ 15 butir per lensa; bagian 7) di kepala `docs/m5/review-g0.md`. Sesudah
  itu dua reviewer review pembuka dijalankan paralel dengan sisa bootstrap:
  - lensa A: carry-over keamanan dan kelas nama bukan str;
  - lensa B: sapuan Desk E-15 dan daftar tombol M5;
  - port `19601`/`19602`, DB `karat_m5r01`/`karat_m5r02`, baca saja, tanpa OE;
  - temuan mentah ditulis ke `review-g0.md` bagian "Temuan mentah" dan diverifikasi S1.
- `scripts/res-lock.sh` dan uji kecilnya (bagian 9 "Sumber daya host"): semafor `flock` di `target/locks/` untuk OE ≤ 2,
  Playwright ≤ 2, dan build release eksklusif. Sebelum memberi slot, skrip memeriksa `available` ≥ 3 GB dan swap
  terpakai < 6 GB (kriteria bootstrap; sejak 14 Des 2026 diganti K-M5-4: available ≥ 3 GiB dan laju swap-in ≤ 512
  halaman/detik, bagian 9 "Sumber daya host").
- `commit-own.sh` menerima nama tahap `S3b` dan `G<n>-fix-<huruf>` (kasus uji di `commit-own-test.sh`).
- Pembersihan sisa riset G11 dan container `karat-m4-s02-fx-redis` (M5-D8); yang ditolak izin masuk daftar tindakan
  manual. Bila `karat-m5r7-oe` masih mendengar di `0.0.0.0:18798` (salinan oracle terbuka ke semua antarmuka host;
  tercatat 14 Des 2026) dan tidak bisa dihentikan, ORCH melaporkannya ke user sebagai tindakan segera.
- Cek bersih bagian 9 ("Mulai dari tree bersih").
- Syarat selesai: `make check`, `scripts/commit-own-test.sh`, `scripts/report/test-cost.sh`, dan `scripts/res-lock.sh
  --self-test` hijau; tree bersih; kedua reviewer selesai atau dihentikan pada batas 90 menit.

#### S1 Kontrak M5, kerangka lintas tahap, DEV-46, O2, dependency, verifikasi review pembuka (S)

- **Kontrak**: `docs/m5/decisions.md` (bagian 2 yang diterima, alokasi ID bagian 4.2 dan 6) dan `docs/m5/interfaces.md`
  (M5-D1). Sesudah S1 selesai, `interfaces.md` milik ORCH.
- **DEV-46** (K-GATE2-10, auth.md 7.1): helper `karat_doc::naming::name_comparable(meta, name)` (Str sah; Int sah hanya
  untuk DocType autoincrement; lainnya tidak). Dipanggil `delete_doc` per nama sebelum `exists`: tidak sebanding →
  `tracing::warn!` lalu `Deleted::Missing` bila `ignore_missing`, selain itu `DoesNotExistError` tanpa pesan, tanpa SQL.
  Menutup `delete_items` (langsung dan job `delete_bulk`), `frappe.client.delete`, dan elemen list `delete_doc_json`.
  `validate.rs:save_passwords_doc` mengikat bentuk teks nama untuk `DELETE __Auth` pada DocType ber-`name` teks.
  Baris `docs/deviations.md` DEV-46 (perilaku, jalur, bukti, uji); komentar `delete_name` diperbarui.
- **O2** (M5-D4): `[profile.dev.package.*]` opt-level 3 untuk `sha2`, `hmac`, `pbkdf2`, `digest`, `block-buffer`,
  `crypto-common`, `hybrid-array`, `cpufeatures`, `typenum`, dan opt-level 2 untuk `karat-auth`; hash pbkdf2 identik
  (uji unit), durasi login dicatat di handoff.
- **Dependency** (S1 satu-satunya pengubah di gelombang 1, lalu ORCH): anggota workspace `crates/karat-zxcvbn` (kerangka
  kosong, diisi S6) di commit pertama; `rpassword` dan `fancy-regex` (bila U6/U3 diterima; `fancy-regex` dipakai S23);
  bagian baru "Biner eksternal" di `docs/deps.md` (`mariadb-dump`/`mysqldump`, `mariadb`/`mysql`, `tar`, `gpg`); entri
  `flate2` untuk `karat-cli`; `deny.toml`. Sesudah commit dependency satu build workspace dan `du -sh target`, `df -h /`
  di handoff (M5-D24).
- **Notice** (K-GATE2-14): inventaris pustaka yang perilakunya ditiru tetapi belum disebut ADR 0006 (gunicorn, nginx,
  MarkupSafe, PyPika, RQ, dan lainnya) di `docs/m5/handoff-s01.md`, dengan usulan notice per butir; penerapan oleh G1.
- **Kerangka lintas tahap** (M5-D1; commit kedua ≤ 1 jam sesudah mulai, tanpa perubahan perilaku):
  - varian `AfterCommit::{Enqueue, Invalidate}` dan lengannya di `crates/karat-core/src/after_commit.rs` dan
    `crates/karat-http/src/after_commit.rs`; lengan memanggil fungsi di modul baru
    `crates/karat-http/src/after_commit_jobs.rs` (milik S5) dan `crates/karat-http/src/after_commit_cache.rs` (milik S7)
    dengan badan no-op/D-4;
  - `crates/karat-core/src/jobs.rs` (tipe; `JobQueue` bawaan D-4) dan `Ctx::enqueue` (D-4) di `ctx.rs`;
  - `JobSpec`, `Registry::job`/`get_job` (kosong), dan `MethodSpec::rate_limit: Option<RateLimit>` (`None`) di
    `crates/karat-http/src/registry.rs`;
  - metode bawaan `DocController::{init, perm_log_options, db_insert}` di `crates/karat-doc/src/controller.rs`, kerangka
    `crates/karat-doc/src/virtuals.rs`, dan `DocFlags::ignore_save_passwords` di `flags.rs` (diabaikan);
  - `make check` hijau; diumumkan di "Progres" `handoff-s01.md`. S5, S7, dan S8 tidak menyunting berkas itu sebelum
    commit ini masuk.
- **Review pembuka** (M5-D20; dijalankan pra-gelombang): S1 memverifikasi temuan mentah di `docs/m5/review-g0.md`
  (CONFIRMED, PLAUSIBLE, atau ditolak), menulis putusan dan pemilik, memperbaiki temuan kecil di path miliknya, dan
  menyerahkan sisanya ke tahap pemilik (handoff) atau M7.
- **Pemilik**: `docs/m5/{decisions.md,interfaces.md,handoff-s01.md,review-g0.md}`; `Cargo.toml`, `Cargo.lock`,
  `crates/*/Cargo.toml` (baris dependency), `crates/karat-zxcvbn/Cargo.toml` dan `src/lib.rs` (kerangka), `deny.toml`,
  `docs/deps.md`; kerangka lintas tahap (sekali, sebelum pemilik modul menyuntingnya:
  `crates/karat-core/src/{after_commit.rs,jobs.rs,ctx.rs}`,
  `crates/karat-http/src/{after_commit.rs,after_commit_jobs.rs,after_commit_cache.rs,registry.rs}`,
  `crates/karat-doc/src/{controller.rs,virtuals.rs,flags.rs}` beserta baris `mod`); `crates/karat-doc/src/delete.rs`,
  `crates/karat-doc/src/naming/mod.rs` (hunk `name_comparable`), `crates/karat-doc/src/validate.rs` (hunk `__Auth`,
  `--patch`); `crates/karat-doc/tests/delete_db.rs` (hunk); `docs/deviations.md` baris DEV-46;
  `scenarios/write/delete/non_str_name.yaml`, `scenarios/write/bulk/delete_items_bool_name.yaml`.
- **Port/DB**: 19301, `karat_m5s01`.
- **Skenario**: `write/delete/non_str_name` (baru, `reset`: `frappe.client.delete` JSON `name: 0`, `delete_items
  "[false]"`, KT AutoInc nama int identik, `name: 1.0`), `write/bulk/delete_items_bool_name` langkah 4 `deviation:
  DEV-46`.
- **Syarat selesai**:
  - `make check` dan `cargo deny check` hijau; kerangka lintas tahap masuk ≤ 1 jam;
  - uji DB DEV-46 (tanpa SQL untuk nama bukan str, job `delete_bulk` ikut, `__Auth` mengikat teks);
  - kedua skenario lulus terhadap OE (target OE dan pagar dari commit pertama S2/S3) dan oracle vs Karat pribadi; bila
    commit pertama S2/S3 terlambat, S1 menyelesaikan bagian lain dan menunggu, tidak menebak;
  - `review-g0.md` ber-putusan; sasaran durasi ≤ 1,5 jam (S8 menunggu slot ini).
- **FR**: kontrak; Gate 2 K-GATE2-10, K-GATE2-12 (O2), K-GATE2-14.

#### S2 Harness I: reset sadar-skema, dbdiff skema, MyISAM, pemulihan cepat, penjaga, sandbox (M–L)

- **Commit pertama (≤ 1 jam, sebelum S1/S8 menjalankan skenario `reset`)**:
  - pagar oracle hidup M5-D18 (h) butir 1 di `harness.sh` (`restore_oracle` → `return 1` di luar jendela) dan
    `fsrestore.rs`;
  - penanda `.dirty` (M5-D5 k) di `oracle_window_begin`, `oracle_lock_shared`, dan `acquire_shared`;
  - `oracle-sandbox.sh` v0: `serve` lewat gunicorn 127.0.0.1, `heartbeat`, `down`, regex nama DB, `port_in_use`;
  - tipe `SchemaDump`/`SchemaDelta` (dipakai S3).
- **Skema** (`crates/karat-difftest/src/schema.rs`, baru): `SchemaDump::load(pool, db)` dari `information_schema`
  (TABLES: engine, row format, collation, create options, comment; COLUMNS: posisi, tipe, nullable, default, charset,
  collation, key, extra, comment; STATISTICS: index, urutan, kolom, unique, sub_part, tipe), nama DB dinormalisasi,
  `diff(a, b) -> Vec<SchemaDelta>`. Subperintah `karat-difftest schema --oracle-db … --karat-db … [--pristine]`.
- **Reset sadar-skema** (`dbdiff.rs`, H-C1/K-AC-3, satu implementasi dengan O1): `plan_reset(now, pristine) ->
  Vec<TableAction>` (fungsi murni; `Skip`, `Dml`, `Rebuild`, `Sequence`, `Fail(alasan)`) dan eksekutor (rebuild =
  `DROP TABLE` + `CREATE TABLE … LIKE <pristine>` + `INSERT … SELECT` di luar transaksi DML; sequence `ALTER SEQUENCE …
  RESTART WITH`); tabel di luar pristine, tabel hilang, atau objek non-tabel = `Fail` (DocType baru = M6); verifikasi
  akhir checksum dan sidik skema. Subperintah `karat-difftest reset-db --target <db> [--pristine <db>] [--verify-only]
  [--manifest <f>]`. Sesi admin harness memakai `lock_wait_timeout` terbatas (bukan sesi Karat).
- **dbdiff skema dan MyISAM**: dbdiff penuh (titik utama dan segmen sebelum reset) ikut membandingkan skema (index tidak
  mengubah `CHECKSUM TABLE`); W4: `Snapshot::begin` membaca isi "sebelum" tabel non-InnoDB saat `begin` (ci.md 7.6).
  W4 berjalan dalam mode laporan sampai G2 (`DIFFTEST_MYISAM=report|gate`; baris `difftest:myisam laporan` ditulis
  lewat S3), lalu bergerbang sesudah aturan Error Log S9 masuk. Aturan tambahan untuk penulis Error Log M3/M4 yang sudah
  ada hanya untuk nilai yang terbukti acak per tulis.
- **O1** (`scripts/harness.sh`): `restore_oracle` = `kill_idle_trx` → `reset-db` → bila gagal pemulihan penuh lama dan
  baris `restore:cadangan <alasan>`; `restore_karat_db` sama untuk DB Karat yang ada; `ensure_pristine_db` menulis
  `fixtures/pristine-v4.sums` (checksum + sidik per tabel), dicek di awal run; `kill_idle_trx` dipanggil juga sebelum
  skenario `ddl: true`.
- **Penjaga** (`guard.rs`, M5-D21): seed memuat `_liked_by`, `_comments`, `_user_tags`, `_assign` (C-3); `counters`
  menambah jumlah Custom Field, Property Setter, User, Role, Has Role, User Permission, Custom DocPerm, dan sidik skema
  `tabKT*` (H-C8); kolom `tabNotification Settings.seen`, jumlah Notification Log per `for_user`, `tabUser.desk_theme`,
  dan jumlah `tabSessions` per user seed (informatif) (M5-D21).
- **Sandbox** (`scripts/oracle-sandbox.sh`, baru; faktor dari `roundtrip.sh`; C10):
  - mode `serve` (gunicorn `127.0.0.1` atas pembungkus `application_with_statics`, aset `var/assets` baca saja),
    `worker`, `socketio`, `exec`, `backup`, `restore`, `heartbeat`, `down`;
  - aturan M5-D18: port dari env, `port_in_use`, bind 127.0.0.1 diperiksa `ss`, penjaga detak 900 detik, nama container
    per tahap, regex nama DB, tanpa `public/`/`private/` dari host, `--rm`, user DB bukan root, pembersihan user `@'%'`
    dan `@'10.0.2.1'`. `scripts/roundtrip.sh` memakai sandbox; langkah 1 membandingkan skema `karat_difftest`
  dengan skema DB oracle sesudah suite yang sama (`DIFFTEST_ORACLE_DB`), bukan pristine (H-C5); `schema-noop` (H-C4:
  `MariaDBTable(dt).validate(); alter()` direkam tanpa dieksekusi untuk semua DocType) di container yang sama.
- **Skenario harness** (`ddl: true`, `reset`, di DocType v4 sampai G1): `write/harness/ddl_reset`, `ddl_reset_after`,
  `ddl_index` (hanya index berubah: skema menangkap, checksum tidak), `ddl_modify` (`MODIFY` tanpa ERROR 1412).
- **Uji**: `plan_reset` enam kasus; `tests/dbdiff_db.rs` (sisip baris, ADD COLUMN, ADD INDEX, MODIFY, tabel ekstra →
  dua pertama pulih, yang terakhir gagal dan memicu cadangan; MyISAM tertangkap); uji mutasi (lewati satu tabel →
  `--verify-only` gagal).
- **Pemilik**: `crates/karat-difftest/src/{schema.rs,dbdiff.rs,guard.rs,cmd_db.rs}` (baris registrasi subperintah di
  `main.rs`), `crates/karat-difftest/src/fsrestore.rs` (hunk `.dirty` dan pagar),
  `crates/karat-difftest/tests/{dbdiff_db.rs,fsrestore_lock.rs}`, `scripts/harness.sh`, `scripts/roundtrip.sh`,
  `scripts/oracle-sandbox.sh`, `fixtures/pristine-v4.sums`, `scenarios/write/harness/ddl_*.yaml`, `docs/difftest.md`
  (bagian dbdiff skema, reset, sandbox).
- **Port/DB**: 19302 (OE 19702/19802/19902), `karat_m5s02`, `karat_m5s02_pristine`, `karat_m5s02_oe`.
- **Syarat selesai**:
  - semua uji di atas hijau; reset sadar-skema dan `--verify-only` lulus di DB pribadi dan OE;
  - uji pagar: tanpa token jendela, reset/flush oracle TIDAK-DIJALANKAN; `restore_oracle` gagal di luar jendela;
    `DIFFTEST_ORACLE_KIND=oe` dengan DB oracle ditolak; uji `.dirty` di `fsrestore_lock.rs`;
  - self-test sandbox: bind 127.0.0.1, detak kedaluwarsa (interval uji pendek), regex DB, nama container ganda ditolak,
    port bentrok gagal cepat; mode `worker` dan `socketio` OE melayani satu job dan satu koneksi socket.io;
  - empat skenario harness lulus self-check OE; durasi `restore_karat_db` lama vs baru dicatat di handoff.
- **FR**: harness FR-DB-8/NFR-7, K-GATE2-12 (O1, W4).

#### S3 Harness II: runner, CI, helper E2E (M)

- **Commit pertama (≤ 1 jam)**:
  - field `ddl: bool`, validasi `--check`, dan trait `SchemaDiffer` bawaan no-op (disambung ke `schema::diff` sesudah
    commit pertama S2);
  - pagar runner M5-D18 (h) butir 1–2: reset/flush oracle hanya di dalam jendela; target `DIFFTEST_ORACLE_KIND=oe`
    dengan DB, Redis TCP, dan direktori berkas OE; probe antrean OE `LLEN`/`ZCARD`;
  - `requireRestoredRun()` memeriksa token jendela (butir 3).
- **Runner dan skema skenario**: field `ddl: bool`; `--check` menolak `ddl: true` tanpa `isolation: reset`, langkah DDL
  (`save_customization`, `reset_to_defaults`, `trim_table`, insert/simpan Custom Field, Property Setter properti kolom,
  `rename_fieldname`) di skenario tanpa `ddl`, dan langkah M5-D5 c di skenario `shared`; untuk `ddl: true` isi "sebelum"
  diambil dari DB pristine dan langkah `dbdiff (skema)` memanggil `schema::diff` (S2).
- **O3**: `JobsProbe::Persistent` (`docker compose … exec -T redis-queue redis-cli` persisten, `EVAL_RO`, batas waktu,
  jatuh ke probe lama) dan memo `jobs_idle_valid` yang dibatalkan setiap request ke oracle, login/logout, reset, dan
  langkah realtime. Hook `KaratJobsProbe` (bawaan no-op) dipilih di modul kerangka
  `crates/karat-difftest/src/jobs_karat.rs` (diisi S10 tanpa menyunting `runner.rs`) dan dijalankan `tokio::join!`
  bersama probe oracle.
- **O7, O8, W7**: `prepare_pair` tanpa `FORCE` bila penanda aset/app cocok, `karat_dev` lewat `reset-db`; `run_pair`
  menjadi satu tahap depan + N tahap latar (log dan status terpisah); ringkasan TSV self-check dan kunci
  `reset_seconds`, `jobs_wait_seconds`, `end_pause_seconds`, `full_dbdiff_seconds`, `property_seconds`; baris
  `history.tsv` `difftest:restore-oracle`, `difftest:restore-karat`, `prepare:e2e-karat`.
- **Mode laporan `@M5`** di `e2e/scripts/run-tagged.sh` (M5-D3) dan uji di `scripts/ci-e2e-report-test.sh`.
- **Helper E2E** (`e2e/tests/helpers.ts`): `requireRestoredRun()`, `secondBrowser(user, url = KARAT_URL_B)`,
  `eventually(fn, {timeout: 2000, interval: 50})` (mencatat latensi ke `test.info().annotations`), `waitListLoaded()`,
  `allowSocketIo404` hanya untuk `E2E_TARGET_KIND=oe`, `dbQuery` untuk `TARGET=karat`.
- **`scripts/report/ci-stats.py`**: run per milestone, lulus/gagal per tahap, median/maks per tahap dan direktori,
  proyeksi terhadap 45 menit.
- **Baris acceptance** (data laporan, bagian 11): `ci.sh` menulis `acceptance:<n> ok|GAGAL` beserta metrik ke
  `history.tsv`. Metriknya: latensi p50/maks dari annotation `eventually`, slot I2 dan slot digabung, detik pengalihan,
  dan durasi acceptance 5. Sumbernya laporan JSON Playwright per spec, keluaran `scheduler_two_procs`, dan `backup-rt`.
  Peta spec/uji → acceptance ada di `scripts/ci-acceptance-map.tsv`; S20, S22, dan S24 menambah baris lewat `--patch`.
  Baris W4 `difftest:myisam laporan` juga ditulis di sini.
- **Pemilik**: `crates/karat-difftest/src/{runner.rs,main.rs,scenario.rs,suite.rs,oracle_jobs.rs,logattr.rs,report.rs}`,
  `scripts/{ci.sh,difftest.sh,e2e-karat.sh,ci-parallel-test.sh,ci-e2e-report-test.sh}` (gel. 1),
  `crates/karat-difftest/src/jobs_karat.rs` (kerangka gel. 1), `scripts/ci-acceptance-map.tsv`,
  `e2e/scripts/run-tagged.sh`, `e2e/tests/helpers.ts`, `e2e/playwright.config.ts`, baris `e2e` di `Makefile`,
  `scripts/report/ci-stats.py`, `docs/difftest.md` (bagian format skenario dan E2E).
- **Port/DB**: 19303, `karat_m5s03`.
- **Syarat selesai**:
  - uji runner: probe tiruan yang menghitung panggilan, memo dibatalkan request, probe macet jatuh ke cadangan,
    `--check` dengan registri skenario palsu lulus/gagal, dan pagar oracle hidup (reset tanpa token ditolak, kind `oe`
    dengan DB oracle ditolak);
  - `ci-parallel-test.sh` tiga tahap; `ci-e2e-report-test.sh`; `write/harness/settle_job` tetap lulus self-check;
  - `jobs_wait_seconds` dan durasi `prepare:e2e-karat` sebelum/sesudah O3/O7 dicatat di `handoff-s03.md` dari satu run
    self-check terhadap OE dan DB pribadi; angka otoritatif diukur G1.
- **FR**: harness; K-GATE2-12 (O3, O7, O8, W7).

#### S4 Fixture v5 (M, non-Rust)

- **Isi** U1 (F1–F12), modul `Karat Fixtures V5`, seed `kt5-*`, patch `seed_v5`. S4 mengonfirmasi rincian ke catatan
  pemilik (customize 5.4, users 5.4, timeline 5.4, auth 5.4, jobs 5.4) dan mencatat setiap pilihan di handoff.
- **Artefak**: `fixtures/verify-v5.sql` (92 cek v1–v4 + cek v5: meta DocType v5, kolom kustom F2 beserta tipe dan
  index, Property Setter, user/role/Has Role, Notification Settings user baru, dokumen timeline, counter v4 tetap;
  `JUMLAH BEDA` 0); daftar regenerasi untuk G1 (snapshot, `files.tar` dan `files-v5.sha256` bila lampiran F8 menambah
  berkas, `pristine-v5.sums`, `seed-docs.txt`, `counter-doctypes.txt --check`, `matrix/read-meta.yaml` + `gen`,
  rekaman boot, `e2e/tests/data/**`, `CLAUDE.md`, `docs/difftest.md`).
- **Uji kering** (tanpa oracle hidup): image kandidat `karat-oracle:v16.63.1-fx5rc` di `ORACLE_BUILD_DIR` (`/mnt`), DB
  `karat_m5s04_fx` dari snapshot v4, Redis sementara, container `--rm`, `bench migrate` + `worker --burst` dua kali
  independen, `verify-v5.sql` = 0, Error Log baru = 0, snapshot ke scratch; login pertama `user_sysmgr`,
  `user_follow`, `user_lockout` diperiksa tidak menulis selain sesi dan Activity Log.
- **Prosedur jendela G1** di `docs/m5/handoff-s04.md` (pola `docs/m4/handoff-s02.md` bagian 4): simpan image v4
  (`docker tag … -v4`), pemulihan v4, rebuild lapis fixture, `make oracle-up`, migrate, tunggu antrean kosong (job
  `create_contact` per user baru), verifikasi, `FORCE=1 scripts/snapshot.sh`, uji pemulihan sekali, artefak,
  `ci.sh full`, langkah akhir M5-D5 a; batal bila > 2 jam dan jalan kembali ke v4 (tag image v4, snapshot v4 dari git,
  tanpa migrate).
- **Pemilik**: `oracle/apps/karat_fixtures/**` (modul v5 dan patch), `fixtures/verify-v5.sql`,
  `docs/m5/handoff-s04.md`, `docs/difftest.md` bagian "Data fixture (snapshot v5)" (draf), skenario
  `read/fixture/v5_users.yaml` (dijalankan sesudah G1).
- **Port/DB**: 19304, `karat_m5s04`, `karat_m5s04_fx`; image kandidat dihapus di akhir S4 (G1 membangun ulang dari
  commit fixture).
- **Syarat selesai**: dua uji kering independen lulus dengan `verify-v5.sql` = 0; `counter-doctypes.txt` tidak berubah
  (v5 tanpa seri, DNR, atau autoincrement baru); prosedur jendela dan jalan kembali ditulis.
- **FR**: fixture (U1).

#### S5 Jobs I: kontrak antrean, kerangka CLI, `update_site_config` (M)

- **J0** (jobs.md 7.1): `karat_core::jobs` (tipe dan trait M5-D1 a), `Ctx::enqueue` langkah 1–13 (M5-D9 b),
  `AfterCommit::Enqueue`, `RequestHead::none()`, `Ctx::job()`/`JobInfo`, `Registry::job`/`get_job` di `karat-http`,
  runner after-commit mendorong `Enqueue` lewat `JobQueue`; `karat_jobs::testing::drain` (antrean Inline) supaya tahap
  lain bisa meng-enqueue sejak gelombang 1. Tipe dan `Ctx::enqueue` sudah ada dari kerangka S1; S5 mengisi badannya di
  `jobs.rs`, `ctx.rs` (hunk), dan `after_commit_jobs.rs`.
- **`KARAT_JOBS_BACKEND`** (M5-D9 g): bawaan `inline` (perilaku DEV-29 sekarang: eksekusi in-process sesudah commit);
  backend `redis` diisi dan dijadikan bawaan oleh S10.
- **Kerangka CLI** (cli C1): `karat-cli` menjadi lib + bin; `GlobalOpts` (`--site <s|all>`, `--sites`/`KARAT_SITES`,
  `--apps`, `--verbose`, `--force`); `get_sites` (`all`, nama, `FRAPPE_SITE`, `default_site`; `currentsite.txt` hanya
  peringatan; galat pemakaian exit 2); `SiteRunner` (M5-D15); `karat --version`.
- **`update_site_config`** (`karat_core::config`): kunci berkas `locks/site_config.lock`, koersi `"0"`/`"1"` → int,
  `"true"`/`"false"` → bool, `"None"` → hapus, tulis atomik `<f>.<pid>.tmp` dengan format `as_json`, `copymode`; varian
  global `common_site_config.json`.
- **Pemilik**: `crates/karat-core/src/{jobs.rs,request.rs (hunk RequestHead::none),config.rs (hunk)}`,
  `crates/karat-core/src/ctx.rs` (hunk `enqueue`), `crates/karat-http/src/registry.rs` (hunk isi registri job,
  `--patch`), `crates/karat-http/src/after_commit_jobs.rs` (gel. 1),
  `crates/karat-jobs/**` (gel. 1: `lib.rs`, `testing.rs`, `Cargo.toml` tanpa dependency baru), `crates/karat-cli/src/**`
  (gel. 1, kecuali modul perintah tahap lain), `docs/m5/handoff-s05.md`.
- **Port/DB**: 19305, `karat_m5s05`.
- **Syarat selesai**: uji unit `enqueue` (dedup saat dipanggil, `QueueOverloaded`, `validate_queue`, after-commit
  dibuang saat rollback, `now=True`), uji `update_site_config` (koersi, atomik, format) terhadap golden [C] cli 3.4,
  `karat --help` tetap memuat `serve`; `karat serve` tidak berubah perilaku (suite M4 hijau di DB pribadi).
- **FR**: FR-JOB-1 (kontrak), FR-CLI-5/9/10 (kerangka).

#### S6 zxcvbn dan kebijakan password (L)

- **`crates/karat-zxcvbn`** (port zxcvbn-python 4.5.0, MIT): `matching` (kamus, l33t, spasial, ulang greedy/lazy tanpa
  regex backreference, urutan, regex, tanggal dengan `REFERENCE_YEAR` 2017, `DATE_MIN_YEAR` 1000, `DATE_MAX_YEAR` 2050),
  `scoring`, `time_estimates`, `feedback`; data `frequency_lists`/`adjacency_graphs` dibangkitkan sekali dari container
  oracle oleh `scripts/gen-zxcvbn-data.sh` (sha256 dicatat).
- **Kebijakan** (`karat-auth/src/password_policy.rs`): `test_password_strength` (allow_guest, semua method; `{}` bila
  kebijakan mati; `user_data` dari user sesi; Guest `("Guest", None, None, <email>, None)`; pemotongan 128; keluaran
  bentuk dict Python dengan repr float dan `calc_time`), `get_feedback` frappe, `handle_password_test_fail`.
- **Property** `karat-difftest --property-password N [--seed HEX]` (`property_password.rs`, baris registrasi di
  `main.rs`): korpus terbangkit (kamus, l33t, tanggal, keyboard, ulang, urutan, Unicode, > 128) sebagai Guest dan dua
  user; seluruh body dibandingkan kecuali `calc_time`; baca saja, aman di oracle hidup dengan kunci bersama.
- **Skenario/spec**: `read/auth/password_strength` (shared); `e2e/tests/desk-password.spec.ts` (`@M5`, kedua target,
  Administrator, tanpa simpan di oracle hidup: mengetik di field Password KT Types tanpa dialog galat, indikator "Weak"
  dan "Excellent").
- **Notice** zxcvbn-python dan Dropbox lewat handoff (G1).
- **Pemilik**: `crates/karat-zxcvbn/**`, `crates/karat-auth/src/password_policy.rs` (+ baris `mod`),
  `crates/karat-difftest/src/property_password.rs`, `scripts/gen-zxcvbn-data.sh`,
  `scenarios/read/auth/password_strength.yaml`, `e2e/tests/desk-password.spec.ts`.
- **Port/DB**: 19306, `karat_m5s06`.
- **Syarat selesai**: vektor emas (puluhan, termasuk auth.md 3.2) dan `--property-password 300` lulus terhadap oracle
  hidup tanpa beda; kelas yang tidak setara (bila ada) dijawab D-4 dengan baris S-AUTH-16, tidak diam.
- **FR**: FR-AUTH-6 (kebijakan), FR-DESK-9 (prasyarat User).

#### S7 Infrastruktur dokumen dan cache (L)

Urutan commit: badan kait di atas kerangka S1 (commit pertama ≤ 30 menit) → kait controller dan child virtual →
`add_seen`/`add_viewed` dan pagar `doc_events` → Permission Log umum → cache dan invalidasi → `get_open_count`.

- **Controller**: `DocController::init` (padanan `__setup__`, dipanggil `DocState::new_doc`/`from_values`/`load`),
  dispatch `Event::Onload` lewat registri di `getdoc` (`set_onload`; D-4 bila manifest punya `onload` yang tidak
  diklaim; menutup risiko users 4.3 butir 2), izin dicek sebelum D-4 child virtual (403 seperti oracle),
  `DocController::perm_log_options()`, dan kait aditif `DocController::db_insert` (bawaan insert biasa; dipakai S17
  untuk retry username User bersavepoint).
- **Virtual**: registri child virtual `(doctype, fieldname) -> provider` dan nilai field virtual (penyedia dipanggil
  saat `as_dict` mencapai field itu, boleh memutasi dokumen sesudah field sebelumnya diserialkan, untuk
  `Scheduled Job Type.next_execution` S11); provider `User.active_sessions` (kosong bila `name != ctx.user`; `SELECT
  user, sessiondata, sid FROM tabSessions WHERE user = ?` tanpa ORDER BY; bentuk dan urutan key users 2.2); baris klien
  untuk child virtual terdaftar diabaikan saat simpan.
- **`add_seen`/`add_viewed`** (bagian `track_seen`/`track_views` S-DOC-10, dipindah dari S19;
  `model/document.py:2089-2130`, `desk/form/load.py:24-59`): `_seen` diperbarui dan View Log (`Plain`) disisipkan lewat
  padanan `commit_after_response` sesudah respons. Dengan ini `getdoc` ToDo, Notification Log, dan Communication tidak
  lagi D-4 untuk bagian ini (`form/load.rs` STUB S-DOC-10 `track_views/track_seen`).
- **Pagar `doc_events` DocType M5** (`doc_events.rs`, pemilik gelombang 1):
  - (a) `NOTIFICATION_COUNT_PORTED` += `ToDo` (`delete_notification_count_for` = hapus kunci `notification_count:ToDo`;
    `frappe/core/notifications.py:7-16`, `desk/notifications.py:161-176`); Communication, Event, dan Workflow Action
    tetap D-4 (sisa M6);
  - (b) handler
    `frappe.integrations.doctype.google_contacts.google_contacts.{insert,update}_contacts_to_google_contacts`
    (`google_contacts.py:213-275`) no-op bila Google Contacts bernama `doc.google_contacts` tidak ada atau
    `sync_with_google_contacts` falsy (insert: juga `pulled_from_google_contacts`; update: juga `modified == creation`);
    selain itu D-4 dengan jangkar sah (aturan 7b). Tanpa ini job `create_contact` sesudah setiap insert User gagal D-4
    di worker;
  - (c) `frappe.flow.doctype.flow_session.flow_session.on_share_removed` (`flow_session.py:466-469`) no-op bila
    `share_doctype != 'Flow Session'`, selain itu D-4 `Permanen (SPEC.md:73)`;
  - uji DB per handler.
- **Permission Log umum** (`karat-doc/src/perm_log.rs`, dipindah dari `report.rs`): `insert_perm_log(doc, before,
  PermLogOptions{for_doctype, for_document, fields: Option<…>})`, `on_update` dan `after_delete`; Report memakai jalur
  yang sama.
- **Cache dan invalidasi** (M5-D11): `clear_user_cache_all`, `clear_global_cache`, `clear_site_cache` dengan pola
  persisten Karat (padanan `persistent_cache_keys` + `karat:jobs:*`, `karat:sched:*`, `global_search_queue`,
  `insert_queue_for_*`, `rl:*`), varian `Invalidate::{UserCache, DoctypeCache}` untuk pengulangan sesudah commit dan
  rollback, `clear_doctype_cache` mendaftarkan ulang dirinya, subscriber pub/sub yang tersambung ulang membuang seluruh
  L1, TTL L1 600 detik dan batas 1.024 kunci; uji "clear-cache tidak menghapus antrean".
- **Uji dua `AppState`** `crates/karat-http/tests/perm_two_appstate.rs` (pola `karat-realtime/tests/two_process.rs`,
  prefix site per tes): tulis di A lewat API tingkat rendah; request pertama B benar untuk role dan User Permission, dan
  benar sesudah pesan invalidasi untuk meta. S15, S17, dan S18 menambah kasus lewat jalur controller nyata dengan hunk
  `--patch`.
- **`frappe.desk.notifications.get_open_count`** (gaps G2 dikoreksi; `desk/notifications.py:241-438`):
  - izin hanya `get_lazy_doc(check_permission=True)` atas dokumen induk; hitungan tautan eksternal memakai
    `frappe.get_all` **tanpa** cek izin (`get_doc_count`: `limit` 100, `distinct`, `ignore_ifnull`, tanpa `order_by`;
    U5 K11); `get_list` berizin hanya di `get_external_links_in_child_tables`; tautan internal = `len(names)` dari field
    dokumen;
  - `open_count` lewat `get_filters_for` (`frappe/core/notifications.py:get_notification_config`, nilai string → None);
  - `@frappe.read_only()` dan `execution_timeout(1)`: timeout seluruhnya → `{"count": []}`, timeout satu hitungan →
    `"?"`; kunci `timeline_data` bila modul DocType punya `get_timeline_data`;
  - dipakai form User (sembilan links), SJT, Error Log, dan ToDo.
- **Skenario**: `read/misc/get_open_count` (Administrator; `user_limited` atas User miliknya sendiri dengan hitungan
  Activity Log > 0, walau `reportview.get_count` Activity Log ditolak (U5 K11); dokumen induk tanpa izin 403);
  `write/timeline/getdoc_seen` (`reset`: `getdoc` ToDo dan Notification Log, `_seen` dan View Log dibandingkan dbdiff);
  `read/perm/if_owner_shared` dan `read/perm/website_shared` (sudah ada, `milestone: M5`, `active_sessions`) lulus;
  `read/user/getdoc_user_forbidden` (403, bukan 501).
- **Pemilik**: `crates/karat-doc/src/{controller.rs,dispatch.rs,load.rs,serialize.rs,child.rs,virtuals.rs,perm_log.rs}`,
  `crates/karat-doc/src/report.rs` (hunk pemindahan), `crates/karat-doc/src/doc_events.rs` (gel. 1: `make_perm_log`,
  pagar notifikasi, Google Contacts, Flow Session), `crates/karat-desk/src/form/load.rs` (gel. 1, termasuk
  `add_seen`/`add_viewed`), baris registrasi View Log `Plain`, `crates/karat-desk/src/misc/notifications.rs` (baru) +
  baris registrasi, `crates/karat-meta/src/cache.rs`, `crates/karat-auth/src/session.rs` (hunk `clear_user_cache_all`),
  `crates/karat-core/src/cache.rs` (hunk `clear_site`, `--patch`), `crates/karat-db/src/cache/{bus.rs,pubsub.rs}`,
  `crates/karat-http/src/after_commit_cache.rs`, `crates/karat-http/tests/perm_two_appstate.rs`, skenario di atas.
- **Port/DB**: 19307 (proses kedua 19407 untuk uji dua proses), `karat_m5s07`.
- **Syarat selesai**:
  - `tests/core_controllers.rs` dan `hook_order.rs` hijau; uji dua `AppState` dan uji antrean di atas;
  - `getdoc` ToDo/Notification Log tanpa D-4, dan `_seen` sama dengan oracle (`timeline.md:680-682`);
  - insert/simpan/hapus ToDo, insert Contact, dan hapus DocShare tanpa D-4 dari pagar `doc_events` (uji DB);
  - suite M2–M4 hijau di DB pribadi (dispatch onload tidak mengubah DocType `Plain`/`Internal`).
- **FR**: FR-DESK-9 (infra), FR-META-3 (invalidasi), K-G2-8 (infra), gaps G2.

#### S8 Auth II: tracker login, rate limit, Password field (M, slot S1)

- **Tracker** (`karat-auth/src/tracker.rs`): `get_login_attempt_tracker`, `add_failure_attempt`,
  `add_success_attempt`, `is_user_allowed`, `delete_login_failed_cache` (hanya count); hash Redis
  `login_failed_count`/`login_failed_time`; urutan `login.rs:authenticate` persis auth.md 2.6; `SecurityException` 500
  tanpa Error Log. Menghapus S-AUTH-03.
- **`rate_limit`**: perintah cache mentah (`set_nx_ex`, `incrby`, `ttl`, `expire`, galat diteruskan) di
  `karat_core::cache`; `MethodSpec::rate_limit(RateLimit{…})`; `call_bind` dipecah (validasi tipe → counter → binding
  argumen); `Retry-After`; pemakai M5: `send_login_link` (memecah S-AUTH-15), `reset_password` (S18), `clear_session`
  (S18), `set_first_password` (S18). `conf.rate_limit` (`RateLimiter` apply/update/headers, 429 non-JSON) menggantikan
  D-4 bagian S-HTTP-13.
- **Password field**: `DocFlags::ignore_save_passwords` (`True` dan daftar) di `save_passwords_doc`;
  `get_decrypted_password(raise_exception=True)`; `karat_doc::password::get_password` (semantik `is_dummy_password`);
  `frappe.client.get_password` (`only_for` System Manager); primitif `karat_auth::password::update_password(ctx, user,
  pwd, logout_all_sessions)` (hash + upsert + `clear_sessions(user, keep_current, force)`).
- **Skenario**: `read/auth/get_password` (shared; `kt5-badtoken` sesudah G1), `write/auth/login_lockout` dan
  `write/auth/send_login_link_rate` (`reset`); `write/auth/rate_limit_reset_password` milik S18 karena butuh
  `reset_password`.
- **Pemilik**: `crates/karat-auth/src/{tracker.rs,login.rs (gel. 1),crypto.rs,password.rs}`,
  `crates/karat-core/src/cache.rs` (hunk perintah mentah, `--patch`),
  `crates/karat-http/src/{rate_limit.rs,rate_limiter.rs}`, `crates/karat-http/src/registry.rs` (hunk `RateLimit`,
  `--patch`), `crates/karat-http/src/{pipeline.rs,response.rs}` (gel. 1, hunk `conf.rate_limit`),
  `crates/karat-doc/src/{flags.rs,password.rs}`, `crates/karat-doc/src/validate.rs` (hunk `ignore_save_passwords`,
  `--patch`), `crates/karat-desk/src/client.rs` (hunk `get_password`), skenario di atas.
- **Port/DB**: 19308 (proses kedua 19408 untuk uji tracker dua proses), `karat_m5s08`.
- **Syarat selesai**: uji tracker `FixedClock` (ambang 10/11, 59/61 detik, reset jendela, tracking mati tetap menulis),
  matriks rate limit, uji dua `Ctx` berbagi Redis; skenario `reset` lulus terhadap OE.
- **FR**: FR-AUTH-6 (dekripsi), FR-AUTH-7.

#### S3b CI O4: konkurensi sisi A/B oracle vs Karat (M; gelombang 2)

- **O4** (ci.md 7.5, M5-D4): request, login, reset, snapshot, dan langkah realtime sisi oracle dan sisi Karat dijalankan
  serentak di oracle vs Karat. Self-check tidak ikut, karena satu oracle melayani kedua sisinya (ci.md 6.1 butir 9).
  - `DIFFTEST_SERIAL_SIDES=1` menjadi jalan kembali.
  - Atribusi log H5/H9 dan urutan realtime tidak berubah. Uji negatif: beda yang disuntik di satu sisi tetap
    terdeteksi saat O4 aktif.
  - Gerbang flake `--repeat 3` sebelum O4 menjadi bawaan.
- **Tahap `rust`**: S3b mengukur durasi tahap `rust` dan `e2e-oracle` dari `history.tsv` G1. Bila `rust` >
  `e2e-oracle`, uji DB berat (`backup_restore`, `scheduler_two_procs`, `schema_db`) dipindah ke tahap latar O8 yang
  berpasangan dengan `difftest` (hunk `ci.sh`), tanpa melewatkan uji mana pun.
- **Pemilik**:
  - `crates/karat-difftest/src/runner.rs` (gel. 2) dan `crates/karat-difftest/tests/runner_o4.rs` (baru);
  - `scripts/ci.sh` (gel. 2, hunk tahap dan `history`);
  - hunk `DIFFTEST_SERIAL_SIDES` di `scripts/difftest.sh`, lewat prosedur `flock` M5-D22 f (pemilik berkas di gelombang
    2 adalah S10);
  - `docs/difftest.md` bagian O4.
- **Port/DB**: 19327 (NN 27), `karat_m5s27`, OE 19727/19827/19927.
- **Syarat selesai**:
  - uji runner O4: urutan per sisi tetap, kegagalan satu sisi tidak menutupi sisi lain, beda yang disuntik terdeteksi;
  - oracle vs Karat terhadap OE + Karat pribadi `--repeat 3` stabil, baik dengan O4 aktif maupun dengan
    `DIFFTEST_SERIAL_SIDES=1`;
  - penghematan per skenario dicatat di handoff; angka otoritatif diukur G2.
- **FR**: K-GATE2-12 (O4).

#### S9 Error Log, `log_error`, global search, Settings (M–L)

- **Commit pertama (≤ 3 jam)**: `update_global_search` (M5-D16 b) dan penghapusan pagar `check_global_search` untuk
  User, Contact, ToDo, File, Report, sehingga S14 tidak tertahan.
- **Global search**: `LPUSH` segera ke `global_search_queue` dengan bentuk upstream (sebelum commit, fallback
  `sync_value` bila Redis tidak terjangkau; M5-D16 b), `sync_global_search` (handler job, dijadwalkan
  S20) dan `rebuild_for_doctype` (handler job, dipanggil S16) nyata, `delete_for_document` dicek. Skenario
  `write/guard/review_global_search_child` (sudah ada) dan `write/global_search/sync` (`reset`: insert lalu
  `execute_event` SJT `sync_global_search` dengan worker di kedua sisi, dbdiff `__global_search`, ditambah langkah
  rollback yang nilainya tetap antre; diverifikasi di jendela G2).
- **Error Log `Ported`**: `validate`, `onload` (seen + commit di GET; tidak bila `flags.read_only`), `clear_error_logs`
  (`only_for`, TRUNCATE), `get_fingerprint_stats` (`Cache-Control: private,max-age=300` hanya GET), `clear_old_logs`.
  `log_error` penulis tunggal (M5-D16 a) dan snapshot Error Log 5xx (S-HTTP-12), yang selalu ditunda ke
  `insert_queue_for_Error Log` (ke DB hanya lewat `save_to_db`) dan menghormati `skip_error_log`; pemanggil "Workspace
  Missing" (S-DESK-05 a) dan "Error Attaching File" (S-DOC-17). DEV-37 diperluas.
- **System Settings dan Website Settings `Ported`** (bagian M5 S-DOC-12, gaps G4): skenario `write/file/settings_reset`
  (K-G2-7, ditulis M5) dan `write/www/login_footer_topbar` (sudah ada), keduanya `reset`.
- **Spec**: `e2e/tests/error-log.spec.ts` (`@M5`: indikator Not Seen → Seen, "Show Similar Errors", panel statistik).
- **Skenario lain**: `read/jobs/error_log_fingerprint`, `write/jobs/error_log_seen` (shared, dokumen `e2e-` dihapus
  beserta Deleted Document), `write/jobs/error_log_insert_limited`, `write/jobs/error_log_clear` (`reset`), aturan
  `scenarios/write/dbdiff.yaml` untuk Error Log (`--patch` per bagian).
- **Pemilik**: `crates/karat-doc/src/{error_log.rs,global_search.rs,system_settings.rs,website_settings.rs}`,
  `crates/karat-doc/src/guard.rs` (gel. 2), `crates/karat-doc/src/lifecycle.rs` (hunk `update_global_search`,
  `--patch`), `crates/karat-http/src/pipeline.rs` (gel. 2, hunk snapshot 5xx),
  `crates/karat-desk/src/misc/error_log.rs` (baru), hunk `log_error` S-DESK-05 (a) di
  `crates/karat-desk/src/{misc/desk_page.rs,nav/*}`, hunk "Error Attaching File" S-DOC-17 di
  `crates/karat-doc/src/{file/attach.rs,doc_events.rs}`, `docs/deviations.md` baris DEV-37, skenario di atas, spec di
  atas.
- **Port/DB**: 19309, `karat_m5s09`.
- **Syarat selesai**:
  - celah MyISAM (S2) menangkap tulisan Error Log per skenario; W4 dibalik ke bergerbang paling lambat G2;
  - skenario M3/M4 yang menulis Error Log (mis. `write/bulk/submit_error_log`) tetap lulus dengan aturan DEV-37;
  - uji `skip_error_log`; skenario 5xx memeriksa antrean Redis `insert_queue_for_Error Log`, bukan `tabError Log`.
- **FR**: FR-JOB-2 (Error Log), controller Error Log (`SPEC.md:411`), FR-JOB-1 (global search), gaps G1, G4.

#### S10 Jobs II: antrean Redis, worker, `karat worker`, migrasi DEV-29 (XL)

- **Antrean** (`karat-jobs/src/queue.rs`, model kunci jobs.md 7.2): `RedisJobQueue` (klien ketat, bukan fail-open) dan
  skrip Lua lewat `EVAL`/`EVALSHA` mentah (`enqueue` dengan dedup saat dipanggil, `dequeue`, `heartbeat`, `finish`
  bertoken, `reap`); id job `create_job_id` persis; registry finished/failed dengan TTL (`result_ttl` 600 detik,
  `failure_ttl` 7 hari, pangkas 1.000).
- **Worker dan eksekusi** (`worker.rs`, `execute.rs`): multi-site, lease 60 detik dan heartbeat lease/3, reaper
  (DEV-47), timeout per job (`tokio::time::timeout`) → rollback, Error Log, `failed`; retry deadlock maks 5; Ctx tanpa
  request dengan `JobInfo`; `after_job`; realtime dari job lewat `RealtimeSink` yang sama; shutdown hangat (`--grace`).
  Eksekutor dan penulis Error Log disuntik lewat trait yang diimplementasikan `karat-http`/`karat-doc` (tanpa siklus
  crate). `karat worker [--queue] [--concurrency] [--burst] [--sites]`.
- **Migrasi DEV-29** (M5-D9 a): `delete_dynamic_links` (after-commit), `delete_bulk`, `_bulk_action`,
  `update_last_synced_on` (langsung, `job_id` + `deduplicate`); `is_job_enqueued` nyata (`boot/keys.rs`); baris DEV-29
  menyempit dan DEV-47 baru di `docs/deviations.md`.
- **Harness**: `difftest.sh` dan `e2e-karat.sh` menyalakan `karat worker` untuk DB yang sama (log ke atribusi H5/H9);
  `karat_jobs_idle` (`crates/karat-difftest/src/jobs_karat.rs`, `LLEN`/`ZCARD` prefix DB sendiri, dua bacaan nol)
  mengisi hook `KaratJobsProbe`; normalisasi metadata `background_job`; skenario lama `write/delete/*`, `write/bulk/*`,
  `write/desk/workspace_widgets_admin` dijalankan ulang, penanda `deviation: DEV-29` dihapus di langkah yang kini sama.
- **Peralihan backend** (M5-D9 g): satu commit membalik `KARAT_JOBS_BACKEND` ke `redis`, memperbarui
  `difftest.sh`/`e2e-karat.sh`, dan diumumkan di "Progres". `karat serve` ber-backend `redis` mencetak WARN bila tidak
  ada heartbeat worker dalam 30 detik. `karat worker` menolak DB CI (M5-D9 f).
- **Skenario baru**: `write/bulk/submit_missing_doc_error_log` (`reset`), `write/harness/settle_job_karat`.
- **Pemilik**: `crates/karat-jobs/src/{queue.rs,worker.rs,execute.rs,lua/*}`, `crates/karat-http/src/jobs_bridge.rs`
  (baru), `crates/karat-cli/src/worker.rs` (+ baris registrasi), hunk enqueue di `crates/karat-doc/src/delete.rs` (gel.
  2), `crates/karat-desk/src/{delete_items.rs,bulk.rs,nav/widgets.rs,boot/keys.rs}` (hunk; juga enqueue
  `mark_as_completed` S-DESK-05 c di `nav/*`), `scripts/{difftest.sh,e2e-karat.sh}` (gel. 2),
  `crates/karat-difftest/src/jobs_karat.rs` (gel. 2; probe didaftarkan di sini tanpa menyunting `runner.rs`, milik S3b),
  skenario di atas, `docs/deviations.md` baris DEV-29 dan DEV-47, `docs/difftest.md` (bagian worker).
- **Port/DB**: 19310, `karat_m5s10`.
- **Syarat selesai**: uji antrean (dedup upstream `test_auto_job_dedup`, `at_front`, after-commit commit vs rollback,
  `QueueOverloaded`, lease kedaluwarsa → antre ulang → batas → failed, token basi ditolak), uji eksekusi (retry, user
  dipertahankan, timeout), suite `write/delete`/`write/bulk` hijau oracle vs Karat dengan worker; gerbang flake lokal
  `--repeat 3` untuk skenario yang dimigrasi.
- **FR**: FR-JOB-1, FR-JOB-2, FR-CLI-1 sebagian (U7).

#### S11 Jobs III: cron, Scheduled Job Type, metode scheduler (L)

- **Cron** (`karat-jobs/src/cron.rs`): port croniter 6.0.0 (5/6/7 kolom dengan detik di kolom ke-6, `*`, `,`, `-`,
  `/`, `a/b`, nama, `L`, `#`, alias `@…`, `?`, `R`; `H`/`W`/`nL` ditolak; DOM/DOW OR; BadCron vs BadDate vs NotAlpha),
  korpus emas dari container oracle (`oracle/scripts/gen_croniter_golden.py`, jobs 3.6 + ±200 kasus acak). `sjt.rs`:
  `CRON_MAP`, `maintenance_offset` (`sha1(site) % 60`), `get_next_execution` (asimetri Hourly/Daily Maintenance),
  `get_queue_name`.
- **Scheduled Job Type `Ported`**: `validate` (pesan dan judul persis), `next_execution` virtual lewat provider S7
  (mutasi `cron_format` sesudah diserialkan), `on_trash`, `execute`/`update_scheduler_log` (SJL `Scheduled` → `Start` →
  `Complete`/`Failed`, `last_execution` per `create_log`), handler job `run_scheduled_job` (bila
  `conf.maintenance_mode`, melempar `InReadOnlyMode('Scheduled jobs can't run in maintenance mode.')` di luar `try`,
  sehingga worker rollback, menulis Error Log ber-`method` path `run_scheduled_job` dengan metadata `background_job`
  `scheduled: true` dan `job_type`, commit, lalu job `failed`; exception dari `execute()` hanya dicetak;
  `scheduled_job_type.py:214-221`, `background_jobs.py:362-368`), `execute_event` (echo, tunduk dedup),
  `skip_next_execution` (quirk `cron_format` tersimpan, Version). Scheduled Job Log `Plain`.
- **Metode**: `frappe.utils.scheduler.get_scheduler_status` (semua user login), `activate_scheduler` (Administrator;
  `set_single_value` + `update_site_config pause_scheduler`), `frappe.core.doctype.rq_job.rq_job.get_custom_queues`.
- **Skenario**: `read/jobs/{scheduler_status,rq_permissions,scheduled_job_type_getdoc,scheduled_job_type_list,
  scheduled_job_log_list}`, `write/jobs/{scheduled_job_type_stop,skip_next_execution,execute_event}` (`reset`;
  `execute_event` diverifikasi di jendela G2 dengan worker kedua sisi), `desk/jobs_rq_job_list`,
  `desk/jobs_scheduled_job_type_form`. Langkah RQ Job admin ber-`deviation`/ditunda bersama S-QUERY-04 (RQ Job virtual
  tetap M7).
- **Notice** croniter lewat handoff.
- **Pemilik**: `crates/karat-jobs/src/{cron.rs,sjt.rs}`, `crates/karat-jobs/tests/{cron_golden.rs,data/**}`,
  `oracle/scripts/gen_croniter_golden.py`, `crates/karat-doc/src/{scheduled_job_type.rs,scheduled_job_log.rs}`,
  `crates/karat-desk/src/misc/scheduler.rs` (baru), skenario di atas.
- **Port/DB**: 19311, `karat_m5s11`.
- **Syarat selesai**: korpus croniter lulus; uji `sjt` (offset `oracle.localhost` 38, `karat.localhost` 34, uji upstream
  `test_scheduled_job_type.py` di-port); uji unit jalur maintenance `run_scheduled_job` (Error Log, status `failed`);
  skenario baca lulus di oracle hidup dengan `ignore` beralasan untuk `next_execution` job Maintenance.
- **FR**: FR-JOB-3 (bagian SJT), controller Scheduled Job Type (`SPEC.md:411`).

#### S12 Customize I: schema sync dan DDL (L)

- **`crates/karat-db/src/schema/`** (M5-D10 a–b): `type_map.rs` (konstanta), `column.rs` (`ColumnSpec`,
  `get_definition`, `DbColumn::definition`, `default_changed*`, `validate_column_name` (regex `\W` versi Python lewat
  tabel S13; sampai S13 masuk, versi ASCII yang menolak semua non-ASCII), `escape_default` (port `frappe.db.escape`
  mysqlclient, M5-D10 b)), `describe.rs`
  (`table_columns_description`, `column_index` termasuk index gabungan, `has_index`, `column_type`, `row_size` tanpa
  filter skema), `table.rs` (`TableSpec`, `DbTable::validate`, `alter`, `run_alter`, `drop_columns`, `rename_column`),
  `ddl.rs` (`sql_ddl` = padanan `commit()` lalu DDL, tanpa commit sesudahnya; M5-D10 b).
- **`karat-meta/src/schema.rs`**: `table_spec(ctx, &DocMeta)` (field ber-nilai + kolom opsional + `_seen`, resolusi
  `link_is_uuid`), `updatedb(ctx, doctype)` (`Exception("Wrong doctype …")`, Single dilewati, meta `cached=False`,
  validate, sync, commit; tabel belum ada → D-4 S-META-10), `trim_table(ctx, doctype, dry_run)`.
- **Golden** `get_definition` 1.480 kasus dari container oracle (`oracle/scripts/gen_get_definition.py`).
- **Uji DB**: `updatedb` menambah kolom setiap fieldtype dan idempoten; `information_schema` = golden Frappe;
  `get_column_index` melewati index gabungan; urutan statement dan commit tengah tercatat lewat penghitung `TxEvent`;
  `schema-noop` (S2) atas DB yang diubah Karat = 0 DDL; default Data `10%` dan teks ber-backtick menghasilkan
  `information_schema.COLUMNS.COLUMN_DEFAULT` sama dengan golden Frappe (`'10%%'` literal); aturan Int per `length`.
- **Pemilik**: `crates/karat-db/src/schema/**`, `crates/karat-db/tests/{schema_db.rs,data/get_definition*.json}`,
  `crates/karat-meta/src/schema.rs` (gel. 2), `oracle/scripts/gen_get_definition.py`, baris S-META-10.
- **Port/DB**: 19312, `karat_m5s12`.
- **Syarat selesai**: golden dan uji DB hijau; `schema-noop` lulus; tidak ada DDL di luar `sql_ddl` (uji grep).
- **FR**: FR-DB-8.

#### S13 Customize II: validasi DocType, predikat Unicode, manifest atribut (M)

- **`crates/karat-doc/src/doctype_validate.rs`**: `validate_fields` (30 pemeriksaan, pesan persis),
  `validate_fields_for_doctype`, `validate_links_table_fieldnames`, `validate_series`,
  `validate_autoincrement_autoname`, `validate_decimal_length`, `check_email_append_to`,
  `get_fields_not_allowed_in_list_view`, `check_fieldname_conflicts`.
- **Predikat Unicode** (`karat-core/src/pystr.rs`): `py_isalpha`, `py_isdigit`, `py_isalnum`, `py_word_char` dari tabel
  CPython (Unicode versi Python oracle) yang dibangkitkan `oracle/scripts/gen_unicode_tables.py` ke
  `crates/karat-core/data/`; uji membandingkan semua code point dengan dump CPython.
- **Manifest `dir()`**: generator `oracle/scripts/gen_core_controllers.py` diperluas dengan atribut kelas per controller
  (dipakai `check_fieldname_conflicts`); `crates/karat-doc/data/core_controllers.v16.63.1.json` dibangkitkan ulang.
- **Pemilik**: `crates/karat-doc/src/doctype_validate.rs`, `crates/karat-core/src/pystr.rs` (gel. 2),
  `crates/karat-core/data/unicode_*`, `oracle/scripts/{gen_unicode_tables.py,gen_core_controllers.py}`,
  `crates/karat-doc/data/core_controllers.v16.63.1.json` (gel. 2).
- **Port/DB**: 19313, `karat_m5s13`.
- **Syarat selesai**: uji per pemeriksaan (pesan persis) dan tabel Unicode lulus; manifest baru lolos
  `tests/core_controllers.rs`.
- **FR**: FR-DESK-8 (prasyarat), dipakai ulang M6 (FR-DESK-10).

#### S14 Timeline I: DocShare, ToDo, Notification Log, follow (L)

- **DocShare `Ported` dan `frappe.share`** (C1 pemilik tunggal): `add`, `add_docshare` (dipakai S17
  `share_with_self`), `set_permission`, `get_users`, `check_share_permission`, `validate_user_access`,
  `notify_assignment` share; controller (`validate`, `cascade_permissions_downwards`, `after_insert` Comment `Shared`,
  `on_trash` Comment `Unshared`, bug T-1/T-2).
- **ToDo `Ported` dan `assign_to`**: `validate` (empat teks pesan), `on_update` (`add_assign_comment`,
  `update_in_reference` `FOR UPDATE`, `_assign` `""`), `on_trash`; `add`, `add_multiple`, `remove`, `remove_multiple`,
  `close`, `set_status`, `notify_assignment`, `new_todo`; DEV-46 di `remove`/`set_status` lewat `name_comparable`.
- **Notification Log `Ported`**: `before_insert`, `after_insert` (realtime `notification`,
  `set_notifications_as_unseen`, D-4 bila Email Account keluar ada: S-JOB-03); `enqueue_create_notification` →
  `ctx.enqueue` after-commit, handler `make_notification_logs` (`_get_user_ids` berdasar email).
- **Follow**: `_follow_document`, `unfollow`, `update_follow`, `follow_document`, `unfollow_document`,
  `follow_created_documents` di insert (menghapus S-DOC-19); hook `karat_perm::hooks::collab` (Tag Link PQC, Document
  Follow `has_permission` + PQC). Comment generik `add_comment(type, text)` dan `notify_change` dengan `key_map` penuh
  (realtime `assignment_logs`, `like_logs`, dan seterusnya).
- **Skenario**: `read/timeline/share_get_users`,
  `write/timeline/{assign,assign_share,assign_bulk,share,follow,todo_rest, delete_cascade}`, `desk/todo_form`,
  `desk/realtime/timeline_assign_events`.
- **Pemilik**: `crates/karat-doc/src/{docshare.rs,share.rs,todo.rs,notification_log.rs,collab/**}`,
  `crates/karat-doc/src/comment.rs` (gel. 2: `add_comment` generik dan `notify_change`),
  `crates/karat-doc/src/lifecycle.rs` (hunk `follow_created_documents`, `--patch`),
  `crates/karat-desk/src/timeline/{mod.rs,assign_to.rs,share.rs,follow.rs}`, `crates/karat-perm/src/hooks/collab.rs`
  (+ baris registrasi), skenario di atas.
- **Port/DB**: 19314 (proses kedua 19414 untuk langkah realtime), `karat_m5s14`.
- **Syarat selesai**:
  - uji DB lebih dulu lewat `karat_jobs::testing::drain` sampai peralihan backend S10, lalu skenario lulus oracle vs
    Karat dengan worker (notifikasi `settle`);
  - uji DB alur assign → ToDo → Comment → `_assign` → job notifikasi dalam satu transaksi;
  - insert/simpan/hapus ToDo dan unshare tanpa D-4.
- **FR**: FR-DESK-7 (sebagian), controller ToDo dan DocShare (`SPEC.md:411`).

#### S15 Users I: metode baca, Permission Manager, Custom DocPerm (L)

- **Metode baca User**: `get_timezones` (data `karat-desk/data/common_timezones.txt` dari `pytz.common_timezones`
  container oracle, uji jumlah dan sha256), `get_all_roles`, `get_current_user_roles`, `get_perm_info` (tiru, U5 K5),
  `get_module_profile`, `has_email_account`, `get_email_awaiting`, `frappe.apps.get_apps`.
- **Permission Manager** (8 method) dan `permissions.py` (`setup_custom_perms`, `copy_perms`, `add_permission`,
  `update_permission_property`, `reset_perms`, `get_all_perms`, `get_linked_doctypes`);
  `validate_permissions_for_doctype` sempit (header `tabDocType` + baris `tabDocPerm`, `validate_permissions` dengan
  pesan persis, `db_update`, `clear_permissions_cache` lewat fungsi S7); bug J9–J11 ditiru.
- **Custom DocPerm `Ported`**: `on_update` (`clear_doctype_cache(parent)`), Permission Log `for_doctype`/`for_document`.
  Kasus Custom DocPerm di `perm_two_appstate.rs` (hunk `--patch`): `permission_manager.add/update/remove` di A, B benar
  sesudah pesan invalidasi, latensi dicatat.
- **User Permission baca**: `get_user_permission_list`, `check_applicable_doc_perm`,
  `frappe.desk.form.linked_with.get_linked_doctypes` (cache Redis); query `role_query`,
  `get_applicable_for_doctype_list` di registri query (S-DESK-02).
- **Skenario**: `read/user/user_methods`, `read/perm_manager/{roles_and_doctypes,get_permissions,misc}`,
  `read/user_permission/{endpoints,search_applicable_for}`, `read/user/getdoc_role_perm_docs`,
  `desk/user/role_form_lists`, `write/perm_manager/{add_update_remove,custom_docperm_set_value}` (`reset`).
- **Notice** pytz lewat handoff.
- **Pemilik**: `crates/karat-desk/src/user_admin/{mod.rs,user_read.rs,permission_manager.rs}`,
  `crates/karat-desk/src/misc/user_permission.rs` (gel. 2, hunk baca), `crates/karat-desk/src/form/linked_with.rs`
  (hunk), `crates/karat-desk/src/search/queries.rs` (gel. 2), `crates/karat-desk/data/common_timezones.txt` +
  generator, `crates/karat-doc/src/{perm_admin.rs,custom_docperm.rs}`, `crates/karat-perm/src/perm_list.rs` (baru),
  skenario di atas.
- **Port/DB**: 19315, `karat_m5s15`.
- **Syarat selesai**: skenario baca lulus di oracle hidup (`linked_doctypes` dan `get_users_with_role` `unordered`);
  skenario `reset` lulus terhadap OE; uji DB `setup_custom_perms` dan `remove` terakhir rollback; kasus Custom DocPerm
  di `perm_two_appstate.rs` hijau.
- **FR**: FR-DESK-9 (Role Permission), controller Custom DocPerm.

#### S16 Customize III: Custom Field, Property Setter, Customize Form (L)

- **Custom Field `Ported`**: `autoname`, `set_fieldname` (predikat Unicode S13, `restricted`), `before_insert`,
  `validate`, `on_update` (`validate_fields_for_doctype`, `clear_cache`, `updatedb`), `on_trash` (kolom tidak di-drop),
  `perm_log_options`, `create_custom_field`; form Custom Field lewat `savedocs` (W8).
- **Property Setter `Ported`**: `autoname`, `validate`, `on_update` (validasi per setter, urutan `docfield_properties`),
  `on_trash`, `perm_log_options` (manifest `perm_log: true`), `frappe.make_property_setter`, `delete_property_setter`.
- **Customize Form `Ported`**: `fetch_to_customize`, `save_customization`, `reset_to_defaults`, `reset_layout`,
  `trim_table` (DEV-48), `allow_property_change`, field order, link/action/state custom, Custom Field `auto_repeat` di
  dalam fetch, pesan "{dt} updated", `rebuild_for_doctype` lewat antrean, `idx` 0-based, presisi tanpa DDL (ditiru);
  `label`/Translation D-4 (S-DESK-08).
- **Endpoint bantu**: `get_row_size_utilization` (user DB site), `get_fields_label`, `get_orphaned_columns`,
  `get_link_filters_from_doc_without_customisations`, `rename_fieldname` (DEV-49).
- **Skenario**: `read/customize/{fetch_doctypes,fetch_errors,perm_limited,helpers,meta_merged}`,
  `desk/customize_form_open`, `write/customize/*` (11 berkas, `ddl: true`, `reset`; dbdiff memuat Permission Log Custom
  Field dan Property Setter; `add_field_types` memuat default Data `10%`), `write/custom_field/{form,
  rename_fieldname}`, `write/property_setter/rest`.
- **Spec**: `e2e/tests/desk-customize.spec.ts` (acceptance 1, M5-D2 butir 1) dan `desk-custom-field.spec.ts`, ditulis di
  awal tahap terhadap OE (`E2E_TARGET_KIND=oe`).
- **Pemilik**: `crates/karat-doc/src/custom/**`, `crates/karat-desk/src/customize.rs` (baru), baris DEV-48 dan DEV-49,
  baris S-DESK-08, skenario dan spec di atas, bagian customize di `scenarios/write/dbdiff.yaml` (`--patch`).
- **Port/DB**: 19316 (proses kedua 19416), OE 19716/19816, `karat_m5s16`, `karat_m5s16_oe`.
- **Syarat selesai**: skenario `write/customize/*` lulus terhadap OE dengan dbdiff skema = 0; spec acceptance 1 lulus di
  OE dan di Karat dua proses (mode laporan di CI sampai G4); `schema-noop` atas DB E2E Karat sesudah spec = 0 DDL.
  Kewajiban M5-D11 (d) (K-M5-24, pindah dari S7): `on_update`/`on_trash` Custom Field, Property Setter, dan
  `save_customization` menjadi pemanggil pertama `clear_doctype_cache` di jalur tulis (C14), dengan kasus di uji dua
  `AppState` (`perm_two_appstate.rs` lewat `--patch` atau uji S16 sendiri) yang membuktikan proses kedua melihat meta
  baru tanpa restart.
- **FR**: FR-DESK-8, controller Custom Field, Property Setter, Customize Form; acceptance 1.

#### S17 Users II: controller User, Role, Has Role, Contact (L)

- **User `Ported`** (users 2.2): `init` (`ignore_save_passwords = ["new_password"]`), `before_naming`, `autoname`,
  `before_insert` (throttle), `validate` lengkap (zxcvbn S6, `check_roles_added`, `set_system_user`, `clean_name`,
  `check_enable_disable` dengan `logout` user lain dan commit tengah J1, `validate_username`,
  `set_frappe_social_login_userid`), `db_insert` dengan retry username bersavepoint, `after_insert`, `on_update`
  (`share_with_self` lewat `add_docshare`, `clear_cache(user)` + pengulangan, `send_password_notification` dengan
  jalur `OutgoingEmailError` → Error Log, `create_contact` lewat antrean, `set_default time_zone`, default bahasa,
  `clear_sessions(force)` saat `user_type` berubah), `onload` (`all_modules`), `populate_role_profile_roles`,
  metode dokumen `add_roles`/`remove_roles`, method `bulk_add_roles`/`bulk_remove_roles` (`user_list.js:74`,
  `user.py:1792-1836`; > 20 user lewat antrean `long`), `perm_log_options`. Hapus User D-4 (S-DOC-21, U4 a).
- **Role `Ported`** (`disable_role` + `clear_site_cache`, `set_desk_properties`, `validate_homepage` lewat resolver
  www, `after_insert` `hdel roles Administrator`, `update_user_type_on_change`, `replicate_role`), **Has Role**
  (`before_insert` berdiri sendiri), **Contact** sempit (`autoname`, `validate`, handler job `create_contact`).
- **`impersonate`** (sesi `impersonated_by`, Activity Log, Notification Log) dan hook User Invitation (S-PERM-01 bagian
  M5).
- **Defaults tulis**: `set_default`, `add_default`, `clear_default` (`karat-doc/src/defaults.rs`).
- **Skenario**: `read/user/{getdoc_user_admin,getdoc_user_self}`, `write/user/{insert_minimal,insert_with_role,
  disable_user,user_type_change,username_collision,errors}`, `write/role/{insert_and_disable,desk_access_change,
  replicate_role}`, `write/perm_manager/effect_immediate` (semua tulis `reset`).
- **Pemilik**: `crates/karat-doc/src/user/**`, `crates/karat-doc/src/{role.rs,has_role.rs,contact.rs}`,
  `crates/karat-doc/src/defaults.rs` (gel. 3), `crates/karat-auth/src/login.rs` (gel. 3, hunk `logout_other`),
  `crates/karat-auth/src/session.rs` (gel. 3, hunk `impersonate`, `--patch`),
  `crates/karat-desk/src/user_admin/impersonate.rs`, `crates/karat-perm/src/hooks/users.rs` (+ baris registrasi),
  baris S-DOC-21, bagian User di `scenarios/write/dbdiff.yaml` (masker `reset_password_key`, `userid`, Error Log;
  `--patch`), hunk kasus role di `crates/karat-http/tests/perm_two_appstate.rs` (`--patch`), skenario di atas.
- **Port/DB**: 19317, OE 19717/19817, `karat_m5s17`, `karat_m5s17_oe`.
- **Syarat selesai**: urutan hook insert User dibandingkan rekaman OE (`hook_order.rs`); uji DB retry username, disable
  bersesi, eskalasi role lewat simpan diri sendiri ditolak (J20), `active_sessions` user lain kosong (J21); skenario
  `reset` lulus terhadap OE; job `create_contact` selesai tanpa `Karat M1:` di log worker; kasus role di
  `perm_two_appstate.rs` (simpan User yang menambah/mencabut Has Role dan `Role.disabled` di A; B benar di request
  pertama) hijau. Commit pertama yang membuat simpan User berfungsi diumumkan di handoff (S18 menunggunya).
- **FR**: FR-DESK-9, controller User, Role, Has Role.

#### S18 Users III: User Permission, akun, `/update-password`, My Settings (M–L)

- **User Permission `Ported`**: `validate` (duplikat dengan filter `""` = `IS NULL OR ''`, default),
  `on_update`/`on_trash` (`hdel user_permissions` + realtime `update_user_permissions` after-commit), Permission Log
  semua field; `add_user_permissions`, `clear_user_permissions` (`DELETE` langsung + `clear_site_cache`).
- **Akun dan password** (bersama auth 7.4): `change_password` (`check_permission("write")`, simpan User),
  `update_password` (cabang `key` dan `old_password`; tanpa keduanya `KeyError` 500), `verify_password`,
  `generate_keys`, `reset_password` (rate limit; cabang user aktif D-4 S-AUTH-13), `set_first_password`,
  `clear_session` (rate limit 10/jam POST), `switch_theme`, `set_session_default_values`; halaman `/update-password`
  (S-WWW-12 a: form `old_password` untuk user login dan cabang `key`).
- **Skenario**: `write/user/{add_role_then_login,password_weak,self_settings,generate_keys,clear_session_own}`,
  `write/auth/{change_password,update_password_old,rate_limit_reset_password}`, `write/user_permission/{insert_validate,
  list_dialog}`, `read/auth/{update_password_guest,verify_password}`, `www/update_password_*`.
- **Spec**: `e2e/tests/desk-user-role.spec.ts` (acceptance 2, M5-D2 butir 2) dan `desk-my-settings.spec.ts` (K-G2-8),
  ditulis di awal tahap terhadap OE; langkah yang butuh controller User menunggu commit S17. Langkah Sign Out sesi
  lain, `switch_theme`, dan `set_session_default_values` di oracle memanggil `requireRestoredRun()` (M5-D5 c).
- **Pemilik**: `crates/karat-doc/src/user_permission.rs`, `crates/karat-desk/src/misc/user_permission.rs` (gel. 3),
  `crates/karat-desk/src/user_admin/account.rs`, `crates/karat-desk/src/www/update_password.rs` + template, hunk kasus
  User Permission di `crates/karat-http/tests/perm_two_appstate.rs` (`--patch`), skenario dan spec di atas.
- **Port/DB**: 19318 (proses kedua 19418), OE 19718/19818, `karat_m5s18`, `karat_m5s18_oe`.
- **Syarat selesai**: spec acceptance 2 lulus di OE dan Karat dua proses dengan latensi grant/revoke ≤ 2 detik tercatat;
  kasus User Permission di `perm_two_appstate.rs` hijau; skenario `reset` lulus terhadap OE.
- **FR**: FR-DESK-9, FR-AUTH-6/7 (endpoint), controller User Permission, K-G2-8; acceptance 2.

#### S19 Timeline II: Comment penuh, markdown2, docinfo, Tag, Like (L)

- **Comment `Ported` penuh**: `validate`, `after_insert` (`notify_mentions`, `notify_change`), `on_update`
  (`update_comment_in_doc`, mention baru saja), `on_trash` (`remove_comment_from_cache`); `add_comment`,
  `update_comment`, `update_comment_publicity`, `Document.add_comment` lewat `run_doc_method` (S-HTTP-21 a);
  `extract_mentions` di atas port BeautifulSoup yang dipindah ke `karat_core::html::soup`; mention grup.
- **markdown2** (`karat-core/src/markdown/`): subset 2.5.5 dengan extras Frappe dan `frappe.utils.markdown`; detektor
  sintaks di luar subset → D-4 (S-DESK-09); korpus ≥ 150 kasus dari container oracle
  (`oracle/scripts/gen_markdown2_corpus.py`); korpus paritas `sanitize_html` konten Quill (carry-over B3).
- **docinfo** (S-DOC-10): Comment tipe `Comment`, Communication + `attachments`, `get_communications`
  (`add_seen`/`add_viewed` sudah dikerjakan S7).
- **Tag**: `DocTags`, `add_tag`, `add_tags`, `remove_tag`, `get_tags`, `get_tags_list_for_awesomebar`, `get_tagged_docs`
  dan `get_documents_for_tag` (DEV-50); Tag, Tag Link, View Log `Plain`. **Like** `toggle_like` (T-4); `get_next`;
  `mark_as_read`, `mark_all_as_read`, `trigger_indicator_hide`; `Version.onload` no-op `Internal(Load)`.
- **Method Desk lonceng dan mention**:
  - `frappe.desk.doctype.notification_settings.notification_settings.set_seen_value`
    (`notification_settings.py:190-195`): no-op saat `flags.read_only`, selain itu `set_value` `seen` dengan
    `update_modified=False`; dipanggil setiap kali panel lonceng dibuka (`notifications.js:465-502`);
  - `frappe.desk.search.get_names_for_mentions` (`desk/search.py:564-600`): user aktif dan User Group, cache
    `users_for_mentions`/`user_groups`, bentuk dan urutan upstream; dipanggil setiap kali `@` diketik
    (`text_editor.js:475`).
- **Skenario**: `read/timeline/{tags,get_next,docinfo_comments,communications,mentions_search}`,
  `write/timeline/{comment,comment_delete, comment_mention,comment_image,like,tag,notification_read}` (`tag` baru dan
  `notification_read` `reset`; `notification_read` memuat langkah `set_seen_value`), `desk/timeline_form`,
  `desk/realtime/timeline_comment_events`.
- **Spec**: `e2e/tests/desk-timeline.spec.ts` dan `desk-timeline-two.spec.ts` (acceptance 4, M5-D2 butir 4).
  `desk-timeline-two` wajib membuka panel lonceng dan mengetik `@` di kotak komentar; langkah lonceng dan mark all as
  read di oracle memanggil `requireRestoredRun()`. Notice markdown2 lewat handoff.
- **Pemilik**: `crates/karat-doc/src/{comment.rs (gel. 3),tags.rs,like.rs,collab/mentions.rs}`, hunk `onload` di
  `crates/karat-doc/src/version.rs`, `crates/karat-core/src/{markdown/**,html/soup.rs}`, hunk pemindahan `soup` di
  `crates/karat-desk/src/www/env.rs`, `crates/karat-desk/src/timeline/{form_utils.rs,tag.rs,like.rs}`,
  `crates/karat-desk/src/form/docinfo.rs`, `crates/karat-desk/src/search/mentions.rs` (baru) + baris registrasi,
  `crates/karat-desk/src/misc/notification_log.rs` (gel. 3, termasuk `set_seen_value`), hunk `doc_attr` di
  `crates/karat-desk/src/rest/mod.rs`, `oracle/scripts/gen_markdown2_corpus.py`,
  `crates/karat-core/tests/data/markdown2_corpus.jsonl`, baris DEV-50 dan S-DESK-09, skenario dan spec di atas.
- **Port/DB**: 19319 (proses kedua 19419), `karat_m5s19`.
- **Syarat selesai**: korpus markdown2 lulus; spec acceptance 4 lulus di oracle hidup dan Karat dua proses (mode laporan
  di CI sampai G4); langkah `user_perm` di `read/timeline/tags` ber-`deviation: DEV-50`.
- **FR**: FR-DESK-7, controller Comment dan Tag; acceptance 4.

#### S20 Jobs IV: scheduler, CLI scheduler, job terjadwal, Submission Queue, acceptance 3 (L)

- **Scheduler** (`karat-jobs/src/scheduler.rs`, M5-D9 d): `sleep_duration` (tick 240 rata 4 menit UTC), lease pemimpin,
  slot atomik (`enqueue_scheduled`), `is_scheduler_inactive` (config dibaca ulang + `tabSingles` langsung), SJT
  `stopped = 0` diacak, `manifest.rs` (status Ported/NoOpGuarded/Unported/Permanen per method `scheduler_events`, uji
  manifest), WARN sekali untuk Unported (S-JOB-01), BadDate dicatat lalu lanjut.
- **CLI**: `karat schedule`, `karat dev` (FR-CLI-5), `karat scheduler enable|disable|pause|resume|status [-f text|json]`
  dan `enable-scheduler`/`disable-scheduler` (teks keluaran bench; cli 2.3).
- **Job terjadwal** (J5): `deferred_insert.save_to_db` dan fallback `insert_record` (S-MISC-04), `sync_user_settings`
  (S-META-02), `clear_expired_sessions` (S-AUTH-10), `clear_notifications`, `check_for_update` NoOp terjaga (S-BOOT-18,
  C19), `monitor.flush`/`send_queued_events`/`update_link_count` NoOp terjaga (S-JOB-02), penjadwalan
  `sync_global_search` (handler S9).
- **Submission Queue** (S-DOC-18): `Document.queue_action`, controller Submission Queue, `execute_action`,
  `get_latest_submissions` (dipanggil `form.js:2597-2601` setiap kali form DocType `queue_in_background` dibuka) dan
  `unlock_doc` (whitelisted); skenario `read/jobs/submission_queue_latest`; fixture F12.
- **Acceptance 3**:
  - `crates/karat-cli/tests/scheduler_two_procs.rs` (M5-D2 butir 3: 40 detik, `SIGSTOP` di detik 8, `SIGCONT` di detik
    22, I0–I4; bergerbang DB seperti uji integrasi);
  - uji `FixedClock` di `karat-jobs`, termasuk pemimpin lama yang bangun sesudah lease diambil, ditambah proptest urutan
    kejadian (seed tercetak);
  - pemeriksa invarian dengan data sintetis; log yang tidak memperlihatkan pengalihan harus gagal.
- **`karat dev`** (FR-CLI-5): `crates/karat-cli/tests/dev_smoke.rs` (bergerbang DB):
  - `karat dev --port 19320` atas DB pribadi dari pristine; login HTTP lulus;
  - `execute_event` SJT menghasilkan SJL `Complete` yang dikerjakan worker di proses yang sama;
  - dengan scheduler enable dan `scheduler_tick_interval` 1, satu slot ter-enqueue;
  - nol `Karat M1:` di log; SIGTERM berhenti hangat ≤ `--grace`.
- **Spec**: `e2e/tests/desk-jobs-scheduler.spec.ts` (`@M5`; langkah tulis hanya Karat, oracle hanya baca; nama diganti
  K-M5-35 dari `jobs-scheduler.spec.ts` supaya masuk proyek desk).
- **Pemilik**: `crates/karat-jobs/src/{scheduler.rs,manifest.rs}`,
  `crates/karat-cli/src/{schedule.rs,dev.rs,scheduler_cmd.rs}` (+ baris registrasi),
  `crates/karat-desk/src/deferred_insert.rs`, `crates/karat-meta/src/user_settings.rs` (hunk `sync_user_settings`),
  `crates/karat-auth/src/{session.rs,login.rs}` (gel. 3, hunk S-AUTH-10, `--patch`),
  `crates/karat-desk/src/boot/mod.rs` (hunk S-BOOT-18), `crates/karat-doc/src/submission_queue.rs`, hunk S-DOC-18 di
  `crates/karat-doc/src/lifecycle.rs` (gel. 3), `crates/karat-desk/src/{form/save.rs,bulk.rs}` (gel. 3),
  `crates/karat-cli/tests/{scheduler_two_procs.rs,dev_smoke.rs}`, `scenarios/read/jobs/submission_queue_latest.yaml`,
  baris S-JOB-01, S-JOB-02, DEV-52, dan DEV-53, hunk `scripts/ci-acceptance-map.tsv` (`--patch`), spec di atas.
- **Port/DB**: 19320 (`karat dev`), `karat_m5s20`, `karat_m5s20_sched`.
- **Syarat selesai**:
  - uji hitam lulus tiga kali berturut-turut di host bersama; I0–I4 semuanya keras, dan slot digabung hanya sah dengan
    catatan dedup;
  - uji `FixedClock` deterministik; `dev_smoke.rs` hijau; skenario Submission Queue lulus;
  - S-MISC-04, S-META-02, S-AUTH-10, S-BOOT-18, S-DOC-18 terhapus.
- **FR**: FR-JOB-3, FR-CLI-5, FR-CLI-10 (scheduler), FR-CLI-1 (U7); acceptance 3.

#### S21 CLI I: backup, restore, partial-restore, enkripsi, mode baca-saja (L)

- **Backup** (cli 2.1, C2): semua opsi bench; nama berkas zona System Settings; `delete_temp_backups`; header member
  pertama; dump lewat biner dengan `--defaults-extra-file` 0600 (DEV-51; `--verbose` mencetak bentuk upstream
  bertopeng); member kedua `flate2`; salinan config; tar lewat biner dari cwd sites (`./<site>/<folder>/files`,
  `--compress`); enkripsi `gpg` + penulisan `backup_encryption_key`; rollback per langkah; ringkasan dan exit code.
- **Restore dan partial-restore** (cli 2.2, C3/C4; M5-D15): jalur alternatif, deteksi paket OpenPGP, dekripsi,
  `is_partial`, `is_downgrade` (semver), `validate_database_sql`, kunci `locks/site_restore.lock`,
  `_is_scheduler_enabled` sebelum drop, koneksi root, `setup_database` (host dari `select user()`), impor
  `MultiGzDecoder` + filter baris sandbox/DEFINER + stdin `mariadb`, cek `tabDefaultValue`, tabel bantu
  `IF NOT EXISTS`, `remove_missing_apps`, S-CLI-01, `toggle_scheduler` (`set_single_value`, `modified` ikut),
  `clear_site_cache` (padanan `frappe.clear_cache()`: pola persisten `hooks.py:621-631` ditambah
  `karat:jobs:*`/`karat:sched:*` dipertahankan, `assets_json` bersama dihapus) + invalidasi, ekstraksi `--strip 2`.
- **Mode baca-saja** (S-HTTP-05, cli C6): `allow_reads_during_maintenance` bawaan True → `flags.read_only` + `Tx`
  `START TRANSACTION READ ONLY`; tulisan → 1792 → `InReadOnlyMode` 503; efek `flags.read_only` lain (boot `read_only`,
  `log_error` ditunda, `track_seen`, Notification Settings/Log, sesi); falsy → `SessionStopped`.
- **Uji**: unit (nama berkas, header dan parse versi, `MultiGzDecoder` atas golden kecil, filter baris, `get_file_size`,
  paket OpenPGP); integrasi `crates/karat-cli/tests/backup_restore.rs` (bolak-balik `CHECKSUM TABLE` kecuali
  `tabSingles`, partial, penolakan [C] 3.7, `--force`, enkripsi `gpg` host) dan `crates/karat-http/tests/maintenance.rs`
  (golden [C] 3.8).
- **Pemilik**: `crates/karat-cli/src/{backup/**,restore.rs,mariadb.rs}` (+ baris registrasi),
  `crates/karat-core/src/tx.rs` (gel. 3), `crates/karat-http/src/pipeline.rs` (gel. 3, hunk maintenance), uji di atas,
  baris DEV-51 dan S-CLI-01.
- **Port/DB**: 19321, OE 19721/19821, `karat_m5s21`, `karat_m5s21_a5*`.
- **Syarat selesai**: backup Karat di-`bench restore` di OE tanpa prompt dan backup OE di-`karat restore`, keduanya
  dengan `CHECKSUM TABLE` sama kecuali `tabSingles` (bukti manual sebelum S22 mengotomasinya); S-HTTP-05 bagian M5
  hilang.
- **FR**: FR-CLI-9, FR-CLI-10 (maintenance).

#### S22 CLI II: perintah admin, `/backups`, acceptance 5 (L)

- **Perintah admin** (cli 2.3, C5): `set-admin-password` (`--logout-all-sessions`, prompt `rpassword`),
  `add-system-manager` (controller User S17), `set-config` (`-g`, `-p` subset `ast.literal_eval`), `clear-cache`
  (`clear_site_cache` + `clear_website_cache` + `reset_metadata_version` + siaran), `set-maintenance-mode`, `drop-site`
  (backup, drop DB dan user `@'%'`/`@<host>`, pindah ke arsip), `version` (empat format).
- **`/backups*`** (S-HTTP-06 bagian M5, cli 2.5): `only_for` System Manager/Administrator (403 Werkzeug), Access Log
  `deferred_insert`, `IndexError` 500 tiruan, `check_path_safety` (Error Log + 403), `send_private_file` X-Accel. Metode
  page `get_backup_files`, `fetch_latest_backups`, `get_backup_encryption_key` (U5 K7), `schedule_files_backup` (enqueue
  `long`; email D-4 S-JOB-03); job `delete_downloadable_backups` (status manifest diubah ke Ported).
- **Acceptance 5**: `scripts/acceptance5.sh` (M5-D2 butir 5; port CI tetap M5-D6: Karat 8024, OE 8025, Redis OE 16398;
  memakai `oracle-sandbox.sh` mode `backup`/`restore`,
  `karat-difftest dbdiff` + `schema`, manifest berkas, logika `rt_check.py` dari `roundtrip.sh`) dan hunk tahap
  `backup-rt` di `scripts/ci.sh` (O8, berpasangan dengan `difftest`, tidak memegang jendela oracle).
- **Skenario**: `read/backups/{route_forbidden,route_admin_missing,route_admin_indexerror}`,
  `write/backups/route_traversal` (`reset`), `desk/backups/{page_admin,page_limited,page_load}`.
- **Pemilik**: `crates/karat-cli/src/admin/**` (+ baris registrasi), `crates/karat-desk/src/backups.rs`,
  `crates/karat-http/src/pipeline.rs` (gel. 4, hunk rute `/backups`), `scripts/acceptance5.sh`, `scripts/ci.sh` (gel. 4,
  hunk `backup-rt`, `--patch` di bawah `flock`), hunk `scripts/ci-acceptance-map.tsv` (`--patch`),
  `crates/karat-cli/tests/admin.rs`, skenario di atas, `docs/difftest.md` (bagian acceptance 5).
- **Port/DB**: 19322, OE 19722/19822, `karat_m5s22`, `karat_m5s22_a5*`.
- **Syarat selesai**: `acceptance5.sh` lulus dua kali berturut-turut ±3 menit dan uji negatifnya; `admin.rs` (golden [C]
  3.4–3.6) hijau; tahap `backup-rt` lulus di `ci-parallel-test.sh` dengan tahap latar lain berjalan serentak (beban
  tiruan). Bukti serentak dengan `difftest` dan `e2e-karat` di `ci.sh full` diberikan gladi G4.
- **FR**: FR-CLI-9, FR-CLI-10; acceptance 5.

#### S23 `dateutil`, `sqlparse.format`, regex Python (L; U3)

- **`dateutil`** (`karat-core/src/dateutil/`): subset `dateutil.parser.parse` yang dicapai `get_datetime`/`getdate`
  Frappe untuk teks non-ISO (S-META-09 Property Setter Date/Datetime/Time, S-QUERY-05 `between`, S-DOC-15 jalur
  tulis), dengan korpus emas dari container oracle (`oracle/scripts/gen_dateutil_corpus.py`) dan detektor D-4 untuk
  masukan di luar korpus yang tidak setara (baris baru hanya dengan jangkar sah).
- **`sqlparse.format`** (`karat-core/src/sqlparse.rs`): subset untuk `sanitize_column` Document Naming Rule (komentar,
  huruf kata kunci) dengan korpus emas.
- **Regex Python redirect** (S-WWW-09): `fancy-regex` dengan peniruan `re.match` (jangkar awal) dan `$` Python (sebelum
  `\n` akhir); skenario `write/www/redirect_regex` (`reset`, menulis Website Settings lewat controller S9).
- **Skenario**: `read/filter_shape/between_non_ascii` dan `write/naming/review_dnr_sanitize_column_upper` (sudah ada)
  lulus; notice python-dateutil dan sqlparse lewat handoff.
- **Pemilik**: `crates/karat-core/src/{dateutil/**,sqlparse.rs}`,
  `crates/karat-core/tests/data/{dateutil,sqlparse}_corpus.jsonl`,
  `oracle/scripts/{gen_dateutil_corpus.py,gen_sqlparse_corpus.py}`; hunk penanda `STUB` keempat baris di
  `crates/karat-core/src/cast.rs`, `crates/karat-db/src/query/{dates.rs,dbutil.rs}`,
  `crates/karat-meta/src/loader.rs`, `crates/karat-doc/src/{format.rs,naming/rule.rs,validate.rs}` (gel. 4),
  `crates/karat-desk/src/www/redirect.rs`, dan ujinya (`crates/karat-meta/tests/cast_oracle.rs`,
  `crates/karat-doc/tests/{format_oracle.rs,d4_paths.rs}`); `scenarios/write/www/redirect_regex.yaml`.
- **Port/DB**: 19323, `karat_m5s23`.
- **Syarat selesai**: korpus lulus; empat baris (S-META-09, S-QUERY-05, S-DOC-15, S-WWW-09) terhapus; bila melewati 2×
  perkiraan, ORCH membawa U3 kembali ke user (bagian 1).
- **FR**: pengecualian biaya bernama Gate 2 ber-"Dihapus di" M5.

#### S24 Integrasi acceptance M5 dan registri (M)

- **E2E dua target**: menjalankan semua spec `@M5` (bagian 5.2) terhadap OE (mode `serve`/`worker`/`socketio`) dan Karat
  dua proses. Run oracle berpemulihan semua spec `@M5` dan rekaman audit method adalah langkah jendela G4; S24 tidak
  memegang jendela; memperbaiki atau mengalihkan temuan ke pemilik lewat tag G4 (pola S16 M4); daftar 5xx tiruan M5
  (E-18).
- **Sapuan A7** (gaps G7, review G4 A7): `e2e/tests/desk-sweep-m5.spec.ts` membuka setiap form/list DocType M5 dan
  mengklik tombol custom yang aman (User: Change/Reset Password, Impersonate, View Permitted Documents, View Doctype
  Permissions, LDAP `get_single_value`; Role; Customize Form Reset/Trim; SJT Execute/Skip; Error Log; panel lonceng;
  mengetik `@` di kotak komentar; form KT Queued Submit F12 dengan `get_latest_submissions`) sebagai
  Administrator dan `user_limited`: nol 501/5xx khusus Karat/`Karat M1:`; tombol yang menuju jalur M6/M7 harus D-4
  berjangkar dan didaftar spec.
- **Registri**: aturan 7b di `stub_registry.rs` dengan registri uji (M5-D19 a); pemeriksaan akhir kolom dan jangkar
  semua baris; audit method `oracle_methods.rs` diperluas dengan method Desk admin M5 (rekaman dari run OE, dicocokkan
  ulang dengan rekaman run oracle berpemulihan di jendela G4).
- **`scripts/check-m5-docs.sh`** (M5-D23 a): mode kerangka (M5-D3) dan `--final`; hunk tahap `rust` di `scripts/ci.sh`
  (`--patch` di bawah `flock`). `todo_registry.rs` diperluas ke `oracle/scripts`, `oracle/apps/karat_fixtures`, dan
  `e2e/scripts` (M5-D23 b).
- **Pemilik**: `e2e/tests/desk-sweep-m5.spec.ts`, `e2e/tests/helpers.ts` (gel. 4), `e2e/tests/data/**` (gel. 4),
  `crates/karat-cli/tests/{stub_registry.rs,oracle_methods.rs,todo_registry.rs}`, hunk `scripts/ci-acceptance-map.tsv`,
  `scripts/check-m5-docs.sh`, `scripts/ci.sh` (gel. 4,
  hunk `rust`, `--patch`), `docs/adr/0003-stub-m1-melewati-m4.md` (gel. 4, pengecualian baru bila U4 a diterima).
- **Port/DB**: 19324 (proses kedua 19424), OE 19724/19824, `karat_m5s24`.
- **Syarat selesai**:
  - semua spec `@M5` lulus di OE dan Karat dua proses dalam `KARAT_MILESTONE=M5` lokal;
  - `KARAT_STUB_GATE=M5 cargo test -p karat-cli --test stub_registry` hijau (kecuali baris yang menunggu U3/U4,
    dicatat);
  - tahap `rust` lokal dengan `KARAT_MILESTONE=M5` lulus, termasuk `check-m5-docs.sh` mode kerangka dan `--self-test`.
- **FR**: integrasi acceptance 1–5, DoD.

#### S25 Persiapan bench M5 (S)

- `scripts/bench.sh`: titik T11 (`getdoc` `KT Customized` c = 1 dan 8) dan T12 (`GET /api/resource` dengan kolom custom
  di `fields`), mode `--mem` M5a (`karat worker` idle), M5b (`karat schedule` idle + CPU 60 detik), M5c (`karat dev`
  idle), M5d (50 siklus tambah/hapus Custom Field di Karat pribadi, VmRSS proses web sebelum/sesudah); kriteria E-20
  tetap; titik memori baru dinilai terhadap "< 150 MB per proses" (`SPEC.md:461`).
- Gladi pengukuran di build release `/mnt` (bukan resmi). Sisi Karat bebas. Sisi oracle hanya di bawah
  `oracle_lock_shared` dengan konkurensi c ≤ 8 dan ≤ 10 menit total, atau dipindah ke jendela G4. Build release memegang
  semafor eksklusif (bagian 9).
- **Pemilik**: `scripts/{bench.sh,bench_summary.py}`, `scenarios/read/bench/**` (titik baru), `docs/bench.md` (bagian M5
  draf), baris `bench` di `Makefile`.
- **Port/DB**: 19325, `karat_m5s25`; target release `/mnt/01DBBA1D2B3C1F60/karat-release`.
- **FR**: NFR-2 (`SPEC.md:592`).

#### S26 Penutupan M5 (S)

- **S26a** (paralel dengan G4-fix): draf `docs/m5/report.md` (bagian 11), `CHANGELOG.md` bagian M5, `CLAUDE.md`
  (status M5, fixture v5, port), `docs/spec-errata.md` (E-22; E-23 bila diminta), ADR 0003, `docs/upstream-map.md`
  (gabungan gelombang 5), `THIRD_PARTY_NOTICES.md` dan `docs/deps.md` diperiksa.
- **S26b**: `scripts/ci.sh` bawaan `KARAT_MILESTONE=M5` dan cabang mode laporan `@M5` dihapus (`run-tagged.sh`, uji
  runner); `check-m5-docs.sh` mode final (mode kerangka ditolak); bench resmi di slot tanpa agen lain (`docs/bench.md`,
  data mentah `target/bench/<stamp>/`, ringkasan `docs/bench/<stamp>.tsv`); tiga run `ci.sh full` berturut-turut untuk
  HEAD kode akhir (tree bersih, masing-masing ≤ 45 menit); skrip biaya sampai titik potong; laporan final; commit
  stempel; `scripts/ci.sh rust` untuk HEAD akhir (M5-D23 c). Perbaikan integrasi kecil bertag G5.
- **Pemilik**: `scripts/ci.sh` (gel. 5), `e2e/scripts/run-tagged.sh` (gel. 5), `scripts/check-m5-docs.sh` (gel. 5),
  `docs/m5/report.md`, `docs/bench.md`, `docs/bench/**`, `CHANGELOG.md`, `CLAUDE.md`, `docs/spec-errata.md`,
  `docs/upstream-map.md`, `docs/adr/0003-stub-m1-melewati-m4.md` (gel. 5).
- **Port/DB**: 19326, `karat_m5s26`.

### 3.3 Gerbang integrasi

| Gerbang | Isi | Syarat lanjut |
| --- | --- | --- |
| G1 | Semua commit gelombang 1 masuk, tree bersih, tidak ada agen tahap yang hidup, tidak ada penanda `.dirty`. Jendela `G1-fixture-v5` oleh agen gerbang (port 19510, DB `karat_m5g1`) dengan prosedur `docs/m5/handoff-s04.md`: snapshot v5, artefak dan rekaman (bagian S4), `pristine-v5.sums`, `CLAUDE.md` bagian fixture, `docs/difftest.md` bagian v5. Verifikasi [GERBANG]: O1 `reset-db` + `--verify-only` di DB oracle dan perbandingan durasi pemulihan lama/baru; meta oracle sesudah reset skema (tidak ada field kustom basi di worker gunicorn; acceptance 6.1 butir 7); login pertama user v5 tidak menulis; biaya nyata probe `EVAL_RO` di `redis-queue` oracle. Notice dan baris registri multi-tahap dari handoff diterapkan. `ci.sh full` gerbang M4 atas v5, diukur `ci-stats.py` terhadap tabel proyeksi M5-D4; proyeksi dihitung ulang dengan W7 per skenario (termasuk skenario shared dan realtime M5 yang direncanakan) dan durasi tahap `rust` vs `e2e-oracle` dicatat untuk S3b. Sampler `Threads_connected` gelombang 1 dilaporkan. Review lima lensa (A kontrak dan infrastruktur dokumen/cache S1/S7; B harness dan CI S2/S3 termasuk bukti "tidak melonggarkan", pagar oracle hidup, `.dirty`, serta bind dan detak OE; C antrean dan kerangka CLI S5; D auth S6/S8 termasuk paritas zxcvbn; E fixture v5 S4) dimulai sesudah jendela selesai dan oracle dipulihkan. ORCH meregenerasi `owners.tsv`, mencocokkan `interfaces.md`, memangkas disk bila perlu | `ci.sh full` M4 lulus di v5; `verify-v5.sql` = 0; self-test harness `--repeat 2` stabil; `reset-db --verify-only` lulus di DB oracle; signature M5-D1 cocok dengan HEAD |
| G2 | Jendela `G2-wave2`: skenario `reset`/`ddl: true` gelombang 2 (S9, S10, S11, S14, S15), `execute_event` dan `sync_global_search` dengan worker di kedua sisi (pembanding efek job acceptance 3), verifikasi tulis temuan review G1. Gerbang flake (M5-D3). Kerangka berjalan dalam mode laporan: acceptance 4 langkah b (assign) dan acceptance 2 langkah a (Permission Manager) dengan `TARGET=karat`. O4 (S3b) diukur dan diuji flake di jendela; proyeksi waktu CI dengan O4; bila > 42 menit: O2b (`G2-fix-c`, gelombang 3) dan draft ADR O6 oleh ORCH. W4 MyISAM dibalik ke bergerbang (S9). ORCH membawa U3 ke user bila proyeksi milestone > 9 H. `ci.sh full` M4. Review lima lensa (A antrean, worker, dan O4: at-least-once, lease, dedup V1, kunci antrean vs pembersihan cache, atribusi dan urutan per sisi O4 S3b; B DDL dan schema: escape, urutan statement, commit tengah, MDL; C timeline share/assign dan DEV-46 diperluas; D izin dan invalidasi cache: Permission Manager, buang sebelum/sesudah commit, revoke; E Error Log, global search, Settings: `skip_error_log`, MyISAM, metadata) | `ci.sh full` M4 lulus; skenario M3/M4 yang dimigrasi ke worker stabil `--repeat 3`; O4 stabil `--repeat 3`; tidak ada hasil berbeda antar-ulangan tanpa pemilik |
| G3 | Di luar kunci eksklusif (agen gerbang, sebelum atau sesudah jendela): uji acceptance 3 tiga kali (di tahap `rust` `ci.sh full`, berpasangan dengan e2e-oracle), `TARGET=karat --repeat-each=3`, dan self-check Karat-vs-Karat. Jendela `G3-wave3` (hanya sisi oracle): skenario `reset`/`ddl: true` gelombang 3 (S16–S21), spec acceptance 1, 2, dan 4 di oracle (run berpemulihan), dan verifikasi tulis temuan review G2. Gerbang flake. Proyeksi waktu CI. `ci.sh full` M4. Review lima lensa (A Customize Form dan DDL: DEV-48/49, injeksi, izin per langkah; B User dan sesi: eskalasi lewat My Settings J20, `active_sessions` J21, commit tengah, `impersonate`; C timeline: markdown/mention/sanitasi, DEV-50; D scheduler dan job terjadwal: invarian slot, inactive, manifest; E backup, restore, maintenance: keamanan tar, kredensial, bypass baca-saja) | `ci.sh full` M4 lulus; spec acceptance 1/2/4 lulus di oracle (run berpemulihan) dan Karat dua proses, dan di OE bila mode `worker`/`socketio` OE tersedia (skenario "tidak terverifikasi OE" per tahap tercatat di handoff dengan anggaran menit jendela); uji acceptance 3 lulus tiga kali dengan I0 terbukti |
| G4 | Jendela G4: run oracle berpemulihan semua spec `@M5` dan rekaman audit method (diserahkan S24), ditambah gladi sisi oracle bench S25 bila dipindah ke sini. Gerbang flake. Gladi resik `KARAT_MILESTONE=M5 scripts/ci.sh full` (aturan 1–9 dan 7b, H5, H9, spec `@M5` tegas, `backup-rt`, acceptance 3) dengan pengukuran waktu terhadap 45 menit. Review integrasi empat lensa (A acceptance dan registri; B tabel keamanan U5: setiap putusan terimplementasi dan bertanda `deviation:`; C CLI admin dan `/backups`; D `dateutil`/regex) | Gladi resik lulus ≤ 45 menit, dengan tahap `rust` lulus termasuk `check-m5-docs.sh` mode kerangka; registri tanpa token ≤ M5 (kecuali butir yang menunggu keputusan user, dicatat); daftar 5xx tiruan M5 lengkap; audit method hijau |
| G5 | Tag perbaikan integrasi kecil S26b (pola G5 M4) | Tiga run penutupan lulus |

Setiap review gerbang mengikuti M5-D20: satu putaran per lensa, daftar periksa ≤ 15 butir per lensa ditulis ORCH
sebelum review, reviewer ≤ 90 menit, verifikasi skeptis setiap temuan (CONFIRMED/PLAUSIBLE, yang tidak tereproduksi
ditolak), dan temuan non-blocker diperbaiki `G<n>-fix` (atau `G<n>-fix-<huruf>` untuk wilayah terpisah) paralel dengan
gelombang berikutnya. Setiap gerbang diakhiri langkah M5-D5 a dan pelepasan kunci jendela. Baris `G<n>` di
`docs/m5/owners.tsv` diisi ORCH dengan path perbaikan yang diizinkan (M5-D22 c). Agen gerbang menulis
`docs/m5/handoff-wave<N>.md` (syarat lanjut, commit, jendela dengan bagian "Progres jendela", gerbang flake, waktu CI
per tahap dan direktori, pemantauan ambang 3×, biaya sementara, isu terbuka, lingkungan) dan review ditulis di
`docs/m5/review-g<N>.md`. Waktu serial per gerbang dianggarkan ±2–3 jam untuk G1/G2 dan ±3–5 jam untuk G3/G4 (bagian
8). Setiap gerbang dimulai dengan memeriksa penanda `.dirty` (M5-D5 k).

## 4. Pemetaan stub → tahap

Registri HEAD `10a376d`: 67 baris (D-4 57, diam 6, D-4+diam 4). `KARAT_STUB_GATE=M5` hari ini gagal tepat untuk 25 baris
(acceptance.md 3.7). Aturan pemecahan mengikuti E-15/E-21 dan M5-D19:

- setiap sisa wajib berjangkar SPEC/D-12 dengan milestone butir > M5 (aturan 7b), berbentuk
  `Permanen (SPEC.md:73|74|460)`, atau menjadi pengecualian biaya bernama yang disetujui user;
- baris tidak dipindah ke `docs/deviations.md` hanya untuk memenuhi gerbang, dan tidak dijadwal ulang tanpa keputusan
  user (U3, U4);
- setiap tahap hanya mengedit baris ID miliknya; baris multi-tahap disunting agen gerbang dari handoff (M5-D19 b);
- S24 memeriksa jangkar dan kelas semua baris di gelombang 4; S26 memeriksa keseluruhan.

### 4.1 Baris yang ditahan gerbang M5

| Stub | Tahap | Hasil | Sisa dan jangkar |
| --- | --- | --- | --- |
| S-HTTP-05 `maintenance_mode` | S21 (mode baca-saja), S22 (`set-maintenance-mode`) | Dipecah | M6 FR-CLI-12 `SPEC.md:399` (serve mendeteksi versi app tertinggal) |
| S-HTTP-06 `/backups*`, `/.well-known/*` | S22 | Dipecah: `/backups*` nyata | `/.well-known/*` M7 `SPEC.md:81` |
| S-HTTP-12 Error Log 5xx | S9 | Dihapus | — |
| S-HTTP-13 key config | S8 (`conf.rate_limit`) | Dipecah | `monitor`, `enable_frappe_logger`, `read_from_replica`: pengecualian biaya bernama M7 (sudah disetujui) |
| S-HTTP-21 method controller | Kode: S19 (`add_comment`), S16 (Customize Form), S17 (User/Role). Teks: G3 dari handoff | Dipecah | (a) `rename` M7 `SPEC.md:82`, method controller M6 `SPEC.md:412`; (b) M6; (c) pengecualian |
| S-WWW-09 regex redirect (pengecualian) | S23 (U3) | Dihapus (port) | — (bila U3 ditolak: M7 `SPEC.md:577` oleh keputusan user) |
| S-WWW-12 (a) `/update-password` | S18 | Dipecah: (a) nyata | (b) M6 `SPEC.md:361`, `:359`; (c) M7 `SPEC.md:81`; (d) `Permanen (SPEC.md:74)` |
| S-BOOT-18 `has_app_updates` | S20 | Dihapus (`check_for_update` NoOp terjaga; nilai sama dengan oracle yang scheduler-nya mati; C19) | — |
| S-META-02 `_user_settings` | S20 | Dihapus | — |
| S-META-09 `dateutil`/`sqlparse` (pengecualian) | S23 (U3) | Dihapus (port) | — (bila U3 ditolak: M7) |
| S-QUERY-05 `between` non-ISO (pengecualian) | S23 (U3) | Dihapus (port) | — |
| S-AUTH-03 tracker login | S8 | Dihapus | — |
| S-AUTH-10 `clear_expired_sessions` | S20 | Dihapus (kalimat `setup_boot_cache` tanpa pembaca dibuang) | — |
| S-AUTH-15 `send_login_link` | S8 | Dipecah: bagian rate limit nyata | Cabang aktif (job `_send_login_link`, email) D-4 di request, M6 `SPEC.md:370`, `:412` |
| S-MISC-04 `deferred_insert` | S20 | Dihapus (`save_to_db`, `insert_record`) | — |
| S-DOC-08 otomasi dan global search | S9 | Dipecah: global search nyata | Notification/Webhook/Assignment Rule/Milestone Tracker/Workflow M6 `SPEC.md:359`, `:412`; Server Script D9 `SPEC.md:34`, Q1 `SPEC.md:45`; Flow `Permanen (SPEC.md:73)`; `doc_events` khusus DocType dan indeks `sqlite_search` dari app lain "Saat app" (D-12 `docs/m1/decisions.md:23`) / M6 FR-SDK-1 `SPEC.md:383`; User Type non-standar: jangkar ditetapkan S9 (aturan 7b) atau dibawa ke U4 sebelum G3 |
| S-DOC-10 docinfo | S7 (`add_seen`/`add_viewed`, gel. 1), S19 (docinfo, gel. 3) | Dipecah | `additional_timeline_content` app lain "Saat app" (D-12 `docs/m1/decisions.md:23`); markdown2 di luar subset ke S-DESK-09; judul link dari Single atau `title_field` di luar meta M7 `SPEC.md:577` (masukan eksotis fail-closed) |
| S-DOC-12 controller `Unported` | Kode: S7 (pagar `doc_events` ToDo/Contact/DocShare, gel. 1); S9, S11, S14, S15 (gel. 2); S16, S17, S18, S19, S20 (gel. 3). Teks: G1, G2, G3 dari handoff | Dipecah: 14 controller M5 + System/Website Settings + controller tersembunyi M5-D17 | Controller M6 `SPEC.md:412`; DocType Layout, Translation, hapus DocType M6/M7; `Version.onload` HTML diff M6 `SPEC.md:412` |
| S-DOC-15 `dateutil` jalur tulis (pengecualian) | S23 (U3) | Dihapus (port) | — |
| S-DOC-17 lampiran | S9 (`log_error`) | Dipecah | Attachment Queue M6 `SPEC.md:412` (U4 b); hook berkas app lain "Saat app" |
| S-DOC-18 Submission Queue | S20 | Dihapus (port termasuk `get_latest_submissions` dan `unlock_doc`, fixture F12) | — |
| S-DOC-19 `follow_created_documents` | S14 | Dihapus | — |
| S-PERM-01 hook izin | Kode: S14 (Tag Link, Document Follow), S17 (User Invitation). Teks: G2, G3 | Dipecah | Attachment Queue M6 `SPEC.md:412` (U4 b); Communication/User Email M6 `SPEC.md:370`, `:412`; Workflow Action M6 `:359`; Prepared Report M6 `:360`; virtual M7 `:83`; Flow* `Permanen (SPEC.md:73)` |
| S-DESK-02 query whitelisted | S15 (`role_query`, `get_applicable_for_doctype_list`) | Dipecah | Report M6 `SPEC.md:360`, email `:370`; `get_user_linked_doctypes` (User Type) "Saat app"; review G2 B-1 M7 |
| S-DESK-05 workspace | S9 ((a) `log_error`), S10 ((c) enqueue `mark_as_completed`) | Dipecah | (b) widget Custom Workspace M6 `SPEC.md:412` (U4 b); (c) blok onboarding tanpa `onboarding_name` M7 `SPEC.md:577`, tautan kartu ber-`country` "Saat app", `get_step_details` di-port S10; terjemahan M7 `SPEC.md:80`; `add_to_apps_screen` app lain "Saat app" |

Baris di luar 25 yang berubah di M5:

| Stub | Tahap | Tindakan |
| --- | --- | --- |
| S-HTTP-02 | Semua pemilik method; teks oleh gerbang | Daftar "keluar dari jalur ini" bertambah (method timeline, customize, users, auth, jobs, backups); sisa M6 `SPEC.md:385`, `:404-412` |
| S-DOC-16 | S7, S11; teks G1/G2 | `User.active_sessions` (K-G2-8) dan `Scheduled Job Type.next_execution` nyata; sisa field/child virtual M7 `SPEC.md:83` |
| S-AUTH-13 | S17, S18; teks G3 | Diperluas: `send_welcome_mail_to_user`, sendmail `set_new_password`, `reset_password` cabang user aktif bila Email Account keluar ada; tetap M6 |
| S-QUERY-04 | S11 (teks) | Menyebut RQ Job/RQ Worker eksplisit (tetap M7 `SPEC.md:83`; U5 K6) |

Proyeksi: 12 baris dihapus utuh (S-HTTP-12, S-WWW-09, S-BOOT-18, S-META-02, S-META-09, S-QUERY-05, S-AUTH-03, S-AUTH-10,
S-MISC-04, S-DOC-15, S-DOC-18, S-DOC-19), 13 dipecah, ±8 baris baru (4.2); registri akhir ±63 baris, semuanya > M5,
"Saat app", atau `Permanen (SPEC.md:73|74|460)`, berjangkar sah menurut aturan 7b, dan berkelas.

### 4.2 Alokasi ID stub baru

| ID | Tahap | Isi | Kelas | Jangkar ("Dihapus di") |
| --- | --- | --- | --- | --- |
| S-JOB-01 | S20 | Scheduler tidak meng-enqueue method `scheduler_events` berstatus Unported (WARN sekali per proses per method); `execute_event` untuk method itu D-4 | D-4+diam | Per method: email M6 `SPEC.md:370`; Log Settings/Auto Repeat/Prepared Report/Email Account M6 `SPEC.md:412`; 2FA/OAuth M7 `SPEC.md:81`; Flow dan website `Permanen (SPEC.md:73\|74)` |
| S-JOB-02 | S20 | Job NoOp terjaga (`monitor.flush`, telemetri pulse, `update_link_count`) yang menjawab D-4 bila pagar menemukan data | D-4 | `monitor` dan pulse mengikuti pengecualian S-HTTP-13/S-BOOT-29 (M7); `update_link_count` M7 `SPEC.md:577` |
| S-JOB-03 | S14 (pertama), S22 | Email keluar bila Email Account outgoing ada: Notification Log, ringkasan Document Follow, notifikasi backup berkas | D-4 | M6 `SPEC.md:370`, `:412` |
| S-CLI-01 | S21 | Restore yang butuh `install_app` (backup tanpa `frappe` di `installed_apps`, `--install-app`) | D-4 | M6 `SPEC.md:389`, `:395` |
| S-DESK-08 | S16 | Customize Form `label`/Translation (label tidak kosong atau Translation untuk `doc_type` ada) | D-4 | M7 `SPEC.md:80` |
| S-DESK-09 | S19 | Isi Comment dengan sintaks markdown2 di luar subset | D-4 | M7 hardening `SPEC.md:577` (masukan eksotis yang sudah fail-closed, aturan K32) |
| S-META-10 | S12 | `DbTable.create` (tabel belum ada untuk DocType non-Single) | D-4 | M6 FR-DESK-10 `SPEC.md:358` |
| S-DOC-21 | S17 | Hapus User (`User.on_trash`) | D-4 | Pengecualian biaya bernama M6 (U4 a); bila ditolak, baris tidak dibuat (port) |
| S-AUTH-16 | S6 (cadangan) | Kelas password yang hasil zxcvbn-nya tidak setara oracle: simpan password saat kebijakan aktif D-4 | D-4 | Hanya bila diperlukan; jangkar ditetapkan bersama ORCH (aturan 7b) |
| S-HTTP-24 | cadangan | Sisa M5 yang ternyata butuh baris tersendiri | sesuai isi | Per isi, aturan 7b |

Tahap pertama yang memakai AREA baru menambahkannya ke daftar AREA D-5 di kepala `docs/stubs.md` lewat bagian
"Registri" handoff: JOB oleh S14 (S-JOB-03), diterapkan G2; CLI oleh S21 (S-CLI-01), diterapkan G3.

### 4.3 Gerbang registri M5

| Syarat | Cek mesin | Pemilik | Bergerbang |
| --- | --- | --- | --- |
| Tidak ada token "Dihapus di" ≤ M5 | `stub_registry` aturan 6, `KARAT_STUB_GATE=M5` | Pemilik baris; teks multi-tahap oleh gerbang | Gladi G4, bawaan sejak S26b |
| Jangkar sah dan sadar milestone | Aturan 7 (rentang `SPEC_SAH`) + aturan 7b baru (milestone butir > gerbang), registri uji lulus/gagal | S24 | Sejak gerbang ≥ M5 |
| Kelas guard dan tanpa "dinilai" | Aturan 8 dan 9 (tetap) | Pemilik baris | Selalu (tegas sejak M4) |
| Pengecualian biaya bernama hanya yang disetujui user | Aturan 7 terhadap tabel ADR 0003 (pengecualian M5 baru bertanda "usulan, menunggu user" sampai dijawab) | S24, S26 | Selalu |
| Nol 501, nol 5xx khusus Karat, nol `Karat M1:` di E2E M5 dan difftest `desk/` | H5, H9 (semua log proses Karat termasuk worker), H11 | S3, S10, S24 | Sejak gerbang ≥ M5 |
| Method Desk admin M5 di oracle terdaftar di registri Karat | `oracle_methods.rs` diperluas | S24 | Tahap `rust`, tegas sejak G4 |

## 5. Tata letak suite dan pemilik skenario

### 5.1 Direktori

| Direktori | Isi | Pemilik |
| --- | --- | --- |
| `scenarios/write/harness/` | `ddl_reset`, `ddl_reset_after`, `ddl_index`, `ddl_modify` (`ddl: true`); `settle_job_karat` | S2; S10 |
| `scenarios/read/fixture/` | `v5_users` (login user v5 tanpa tulisan) | S4 (dijalankan sesudah G1) |
| `scenarios/write/delete/non_str_name`, `scenarios/write/bulk/delete_items_bool_name` | DEV-46 | S1 |
| `scenarios/read/misc/get_open_count`, `scenarios/read/user/getdoc_user_forbidden`, `scenarios/write/timeline/getdoc_seen` | Infrastruktur dokumen | S7 |
| `scenarios/read/auth/` | `password_strength` / `get_password` / `update_password_guest`, `verify_password` | S6 / S8 / S18 |
| `scenarios/write/auth/` | `login_lockout`, `send_login_link_rate` / `change_password`, `update_password_old`, `rate_limit_reset_password` (semua `reset`) | S8 / S18 |
| `scenarios/read/jobs/error_log_fingerprint`, `scenarios/write/jobs/error_log_*`, `scenarios/write/global_search/`, `scenarios/write/guard/review_global_search_child`, `scenarios/write/file/settings_reset`, `scenarios/write/www/login_footer_topbar` | Error Log, global search, Settings | S9 |
| `scenarios/write/bulk/submit_missing_doc_error_log`; skenario lama `write/delete/*`, `write/bulk/*`, `write/desk/workspace_widgets_admin` (penanda DEV-29) | Antrean dan worker | S10 |
| `scenarios/read/jobs/` (selain `error_log_fingerprint` dan `submission_queue_latest`), `scenarios/write/jobs/{scheduled_job_type_stop,skip_next_execution,execute_event}`, `scenarios/desk/jobs_*` | Scheduled Job Type | S11 |
| `scenarios/read/jobs/submission_queue_latest` | Submission Queue | S20 |
| `scenarios/read/customize/`, `scenarios/desk/customize_form_open`, `scenarios/write/{customize,custom_field,property_setter}/` | Customize Form (`write/**` `ddl: true`, `reset`) | S16 |
| `scenarios/read/timeline/share_get_users`, `scenarios/write/timeline/{assign,assign_share,assign_bulk,share,follow,todo_rest,delete_cascade}`, `scenarios/desk/todo_form`, `scenarios/desk/realtime/timeline_assign_events` | Timeline I | S14 |
| `scenarios/read/timeline/{tags,get_next,docinfo_comments,communications,mentions_search}`, `scenarios/write/timeline/{comment,comment_delete,comment_mention,comment_image,like,tag,notification_read}`, `scenarios/desk/timeline_form`, `scenarios/desk/realtime/timeline_comment_events` | Timeline II | S19 |
| `scenarios/read/user/{user_methods,getdoc_role_perm_docs}`, `scenarios/read/perm_manager/`, `scenarios/read/user_permission/`, `scenarios/desk/user/`, `scenarios/write/perm_manager/{add_update_remove,custom_docperm_set_value}` | Users I | S15 |
| `scenarios/read/user/{getdoc_user_admin,getdoc_user_self}`, `scenarios/write/user/{insert_minimal,insert_with_role,disable_user,user_type_change,username_collision,errors}`, `scenarios/write/role/`, `scenarios/write/perm_manager/effect_immediate` | Users II | S17 |
| `scenarios/write/user/{add_role_then_login,password_weak,self_settings,generate_keys,clear_session_own}`, `scenarios/write/user_permission/`, `scenarios/www/update_password_*` | Users III | S18 |
| `scenarios/read/backups/`, `scenarios/write/backups/route_traversal`, `scenarios/desk/backups/` | `/backups` dan page | S22 |
| `scenarios/read/filter_shape/between_non_ascii`, `scenarios/write/naming/review_dnr_sanitize_column_upper`, `scenarios/write/www/redirect_regex` | `dateutil`, `sqlparse`, regex | S23 |
| `scenarios/read/bench/` (T11, T12) | Bench M5 | S25 |
| `scenarios/write/dbdiff.yaml` (aturan) | Per bagian: skema S2, Error Log S9, metadata job S10, customize S16, User S17 | `--patch` per bagian |

Semua file baru berlabel `milestone: M5`; skenario yang menulis data admin (M5-D5 c) wajib `isolation: reset`, dan yang
menjalankan DDL juga `ddl: true`. Skenario yang meniru 5xx oracle tidak ditaruh di `desk/` (E-18). Total ±125–140
skenario baru (timeline ±22, customize ±19, users ±31, jobs ±15–20, auth ±12, backups 7, harness/fixture ±7, Error
Log/global search/Settings ±8, `dateutil`/regex ±3, infrastruktur ±3).

### 5.2 Spec Playwright

Semua test di spec M5 bertag `{ tag: '@M5' }` (M5-D3). Spec ditulis di awal tahap pemiliknya terhadap OE
(`E2E_TARGET_KIND=oe`) atau oracle hidup (hanya bila aman), lalu Karat dalam mode laporan sampai G4. Langkah yang menulis
data admin memanggil `requireRestoredRun()` di oracle.

| Spec | Isi | Penulis (gel.) | Pemilik integrasi |
| --- | --- | --- | --- |
| `desk-password.spec.ts` | Password control tanpa dialog 501, indikator kekuatan (KT Types, tanpa simpan di oracle hidup) | S6 (1) | S24 |
| `error-log.spec.ts` | Error Log `e2e-`: Not Seen → Seen, Show Similar Errors, panel statistik | S9 (2) | S24 |
| `desk-customize.spec.ts` | Acceptance 1 a–e (M5-D2 butir 1); dua proses | S16 (3) | S24 |
| `desk-custom-field.spec.ts` | Form Custom Field baru, field muncul di form DocType target | S16 (3) | S24 |
| `desk-user-role.spec.ts` | Acceptance 2 a–f (M5-D2 butir 2); dua proses, `eventually` 2 detik | S18 (3) | S24 |
| `desk-my-settings.spec.ts` | K-G2-8: dialog My Settings, Change Password, View Full Profile, Sign Out sesi lain (Sign Out sesi lain, ganti tema, dan session defaults memanggil `requireRestoredRun()` di oracle) | S18 (3) | S24 |
| `desk-timeline.spec.ts` | Acceptance 4 a–e (M5-D2 butir 4) | S19 (3) | S24 |
| `desk-timeline-two.spec.ts` | Acceptance 4 dua proses: comment/assignment lewat realtime, mengetik `@` di komentar (`get_names_for_mentions`), membuka panel lonceng (`set_seen_value`), `assign_to.close`, mark all as read (langkah lonceng dan mark all as read memanggil `requireRestoredRun()` di oracle) | S19 (3) | S24 |
| `desk-jobs-scheduler.spec.ts` (K-M5-35; semula `jobs-scheduler.spec.ts`, diganti supaya masuk proyek `desk-*` di `e2e/playwright.config.ts`) | Execute SJT, SJL `Complete`, indikator dan tombol Enable Scheduler (tulis hanya Karat) | S20 (3) | S24 |
| `desk-sweep-m5.spec.ts` | Sapuan A7 tombol M5 (Administrator dan `user_limited`), termasuk panel lonceng, `@` di komentar, dan form KT Queued Submit F12 | S24 (4) | S24 |
| Spec M4 (16) | Dipertahankan; helper `waitListLoaded` dipakai di semua spec yang menunggu `list_update` | — | S24 |

### 5.3 Peta acceptance M5

| Klaim | E2E | Difftest | Uji multi-proses / integrasi |
| --- | --- | --- | --- |
| 1a. Custom Field lewat Customize Form (DDL, Permission Log) | `desk-customize` a | `write/customize/add_field_desk`, `add_field_types`, `unique_orphan`, `remove_reset_trim` (dbdiff skema) | `schema-noop` atas DB E2E Karat; `roundtrip.sh` skema vs oracle |
| 1b. Field muncul di form dan nilai tersimpan | `desk-customize` b, `desk-custom-field` | `write/customize/add_field_desk` (savedocs + getdoc), `read/customize/meta_merged` | — |
| 1c. Proses lain melihat field tanpa restart | `desk-customize` c (`user_limited` di proses B) | — | `crates/karat-http/tests/perm_two_appstate.rs` (invalidasi meta, S7) |
| 2a. Role dan aturan Role Permission Manager | `desk-user-role` a | `write/role/insert_and_disable`, `write/perm_manager/add_update_remove` | — |
| 2b. User baru lewat Desk, password lewat dialog Change Password | `desk-user-role` b | `write/user/insert_minimal`, `insert_with_role`, `write/auth/change_password` | — |
| 2c. Izin langsung berlaku, grant dan revoke ≤ 2 detik | `desk-user-role` c–d (proses B) | `write/perm_manager/effect_immediate`, `write/user/add_role_then_login`, `write/user_permission/insert_validate` | `crates/karat-http/tests/perm_two_appstate.rs`: request pertama benar untuk role (S17) dan User Permission (S18), benar sesudah invalidasi untuk Custom DocPerm (S15) |
| 2d. Nonaktif/cabut role desk memutus sesi | `desk-user-role` e | `write/user/disable_user`, `user_type_change` | — |
| 2e. My Settings (K-G2-8) | `desk-user-role` f, `desk-my-settings` | `write/user/self_settings`, `read/user/getdoc_user_self` | — |
| 3. Dua scheduler, tepat sekali per slot | `desk-jobs-scheduler` (baca/tulis Karat) | `read/jobs/*`, `write/jobs/execute_event` (efek job vs oracle di jendela) | `scheduler_two_procs.rs` (I0–I4: pengalihan terbukti, per slot, tanpa ganda), uji `FixedClock` termasuk split-brain |
| FR-CLI-5 `karat dev` (web, worker, dan scheduler dalam satu proses) | — | — | `crates/karat-cli/tests/dev_smoke.rs` (S20) |
| 4a. Comment di timeline | `desk-timeline` a, `desk-timeline-two` | `write/timeline/comment`, `desk/realtime/timeline_comment_events` | — |
| 4b. Assignment di timeline dan notifikasi | `desk-timeline` b, `desk-timeline-two` | `write/timeline/assign`, `desk/realtime/timeline_assign_events` | — |
| 4c. Tag di sidebar dan list view (E-22) | `desk-timeline` c | `write/timeline/tag`, `read/timeline/tags` | — |
| 5a. Backup oracle → restore Karat | — | `read/backups/*` | `acceptance5.sh` arah oracle → Karat (dbdiff, skema, berkas, layanan baca) |
| 5b. Backup Karat → restore Frappe image oracle | — | — | `acceptance5.sh` arah Karat → oracle (`bench restore` tanpa prompt, `bench migrate` tanpa perubahan skema, `get_doc`) |

Syarat bersama: semua respons < 500, nol error console di luar daftar izin, nol `Karat M1:` di log semua proses Karat.

## 6. Alokasi deviasi dan errata

Nomor berikutnya sesudah DEV-46 (dialokasikan Gate 2). DEV-26 tetap tidak dipakai; DEV-38 cadangan U6 M4 yang tidak
dipakai. Nomor yang diusulkan berbeda oleh catatan riset (DEV-47/48 customize dan jobs, DEV tanpa nomor timeline, cli,
users; gaps C8) diganti tabel ini.

| ID | Tahap | Isi | Syarat |
| --- | --- | --- | --- |
| DEV-46 | S1, S14 | Nama bukan str pada DocType ber-`name` teks diperlakukan sebagai dokumen tidak ada tanpa query (`delete_items` langsung dan job `delete_bulk`, `frappe.client.delete`, `delete_doc_json`, `assign_to.remove`/`remove_multiple`/`set_status`); `DELETE __Auth` mengikat bentuk teks. Upstream menghapus massal semua baris yang bernilai numerik sama | Pasti (Gate 2), perluasan U5 K1 |
| DEV-47 | S10 | Worker at-least-once: job yang lease-nya kedaluwarsa diantre ulang sampai `job_max_attempts` (3), lalu `failed` "AbandonedJobError" dengan Error Log. Upstream: job yang ditinggalkan worker mati langsung `failed` tanpa ulang | Pasti (SPEC FR-JOB-2) |
| DEV-48 | S16 | Method Customize Form yang menulis menuntut `write` Customize Form; upstream cukup `read` (`handler.py:run_doc_method`) | U5 K3 |
| DEV-49 | S16 | `rename_fieldname` menjalankan `validate_column_name` atas fieldname baru sebelum DDL; upstream menyisipkannya mentah ke `ALTER TABLE … CHANGE COLUMN` | U5 K4 |
| DEV-50 | S19 | `get_tagged_docs` dan `get_documents_for_tag` hanya mengembalikan dokumen yang boleh dibaca user sesi | U5 K2 |
| DEV-51 | S21 | Kredensial DB untuk biner client lewat `--defaults-extra-file` 0600, bukan argv; byte header gzip member pertama berkas backup berbeda dari Python/gzip CLI (tidak terlihat oleh pembaca gzip) | Pasti (NFR-1) |
| DEV-52 | S20 | `CroniterBadDateError` satu SJT dicatat lalu scheduler lanjut ke SJT berikutnya; upstream menghentikan sisa loop site pada tick itu, dengan urutan acak (`utils/scheduler.py:111-150`) | Pasti (dialokasikan revisi 1, F3) |
| DEV-53 | S20 | `karat schedule` kedua untuk site yang sama tetap hidup sebagai cadangan dengan lease pemimpin Redis; upstream `bench schedule` kedua keluar segera (exit 0) karena FileLock non-blocking gagal diambil (`utils/scheduler.py:35-53`) | Pasti (FR-JOB-3 dan acceptance 3 meminta dua proses scheduler aktif) |
| DEV-55 | G2-fix | L1 meta tidak menyimpan meta dari read view transaksi lama (koneksi lepas autocommit, epoch ganda); revoke izin lintas proses berlaku di bawah beban. Upstream juga basi (meta Redis tanpa TTL sesudah revoke) | Fail-safe (K-M5-31, review G2 G2D-1; dialokasikan ORCH pra-gelombang 3) |
| DEV-56 | G2-fix-c | Cadangan paritas `write/jobs/scheduled_job_type_stop` atau beda harness lain yang terlihat dari luar | Bila dipakai (K-M5-30) |
| DEV-57 | G2-fix-b | Cadangan antrean/schema bila perbaikan G2A-*/G2B-* tidak bisa meniru upstream persis | Cadangan (K-M5-34 meniru semuanya) |
| DEV-45 (diperluas) | G3-fix-u | `frappe.desk.form.utils.get_next` atas `sort_field` ber-mask (tanpa hak unmask) atau field permlevel yang tidak terbaca user diganti diam-diam ke `creation` dengan `sort_order` sama (lokasi `form_utils.rs:get_next`), konsisten dengan ORDER BY ber-mask K-M5-33 (G3C-1, tanpa DEV baru) | Fail-safe (K-M5-49) |
| DEV-51 (teks) | G3-fix-j | Berkas opsi `--defaults-extra-file` meng-escape `"` (G3E-1); berkas opsi di direktori sementara pribadi 0700 dan dibersihkan saat sinyal (G3E-3, tanpa DEV baru kecuali terlihat) | Pasti (K-M5-53) |
| DEV-58 | G4-fix-u | `Document.add_comment` lewat `run_doc_method`/`execute_doc_method` (semua pintu, satu titik `ops.rs:add_comment_method`): untuk pemanggil selain Administrator `comment_email` = user sesi, `comment_by` milik user sesi, `comment_type` selain "Comment" ditolak sebelum tulisan (G4B-4) | Fail-safe (U5 K12, K-M5-71; dialokasikan ORCH pasca-G4) |
| DEV-57 (diperluas) | G4-fix-j | `karat set-config -p` fail-closed untuk int di luar i64/u64 dan nilai non-finite (exit bukan nol, berkas tidak berubah); upstream menulis int utuh atau `Infinity` (G4C-2) | Pasti (K-M5-76) |
| DEV-45 (G4B-3) | G4-fix-u | `get_next`: `sort_field` dikanonikalisasi ke kolom meta menurut pencocokan identifier MariaDB sebelum fail-safe K-M5-49 (tanpa DEV baru) | Fail-safe (K-M5-69) |
| DEV-49 (teks) | G4-fix-h | Klaim "dbdiff isi dan skema skenario tetap tegas" dikoreksi sesudah dbdiff skema skenario membandingkan definisi dan posisi kolom satu sisi (G4E-1) | Teks (K-M5-73) |
| DEV-29 (dipersempit) | S10 | Hanya callback `frappe.db.after_commit` in-process (`File._delete_file_on_disk`) yang sinkron sebelum respons; semua `frappe.enqueue` lewat antrean | Pasti |
| DEV-37 (diperluas) | S9 (S10, S11, S17 lewat handoff) | Isi Error Log gaya Karat juga untuk metadata `background_job`, `details` Scheduled Job Log `Failed`, Error Log email selamat datang/reset, dan 5xx (C4: tanpa DEV baru) | Pasti |
| DEV-21 (tetap) | — | `encryption_key` tidak dibangkitkan Karat sampai `karat new-site` M6 | — |

Errata (ditulis S26 ke `docs/spec-errata.md`):

- E-22 acceptance 4 (tag di sidebar form dan list view, bukan timeline) (U8 a);
- E-23 dicadangkan bila user ingin tafsir acceptance 2/3/5 (U8 b–d) dicatat sebagai errata, bukan tafsir di keputusan.

Tafsir yang bukan errata dicatat di laporan bagian "Beda dari SPEC": FR-CLI-1 ditarik ke M5 (U7), controller tersembunyi
(M5-D17), lock scheduler Redis dengan proses cadangan (DEV-53, M5-D9 d), at-least-once (DEV-47).

## 7. Carry-over M4

Aturan pemilahan (pola K32): **M5** untuk butir yang menyentuh jalur M5, keamanan, atau acceptance; **M7** untuk
masukan eksotis yang sudah fail-closed atau sudah tercatat; **tutup** bila cukup bukti. Tidak ada butir yang dibuang.

| Butir | Asal | Tujuan | Tahap | Cara verifikasi / alasan |
| --- | --- | --- | --- | --- |
| A7 sapuan E-15 Desk (nol 501/`Karat M1:`/5xx khusus Karat), termasuk tombol custom DocType inti dan halaman www yang ditautkan (`/me` → `/update-password`, `/third_party_apps`) | review G4 bagian 6 | M5 | Review pembuka lensa B (daftar), S24 (`desk-sweep-m5`), pemilik tombol | Tombol M5 (User, Role, Customize Form, SJT, Error Log) di-port atau D-4 berjangkar dan terdaftar di spec |
| Kelas "bool/int sebagai nama" | S18b M4, report 7.2/7.3 | M5 | S1 (DEV-46), review pembuka lensa A | Mencari jalur lain yang mengikat nilai bukan str ke kolom teks `name` (filter `name = true`, `get_value` nama bool, `frappe.client.get` nama int); temuan ke DEV-46 atau M7 |
| B1/B2 pemindai PDF | review G4 | M7 | Review pembuka lensa A (konfirmasi) | Tidak ada fitur M5 yang menyentuhnya; lampiran seed F8 bukan PDF |
| B3 port BeautifulSoup | review G4 | M5 sebagian | S19 | Korpus paritas `sanitize_html` dan `extract_mentions` untuk konten Quill; sisanya M7 |
| B4 413 chunked | review G4 | M7 | — | `/backups` hanya unduhan |
| B8 paritas PIL `strip_exif_data` | review G4 | M7 | S18 (cek regresi) | Foto `user_image` My Settings melewati jalur yang sama; tidak ada perubahan perilaku |
| Butir unchecked G4 (pemindai PDF linear, kunci L1 `singles.rs` per nama yang diminta, C5 soup footer) | handoff-wave4 8.5 | M7 kecuali review pembuka menemukan kebocoran | Review pembuka lensa A | — |
| Race cache Redis antar-tes di biner uji paralel (`boot_db.rs`) | S18b `2942af9` | M5 (aturan) | Semua tahap ber-uji DB | Uji DB yang menyentuh `roles`/`bootinfo`/`user_permissions` memakai prefix site per tes (pola `two_process.rs`) atau serial; butir daftar periksa review |
| Race list view (`doctype_subscribe` sebelum muatan pertama) | S18b `ec8d148` | M5 (aturan) | S3 (`waitListLoaded`), semua spec | Wajib di spec yang menunggu `list_update` |
| Galat transport socket.io oracle di luar CONNECT, nama hash seluruhnya angka, awalan waktu | handoff-wave4 8.6 | Batas diketahui | — | Peluang tetap; dicatat di laporan |
| Penjaga seed buta tulisan tanpa `modified` (C-3) | review G4 C-3 | **M5** (ditarik) | S2 | Alur timeline menulis `_liked_by`/`_comments`/`_user_tags`/`_assign` dengan `update_modified=False` |
| `CI=1` mematikan penjaga Playwright (C-4) | review G4 C-4 | M7 | — | Tidak menyentuh M5 |
| K-G2-8 `active_sessions`/My Settings | K-GATE2-9 | M5 | S7 (infra), S17 (User), S18 (E2E) | Spec `desk-my-settings`, uji negatif J20/J21 |
| DEV-46 | K-GATE2-10 | M5 | S1 | Tahap pertama |
| GHSA DEV-25/42/45/46 dan kandidat baru U5 | K-GATE2-11 | ORCH (di luar repo) | — | Draf ORCH, pengiriman user |
| Inventaris notice pustaka yang ditiru (gunicorn, nginx, MarkupSafe, PyPika, RQ, dan lainnya) | K-GATE2-14 | M5 | S1 (inventaris), G1 (penerapan), S26 (periksa) | Notice per ADR 0006 B |
| Visibilitas repo dan push | K-GATE2-15 | User | U9 | — |
| Waktu CI 45 menit dan optimasi | K-GATE2-12 | M5 | M5-D4 | — |
| Tindakan manual K-G4-6 dan sisa riset M5 G11 | report M4 bagian 12, gaps G11 | ORCH/user | Bootstrap | Yang ditolak izin masuk laporan |
| Review G2 B-1 (`Lookup::Other`) | K-G3-11 | M7 | — | Query M5 baru masuk registri query Rust, tidak lewat `Lookup::Other` |
| P4 S13 `parse_json`/posisi galat `json_loads` | K-G3-11 | M7 | — | Skenario JSON rusak M5 (`add_comment`, `assign_to.add`, `save_customization`) membandingkan `exc_type` saja |
| B-4 `karat_db::table_name` nama berawalan `__` | review G2 | M5 (cek) | S21 | Jalur backup Karat tidak lewat `table_name` DocType (`__Auth`, `__global_search`, `__UserSettings`) |
| B-3, B-5, B-6 | review G4 | M7 | — | Masukan eksotis fail-closed |
| Kandidat B12 kecil (`authz.rs:validate_auth` tanpa cache) | K-G4-4 | M7 | S25 (catat bila terlihat di bench) | — |

Daftar periksa review pembuka (ditulis bootstrap ORCH, ≤ 15 butir per lensa): lensa A memuat butir kelas nama bukan
str, B1/B2/B4/B8, butir unchecked G4, race cache uji, dan jalur keamanan yang berubah sesudah `ede91dd` (tidak ada,
dicek); lensa B memuat sapuan A7 dengan daftar tombol form User, Role, Customize Form, Scheduled Job Type, Error Log,
page `backups`, dan `/me`.

## 8. Perkiraan ukuran

| Tahap | Produksi (baris) | Uji (baris) | Skenario/spec baru |
| --- | --- | --- | --- |
| Bootstrap ORCH | ±80 (`res-lock.sh`; dokumen; alat laporan ±600 Python tidak dihitung) | ±150 (`test-cost.sh`, uji semafor) | 0 |
| S1 | 150–300 (DEV-46, `name_comparable`, O2) | 200–300 | 2 |
| S2 | 1.550–2.150 Rust/shell (skema, reset, MyISAM, O1, penjaga, sandbox dengan worker/socketio/detak, pagar oracle hidup, `.dirty`) | 600–850 | 4 |
| S3 | 1.050–1.550 (runner, target OE dan pagar, O3, O7, O8, W7, baris acceptance, `ci-stats.py`) | 450–700 | 0 |
| S3b | 350–550 (O4, pemindahan tahap `rust` bersyarat) | 250–400 | 0 |
| S4 | 100–200 shell (+ 0,8–1,2 ribu Python/JSON, 250–350 SQL) | — | 1 |
| S5 | 950–1.350 (J0, `KARAT_JOBS_BACKEND`, kerangka CLI, `update_site_config`) | 400–500 | 0 |
| S6 | 1.500–1.900 (+ data ±800 KB, generator ±80) | 450–650 (+ property ±200) | 1 + 1 spec |
| S7 | 1.600–2.150 (+ `add_seen`/`add_viewed`, pagar `doc_events`) | 900–1.200 (+ `perm_two_appstate.rs`) | 4 |
| S8 | 800–1.050 | 900–1.100 | 4 |
| S9 | 1.200–1.800 | 600–800 | ±8 + 1 spec |
| S10 | 1.800–2.500 (+ harness 300–500 termasuk) | 700–1.000 | 2 (+ ulang skenario lama) |
| S11 | 1.300–1.800 | 700–1.000 (+ korpus) | ±10 |
| S12 | 1.400–1.900 | 900–1.200 (+ golden) | 0 |
| S13 | 1.100–1.500 (+ data Unicode) | 750–950 | 0 |
| S14 | 1.600–2.000 | 900–1.100 | ±10 |
| S15 | 1.600–2.000 (+ data ±600) | 900–1.100 | ±10 |
| S16 | 1.800–2.400 | 900–1.200 | ±19 + 2 spec |
| S17 | 1.900–2.400 | 1.100–1.300 | ±12 |
| S18 | 1.200–1.600 | 700–900 | ±12 + 2 spec |
| S19 | 1.950–2.300 (− `add_seen`/`add_viewed`, + `set_seen_value`, `get_names_for_mentions`) | 1.000–1.200 (+ korpus) | ±14 + 2 spec |
| S20 | 1.700–2.400 (+ method Submission Queue) | 1.000–1.450 (+ uji hitam, `dev_smoke.rs`) | 1 + 1 spec |
| S21 | 1.600–2.100 | 1.000–1.200 | 0 |
| S22 | 1.500–2.000 (+ `acceptance5.sh` ±350 shell) | 800–900 | 7 |
| S23 | 1.700–2.800 | 800–1.200 (+ korpus) | 1 (+ 2 yang sudah ada) |
| S24 | 300–700 (aturan 7b, `check-m5-docs.sh`, perbaikan) | 1.100–1.600 TS | 1 spec |
| S25 | 300–600 skrip | 100–200 | 2 |
| S26 | ±100 dan dokumen | — | 0 |
| **Total** | **±32–44 ribu**, dikurangi tumpang tindih perekat ±1–1,5 ribu: **±31–43 ribu** | **±19–25 ribu** | **±125–140 skenario + 10 spec + 3 uji multi-proses** |

Angka mentah per tahap diambil dari catatan riset (timeline 8, customize 8, users 8.1, jobs 8.1, auth 8, cli 8,
acceptance 8.1, ci 8) dengan tumpang tindih yang sudah diputus (DocShare, zxcvbn, harness DDL, `SiteRunner`, endpoint
password, Error Log; gaps 0 butir 9), ditambah celah tanpa pemilik (global search, `get_open_count`, System/Website
Settings, User Invitation, Submission Queue, `impersonate`, `dateutil`/`sqlparse`/regex).

Konversi ke waktu (data `docs/m4/report.md` bagian 3):

- **Laju M4**: produksi +37.058 baris bersih dalam 6,34 H (36,13 jam aktif; H = 5,7 jam), yaitu ±5,8 ribu baris per H,
  sudah termasuk gerbang, review, perbaikan, dan tiga run penutupan.
- **Galat perkiraan baris M4**: realisasi 1,37× batas atas plan mentah (37,1 vs 27 ribu; 1,37–1,76× rentang mentah,
  0,95–1,43× terkoreksi). Rencana ini memakai faktor ±1,3 untuk rentang (±40–56 ribu). Nilai tengah terkalibrasi M4
  (batas bawah mentah × 1,76, batas atas × 1,37) adalah ±55–59 ribu.
- **Kode dan review M5**:
  - mentah 31–43 ribu / 5,8 = ±5,3–7,4 H;
  - terkoreksi 40–56 ribu / 5,8 = **±6,9–9,6 H**;
  - terkalibrasi M4 55–59 ribu / 5,8 = ±9,5–10,2 H.
- **Tambahan ±0,5–0,8 H**:
  - jendela fixture v5 (45–60 menit + `ci.sh full`);
  - skenario `reset` dan DDL di jendela G2/G3 (±55 skenario `reset` baru vs 35 di M4);
  - jendela G3/G4 masing-masing 3–5 jam;
  - uji acceptance 3 (±60 detik per run) dan acceptance 5 (±3 menit per run);
  - CI 45 menit per run di ±4 gerbang, gladi resik, dan tiga run penutupan.
- **Total ±7,4–10,4 H** (±42–59 jam aktif); nilai tengah terkalibrasi M4 **±10,4 H**. Dengan pola M4 (36 jam aktif dalam
  ±2,1 hari kalender) ditambah jeda batas pemakaian: ±3–5,5 hari kalender.
- **Biaya**: M4 ±$46 per jam aktif ($1.644 / 36,13), jadi M5 ±$1.950–2.750 setara API; riset dan rencana M5 sudah
  terpakai di workflow `wf_ce175b7a-ff8` (dihitung di laporan).
- **Pembanding**:
  - revisi Gate 1 M5 3–4 H → 1,85–3,5×; nilai tengah terkalibrasi (±10,4 H) melewati 3× batas bawah (9 H);
  - proyeksi laporan M4 (faktor 1,70–2,54×) 5,1–10,1 H → ujung atas dan nilai tengah terkalibrasi sedikit di atas
    rentang;
  - ini dilaporkan di setiap gerbang dan di laporan M5; ORCH membawa U3 (jadwal ulang S23) ke user di G2 bila
    proyeksi melewati 9 H.

Pemantauan: agen gerbang menulis tabel baris produksi per tahap terhadap batas atas tabel ini di handoff gelombang.
Tahap > 2× batas atas dibahas ORCH sebelum gelombang berikutnya. Tahap harness (S2, S3, S3b, bagian harness S10)
dibandingkan dengan rasio harness M4 (2,4×). Satu FR yang ternyata > 3× perkiraan → berhenti dan tulis draft ADR
(CLAUDE.md). Kandidat terbesar:

- S10 (antrean dan worker, XL; migrasi DEV-29 menyentuh skenario M3/M4);
- S23 (`dateutil`: sebaran perkiraan terlebar; batas internal 1,5× dengan detektor D-4 fail-closed; U3 ke user di G2
  bila proyeksi milestone > 9 H);
- S2, S3, dan S3b (harness; M4 S3 realisasi 2,40×);
- S7 (infrastruktur lebar di jalur kritis);
- S19 (subset markdown2 dan detektor D-4);
- S16 dan S17 (Customize Form dan User, banyak cabang upstream);
- S6 (zxcvbn; paritas korpus di luar golden).

## 9. Aturan kerja paralel

Warisan `docs/m4/plan.md` bagian 9 dan `docs/m3/plan.md` bagian 8 tetap berlaku utuh: algoritma `commit-own.sh`
dengan CAS `update-ref`, daftar larangan git, dan aturan file bersama. Tambahan M5 dan pelajaran M4 (`docs/m4/handoff-wave1..4.md`,
`docs/m4/handoff-keputusan.md` bagian 4) di bawah.

### Mulai dari tree bersih

- Commit bootstrap `-s ORCH` (pra-gelombang, bukan S1) masuk sebelum agen lain mulai, supaya tabel kepemilikan berlaku
  terhadap HEAD yang sama. Di setiap gerbang ORCH meregenerasi `owners.tsv` (M5-D22 c).
- Cek ORCH sebelum setiap gelombang:
  - `SHOW DATABASES LIKE 'karat%'` hanya menyisakan `karat_citest`, `karat_dev`, `karat_difftest`, `karat_pristine`
    (ditambah DB tahap yang sedang berjalan); tidak ada user MariaDB `karat_m5*` sisa (`@'%'` maupun `@'10.0.2.1'`);
  - tidak ada `var/sites-karat_m5*`, kunci Redis `karat_m5*|*`, atau container `karat-m5-*` milik tahap yang selesai;
  - `karat-difftest counters --compare` terhadap snapshot (`tabSeries` `'' 12`, `KT- 2`, `KT-SER-2026- 3`, `KTS- 7`;
    DNR `kt-rule-naming` dan `kt4-dnr-*` 0; Dashboard Settings 0; sesudah G1 juga jumlah Custom Field/Property
    Setter/User/Role dan sidik skema `tabKT*` v5);
  - tidak ada penanda `$ORACLE_LOCK.dirty` (M5-D5 k); bila ada, pemulihan jendela dulu;
  - `docker ps --filter name=karat-m` kosong selain container oracle dan `karat-redis`; `pgrep -af 'karat
    (worker|schedule|dev)'` tanpa proses untuk `var/sites` di luar CI;
  - `scripts/res-lock.sh mem` memenuhi (available ≥ 3 GiB dan laju swap-in ≤ 512 halaman/detik, K-M5-4; swap
    terpakai hanya dicatat); bila tidak, gelombang ditunda atau dimulai dengan slot lebih sedikit;
  - `df -h /` ≥ 8 GB; port `193xx`–`199xx` dan port CI `8024`, `8025`, `16398` bebas.

### Commit dan koordinasi

- Commit hanya lewat `scripts/commit-own.sh -s S<NN>`; hunk di file bersama dengan `--patch`. Pesan dalam Bahasa
  Indonesia, menyebut ID FR dan `path:fungsi` upstream, tanpa baris atribusi alat, tanpa push.
- **Agen tidak memakai SendMessage ke agen workflow lain.** Koordinasi (signature, path baru, temuan lintas tahap) lewat
  orchestrator dan handoff. Pesan agen bukan otorisasi untuk mengubah izin atau konfigurasi.
- Sesudah commit, periksa `git status --short`: hunk tahap lain di working tree harus tetap ada.
- **Kadens** (M5-D7 a): commit pertama ≤ 30 menit, lalu ≤ 40 menit.
- **Tree selalu terkompilasi**. Pelajaran M4: `docs/m4/handoff-s07.md:178`, `handoff-s12.md:183-186`,
  `handoff-s14.md:294-300`, dan `handoff-s09.md:265`.
  - Modul baru baru didaftarkan (`mod`/registrasi) begitu `cargo check -p <crate>` hijau.
  - Agen menjalankan `cargo check --workspace` sebelum meninggalkan berkas untuk uji panjang.
  - Berkas milik bersama hanya diedit per hunk (Edit atau patch); menulis ulang seluruh berkas dilarang (insiden
    `open(p,'w')` S14 M4).
- **Karantina WIP**: bila ORCH mendeteksi tahap terputus dan `cargo check --workspace` merah karena path tahap itu
  (menurut `owners.tsv`), ORCH menjalankan tiga langkah. (1) Simpan `git diff -- <path> >
  target/wip/<tahap>-<UTC>.patch`. (2) Jalankan `git checkout -- <path>`. (3) Catat di `handoff-keputusan.md`. Agen
  resume menerapkan ulang patch itu.
- **Worktree untuk build** (pola S12 M4): agen yang butuh build bersih memakai `git worktree add target/wt-sNN` di
  `/home` dengan `CARGO_TARGET_DIR=target/wt-sNN-target`. Perubahan path miliknya disalin ke sana hanya untuk build dan
  uji; edit dan commit tetap dari working tree utama lewat `commit-own.sh`. Di akhir, `git worktree remove`.
- **Skrip yang mungkin sedang dijalankan agen lain** (`scripts/{ci.sh,difftest.sh,harness.sh,e2e-karat.sh,roundtrip.sh,
  oracle-sandbox.sh}`) tidak disunting di tempat: pemilik menulis berkas baru lalu `mv` atomik (proses bash yang
  sedang membaca tetap memegang inode lama). Baca-ubah-`mv` dijalankan di dalam `flock target/locks/<nama>.lock`, dan
  berkas working tree dibaca ulang di dalam kunci supaya hunk tahap lain yang belum di-commit tidak tertimpa (M5-D22 f).
  Selama jendela gerbang tidak ada agen tahap yang hidup.
- Tahap yang menunggu commit tahap lain di gelombang yang sama mengerjakan bagian yang tidak bergantung lebih dulu dan
  membaca "Progres" handoff penyedia; tidak menebak signature. Daftar tunggunya:
  - S5, S7, S8 ← kerangka S1;
  - S1 dan S8 ← commit pertama S2/S3 (OE dan pagar);
  - S2 ↔ S3: commit pertama masing-masing;
  - S14 ← S9 commit pertama dan S10 (`karat worker`, `KaratJobsProbe`);
  - S18 ← S17 controller User;
  - S11 ← S10 untuk efek `execute_event`.

### Ketahanan terhadap pemutusan

- M5-D7 berlaku untuk semua agen. Agen yang di-resume memulai dengan `git log --oneline -20`, bagian "Progres" handoff
  miliknya, dan `ps`/`docker ps` untuk proses serta container miliknya dari percobaan sebelumnya (dimatikan dulu,
  pelajaran riset M5: proses sisa percobaan pertama memegang port). Agen gerbang atau ORCH yang melanjutkan memeriksa
  penanda `$ORACLE_LOCK.dirty` lebih dulu (M5-D5 k).
- Perintah > 5 menit dijalankan di latar dengan log di `target/ci/` atau scratch tahap; hasil dibaca dari log.

### Satu penulis per file bersama

| File | Penulis |
| --- | --- |
| `Cargo.toml`, `Cargo.lock` (dependency), `deny.toml`, `docs/deps.md`, anggota workspace | S1 (gel. 1), lalu ORCH |
| `THIRD_PARTY_NOTICES.md` | S1 (inventaris di handoff), agen gerbang dari bagian "Notice" handoff, S26 |
| `docs/stubs.md` | Baris milik satu tahap: tahap itu (bagian 4). Baris multi-tahap (M5-D19 b): agen gerbang dari handoff. Pemeriksaan jangkar dan kelas: S24. Akhir: S26 |
| `docs/deviations.md` | Baris DEV milik tahap (bagian 6); perluasan DEV-37 dari S10/S11/S17 lewat handoff ke gerbang |
| `docs/upstream-map.md` | Bagian "Upstream map" handoff; digabung agen gerbang (gel. 1–4) dan S26 |
| `docs/spec-errata.md`, `CHANGELOG.md` | S26 |
| `CLAUDE.md` | G1 (baris fixture v5), S26 |
| `docs/m5/{decisions.md,interfaces.md}` | S1 (gel. 1), lalu ORCH |
| `docs/m5/owners.tsv`, `docs/m5/handoff-keputusan.md`, `docs/m5/workflows.tsv` | ORCH |
| `docs/difftest.md` | Per bagian: S2 (dbdiff skema, reset, sandbox), S3 (format skenario, E2E), S4 dan G1 (fixture v5), S10 (worker), S22 (acceptance 5) |
| `docs/adr/0003-*.md` | S24 (gel. 4, pengecualian baru bila U4 a diterima), S26 |
| `crates/*/src/lib.rs`, `mod.rs`, registri method dan controller | Baris `mod`/registrasi milik tahap |
| `crates/karat-core/src/after_commit.rs`, `crates/karat-http/src/after_commit.rs` | S1 (kerangka varian dan lengan, gel. 1); badan lengan di `crates/karat-http/src/after_commit_jobs.rs` (S5 gel. 1, S10 gel. 2) dan `after_commit_cache.rs` (S7 gel. 1); S10 (gel. 2) bila runner perlu berubah |
| `crates/karat-core/src/jobs.rs`, `crates/karat-doc/src/flags.rs` | S1 (kerangka), lalu S5 (`jobs.rs`) dan S8 (`flags.rs`) di gel. 1 |
| `crates/karat-core/src/cache.rs` | S7 (`clear_site`, TTL) dan S8 (perintah mentah) di gel. 1 lewat `--patch` |
| `crates/karat-http/src/registry.rs` | S1 (kerangka `JobSpec`, `MethodSpec::rate_limit`); lalu S5 (isi registri job) dan S8 (`call_bind` dipecah) di gel. 1 lewat `--patch` |
| `crates/karat-http/src/pipeline.rs` | S8 (gel. 1), S9 (gel. 2), S21 (gel. 3), S22 (gel. 4) |
| `crates/karat-doc/src/validate.rs` | S1 (`__Auth`) dan S8 (`ignore_save_passwords`) di gel. 1 lewat `--patch`; S23 (gel. 4) |
| `crates/karat-doc/src/delete.rs` | S1 (gel. 1), S10 (gel. 2) |
| `crates/karat-doc/src/lifecycle.rs` | S9 (`update_global_search`) dan S14 (`follow_created_documents`) di gel. 2 lewat `--patch`; S20 (gel. 3) |
| `crates/karat-doc/src/comment.rs` | S14 (gel. 2), S19 (gel. 3) |
| `crates/karat-doc/src/{controller.rs,load.rs,serialize.rs,child.rs,doc_events.rs,virtuals.rs}` | S1 (kerangka metode bawaan `controller.rs` dan `virtuals.rs`), lalu S7 (gel. 1, termasuk pagar `doc_events` DocType M5); sesudahnya hanya baris registrasi controller dan handler |
| `crates/karat-http/tests/perm_two_appstate.rs` | S7 (gel. 1); kasus S15 (gel. 2), S17 dan S18 (gel. 3) lewat `--patch` |
| `crates/karat-doc/data/core_controllers.v16.63.1.json` dan generatornya | S13 (gel. 2); lainnya lewat ORCH |
| `crates/karat-doc/src/guard.rs` | S9 (gel. 2) |
| `crates/karat-doc/src/defaults.rs` | S17 (gel. 3) |
| `crates/karat-desk/src/form/load.rs` | S7 (gel. 1, termasuk `add_seen`/`add_viewed`) |
| `crates/karat-desk/src/misc/user_permission.rs` | S15 (gel. 2), S18 (gel. 3) |
| `crates/karat-desk/src/search/queries.rs` | S15 (gel. 2) |
| `crates/karat-auth/src/session.rs` | S7 (gel. 1); S17 dan S20 (gel. 3) lewat `--patch` |
| `crates/karat-auth/src/login.rs` | S8 (gel. 1); S17 dan S20 (gel. 3) lewat `--patch` |
| `crates/karat-core/src/{tx.rs,config.rs,pystr.rs,html/**}` | `tx.rs` S21 (gel. 3); `config.rs` S5 (gel. 1); `pystr.rs` S13 (gel. 2); `html/**` S19 (gel. 3) |
| `crates/karat-cli/src/{main.rs,lib.rs}` | S5 (gel. 1); sesudahnya baris registrasi perintah (S10, S20, S21, S22) |
| `crates/karat-cli/tests/{stub_registry.rs,oracle_methods.rs,todo_registry.rs}` | S24 (gel. 4) |
| `crates/karat-difftest/src/{runner.rs,main.rs,scenario.rs}` | S3 (gel. 1; baris registrasi S2 dan S6); S3b (gel. 2, O4); probe Karat S10 lewat `jobs_karat.rs` tanpa menyunting `runner.rs` |
| `crates/karat-difftest/src/{fsrestore.rs,jobs_karat.rs}` | `fsrestore.rs` S2 (gel. 1, `.dirty` dan pagar); `jobs_karat.rs` S3 (kerangka gel. 1), S10 (gel. 2) |
| `crates/karat-difftest/src/{dbdiff.rs,schema.rs,guard.rs}` | S2 (gel. 1) |
| `scripts/ci.sh` | S3 (gel. 1); S3b (gel. 2); S22 dan S24 (gel. 4) lewat `--patch` di bawah `flock` (M5-D22 f); S26 (gel. 5) |
| `scripts/{difftest.sh,e2e-karat.sh}` | S3 (gel. 1), S10 (gel. 2; hunk `DIFFTEST_SERIAL_SIDES` dari S3b di bawah `flock`) |
| `scripts/res-lock.sh`, `scripts/ci-acceptance-map.tsv` | `res-lock.sh` ORCH; peta acceptance S3 (gel. 1), baris S20, S22, dan S24 lewat `--patch` |
| `scripts/{harness.sh,roundtrip.sh,oracle-sandbox.sh}` | S2 (gel. 1) |
| `e2e/scripts/run-tagged.sh` | S3 (gel. 1), S26 (gel. 5) |
| `e2e/tests/helpers.ts`, `e2e/tests/data/**` | S3 (gel. 1), G1 (regenerasi v5), S24 (gel. 4) |
| Spec Playwright M5 | Penulis di bagian 5.2; S24 di gel. 4 |
| `scenarios/write/dbdiff.yaml` | Per bagian lewat `--patch` (bagian 5.1) |
| `Makefile` | Satu baris target per tahap (S3 `e2e`, S25 `bench`) |

### Sumber daya host

Host bersama layanan produksi sudah tertekan memori sebelum M5. Keadaan 14 Des 2026 pagi: RAM 15,9 GB, available
±6,3 GB, swap terpakai ±5,7 dari 8 GB, 8 CPU, `mariadbd` ±4 GB RSS. Saat swap thrash, uji berbasis waktu gagal palsu:
acceptance 2 `eventually` 2000 ms, lease acceptance 3, dan `within_ms` realtime. Sesudah gelombang 1 swap terisi ±7,5
dari 8 GB oleh halaman dingin layanan lama (`mariadbd` oracle ±1,4 GB, `mariadbd` sistem ±1,1 GB, Postiz ±1 GB, gunicorn
produksi) dengan laju swap-in ±4 halaman/detik dan available ±7,8 GB. `swapoff` butuh root. Swap terpakai karena itu
bukan ukuran thrash, sedangkan laju swap-in adalah ukuran thrash (K-M5-4).

- Semafor `scripts/res-lock.sh` (bootstrap ORCH; `flock` di `target/locks/`): OE ≤ 2 serentak, run Playwright ≤ 2
  serentak, build release `/mnt` eksklusif. Sebelum memberi slot (semua kelas) skrip memeriksa dua hal (K-M5-4):
  - `MemAvailable` ≥ 3 GiB;
  - laju swap-in ≤ 512 halaman/detik, yaitu selisih `pswpin` `/proc/vmstat` dalam sampel 2 detik dibagi 2.
  Swap terpakai hanya dicetak di pesan dan tidak menahan slot. Ambang dan jarak sampel tidak bisa diubah lewat env (env
  uji hanya mengganti berkas sumber). Bila tidak memenuhi, agen menunggu (≤ 15 menit) lalu melapor ke ORCH.
  Pemeriksaan sekali: `scripts/res-lock.sh mem`.
- Agen tahap memakai `CARGO_BUILD_JOBS=4`.
- Maksimum 7 agen pelaksana per gelombang, termasuk `G<n>-fix` dan `G<n>-fix-<huruf>` (bagian 3.1).
- Latensi acceptance 2 dan invarian waktu acceptance 3 hanya otoritatif di jendela gerbang atau CI tanpa agen tahap; di
  tingkat tahap angkanya informatif. Latensi dicatat dengan cap waktu sisi server (commit di A dan request di B) supaya
  beban host terpisah dari tunda invalidasi (M5-D11 e).

### Oracle, Redis, port, DB, disk, docker

- **Oracle**: mengikuti M5-D5 dan M5-D21.
  - Uji yang memulihkan atau menulis oracle (`ci.sh full`, `make difftest` berpemulihan, skenario `reset`, spec yang
    menulis data admin ke oracle) hanya dijalankan agen gerbang dan S26b di jendela yang memegang kunci eksklusif
    (`oracle_window_begin`). S24 menyerahkan run oracle berpemulihan ke jendela G4. Agen tahap memakai OE untuk jalur
    tulis dan oracle hidup hanya baca atau dokumen `e2e-`/`research-m5-` ber-nama hash di bawah kunci bersama.
  - Generator data dari Python oracle (zxcvbn, croniter, markdown2, `get_definition`, tabel Unicode, `pytz`, manifest
    `dir()`, `dateutil`, `sqlparse`) dijalankan di container sandbox dari image yang sama, bukan di container oracle
    hidup.
  - Langkah terakhir setiap jendela: M5-D5 a, baru kunci dilepas.
- **Redis**: hanya Redis Karat 6320 dan hanya prefix DB sendiri (`flush_karat_redis <db>`, termasuk kunci antrean
  `<db>|karat:jobs:*`). Jangan pernah `FLUSHALL`; jangan menyentuh Redis 6379/6380/11000/13000, Redis oracle, atau DB 2
  Redis Karat (sisa probe G11, dibersihkan ORCH). Redis OE adalah container sementara milik tahap di port `198NN`.
- **Uji DB dan kunci cache bersama** (aturan A9 review pembuka, `review-g0.md`; K-M5-9): uji DB yang menulis atau
  menghapus kunci cache bersama (`roles`, `user_permissions`, `defaults`, `masked_fields`, `bootinfo`, meta) memakai
  prefix site acak per uji (pola `crates/karat-db/tests/cache_redis.rs`) atau berjalan serial, dan tidak mengisi Redis
  dari transaksi yang belum commit.
- **Port dan DB**: M5-D6. Port 8020–8023 dan DB `karat_dev`, `karat_difftest`, `karat_citest`, `karat_pristine` (serta
  turunan CI `*_a5*`, `*_sched`) hanya untuk harness CI. Instans pribadi `KARAT_DB_MAX_CONNECTIONS=4`.
- **OE**: `scripts/oracle-sandbox.sh` dengan port dari env tahap; image `karat-oracle:v16.63.1` (sesudah G1 tag v5)
  dipakai baca saja; container `karat-m5-sNN-oe-<pid>` beserta `-redis`, `-worker`, dan `-socketio`, `--rm`, penjaga
  detak 900 detik (M5-D18), semua layanan terikat 127.0.0.1, slot semafor OE ("Sumber daya host"); DB `karat_m5sNN_oe`
  dengan user DB bukan `root`; aset `var/assets` baca saja.
- **Pembersihan per tahap, wajib sebelum selesai**:
  - proses yang dinyalakan dimatikan (Karat A/B, worker, schedule, dev; OE beserta Redis, worker, dan socket.io-nya
    lewat `oracle-sandbox.sh down`), lalu slot semafor dilepas;
  - `DROP DATABASE` `karat_m5sNN` dan turunannya (`_pristine`, `_oe`, `_fx`, `_a5*`, `_sched`), lalu `DROP USER`
    `@'%'` dan `@'10.0.2.1'`;
  - `rm -rf var/sites-karat_m5sNN`; `flush_karat_redis` untuk setiap DB tahap;
  - dokumen dan berkas `e2e-*`/`research-m5-*` buatan sendiri di oracle dihapus (Error Log beserta Deleted
    Document-nya); sesi cookie di-logout;
  - salinan binary, artefak Playwright, dan rahasia di scratch dihapus; image kandidat (S4) dihapus;
  - penghapusan yang ditolak izin dilaporkan di bagian "Lingkungan" handoff (M5-D8), tanpa jalan pintas.
- **Disk dan build**: M5-D24. Root ±11 GB dipakai bersama layanan produksi (Postiz, n8n, dtamu):
  - tidak ada target dir tambahan, `target/release`, salinan repo, atau artefak besar di root; build release hanya di
    `/mnt`; `cargo clean` dan `prune-target.sh` dilarang bagi agen tahap; cek `df -h /` sebelum build (lapor < 8 GB,
    berhenti < 6 GB);
  - binary untuk uji panjang (Karat pribadi, OE berpasangan, uji acceptance) disalin ke scratch tahap supaya build agen
    lain tidak menggantinya di tengah run (bila `df -h /` < 8 GB: ke `target/run-<tahap>/` di `/home`), dan dihapus di
    akhir;
  - bila agen perlu bekerja pada salinan source, `CARGO_TARGET_DIR` terpisah di
    `/home/erpnext/karat/target/<tahap>-copy` (dihapus di akhir), tidak pernah di disk root.
- **Docker**: rebuild oracle hidup hanya di jendela G1; container sementara selalu `--rm` dengan `trap`; `docker compose
  exec` ke oracle untuk tulis hanya di jendela; baca (`sha256sum`, probe `EVAL_RO`) boleh.

## 10. Risiko rencana

| Risiko | Tanda | Respons |
| --- | --- | --- |
| Isolasi DDL di harness gagal (index lolos checksum, ERROR 1136/1412, ALTER menunggu MDL sampai `lock_wait_timeout` 86400, kolom tetap sesudah Custom Field dihapus, meta basi di worker gunicorn oracle) | Uji `dbdiff_db.rs` S2 gagal, skenario `ddl: true` menggantung, dbdiff "lulus" padahal skema beda | Satu pemilik S2 di gelombang 1; reset sadar-skema + dbdiff skema + verifikasi checksum dan sidik; `kill_idle_trx` sebelum skenario DDL; `lock_wait_timeout` sesi harness dibatasi; `ddl: true` wajib `reset`; verifikasi meta oracle sesudah reset di jendela G1 |
| Waktu CI > 45 menit | `ci-stats.py` di G1/G2 memproyeksikan > 40 menit; derau host ±10% | Set wajib di gelombang 1; O4 wajib di S3b (gel. 2); O2b/O5 bila masih > 42/45; draft ADR O6 di G2 bila > 42 dengan O4. Tanpa memotong suite (kriteria berhenti laporan M4) |
| Rantai acceptance 2 terlambat (User menunggu antrean, global search, `log_error`, zxcvbn, DocShare, `get_open_count`, Permission Log) | Commit penyedia gelombang 1–2 belum masuk di G2; S17 belum menyimpan User di pertengahan gelombang 3 | Prasyarat dipindah ke gelombang 1–2 (S5, S6, S7, S8, S9, S14, S15); signature dikunci S1; S18 menulis spec dan bagian User Permission lebih dulu |
| "Langsung berlaku" lintas proses: revoke terlambat (pub/sub hilang, L1 tanpa TTL, buang sebelum commit) | Uji dua `AppState` atau `eventually(2000)` gagal; latensi revoke mendekati 2 detik | M5-D11 (ulang sesudah commit, flush L1 saat sambung ulang, TTL 600 detik); bila masih lambat, cek epoch sinkron per request (biaya NFR-2 dicatat). Revoke terlambat diperlakukan sebagai temuan keamanan, bukan flake |
| Antrean di Redis cache bersama: job hilang (eviction, restart, pembersihan) atau jalan ganda (at-least-once) | Uji "clear-cache tidak menghapus antrean" gagal; job non-idempoten tercatat dua kali | Kunci antrean di pola persisten (M5-D9 e); ack segera sesudah commit; uji kill worker hanya di uji Karat; produksi `redis_queue` `noeviction` didokumentasikan |
| Migrasi DEV-29 ke antrean membuat skenario M3/M4 flaky (urutan realtime, `settle`) | Gerbang flake G2 menunjukkan beda antar-ulangan di `write/delete`/`write/bulk`/`desk/realtime` | `karat_jobs_idle` serentak dengan tunggu oracle; worker konkurensi 1 dan `--burst` di uji; perbaikan di harness tanpa melonggarkan |
| Paritas zxcvbn (skor atau saran berbeda) | Property test `--property-password` menemukan beda | Port sendiri dengan korpus emas; kelas yang tidak setara D-4 (S-AUTH-16), tidak pernah diam |
| Jendela fixture v5 gagal atau berlarut | Uji kering S4 gagal, `verify-v5.sql` ≠ 0, suite M2–M4 merah di v5, rekaman boot berubah tak terduga | Dua uji kering independen wajib lulus; v1–v4 tidak disentuh; batas 2 jam lalu kembali ke tag image v4; regenerasi rekaman dan data E2E dalam jendela yang sama dan direview di G1 |
| Ukuran melebihi perkiraan (S10, S23, S19, S7) atau milestone > 3× revisi Gate 1 | Tabel pemantauan gerbang: tahap > 2× batas atas (harness > 2,4×); proyeksi H melewati 9 H (3× batas bawah revisi Gate 1); nilai tengah terkalibrasi M4 sudah ±10,4 H | ORCH melapor ke user di G2 dan sebelum gelombang berikutnya; opsi yang sudah disiapkan: U3 dijadwal ulang (S23), markdown2 dipersempit dengan D-4 lebih luas (S-DESK-09), RQ virtual tetap M7 |
| Oracle hidup bergeser atau terkunci oleh agen paralel (lockout IP `10.0.2.1` 60 detik, kuota `reset_password`, Tag Prompt, DDL tak sengaja) | Penjaga counter/seed/skema gagal; login oracle 500 `SecurityException` | M5-D5 c dan `--check` (S3); penjaga diperluas (M5-D21); OE untuk pengembangan; pergeseran dipulihkan hanya di jendela berikutnya, agen pelaku berhenti dan melapor |
| Tabrakan port dan proses sisa (tiga insiden riset M5) | Server gagal bind atau request menembak proses agen lain | Tabel port M5-D6, `port_in_use` di setiap skrip, port OE dari env, agen yang di-resume mematikan proses sisa miliknya lebih dulu |
| Uji multi-proses berbasis waktu nyata flaky di host bersama (acceptance 3) | Uji hitam gagal sesekali tanpa perubahan kode | I0–I4 keras dengan pengecualian slot gabung yang tercatat; otoritatif di tahap `rust` `ci.sh full`; determinisme dipikul uji `FixedClock`; tiga run berturut-turut di G3 |
| Uji acceptance 3 lulus kosong (pengalihan pemimpin tidak pernah terjadi) | Log tanpa perpindahan token pemimpin | M5-D2 (3): jeda > L + 2 × tick dan I0 wajib; pemeriksa gagal bila pengalihan tidak terbukti |
| Salah set env membuat harness memulihkan atau mem-`FLUSHALL` oracle hidup di luar jendela (kelas insiden S9 M4 dan insiden port riset M5) | Penjaga counter/seed gagal; sesi oracle putus | Pagar M5-D18 (h) di commit pertama S2/S3, sebelum skenario `reset` pertama: penolakan tanpa token jendela, target OE eksplisit, regex nama DB, `restore_oracle` gagal di luar jendela |
| OE terbuka ke LAN atau internet (salinan oracle dengan Administrator/admin dan API key fixture) | `ss -ltn` memuat `0.0.0.0:<port OE>` | Semua layanan OE terikat 127.0.0.1 (M5-D18) dengan self-test `ss`; sisa riset `karat-m5r7-oe` di `0.0.0.0:18798` (tercatat 14 Des 2026) dibersihkan bootstrap atau dilaporkan ke user |
| Agen gerbang terputus di tengah jendela sehingga oracle setengah-DDL atau setengah-migrate | Penanda `.dirty` ada sesudah penahan kunci mati | M5-D5 k: kunci bersama ditolak selama `.dirty` ada; resume dimulai dari langkah pemulihan |
| Interop dump `mariadb-dump` 10.6 (host) ↔ server 11.8 dan restore saat `karat serve` hidup | `acceptance5.sh` gagal impor di satu arah; `DROP DATABASE` menunggu kunci | Restore di uji memakai klien image oracle untuk arah Karat → oracle; restore ke DB uji baru, bukan DB yang dilayani; saran `set-maintenance-mode on` di dokumentasi |
| Penutupan celah MyISAM memunculkan selisih Error Log yang selama ini tidak terlihat | Skenario M3/M4 lama gagal di dbdiff skenario sesudah S2 | Bukan pelonggaran: aturan DEV-37 yang ada dipakai; selisih baru menjadi isu pemilik S9 |
| RAM host (swap ±5,7 GB sudah terpakai sebelum M5, ±7,5 dari 8 GB halaman dingin sesudah gelombang 1) dengan 7 agen, worker, OE, dan Playwright | available < 3 GiB, laju swap-in > 512 halaman/detik (thrash), OOM, uji waktu gagal palsu. Swap terpakai sendiri bukan gejala (K-M5-4) | Bagian 9 "Sumber daya host": semafor OE ≤ 2 dan Playwright ≤ 2 dengan kriteria K-M5-4, `CARGO_BUILD_JOBS=4`, batas 7 agen termasuk `G<n>-fix`; angka waktu otoritatif hanya di gerbang/CI; OE dimatikan sesudah dipakai (penjaga detak) |
| Disk root penuh | `df -h /` < 8 GB | M5-D24; ORCH memangkas di gerbang; image kandidat dan container sementara dihapus |
| Batas pemakaian 5 jam memutus agen (empat kali di M4) | Agen berhenti tanpa hasil | M5-D7 (commit sering, "Progres", resume idempoten); token percobaan pertama ikut biaya |
| Izin `rm`/`docker stop` ditolak bagi agen | Sisa scratch, target, container | M5-D8; penjaga detak OE tidak butuh `rm`/`docker stop`; ORCH/gerbang membersihkan; sisanya "Tindakan manual user" |
| Peniruan bug keamanan tanpa keputusan | Temuan review kelas keamanan tanpa DEV atau tanpa keputusan tiru | Tabel U5; review G4 lensa B memeriksa setiap putusan; kandidat GHSA dicatat ORCH |
| Keputusan user tertunda (U3, U4, U8 a–d, U9) | Gerbang registri M5 gagal di baris U3/U4; push tertahan | Default "Usulan" (pola M2–M4); label "usulan, menunggu user"; laporan menyatakan status bersyarat bila belum dijawab |
| Review berlapis tanpa ujung (pola K32) | Temuan per putaran tidak turun | Aturan berhenti berbasis cakupan (M5-D20); masukan eksotis fail-closed ke M7 |

## 11. Data dan prosedur laporan M5

Penulis: S26 (S26a draf, S26b final), dengan data dari orchestrator dan agen gerbang. Kerangka mengikuti
`docs/m4/report.md` dan `docs/m4/plan.md` bagian 11; alat di `scripts/report/` (U9). Transkrip tidak disalin ke repo:
yang masuk hanya angka agregat, label, dan ID workflow.

Data yang dikumpulkan:

1. **Waktu per gelombang dan per tahap.**
   - Orchestrator mencatat ID workflow, ID task, mulai, selesai, jeda, dan resume setiap gelombang dan gerbang di
     `docs/m5/handoff-keputusan.md` (jam WIB, UTC dalam kurung), dan peta workflow → milestone di
     `docs/m5/workflows.tsv`. Baris pertama: `wf_ce175b7a-ff8` (riset `riset5:*`, kritik, rencana, review; agen
     `catat Gate 2` di workflow yang sama tidak dihitung ke M5).
   - Jam aktif = gabungan interval [timestamp pertama, terakhir] per agen; agen-jam; jumlah agen (pelaksana, reviewer);
     hari kalender. Rentang workflow tidak dipakai sebagai kecepatan.
2. **Biaya per gelombang** (`scripts/report/cost.py`, algoritma `docs/m4/bench.md` 7.7 yang dipakai skrip S18 M4).
   - Token per kategori (input, cache write 5 menit dan 1 jam, cache read, output); `usage` dibaca sekali per
     `message.id`, kompaksi per `requestId`; sesi orchestrator dan subagen lepas ikut.
   - Harga setara API dibaca ulang dari skill `claude-api` saat laporan (berkas `--prices` bertanggal), bukan ingatan.
   - Biaya sementara dihitung agen gerbang di setiap gerbang (handoff gelombang), supaya aturan 3× terlihat sebelum
     penutupan. Angka "token subagen" orchestrator dilaporkan terpisah dengan label "konteks panggilan terakhir, bukan
     konsumsi".
3. **Keluaran**: commit dan baris produksi/uji (`scripts/report/loc.py`; produksi = baris sebelum `#[cfg(test)]` pertama
   di `src/`), skenario per direktori, uji Rust, spec E2E, data terbangkit (ukuran dan sha256).
4. **CI** (`scripts/report/ci-stats.py`): run M5 dari `target/ci/history.tsv` (jumlah, lulus/gagal per penyebab,
   median/maks per tahap dan per direktori), proyeksi di setiap gerbang terhadap 45 menit, gladi resik G4, dan stempel
   tiga run penutupan (masing-masing ≤ 45 menit, dicocokkan mesin dengan `history.tsv` oleh `check-m5-docs.sh --final`,
   M5-D23 a).
   - Rincian baru W7 (pemulihan, reset, tunggu job, `END_PAUSE`, dbdiff penuh, property).
   - Dampak setiap optimasi O1–O8, sebelum dan sesudah: O1 dari S2, O2 dari S1, O3/O7 dari S3, O4 dari S3b; angka
     otoritatif dari gerbang.
   - Status dan metrik per acceptance (latensi grant/revoke p50/maks, slot I2 dan slot gabung, detik pengalihan, durasi
     acceptance 5) dari baris `acceptance:<n>` di `history.tsv` (S3).
5. **Mutu**: temuan review per gerbang (review pembuka, G1–G4: CONFIRMED/PLAUSIBLE, keparahan, milestone, status),
   hasil gerbang flake, nondeterminisme yang ditemukan, run CI gagal per penyebab dan perbaikannya.
6. **Performa** (`SPEC.md:592`): bench resmi S26b dengan protokol `scripts/bench.sh` (T1–T10, T11/T12, memori M1–M4 dan
   M5a–M5d), kriteria E-20; setiap angka merujuk stempel, git rev, dan sha256 binary release; data mentah di
   `target/bench/<stamp>/`, ringkasan di `docs/bench/<stamp>.tsv`.
7. **Deviasi, errata, dan stub**: DEV-46..DEV-53, DEV-29 dan DEV-37 yang berubah; E-22 (dan E-23
   bila diminta); tabel registri akhir (bagian 4.3) dan pengecualian biaya bernama (lama dan S-DOC-21 bila U4 a);
   "Beda dari SPEC" (FR-CLI-1 ditarik ke M5, controller tersembunyi M5-D17, tafsir acceptance 2/3/5, lock scheduler
   Redis); daftar 5xx tiruan M5 (E-18); temuan keamanan dan putusan U5; batas yang diketahui.
8. **Perbandingan perkiraan**: revisi Gate 1 (3–4 H), proyeksi laporan M4 (5,1–10,1 H), dan rencana ini (bagian 8,
   mentah dan terkoreksi) terhadap realisasi, per tahap dan per milestone. **Titik potong biaya**: stempel UTC commit
   stempel S26b; biaya sesudahnya diberi label "perkiraan ekor".
9. **Rekomendasi dan pertanyaan** (DoD "laporan singkat"):
   - status acceptance 1–5 di CI (tiga run gerbang M5 berturut-turut), atau daftar yang gagal beserta tahap dan
     penyebab; selama U8 b–d belum dijawab, acceptance 2/3/5 ditulis "lulus menurut tafsir U8 b–d, menunggu user";
   - rasio realisasi terhadap perkiraan dan apakah ambang 3× terlampaui di tingkat FR atau milestone;
   - putusan NFR-2 M5;
   - proyeksi M6–M7 dari rasio M5 dan M4;
   - keputusan user yang menunggu: butir U yang masih default, E-1..E-13, GHSA, visibilitas repo dan push, tindakan
     manual, dan **Q1** (Runtime Server Script) yang menjadi lingkup M6 (`SPEC.md:566`) sehingga perlu dijawab sebelum
     M6 dimulai.

Prosedur:

- **Setiap gerbang**: agen gerbang mencatat stempel CI, `ci-stats.py`, tabel pemantauan 3×, dan biaya sementara di
  `docs/m5/handoff-wave<N>.md`; ORCH mencatat ID workflow dan jeda di `handoff-keputusan.md`.
- **S26a**: menulis draf laporan dari data gerbang (status dokumen "draf"), `CHANGELOG.md`, `CLAUDE.md`, errata.
- **S26b**:
  - mengganti bawaan `KARAT_MILESTONE` ke M5 dan memasang `check-m5-docs.sh` mode final (M5-D23);
  - menjalankan bench resmi di slot tanpa agen lain;
  - menjalankan `scripts/report/cost.py` atas semua workflow M5 sampai titik potong dan mengisi tabel per milestone
    (M0–M5) dan per gelombang M5;
  - menjalankan tiga run `ci.sh full` terakhir untuk HEAD kode akhir (tree bersih);
  - menulis laporan final (status "pra-stempel", lalu "final");
  - commit stempel yang hanya menyentuh `docs/`, `CHANGELOG.md`, dan `CLAUDE.md`, mencatat
    `git diff --name-only <rev_ci>..HEAD`, lalu `scripts/ci.sh rust` untuk HEAD akhir (M5-D23 c);
  - menyerahkan ke orchestrator; push hanya sesudah konfirmasi user (U9).
