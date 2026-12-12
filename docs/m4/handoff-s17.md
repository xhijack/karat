# Serah terima S17: bench NFR-2 dan jalur panas B11, B8, B9, B7, B5 (gelombang 3)

Tahap S17 rencana M4 ([plan.md](plan.md) bagian 3.2 "S17", keputusan K-G1-1, K-G2-11), port 18317, DB `karat_m4s17`.
Dikerjakan dua agen berurutan pada 12 Des 2026: agen pertama 14:53–16:01 WIB (skenario titik, B11, B8 + B9,
`bench.sh`), agen lanjutan 16:07–17:10 WIB (B7, B5, `docs/bench.md`, handoff, verifikasi, pembersihan).

## Progres

Selesai dan di-commit (semua lewat `scripts/commit-own.sh -s S17`):

| Butir | Commit | Catatan |
| --- | --- | --- |
| Skenario titik ukur `read/bench/{points,points_limited,points_perm,payload_big}` | `1a010b2` | Self-check oracle hidup 4/4; oracle vs Karat pribadi 4/4 |
| **B11** jalur list baris besar tanpa salinan per sel | `8e20f49` | Mulai **14:53:53**, selesai **15:52:27** WIB (±59 menit dari 3 jam; +180/−45 baris produksi dari ±800). Lihat bagian "B11" |
| **B8 + B9** peta Permission Type dan Server Script `permission_query` di L1 | `8a967f8` | Query T1 Administrator 4 → 2 |
| `scripts/bench.sh`, `scripts/bench_summary.py`, `make bench` | `daa2edc` | Uji fungsi `--polite` lulus (bagian "Hasil indikatif") |
| **B7** cache info User di Redis Karat | `c805bcb` | Titik panggil `Session.resume` di `login.rs` belum diganti (bukan path S17): patch dan bukti uji di "Permintaan" butir 1 |
| **B5** L1 form meta tanpa pohon DocMeta kedua | `30cb8d1` | M4 172–177 → 107–116 MB |
| `docs/bench.md` (draf: protokol, B0, S17, tempat G3) dan handoff ini | commit dokumen terakhir S17 | |

Tidak dikerjakan: **B10** (`--max-inflight`, K-G1-1). Belum: pengukuran ulang G3 dan resmi S18; penggantian titik
panggil B7 (G3, atau pemegang `login.rs`).

## B11 (K-G1-1, K-G2-11)

- Langkah pertama (agen pertama): profil per tahap dengan pengambil sampel gdb (`perf` tidak tersedia,
  `perf_event_paranoid = 4`; skrip di scratch, bukan repo). Hotspot T3 sebelum B11: alokator ±35% self yang dipicu
  salinan pohon hasil: `build_json` meng-clone `frappe.response` (±13%), `QueryOutput::to_json` menyalin key dan
  nilai per sel (±18%), `decode_row_values` menyalin nama tipe per sel dan `trim_end_matches` (±5%). Semua diperbaiki
  di `8e20f49`.
- Profil verifikasi sesudah B11 (agen lanjutan, 16:1x WIB, T3 c = 1, 120 sampel, 104 sibuk; binary HEAD B8/B9):
  frame Karat terdekat terbesar `exec.rs:95` (`into_json`, 13,5%), `decode.rs:61` (`fetch_all` sqlx, 11,5%),
  `decode.rs:43` (`into_dicts` salinan nama kolom per sel, 9,6%), `pipeline.rs:186` (7,7%), `json.rs` encode (±10%);
  self teratas `_int_malloc` 8,7%. **Tidak ada fungsi yang bisa diperbaiki dengan ≥ 15% CPU per request**; biayanya
  struktural (tiga lintasan pohon per sel: baris `IndexMap` Karat, `serde_json::Map` ber-SipHash, encode). Karena itu
  B11 dihentikan pada 15:52:27 sesuai K-G2-11 (dicatat di sini), tanpa memakai sisa jam.
- CPU Karat per request T3: B0 46,7 ms (c = 8); sesudah B11 16,7 ms (c = 1) dan 24,3 ms (c = 8), indikatif dengan
  load host 2–8. Oracle (gunicorn) ±17 ms. Sasaran handoff-b0 (≤ 10 ms, ≥ 3×) **tidak tercapai**.
