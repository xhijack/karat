# M2: laporan penutupan

Ditulis tahap S15 pada 8 Desember 2026; disalin ke repo oleh orchestrator (subagen tidak boleh menulis berkas laporan).

## 1. Ringkasan
- Status: selesai teknis. Lima acceptance M2 dan DoD lulus di CI lokal untuk HEAD 7720085. Push masih ditunda (Gate 1 bagian 12).
- Pekerjaan M2: 15 tahap dalam 6 gelombang, ditambah 2 batch perbaikan temuan review M1. Ada ±124 commit lokal sejak a769d1d.
- Ukuran:
  - Kode produksi Rust (tanpa modul #[cfg(test)] dan tanpa harness) naik dari 26,4 ribu ke 46,0 ribu baris (+19,6 ribu). Plan memperkirakan 15–17 ribu, jadi ±1,2×.
  - Harness karat-difftest naik dari 3,0 ribu ke 6,4 ribu baris.
  - crates/*/tests bertambah 21,1 ribu baris (termasuk fixture JSON).
  - Skenario bertambah 195 file YAML (17,1 ribu baris). Crate karat-perm kini 3,6 ribu baris produksi.
- Stub turun dari 87 ke 82: 23 dihapus, 18 baru yang sempit dan bermilestone, dan tidak ada lagi yang "Dihapus di" M2.
- Deviasi baru DEV-18..23. Tidak ada FR yang melebihi 3× perkiraan, dan tidak ada ADR baru.

## 2. Acceptance dan bukti
1. Suite read/ ≥150 skenario: **lulus.**
   - read/** berisi 203 file. Yang bermilestone ≤M2 ada 201: 155 tulisan tangan dan 46 dibangkitkan.
   - Oracle vs Karat setelah pemulihan DB: ≤M2 201/201 lulus (log difftest run akhir).
   - Cakupan: filter 40, filter_shape 10, fields 8, agg 6, order 6, child 7, paging 4, perm 29, guest 5, rest_v1 10, rest_v2 12, client 8, meta 11, token 4, state 2, reportview 4, datar 37.
2. Property test 1.000 kombinasi: **lulus.**
   - Oracle vs Karat, seed 6b61726174: 1.000/1.000. Kasus tidak sah 1,3% (417×8, 500×5).
   - Self-check 200 kasus lulus. Seed acak S7/S9/S11/S14 juga 1.000/1.000.
3. Login dengan password buatan oracle dan cookie sama: **lulus.**
   - scenarios/auth/ 18 file (14 bermilestone M2): login_users, cookie beserta atributnya, token/Basic, sesi kedaluwarsa, deny_multiple_sessions.
4. Tidak ada stub M2: **terpenuhi.**
   - Tidak ada lagi baris dengan "M2" di kolom "Dihapus di" (dicek dengan parse kolom).
   - stub_registry (komentar STUB dua arah) hijau.
5. D-1 berakhir: **terpenuhi.**
   - karat-redis 127.0.0.1:6320 menyimpan sesi `<db>|session`, _user_settings, bootinfo, metadata_version, unseen_notes, insert_queue, dan bus invalidasi.
   - Uji cache_redis dan auth_db kini dijalankan di tahap CI rust.
6. DoD (ci full dan dokumen mutakhir): **terpenuhi**, kecuali berkas laporan ini (lihat di atas).
   - stubs, deviations, upstream-map (gaps G12), CHANGELOG, CLAUDE.md, interfaces final, spec-errata.
   - Tidak ada TODO tanpa nomor issue.

## 3. Yang selesai
- Meta (FR-META-1..4):
  - konstanta frappe.model dan helper DocMeta murni;
  - getdoctype 344 DocType identik;
  - L1 ber-epoch + pub/sub dan clear_doctype_cache lintas proses;
  - masked_fields dan kanban per user.
- Query (FR-DB-1..7):
  - mesin async lewat QueryEnv dengan AST subset pypika, join child/link;
  - field, 17 fungsi SQL, agregat, label;
  - semua OPERATOR_MAP, timespan, between, nested set;
  - allowlist kolom dan tiruan error MariaDB 11.8;
  - urutan default/eksplisit, dbutil frappe.db, savepoint.
- Permission (FR-PERM-1..7, jalur baca):
  - karat-perm: DocPerm/Custom DocPerm, permlevel, if_owner, User Permission, DocShare, kondisi list;
  - hook untuk 5 DocType, plus registri hook app Rust;
  - dipakai di reportview, form, boot, frappe.client, dan REST.
- Auth (FR-AUTH-1..5):
  - sesi di Redis;
  - validate_auth: token, Basic, Bearer tanpa baris token;
  - Activity Log, hook login, restrict_ip, deny_multiple_sessions;
  - hash ulang needs_update.
- API (FR-API-1..5, jalur baca):
  - router werkzeug v1/v2, REST v1/v2, frappe.client baca, v2 RPC;
  - kelas error MySQLdb, handle_does_not_exist_error, halaman 500 gunicorn.
- Alat: fixture/snapshot v2, Redis Karat + harness, fitur difftest, property test, generator.
- Yang dikerjakan S15 sendiri:
  - gerbang CI bawaan M2;
  - uji integrasi DB di tahap CI rust. Sejak M1, KARAT_TEST_SITES tidak pernah diset di CI, sehingga semua *_db.rs dilewati diam-diam;
  - jembatan karat-http yang belum terpasang kini menjawab error internal, bukan D-4 tak terdaftar (isu S9);
  - stub S-HTTP-13/S-BOOT-22, koreksi DEV-14, peta upstream, CHANGELOG, CLAUDE.md, interfaces final, errata.

## 4. Tahap (waktu commit WIB 7–8 Des)

| Tahap | Waktu | Catatan |
| --- | --- | --- |
| Perbaikan review M1 | 20.10–20.54 dan 23.45–00.17 | |
| Riset/rencana/ADR 0002 | 23.25 | |
| Gelombang 1 (S1, S2) | 23.59–01.08 | |
| Gelombang 2 (S3, S4, S5, S8) | 01.21–02.01 | |
| Gelombang 3 (S6, S7, S10, S12, S13) | 02.28–06.01 | Terputus ±04.00–05.25 karena batas akun |
| Gelombang 4 (S9, S11) | 06.11–06.51 | |
| Gelombang 5 (S14) | 07.12–07.48 | |
| Gelombang 6 (S15) | 07.53–08.22 | |

## 5. Uji
Run akhir ci full untuk 7720085 (baris di atas):
- Tahap rust: memulihkan karat_citest, lalu 640 uji lulus, termasuk semua uji DB.
- Tahap difftest:
  - Self-check: 247/247 skenario, 2.477 langkah PASS; property 200 lulus.
  - Oracle vs Karat (gerbang M2): 244 lulus, 0 gagal di gerbang. Ada 3 yang gagal di luar gerbang: read/perm/if_owner_shared (M5), read/perm/website_shared (M5), dan write/insert_simple_mandatory (M3).
  - Langkah: 2.446 PASS, 7 FAIL (semuanya di 3 skenario luar gerbang), 24 DEV.
  - Property 1.000 kasus lulus.
- e2e oracle dan e2e Karat: lulus.
- Sebelum dan sesudah perubahan, juga hijau: fmt, clippy -D warnings, cargo test --workspace dengan KARAT_TEST_SITES=var/sites-karat_m2s15 (640 uji), cargo deny, dan --check (247 skenario valid).

## 6. Beda dari SPEC
Rinciannya di docs/spec-errata.md (E-1..E-10). SPEC.md tidak diubah.
- E-1 FR-DB-5: jalur API tanpa order_by memang tidak punya ORDER BY.
- E-2 FR-PERM-3: apply_to_all_doctypes tidak pernah dibaca upstream.
- E-3: urutan dari set() Python tidak stabil (DEV-14, DEV-18).
- E-4: Tipe inti memakai time/jiff, dan Time berupa timedelta.
- E-5: api/v2.py juga memuat mcp dan discovery.
- E-6: Bearer diterima upstream; token diabaikan bila sesi sudah login.
- E-7: `added` bocor dari form meta (DEV-22).
- E-8: Redis Karat dikosongkan per prefix, tidak dengan FLUSHALL (M2-D2).
- E-9 dan E-10: satuan "skenario" (U5) dan definisi "valid" pada property test.

2FA, OAuth Bearer, dan Virtual DocType tetap M7.

## 7. Deviasi
Deviasi baru:
- DEV-18: urutan Allow
- DEV-19: teks SQL debug
- DEV-20: karakter URI mentah
- DEV-21: encryption_key tidak ada
- DEV-22: meta hanya L1 dan `added`
- DEV-23: Tier B ADR 0002

Diubah: DEV-7 (needs_update), DEV-14 (diperluas, lalu dikoreksi S15), DEV-15 (sebagian dicabut). DEV-11, DEV-12, DEV-16, dan bagian JSON DEV-15 kini dirujuk sebagai dicakup DEV-23.

Langkah ber-deviation: DEV-9 1, DEV-19 2, DEV-22 17, DEV-23 14.

## 8. Stub tersisa per milestone (82)

| Milestone | Jumlah | Stub |
| --- | --- | --- |
| M3 | 13 | S-HTTP-11, S-HTTP-15, S-HTTP-16, S-HTTP-17, S-AUTH-09, S-DOC-01..07, S-DOC-11 |
| M4 | 27 | S-HTTP-03, S-HTTP-04, S-HTTP-06, S-HTTP-20, S-WWW-01, S-WWW-07, S-BOOT-01..13, S-BOOT-22, S-QUERY-03, S-RT-01, S-RT-02, S-MISC-02, S-MISC-03, S-DOC-09, S-PERM-01 |
| M5 | 23 | S-HTTP-05, S-HTTP-08, S-HTTP-12, S-HTTP-13, S-WWW-02, S-WWW-04, S-WWW-05, S-WWW-09, S-WWW-10, S-BOOT-18, S-BOOT-19, S-BOOT-26, S-META-02, S-META-08, S-META-09, S-QUERY-05, S-AUTH-03, S-AUTH-10, S-AUTH-13, S-MISC-01, S-MISC-04, S-DOC-08, S-DOC-10 |
| M6 | 6 | S-HTTP-02, S-HTTP-18, S-BOOT-16, S-META-05, S-AUTH-14, S-PERM-02 |
| M7 | 10 | S-HTTP-19, S-WWW-03, S-WWW-11, S-BOOT-14, S-QUERY-04, S-QUERY-07, S-QUERY-08, S-AUTH-11, S-AUTH-12, S-MISC-05 |
| Saat app di-port | 3 | S-META-06, S-META-07, S-QUERY-06 |

Dihapus selama M2 (23): S-HTTP-09, S-HTTP-10, S-HTTP-14, S-WWW-06, S-WWW-08, S-WWW-13, S-BOOT-15, S-BOOT-20, S-BOOT-23..25, S-META-01, S-META-03, S-META-04, S-QUERY-01, S-QUERY-02, S-AUTH-01, S-AUTH-02, S-AUTH-04..08.

Catatan:
- S-AUTH-14 dipertahankan walau di luar alokasi plan. Mendaftarkan D-4 itu lebih ketat daripada membiarkannya sebagai "D-4 umum D-12" tanpa baris.
- Acceptance M4 ("stub M1 habis") masih bergantung pada ADR 0003.

## 9. Kejutan
1. Kerja paralel di satu working tree menghasilkan commit yang menimpa tahap lain. HEAD sudah konsisten, tetapi commit antara aaad0ea..da7beda dan bd8db1d..080ddbf tidak konsisten.
2. Bentrok nomor DEV-17 dan S-HTTP-16.
3. Oracle tidak deterministik:
   - urutan set() Python;
   - `added` bocor di worker yang membangun form meta (≤600 detik).
4. Token API diabaikan bila sesi sudah login. Akibatnya 4 skenario S11 sempat menguji Administrator.
5. `run` falsy membuat gunicorn crash (500 polos), sehingga perlu FrappeError::uncaught.
6. Kesetaraan byte memaksa port kecil dari pustaka Python: pydantic smart union, matcher werkzeug, saran CPython, base64 CPython, label pypika, dan kelas error mysqlclient.
7. Uji DB tidak pernah jalan di CI sejak M1 (ditutup S15).
8. Disk root sempat tinggal 0,7–2 GB (sudah ditangani prune-target.sh).
9. Tahap CI difftest sempat 653 detik; turun ke 473–494 detik setelah opt-level 2 untuk harness.
10. Batas pemakaian akun memutus gelombang 3.

## 10. Perkiraan M3 direvisi
- M2 selesai ±1,7–1,9 H, sedangkan perkiraan Gate 1 1,5–2 H.
- M3 direvisi dari 2–2,5 H menjadi **2,5–3 H**. Pendorongnya:
  - 13 stub M3 (controller S-DOC-01, lifecycle, rute tulis S-HTTP-16/17, validate_higher_perm_levels S-DOC-02, sanitasi HTML);
  - sisi tulis cache yang ditunda M2-D4 (clear_doctype_cache dipanggil dari jalur tulis, roles/user_permissions/defaults/document_cache di Redis, singles::clear_cache setelah commit);
  - suite write/ dengan selisih DB;
  - 50 insert paralel;
  - bench migrate bolak-balik.
- ADR strategi controller Python belum ada, dan itu yang menentukan rentang atas.
- M4–M6 tetap.

## 11. Jam kerja (jam dinding, dari waktu commit)
- Perbaikan review: ±3,5 jam, sebagian paralel dengan riset.
- Gelombang 1–2: 2,0 jam.
- Gelombang 3: 3,5 jam (±1,4 jam terputus).
- Gelombang 4: 0,7 jam.
- Gelombang 5: 1,0 jam.
- S15: 0,5 jam.
- Total riset sampai penutupan ±10–11 jam (≈1,7–1,9 H, dengan H = 5,7 jam). Token subagen (diisi orchestrator): review M1 + riset M2 7,99 jt; gelombang 1–2 3,84 jt; gelombang 3 percobaan terputus 3,01 jt; gelombang 3–6 4,33 jt; total ±19,2 jt.

## 12. Isu terbuka
- Ada commit antara yang tidak konsisten di riwayat lokal.
- Self-check meta_v2_links baru boleh dijalankan ≥10 menit setelah run berpemulihan.
- write/insert_simple_mandatory berhenti di S-DOC-02.
- getdoc DocShare dengan Comment dan getdoc User hanya teruji di skenario M5.
- CSRF untuk user selain Administrator belum bisa di-difftest (G9).
- profile.dev opt-level 2 (S14).
- Tahap rust kini memulihkan karat_citest setiap run (±30 detik, juga di pre-push bila oracle jalan).

## 13. Pertanyaan untuk user
1. Push dan riwayat: rapikan dulu commit antara yang tidak konsisten sebelum push, atau push apa adanya?
2. Mulai M3? Prasyaratnya: ADR strategi controller Python (Gate 1 keputusan 4) dan keputusan ADR 0003.
3. Setuju errata E-1..E-10 dimasukkan ke SPEC.md?
4. ADR 0002 sekarang "diterima sementara". Jadikan final?
5. S-QUERY-07 dan S-HTTP-19 tetap "M7 (dinilai)"?
6. Uji DB di tahap CI rust jadi bagian tetap ADR 0001?
