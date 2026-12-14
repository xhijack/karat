# Serah terima M5 tahap S6 (gelombang 1): zxcvbn, kebijakan password, `test_password_strength`

S6 mem-port zxcvbn-python 4.5.0 (MIT) ke crate `karat-zxcvbn`, kebijakan password Frappe
(`frappe/utils/password_strength.py`, `frappe/core/doctype/user/user.py:test_password_strength` dan
`handle_password_test_fail`) ke `crates/karat-auth/src/password_policy.rs`, property test
`karat-difftest --property-password N`, skenario `read/auth/password_strength`, dan spec
`e2e/tests/desk-password.spec.ts` ([plan.md](plan.md) bagian 3.2 S6, M5-D14). Port 19306, DB `karat_m5s06`.
Kontrak signature: [interfaces.md](interfaces.md) bagian 6.

## Progres

| Butir | Status | Commit |
| --- | --- | --- |
| Kerangka handoff | selesai | `74611f0` |
| `scripts/gen-zxcvbn-data.sh` dan data terbangkit (`frequency_lists`, `adjacency_graphs`, `unicode`, sha256) | selesai | `d9f9c67` |
| `karat-zxcvbn`: desimal Python (prec 28), matching, scoring, time_estimates, feedback, `Strength::to_python_json` | selesai | `d9f9c67` |
| Vektor emas dari container sandbox image oracle (159 kasus, `tests/golden.rs`, lulus persis) | selesai | `d9f9c67` |
| Baris owners.tsv S6 (karat-auth/Cargo.toml, Cargo.lock, normalize.rs) lewat `-s ORCH` | selesai | `80bc31d` |
| `password_policy.rs`: `test_password_strength`, `get_feedback` frappe, `handle_password_test_fail`, method allow_guest; fallback `json.dumps` untuk int > 64-bit | selesai | `6165a78` |
| Masker `calc_time` di `normalize.rs` (M5-D18 h) | selesai | `6165a78` (rustfmt: commit ini) |
| Skenario `read/auth/password_strength` (40 langkah; self-check oracle 40/40, Karat lama 501, Karat baru 40/40 termasuk `raw`) | selesai | `6165a78` |
| `karat-difftest --property-password N [--seed HEX]` (`property_password.rs`, baris registrasi `main.rs`) | selesai | `65bd879` |
| `--property-password 300` terhadap oracle hidup (seed bawaan `5a0c0b6e` 300/300; seed `9f31c2d4e5` 600/600; Karat-vs-Karat 300/300 tanpa 5xx) | selesai | `65bd879` |
| Karakter yang belum ada di Unicode 16.0.0 Python (std Rust: 18.0.0, 220 code point baru berhuruf besar/kecil) diperlakukan tanpa kasus seperti CPython; vektor emas 164; `--check` generator diperbaiki | selesai | `addb6c3` |
| Uji unit `password_policy.rs` (feedback Frappe, kebijakan mati, `handle_password_test_fail`); isi handoff bagian 1-3, Registri, Notice, Upstream map | selesai | `ab652f2` |
| `docs/deps.md` kolom "Dipakai di" karat-zxcvbn (uji `deps_registry`); baris owners.tsv lewat ORCH `2d7b085` | selesai | `9ca0e0f` |
| `e2e/tests/desk-password.spec.ts` (`@M5`, kedua target) | ditulis, belum dijalankan (lihat Lingkungan) | `4416d38` |
| Spec diperketat (lanjutan ke-2): `afterEach` logout (K-G1-6, K-G2-2; sebelumnya sesi Administrator tertinggal di `tabSessions` oracle hidup), respons dicocokkan dengan `new_password` lengkap (bukan panggilan debounce atas nilai parsial), dialog realtime job agen lain ditutup sebelum mengetik, cek dialog dibatasi ke galat method ini; `--list` lulus | selesai, belum dijalankan (semafor res-lock kode 3 lagi 08.05-08.20 WIB) | `f831a20` |
| Pembersihan: Karat 19306 dimatikan, `DROP DATABASE karat_m5s06`, `DROP USER 'karat_m5s06'@'%'` (dan `@'10.0.2.1'`, tidak ada), `var/sites-karat_m5s06` dihapus, `flush_karat_redis karat_m5s06` (12 kunci); tanpa OE, tanpa slot res-lock tertahan, tanpa dokumen e2e-/research-m5- di oracle. `rm -rf` scratch ditolak izin (lihat Lingkungan) | selesai | `4416d38` |