- Usulan untuk M7/E-20: encoder JSON streaming langsung dari baris DB untuk `get_list`/`document_list` (butuh
  dukungan JSON mentah di pipeline respons, `rest/v1.rs`, dan `client.rs`), dan alokator lain (jemalloc/mimalloc,
  dependency baru lewat ORCH). Usulan angka E-20 di `docs/bench.md` bagian 8.

## B7 (cache info User)

- `crates/karat-auth/src/user.rs:get_user_info_cached`: kunci `<db_name>|karat:user_info:v1::<user>`, TTL 3600 s,
  padanan `frappe/model/document.py:get_cached_doc`/`get_cached_value("User", ...)` (`document_cache::User::<name>`,
  `_set_document_in_cache`). Miss lewat `get_user_info_detached` (koneksi lepas, M3-D5); user tidak ada tidak
  disimpan; isi rusak = miss lalu ditimpa; Redis mati = baca DB (fail-open).
- `clear_user_info_cache(cache, Some(name) | None)`: bagian User dari `clear_document_cache` (klausa C17). Pemanggil
  di M4: tidak ada selain login, karena User `Unported` (simpan/hapus/rename D-4, S-DOC-12; uji
  `controller::tests::status_bawaan_sama_dengan_m2`) dan tulisan `tabUser` Karat lain bukan kolom `UserInfo`.
  **Controller User yang di-port kelak (M5) wajib memanggilnya sesudah commit dan rollback.**
- `find_by_credentials` (login dengan kredensial) membuang kunci user itu. Upstream tidak (`auth.py:LoginManager.login`
  hanya `frappe.clear_cache(user=...)`). Beda hanya terlihat bila `tabUser` diubah lewat SQL langsung; tanpa ini uji
  `auth_db::restrict_ip_tiga_titik` (SQL langsung lalu resume) gagal bergantung urutan. Lihat "Isu terbuka" butir 1.
- `get_user_info_detached` sengaja tidak diubah: uji `auth_db::user_info_resume_lewat_koneksi_lepas` (milik G2-fix)
  mengasersi tepat satu event `Detached`.

## B5 (form meta)

- `crates/karat-meta/src/cache.rs:FormEntry::Shared` memegang `Arc` meta biasa yang sama (`doctype_meta::<meta.name>`
  di L1), baris `links` form (ber-`added`), dan aset (`form.rs:Assets`, `Arc`). `MetaCache::form` merakit `FormMeta`
  baru per hit. `same_except_links` dan perakitan memakai daftar field `DocMeta` lengkap tanpa `..`, sehingga field
  baru di `karat-core` memaksa keputusan di sini. Bila meta biasa di L1 berbeda atau tidak ada: `FormEntry::Full`.
- Opsi B0 "byte JSON yang di-splice" tidak diambil (pesan commit `30cb8d1`): splice butuh `lib.rs:get_meta_bundle`,
  `form_load.rs`, dan JSON mentah di pipeline respons (bukan path S17); hasil memori setara karena yang dibuang adalah
  pohon kedua.

## Antarmuka nyata (path:fungsi)

