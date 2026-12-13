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
| Dekorator `rate_limit` (`karat-http/src/rate_limit.rs`, `call_bind` dipecah `prepare_call`/`finish_call`, `pipeline.rs:call_whitelisted`), `send_login_link` (S-AUTH-15 dipecah) | selesai | (commit ini) |
| `conf.rate_limit` (`karat-http/src/rate_limiter.rs`, S-HTTP-13 dipecah) | belum | |
| Password field: `ignore_save_passwords`, `get_decrypted_password(raise_exception=True)`, `karat_doc::password::get_password`, `frappe.client.get_password`, `karat_auth::password::update_password` | belum | |
| Skenario `read/auth/get_password`, `write/auth/login_lockout`, `write/auth/send_login_link_rate` | belum | |

## 1. Antarmuka nyata

Diisi bertahap.

## 2. Cara uji

Diisi bertahap.

## 3. Skenario

Diisi bertahap.

## Registri

Diisi bertahap.

## Notice

Diisi bertahap.

## Upstream map

Diisi bertahap.

## Lingkungan

Diisi bertahap.