## 1. Antarmuka nyata

Kontrak `docs/m5/interfaces.md` bagian 6, keadaan HEAD:

```rust
// crates/karat-zxcvbn/src/lib.rs (port zxcvbn-python 4.5.0)
pub fn zxcvbn(password: &str, user_inputs: &[String]) -> Result<Strength, ZxcvbnError>;   // PERUBAHAN, lihat bawah
pub enum ZxcvbnError { Python { exc_type: &'static str, message: String }, Internal(String) }
pub struct Strength { pub guesses: Num, pub guesses_log10: f64, pub sequence: Vec<Match>, pub calc_time: Duration,
                      pub crack_times_seconds: [Dec; 4], pub crack_times_display: [String; 4], pub score: u8,
                      pub feedback: Feedback }
impl Strength {
    pub fn to_python_json(&self) -> serde_json::Value;   // dict Python (json_handler: Decimal -> float); int > 64-bit -> float
    pub fn to_py_value(&self) -> PyValue;                // pohon bertipe Python (int besar, float, Decimal->float)
}
pub enum Num { Int(i64), Pow10(u32), Float(f64), Dec(Dec) }             // tipe angka Python yang terlihat di JSON
pub enum PyValue { None, Bool, Int, BigInt(String), Float, Str, List, Dict(Vec<(String, PyValue)>) }
impl PyValue { pub fn dumps(&self) -> String; pub fn has_big_int(&self) -> bool; pub fn to_json(&self) -> Json;
               pub fn dict_set/dict_get/dict_remove(..) }
pub struct Match { pub i, pub j, pub token: String, pub kind: Kind, pub guesses: Option<Num>, pub guesses_log10: Option<f64> }
pub enum Kind { Dictionary(Dictionary), Spatial{..}, Repeat{..}, Sequence{..}, Regex{..}, Date{..}, Bruteforce }
pub fn start_upper_match(token: &str) -> bool; pub fn all_upper_match(token: &str) -> bool;  // scoring.py START_UPPER/ALL_UPPER
pub fn py_float_repr(f: f64) -> String; pub fn format_timedelta(d: Duration) -> String; pub const MAX_LENGTH: usize = 128;

// crates/karat-auth/src/password_policy.rs
pub async fn test_password_strength(ctx: &mut Ctx, password: &str, user_inputs: Option<&[Json]>) -> FrappeResult<Json>;
pub async fn test_password_strength_py(ctx: &mut Ctx, password: &str, user_data: Option<&[Json]>)
    -> FrappeResult<Option<PyValue>>;
pub fn password_strength(ctx: &Ctx, password: &str, user_inputs: &[String]) -> FrappeResult<(Strength, PyValue)>;
pub fn get_feedback(ctx: &Ctx, score: u8, sequence: &[Match]) -> FrappeResult<PyValue>;
pub fn handle_password_test_fail(ctx: &mut Ctx, feedback: &Json) -> FrappeError;
pub fn py_str(v: &Json) -> String;                           // str(arg) Python untuk user_inputs
pub fn register(reg: &mut Registry);                         // dipanggil karat_auth::register
pub const METHOD: &str = "frappe.core.doctype.user.user.test_password_strength";
```