| Path | Fungsi | Catatan |
| --- | --- | --- |
| `crates/karat-auth/src/user.rs` | `pub async fn get_user_info_cached(ctx: &mut Ctx, name: &str) -> FrappeResult<Option<UserInfo>>` | B7; tanpa query dan tanpa membuka transaksi saat hit |
| `crates/karat-auth/src/user.rs` | `pub async fn clear_user_info_cache(cache: &SiteCache, name: Option<&str>)` | B7, C17 |
| `crates/karat-auth/src/user.rs` | `find_by_credentials` | Kini membuang kunci cache user itu |
| `crates/karat-meta/src/cache.rs` | `MetaCache::{form, set_form}`, `FormEntry`, `same_except_links` (crate-internal) | B5; API publik `get_form_meta`/`get_meta_bundle`/`FormMeta` tidak berubah |
| `crates/karat-meta/src/form.rs` | `FormMeta::{from_shared, shared_assets}` (`pub(crate)`), `type Assets` | B5 |
| `crates/karat-perm/src/rights.rs` | `doctype_ptype_map` (L1 per site, `EpochMap` `CacheKind::Meta`) | B8 (`8a967f8`) |
| `crates/karat-perm/src/hooks/mod.rs` | `permission_query_scripts` (L1 `server_script_map`) | B9 (`8a967f8`) |
| `crates/karat-db/src/query/exec.rs` | `QueryOutput::into_json(self) -> Json` | B11; dipakai `karat-desk/src/client.rs:get_list_impl` |
| `crates/karat-db/src/decode.rs` | `Table::into_dicts` (hash kolom sekali per query), `split_unsigned` | B11 |
| `crates/karat-http/src/response.rs` | `build_json` tanpa clone pohon respons | B11 |
| `crates/karat-core/src/json.rs` | `write_str`, `write_number`, objek tanpa `Vec` entri, `exceeds_depth` tanpa `Box<dyn Iterator>` | B11 |
| `scripts/bench.sh`, `scripts/bench_summary.py`, `Makefile` target `bench` | Protokol `docs/bench.md` bagian 3–4 | |

## Cara uji

```sh
export PATH=$HOME/.cargo/bin:$PATH
# DB pribadi dari snapshot v4
KARAT_DB=karat_m4sNN KARAT_SITES_DIR=var/sites-karat_m4sNN scripts/karat-env.sh
# B7 (unit + DB: miss 1 query lalu hit 0, tanpa transaksi, isi rusak, clear, user tidak ada, login membuang kunci)
KARAT_TEST_SITES=$PWD/var/sites-karat_m4sNN cargo test -p karat-auth --lib user::
# B5 (unit + DB: entri Shared untuk User, KT Simple, KT Parent, KT Child, ToDo, DocType; hit sama persis)
KARAT_TEST_SITES=$PWD/var/sites-karat_m4sNN cargo test -p karat-meta --lib cache::
# B8/B9
KARAT_TEST_SITES=$PWD/var/sites-karat_m4sNN cargo test -p karat-perm --lib rights::
# Body identik dan suite read/ terhadap Karat release pribadi (oracle hidup, kunci bersama diambil karat-difftest)
karat-difftest --karat-url http://127.0.0.1:<port> --karat-log <log> --milestone M4 --only read/
# auth/ dan www/ (db_check butuh DB kedua sisi)
karat-difftest --karat-url ... --karat-sites $PWD/var/sites-karat_m4sNN \
  --oracle-db mysql://root:karat-oracle@127.0.0.1:3320/_3e181f3821d6dfc2 --milestone M4 --only-exact auth/... 
# Bench
make bench ARGS="--dry-run"; BENCH_BUILD=1 make bench ARGS="--points all --mem-m4"
```

Hasil verifikasi agen lanjutan (binary release dari salinan HEAD `30cb8d1` + titik panggil B7, DB pribadi dipulihkan
dari snapshot):

- `read/`: 253 skenario, **250 lulus, semua ≤ M4 lulus**; 3 gagal hanya M5 (`read/filter_shape/between_non_ascii`,
  `read/perm/if_owner_shared`, `read/perm/website_shared`). Termasuk `read/bench/payload_big` (T3 dan seluruh DocField,
  body identik) dan `read/meta/getdoctype_all_*` (B5).
- `auth/` dan `www/` dengan `--oracle-db`/`--karat-sites`: **41/41 lulus**.
- `desk/`: 53 skenario, 50 lulus; gagal `desk/list_view` dan `desk/savedocs` (data e2e agen lain di oracle hidup:
  60 vs 53 baris KT Simple, noise yang sudah tercatat di docs/difftest.md), dan `desk/limited/submit_cancel`
  (`isolation: reset`, tidak dijalankan tanpa pemulihan). Tidak ada kegagalan yang menyentuh B5/B7.
- `cargo test -p karat-auth` dua kali berturut-turut, juga di salinan dengan titik panggil B7 terpasang: lulus (46 + 19).
- `cargo test -p karat-meta`: lulus (35 unit + 22 integrasi).

## Hasil indikatif

Lihat `docs/bench.md` bagian 6. Ringkas (A/B Karat saja, load host 2–14):

