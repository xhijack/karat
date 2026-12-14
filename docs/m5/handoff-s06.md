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
| Karakter yang belum ada di Unicode 16.0.0 Python (std Rust: 18.0.0, 220 code point baru berhuruf besar/kecil) diperlakukan tanpa kasus seperti CPython; vektor emas 164; `--check` generator diperbaiki | selesai | (commit ini) |
| `e2e/tests/desk-password.spec.ts` (`@M5`, kedua target) | belum | |
| Pembersihan | belum | |

## 1. Antarmuka nyata

Diisi sesudah commit antarmuka.

## 2. Cara uji

Diisi sesudah commit antarmuka.

## 3. Skenario

Diisi sesudah skenario masuk. Semua langkah S6 baca saja (`isolation: shared`); daftar reset/ddl untuk jendela gerbang:
kosong.

## Registri

Diisi di akhir tahap.

## Notice

Diisi di akhir tahap.

## Upstream map

Diisi di akhir tahap.

## Lingkungan

Diisi di akhir tahap.