**Permintaan perubahan kontrak (ORCH, interfaces.md bagian 6):** `zxcvbn()` mengembalikan
`Result<Strength, ZxcvbnError>`, bukan `Strength`. Alasan: zxcvbn-python 4.5.0 melempar exception untuk dua kelas
masukan yang terlihat dari luar sebagai 500 (diverifikasi di container sandbox image oracle, vektor emas):
`zxcvbn("")` -> `IndexError: list index out of range` (`scoring.py:most_guessable_match_sequence` -> `unwind(0)` ->
`optimal['g'][-1]`), dan lima/enam digit desimal diikuti `\n` (mis. `"12345\n"`) -> `ValueError: invalid literal for
int() with base 10: '\n'` (`matching.py:date_match`: `^\d{4,8}$` cocok sebelum `\n` akhir, potongan `token[l:]` =
`"\n"`). Tidak ada pemanggil lain di HEAD.

Semantik untuk S17 (`User.validate` -> `password_strength_test`, `user.py:912-923`): panggil
`test_password_strength(ctx, &new_password, Some(&[first_name, middle_name, last_name, email, birth_date]))` dengan
nilai JSON per field (null -> `"None"`, tanggal sebagai teks ISO, seperti `str()` Python), lalu bila
`result["feedback"]["password_policy_validation_passed"]` bukan `true`: `return Err(handle_password_test_fail(ctx,
&result["feedback"]))`. `{}` (kebijakan mati) dan `null` (password kosong) tidak gagal. Lewati bila
`flags.ignore_password_policy` (milik S17). Exception zxcvbn menjadi `FrappeError` `ValueError`/`IndexError` (500)
seperti upstream.

Respons method: bila hasil memuat int di luar 64-bit (bruteforce `10**n`, token >= 20 karakter) dan amplop hanya
berisi hasil method (tanpa `docs` berisi, `_server_messages`, `exc`, `_debug_messages`, `_error_message`), handler
memasang `ResponseType::Raw` dengan teks `json.dumps({"message"|"data": hasil})` Python (`frappe/utils/data.py:
orjson_dumps` jatuh ke `json.dumps` karena `orjson.dumps` menolak int itu). Selain itu jalur JSON biasa (`orjson`).

## 2. Cara uji

```bash
export PATH=$HOME/.cargo/bin:$PATH CARGO_BUILD_JOBS=4
cargo test -p karat-zxcvbn                          # 18 unit + vektor emas tests/golden.rs (164 kasus, teks json.dumps persis)
cargo test -p karat-auth --lib password_policy      # feedback Frappe, kebijakan mati, handle_password_test_fail, repr/dumps = karat-core
cargo test -p karat-difftest --lib property_password calc_time   # korpus deterministik, langkah, masker calc_time
scripts/gen-zxcvbn-data.sh --check                  # drift data + vektor emas terhadap Python image oracle (container sandbox --rm)
# Karat pribadi (DB karat_m5s06, port 19306):
KARAT_DB=karat_m5s06 KARAT_SITES_DIR=var/sites-karat_m5s06 scripts/karat-env.sh
KARAT_DB_MAX_CONNECTIONS=4 <salinan target/debug/karat> serve --bind 127.0.0.1:19306 --sites var/sites-karat_m5s06
karat-difftest --self-check --only-exact read/auth/password_strength            # oracle hidup, kunci bersama
karat-difftest --only-exact read/auth/password_strength --karat-url http://127.0.0.1:19306 --karat-sites var/sites-karat_m5s06
karat-difftest --property-password 300 --karat-url http://127.0.0.1:19306 --karat-sites var/sites-karat_m5s06
karat-difftest --self-check --self-check-target karat --property-password 300 --karat-url http://127.0.0.1:19306 \
  --karat-sites var/sites-karat_m5s06              # pra-cek tanpa oracle: tidak ada 5xx di korpus
scripts/res-lock.sh run playwright --label S06 -- scripts/e2e-oracle-local.sh --project=desk tests/desk-password.spec.ts
```