| Butir | Sebelum | Sesudah |
| --- | --- | --- |
| B11 CPU T3 c = 1 | 29–31 ms/request | 17–20 ms/request (16,7 ms di profil verifikasi) |
| B8 + B9 query T1 | 4 | 2 |
| B7 query T1 / T7 | 2 / 14 | 1 / 13 |
| B7 CPU Karat T1 c = 8 / T7 c = 1 | 0,95–1,00 / 1,77 ms | 0,82–0,83 / 1,56 ms |
| B5 RSS M4 (getdoctype 246 DocType non-child) | 172–177 MB | 107–116 MB |
| B5 CPU getdoctype hit | 1,26–1,34 ms | 1,42–1,46 ms |

Run `bench.sh --polite` (`s17test-20261212T085959Z`, sesudah B11/B8/B9): T1 c = 8 5,21×, T3 c = 8 **1,65×**, T7 c = 1
p99 14,42 vs 27,17 ms. Run kedua sesudah B7/B5 (`s17-20261212T100121Z`, `docs/bench/s17-20261212T100121Z.tsv`, binary
salinan `3174540` + titik panggil B7, load 2,2–3,9, penjaga tidak dimatikan): T1 c = 1 2,44×, c = 8 5,99×; T3 c = 8
**1,74×**; T7 c = 1 2,52×, p99 8,85 vs 18,71 ms; memori M1 19,2 MB, idle 90,9 MB, M4 150,7 MB. Body semua titik
identik. G3 mengukur ulang di slot sepi.

## Skenario

| File | `isolation` | Catatan |
| --- | --- | --- |
| `scenarios/read/bench/points.yaml` | shared | T1, T2 (filter seed `kt-`), T3, T7, T8, T10, T6 token di akhir (K-G1-5) |
| `scenarios/read/bench/points_limited.yaml` | shared | T4, T9 |
| `scenarios/read/bench/points_perm.yaml` | shared | T5 |
| `scenarios/read/bench/payload_big.yaml` | shared | T3 dan seluruh DocField `as_dict` dan `as_dict=0` |

Tidak ada skenario `isolation: reset` S17 untuk jendela G3.

## Registri

- `docs/stubs.md`: tidak ada perubahan. Klausa `clear_cache` S-DOC-09 sudah dihapus S12; cache User B7 kini nyata
  dengan `clear_user_info_cache` sebagai titik invalidasi (C17).
- `docs/deviations.md`: tidak ada nomor baru dari S17. Lihat "Isu terbuka" butir 1 (G3 menilai perlu nomor atau tidak).

## Upstream map (untuk `docs/upstream-map.md`)

| Upstream | Karat |
| --- | --- |
| `frappe/model/document.py:get_cached_doc`, `get_cached_value`, `_set_document_in_cache`, `get_document_cache_key` (User, kolom `UserInfo`) | `crates/karat-auth/src/user.rs:get_user_info_cached` |
| `frappe/model/document.py:clear_document_cache` (bagian User) | `crates/karat-auth/src/user.rs:clear_user_info_cache` |
| `frappe/core/doctype/permission_type/permission_type.py:get_doctype_ptype_map` (`@site_cache`) | `crates/karat-perm/src/rights.rs:doctype_ptype_map` (L1) |
| `frappe/core/doctype/server_script/server_script_utils.py:get_server_script_map` (`client_cache`) | `crates/karat-perm/src/hooks/mod.rs:permission_query_scripts` (L1) |
| `frappe/desk/form/meta.py:get_meta` (`client_cache` `doctype_form_meta::<dt>`), `FormMeta.load_dashboard` | `crates/karat-meta/src/cache.rs:MetaCache::{form, set_form}`, `FormEntry` |
| `frappe/utils/response.py:as_json`, `frappe/utils/data.py:orjson_dumps` (jalur cepat) | `crates/karat-http/src/response.rs:build_json`, `crates/karat-core/src/json.rs` |
| `frappe/database/database.py:Database.sql` (`as_dict`, `_dict(zip(...))`) | `crates/karat-db/src/decode.rs:Table::into_dicts`, `crates/karat-db/src/query/exec.rs:QueryOutput::into_json` |

