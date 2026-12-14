# Serah terima M5 tahap S8 (gelombang 1): auth II, tracker login, rate limit, Password field

S8 mengerjakan auth II M5 ([plan.md](plan.md) bagian 3.2 S8, M5-D1 e, M5-D14, U5 K10; [auth.md](auth.md) 2.6, 2.7,
2.1, 2.2, 7.2-7.4): `LoginAttemptTracker` (FR-AUTH-7, menghapus S-AUTH-03), perintah cache mentah dan dekorator
`rate_limit` di registri method (`call_bind` dipecah, `Retry-After`; memecah S-AUTH-15), `conf.rate_limit`
(`RateLimiter`, bagian S-HTTP-13), `DocFlags::ignore_save_passwords`, `get_decrypted_password(raise_exception=True)`,
`karat_doc::password::get_password`, `frappe.client.get_password`, dan primitif
`karat_auth::password::update_password(ctx, user, pwd, logout_all_sessions)`. Port 19308 (proses kedua 19408), DB
`karat_m5s08`.

## Progres

| Butir | Status | Commit |
| --- | --- | --- |
| Kerangka handoff | selesai | `fb99c1d` |
| Tracker login `karat-auth/src/tracker.rs` (`get_login_attempt_tracker`, `add_failure_attempt`, `add_success_attempt`, `is_user_allowed`, `delete_login_failed_cache`), urutan `login.rs:authenticate` persis auth.md 2.6, uji `FixedClock`; baris S-AUTH-03 dihapus | selesai | `225712f` |
| Perintah cache mentah (`set_nx_ex`, `incrby`, `ttl`, `expire`) di `karat_core::cache` dan backend Redis (baris owners `backend.rs` lewat ORCH `7c097a4`) | selesai | `5e3f6b8` |
| Dekorator `rate_limit` (`karat-http/src/rate_limit.rs`, `call_bind` dipecah `prepare_call`/`finish_call`, `pipeline.rs:call_whitelisted`), `send_login_link` (S-AUTH-15 dipecah) | selesai | `93ee19c` |
| `conf.rate_limit` (`karat-http/src/rate_limiter.rs`: `from_conf`, `load`, `apply`, `headers`, `update`, `respond`; `pipeline.rs:before_request`, `respond`, `html_error_page` 429; `response.rs:process_response`), S-HTTP-13 dipecah; ADR 0003 menandai S-AUTH-03 dihapus (owners lewat ORCH) | selesai | (commit ini) |
| Password field: `ignore_save_passwords` (`validate.rs:save_passwords_doc`), `crypto::get_decrypted_password_strict` (`raise_exception=True`), `karat_doc::password::get_password`, `frappe.client.get_password`, `karat_auth::password::update_password`; skenario `read/auth/get_password` (shared): self-check oracle hidup 15/15, oracle vs Karat 15/15 (baris `pub mod perm_log;` milik S7 yang ikut terbawa di `1051386` dibuang `24f4dce`, lihat Lingkungan) | selesai | `1051386` |
| Skenario `write/auth/login_lockout`, `write/auth/send_login_link_rate` (`reset`): `--check` lulus, self-check Karat vs Karat lulus (19/19 dan 10/10 termasuk dbdiff); self-check OE belum (slot `res-lock.sh` ditolak: swap > 6 GiB), lihat bagian 3 | sebagian (OE) | `37b811b` |

## 1. Antarmuka nyata

Diisi bertahap.

## 2. Cara uji

Diisi bertahap.

## 3. Skenario

| Skenario | Isolasi | Status |
| --- | --- | --- |
| `write/auth/login_lockout` (baru, `milestone: M5`, 18 langkah + dbdiff) | `reset` | `--check` lulus. Self-check Karat vs Karat (`DIFFTEST_RESTORE=karat`) lulus 19/19 termasuk dbdiff. Snapshot v4 tidak punya `user_lockout` (fixture v5 F6, G1): dengan pristine v4 murni semua login `user_lockout` menjadi "Invalid login credentials" (langkah 16 401 di kedua sisi, jalur kunci user tidak teruji); dengan `user_lockout` tiruan (salinan baris `user_limited` di `karat_m5s08_pristine`, hanya DB pribadi) langkah 16 = 500 `SecurityException`, body `{"exc_type":"SecurityException","_server_messages":"[...Your account has been locked and will resume after 60 seconds...]"}` tanpa `message`/`exc`/Set-Cookie, sama dengan bukti oracle auth.md 3.3. Self-check OE dan oracle vs Karat: jendela G1 sesudah snapshot v5 (butuh `user_lockout`) |
| `write/auth/send_login_link_rate` (baru, `milestone: M5`, 9 langkah + dbdiff) | `reset` | `--check` lulus; self-check Karat vs Karat lulus 10/10 termasuk dbdiff (5 x 500 `TypeError` tiruan oracle, H11). Self-check OE belum (slot ditolak memori); oracle vs Karat: jendela G1 |

| `read/auth/get_password` (baru, `milestone: M5`, 15 langkah) | `shared` (baca saja) | self-check oracle hidup lulus 15/15 (counter/seed tetap); oracle vs Karat (`DIFFTEST_RESTORE=karat`, Karat pribadi 19308) lulus 15/15, H5 0, 5xx 0. Langkah `kt5-badtoken` 404 di kedua sisi sampai snapshot v5; sesudah G1 harus 417 `InvalidToken` di kedua sisi (diuji juga di uji DB `karat-doc/src/password.rs`) |

Daftar `reset` untuk jendela gerbang: `write/auth/login_lockout` (sesudah snapshot v5), `write/auth/send_login_link_rate`.
Catatan untuk gerbang: langkah ke-12 `login_lockout` harus jatuh < 60 detik sesudah kegagalan pertama (16 request);
`Retry-After` tidak dibandingkan di `send_login_link_rate` sampai normalisasi bertoleransi S3 (M5-D18 h) ada.

## Registri

Diisi bertahap.

## Notice

Diisi bertahap.

## Upstream map

Diisi bertahap.

## Lingkungan

Diisi bertahap.