Hasil di tahap (14 Des 2026): vektor emas 164/164; skenario self-check oracle 40/40; oracle vs Karat sebelum S6
(binary dibangun sebelum `6165a78`) 501 untuk langkah 200; oracle vs Karat sesudah `6165a78` 40/40 termasuk `raw` (fallback
`json.dumps` v1 dan v2); `--property-password 300` seed `5a0c0b6e` 300/300 (65 detik), seed `9f31c2d4e5` 600/600;
Karat vs Karat 300/300 tanpa 5xx.

## 3. Skenario

| Skenario | Isolation | Isi |
| --- | --- | --- |
| `read/auth/password_strength` (M5, 40 langkah) | shared (baca saja) | Guest: contoh auth.md 3.2 (`admin`, frasa panjang, kosong `{}`, GET), l33t, terbalik, tanggal, keyboard/keypad, ulang, urutan (feedback tanpa `warning`), nama, huruf besar, kuat (feedback kosong), Unicode (CJK, `İ`, sigma, emoji, digit Arab-Indic), acak 30 karakter dan > 128 (fallback `json.dumps`), `user_data` list/angka-bool/kosong/teks (417)/`new_password` int (417), `key`+`old_password`, `\n` akhir, v2 (amplop `data`, juga fallback); token `user_limited` (nama/email sendiri) dan `user_perm` |
| property `--property-password N` | shared (baca + sesi login) | korpus 11 kategori bergiliran Guest/Administrator/user_limited, `[status, headers.content-type, body, raw]` |

Daftar reset/ddl untuk jendela gerbang: **kosong**. Masukan yang membuat oracle 500 (password kosong lewat zxcvbn
langsung tidak terjangkau HTTP; digit + `\n`) tidak dikirim ke oracle hidup karena menulis Error Log; diuji vektor
emas. G1 boleh menambah langkah `"12345\n"` di jendela berpemulihan bila Error Log S9 sudah ada.

Normalisasi baru (M5-D18 h, `crates/karat-difftest/src/normalize.rs:mask_calc_time`): `calc_time`
(`format_timedelta`) di `body.message`/`body.data` dan `raw` menjadi `<CALC_TIME>`. Permintaan ke pemilik
`docs/difftest.md` (G1/S3): tambahkan baris normalisasi ini di bagian normalisasi.

## Registri

- Stub: tidak ada baris baru; **S-AUTH-16 tidak dibuat** (tidak ada kelas masukan yang tidak setara: vektor emas
  164/164, property 900/900; kelas Unicode 17/18 ditutup `addb6c3`).
- S-HTTP-02 (teks oleh gerbang, M5-D19 b): `frappe.core.doctype.user.user.test_password_strength` keluar dari jalur
  D-4 "method belum di-port" (nyata sejak `6165a78`).
- Deviasi: tidak ada. Satu batas yang diketahui, terlalu sempit untuk DEV: anotasi `user_data: tuple | None` tidak
  punya `ParamType` tuple di `karat_http::registry`, jadi divalidasi di handler sesudah binding; bila `new_password`
  hilang **dan** `user_data` bertipe salah sekaligus, oracle menjawab `FrappeTypeError` 417 (validasi tipe
  mendahului panggilan) sedangkan Karat `TypeError` 500 (argumen wajib). Usul: pemilik `registry.rs` menambah
  `Atom::Tuple` (pesan `tuple | None`), lalu param `user_data` memakai `ParamType::Union(&[Atom::Tuple])` dengan
  `default_none`.

## Notice

Untuk `THIRD_PARTY_NOTICES.md` (G1, ADR 0006). Port perilaku dan data (bukan salinan kode Python):