## Permintaan ke ORCH dan tahap lain

1. **Titik panggil B7** (untuk G3 atau pemegang `crates/karat-auth/src/login.rs`; satu baris):

   ```diff
   --- a/crates/karat-auth/src/login.rs  (login_manager)
   -    let info = user::get_user_info_detached(ctx, &session_user).await?;
   +    let info = user::get_user_info_cached(ctx, &session_user).await?;
   ```

   Komentar di atasnya (`set_user_info(resume=True)` membaca `get_cached_value("User", ...)`: di luar transaksi,
   M3-D5) tetap benar. Diuji agen lanjutan di salinan HEAD dengan patch ini: `cargo test -p karat-auth` lulus dua kali
   berturut-turut (termasuk `restrict_ip_tiga_titik` dan `user_info_resume_lewat_koneksi_lepas`), `read/` 250/250
   ≤ M4, `auth/` + `www/` 41/41, dan angka B7 di atas. Disarankan sekalian menambah asersi di
   `auth_db.rs:user_info_resume_lewat_koneksi_lepas` untuk `get_user_info_cached` (hit tanpa event `Tx`).
2. **E-20** (U7): T3 tetap < 3× sesudah B11; usulan angka di `docs/bench.md` bagian 8, keputusan Gate 2.
3. **Dependency** (opsional, M7): alokator jemalloc/mimalloc untuk jalur payload besar, hanya lewat ORCH dan
   `docs/deps.md`. Tidak diminta untuk M4.
4. `docs/upstream-map.md`: baris di atas digabung gerbang.

## Isu terbuka

1. B7 `find_by_credentials` membuang cache saat login, upstream tidak. Tidak terlihat lewat HTTP di fixture (tidak ada
   jalur Karat yang mengubah kolom `UserInfo` selain SQL langsung, dan pemulihan DB mengosongkan Redis). Bila G3 menilai
   ini deviasi yang perlu dicatat, butuh nomor DEV dari tabel alokasi.
2. T3 (payload besar) 1,65× indikatif; CPU Karat per request di c = 8 (24–27 ms) lebih tinggi daripada di c = 1
   (16,7 ms), kemungkinan kontensi alokator glibc antar thread dan SMT dengan agen lain. Perlu dicek ulang di slot
   sepi (G3).
3. M3 (memori sesudah E2E `user_limited`) belum diukur oleh S17 (`bench.sh --mem-m3` tersedia).
4. Biner release agen pertama berisi debuginfo (210 MB), agen lanjutan tanpa (58 MB); kinerja setara, ukuran berbeda.

## Jumlah baris produksi

Baris produksi Rust (tanpa modul `#[cfg(test)]` di akhir file, `tests/`, data), dihitung dari diff commit S17:
B11 `8e20f49` +180/−45, B8 + B9 `8a967f8` +80/−6, B7 `c805bcb` +131/−2, B5 `30cb8d1` +125/−13; total +516/−66.
Plan bagian 8: 0–600 Rust (B5–B10) dan 450–800 skrip; skrip `bench.sh` 447 + `bench_summary.py` 372 = 819 baris
(±1,0× batas atas).

## Lingkungan dan pembersihan

Lihat bagian akhir laporan agen lanjutan; ringkas: proses Karat 18317 dimatikan, DB `karat_m4s17` dan user-nya di-DROP,
`var/sites-karat_m4s17` dihapus, `flush_karat_redis karat_m4s17`, salinan sumber `/mnt/01DBBA1D2B3C1F60/karat-release/
src-s17` dan `/home/erpnext/karat-s17-src` (agen pertama) dihapus, 12 dokumen `e2e-difftest-*` KT Simple yang dibuat
run `desk/savedocs*` agen lanjutan di oracle dihapus lewat API, sesi login Administrator oracle di-logout. Counter
oracle tidak berubah (`tabSeries` `''` 12, `KT-` 2, `KT-SER-2026-` 3, `KTS-` 7; `last_synced_on` maks
2026-03-06 12:38:48; Dashboard Settings 0). Target release `/mnt/01DBBA1D2B3C1F60/karat-release` disimpan untuk G3/S18.