1. **zxcvbn-python 4.5.0** (github.com/dwolfhub/zxcvbn-python), MIT. Teks dari
   `site-packages/zxcvbn-4.5.0.dist-info/LICENSE.txt` image oracle:

   ```text
   MIT License

   Copyright (c) 2016 Daniel Wolf

   Permission is hereby granted, free of charge, to any person obtaining a copy
   of this software and associated documentation files (the "Software"), to deal
   in the Software without restriction, including without limitation the rights
   to use, copy, modify, merge, publish, distribute, sublicense, and/or sell
   copies of the Software, and to permit persons to whom the Software is
   furnished to do so, subject to the following conditions:

   The above copyright notice and this permission notice shall be included in all
   copies or substantial portions of the Software.

   THE SOFTWARE IS PROVIDED "AS IS", WITHOUT WARRANTY OF ANY KIND, EXPRESS OR
   IMPLIED, INCLUDING BUT NOT LIMITED TO THE WARRANTIES OF MERCHANTABILITY,
   FITNESS FOR A PARTICULAR PURPOSE AND NONINFRINGEMENT. IN NO EVENT SHALL THE
   AUTHORS OR COPYRIGHT HOLDERS BE LIABLE FOR ANY CLAIM, DAMAGES OR OTHER
   LIABILITY, WHETHER IN AN ACTION OF CONTRACT, TORT OR OTHERWISE, ARISING FROM,
   OUT OF OR IN CONNECTION WITH THE SOFTWARE OR THE USE OR OTHER DEALINGS IN THE
   SOFTWARE.
   ```

2. **zxcvbn (Dropbox)**, asal algoritma dan daftar frekuensi/graf (`crates/karat-zxcvbn/data/*.json` dibangkitkan
   dari salinan Python-nya), MIT, "Copyright (c) 2012-2016 Dan Wheeler and Dropbox, Inc." (github.com/dropbox/zxcvbn
   `LICENSE.txt`). Wheel zxcvbn-python tidak menyertakan berkas ini; G1 mengambil teks lengkapnya dari repo
   upstream, bukan dari ingatan.
3. `frappe/utils/password_strength.py` menyebut kode feedback-nya diturunkan dari sans-serif/python-zxcvbn
   (`LICENSE.txt` repo itu). Kode itu bagian dari Frappe (MIT, notice Frappe yang sudah ada); G1 menilai apakah
   notice terpisah perlu (lisensi repo itu belum diperiksa S6, tanpa akses jaringan).
4. Tabel `str.isdecimal`/`str.isspace`/kategori `unicodedata` CPython 3.14 (Unicode 16.0.0) di `data/unicode.json`:
   data Unicode (Unicode License v3) yang dibaca lewat CPython (PSF); sama dengan butir CPython yang sudah ada di
   ADR 0006 (review G4 D-8), cukup disebut di butir itu.

## Upstream map

| Upstream | Karat |
| --- | --- |
| `zxcvbn/__init__.py:zxcvbn` | `karat_zxcvbn::zxcvbn` |
| `zxcvbn/matching.py:omnimatch`, `dictionary_match`, `reverse_dictionary_match`, `relevant_l33t_subtable`, `enumerate_l33t_subs`, `l33t_match`, `spatial_match(_helper)`, `repeat_match`, `sequence_match`, `regex_match`, `date_match`, `map_ints_to_dmy`, `map_ints_to_dm`, `two_to_four_digit_year` | `crates/karat-zxcvbn/src/matching.rs` (nama sama) |
| `zxcvbn/scoring.py:most_guessable_match_sequence`, `estimate_guesses`, `*_guesses`, `nCk`, `uppercase_variations`, `l33t_variations` | `crates/karat-zxcvbn/src/scoring.rs` |
| `zxcvbn/time_estimates.py:estimate_attack_times`, `guesses_to_score`, `display_time`, `float_to_decimal` | `crates/karat-zxcvbn/src/time_estimates.rs`, `decimal.rs:Dec::from_f64` |
| `zxcvbn/feedback.py:get_feedback` | `crates/karat-zxcvbn/src/feedback.rs` |
| `decimal` CPython (konteks bawaan prec 28, `ROUND_HALF_EVEN`) | `crates/karat-zxcvbn/src/decimal.rs` |
| `float.__repr__`, `json.dumps` (`ensure_ascii`), `frappe/utils/data.py:format_timedelta` | `crates/karat-zxcvbn/src/pyval.rs`, `lib.rs:format_timedelta` |
| `frappe/utils/password_strength.py:test_password_strength`, `get_feedback`, `get_match_feedback`, `get_dictionary_match_feedback` | `crates/karat-auth/src/password_policy.rs:password_strength`, `get_feedback`, ... |
| `frappe/core/doctype/user/user.py:test_password_strength`, `handle_password_test_fail` | `password_policy.rs:test_password_strength(_py)`, `handle_password_test_fail`, method `METHOD` |
| `frappe/utils/data.py:orjson_dumps` (fallback `json.dumps` untuk int > 64-bit) | `password_policy.rs:method` (`ResponseType::Raw`) |

Catatan perilaku yang ditiru (semua terverifikasi vektor emas atau oracle): `REFERENCE_YEAR` 2017; tipe angka per
pola (nCk float, variasi huruf int 1/2 atau float, spatial float, repeat Decimal, bruteforce `10**n`); `max(x, min)`
mempertahankan tipe operand pertama bila sama; `math.log(x, 10)` = `log(x)/log(10.0)`; `$` regex cocok sebelum `\n`
akhir; `\d`/`\s`/`int()` Unicode; `user_inputs` ganda memakai rank terakhir; feedback Frappe: cabang
`repeated_char`, `l33t_entropy`, dan `"english"` mati, sequence tanpa `warning`, ALL_UPPER tanpa cek lower;
`password_policy_validation_passed` memakai `cint(minimum_password_score)` sedangkan feedback memakai
`int(... or 2)`.

Ukuran (baris Rust, `wc -l` berkas hingga modul `#[cfg(test)]`): produksi `karat-zxcvbn` 2.797 +
`password_policy.rs` ±430 = ±3.230 (plan bagian 8: 1.500-1.900). Lebih besar karena emulasi `decimal` CPython dan
bilangan bulat presisi bebas sendiri (±440, tanpa dependency baru), encoder `json.dumps`/repr float Python (±280)
untuk respons fallback yang setara byte, dan tabel Unicode Python. Uji: unit ±400 + `tests/golden.rs` 66 + vektor
emas 164 baris; property `property_password.rs` ±560 (plan ±200); skenario 135 baris YAML; spec 49 baris; generator
±190 baris shell/Python; data ±810 KB.

## Lingkungan

- **Spec E2E belum dijalankan** (kedua target). `scripts/res-lock.sh run playwright --label S06 -- scripts/e2e-oracle-local.sh
  --project=desk tests/desk-password.spec.ts` menunggu 900 detik (07.41-07.56 WIB) lalu gagal kode 3: swap terpakai
  8.112-8.191 MiB dari ambang < 6.144 MiB (MemAvailable 5,8-8,1 GiB). Ambang tidak dilonggarkan. Untuk G1:
  jalankan perintah di atas (TARGET=oracle, tanpa simpan) dan `TARGET=karat` lewat `scripts/e2e-karat.sh` dengan
  `--grep @M5 tests/desk-password.spec.ts`; harapan: indikator "Weak" (skor 0, `admin`) lalu "Excellent" (skor 4,
  frasa panjang), nol 5xx/console error, tanpa dialog galat. Spec ditulis menurut `password.js` v16.63.1; selektor
  `.password-strength-indicator .progress-text` dan `.progress-bar-success` belum diamati di browser.
  Percobaan kedua (agen lanjutan ke-2, sesudah `f831a20`): perintah yang sama 08.05-08.20 WIB kembali gagal kode 3,
  swap terpakai 8.116-8.128 MiB (`SwapFree` ±1 MiB, MemAvailable 7,9-9,2 GiB). Swap yang sudah penuh tidak turun
  sendiri tanpa `swapoff`/`swapon` (root), jadi spec ini terhalang sampai ORCH/user menurunkan swap atau G1
  menjalankannya di jendela gerbang. Selektor sudah dicocokkan ulang dengan `password.js:make_input`/
  `set_strength_indicator` (kelas `password-strength-indicator hidden`, `progress-text`, `progress-bar
  progress-bar-success`) dan `ktt-001` memang ber-password (`seed.py:seed_kt_types`, `i % 10 == 0`); `npx playwright
  test --list` lulus. TypeScript tidak diperiksa tipe (paket `typescript` tidak terpasang di `e2e/`).
- Oracle hidup dipakai hanya baca di bawah kunci bersama (karat-difftest mengambilnya): self-check skenario, run
  oracle vs Karat, dan property (login Administrator/user_limited lewat runner, logout di akhir). Tanpa OE, tanpa
  DDL, tanpa jendela eksklusif. Counter sesudah semua run: `tabSeries` '' 12, KT- 2, KT-SER-2026- 3, KTS- 7; DNR 0;
  Dashboard Settings 0 (sama dengan snapshot).
- Generator data dan vektor emas: container sandbox `docker run --rm --network none` dari image
  `karat-oracle:v16.63.1` (bukan container oracle hidup), semuanya sudah keluar.
- Karat pribadi port 19306, DB `karat_m5s06`, `var/sites-karat_m5s06`, Redis prefix `karat_m5s06|`; binary disalin ke
  scratch tahap. Dibersihkan di akhir tahap (bagian Progres "Pembersihan"). **Tindakan manual:** `rm -rf` atas
  `/tmp/claude-1001/s/655688306844/scratchpad/m5-s06/{bin,self,zx}` ditolak izin agen; isinya salinan binary debug
  `karat-old`, `karat-new`, `karat-difftest` (±260 MB), dump respons self-check skenario (respons oracle baca saja),
  dan salinan sumber zxcvbn-python dari image (MIT), tanpa rahasia. Hapus manual.
- Kepemilikan: baris owners.tsv S6 tambahan lewat `-s ORCH` (`80bc31d`: karat-auth/Cargo.toml, Cargo.lock,
  normalize.rs; docs/deps.md ikut masuk `bf63fb3` milik S7 karena commit itu membawa hunk owners.tsv S6 yang belum
  di-commit; jumlah baris kasus 9 diselaraskan di commit ORCH sesudahnya).
- Lanjutan ke-2 (08.05-08.30 WIB): `make check` hijau di tree bersama (1.560 lulus, 0 gagal, 2 diabaikan; tree memuat
  hunk `crates/karat-http/src/registry.rs` tahap lain yang belum di-commit), `cargo deny check` ok,
  `KARAT_STUB_GATE=M4 stub_registry` 13/13, `cargo test -p karat-zxcvbn` (18 unit + vektor emas) dan uji
  `password_policy`/`property_password`/`calc_time` hijau. Tanpa Karat pribadi, DB, OE, atau sesi oracle (spec tidak
  sempat login). `rm -rf` scratch `m5-s06/{bin,self,zx}` ditolak izin lagi.
- `make check` di tree bersama (07.58-08.01 WIB): `cargo fmt --check` gagal hanya untuk
  `crates/karat-http/src/after_commit_cache.rs` (perubahan belum di-commit milik S7, bukan S6); langkah berikutnya
  dijalankan terpisah: `cargo clippy --workspace --all-targets -- -D warnings` rc=0, `cargo test --workspace` 1.558
  lulus, 0 gagal, 2 diabaikan. `cargo deny check` ok; `KARAT_STUB_GATE=M4 stub_registry` 13/13; `deps_registry` ok;
  `scripts/commit-own-test.sh` 267/0. Suite difftest M1-M4 penuh tidak dijalankan terhadap Karat S6 (butuh pemulihan
  oracle; perubahan S6 di luar jalur lain: satu method baru, masker yang hanya menyentuh key `calc_time`, opsi CLI
  baru) dan diserahkan ke `ci.sh full` G1.
