# Serah terima M5 tahap S18 (gelombang 3): Users III (User Permission, akun dan password, `/update-password`, My Settings, acceptance 2)

S18 mengerjakan Users III M5 ([plan.md](plan.md) bagian 3.2 S18, M5-D2 butir 2, M5-D11, M5-D12, K-M5-31, K-M5-35,
K-GATE2-9/K-G2-8): controller User Permission `Ported`
(`frappe/core/doctype/user_permission/user_permission.py`), endpoint tulis dialog User Permission
(`add_user_permissions`, `clear_user_permissions`, `get_applicable_for_doctype_list`), endpoint akun dan password
modul `frappe/core/doctype/user/user.py` (`change_password`, `update_password`, `verify_password`, `generate_keys`,
`reset_password`, `set_first_password`, `clear_session`, `switch_theme`) dan `set_session_default_values`
(`frappe/core/doctype/session_default_settings/session_default_settings.py`), halaman `/update-password` (S-WWW-12 a,
`frappe/www/update-password.{py,html}`), spec acceptance 2 `e2e/tests/desk-user-role.spec.ts` dan
`e2e/tests/desk-my-settings.spec.ts` (K-G2-8), serta kasus User Permission di
`crates/karat-http/tests/perm_two_appstate.rs`. Port 19318 (proses kedua 19418), DB `karat_m5s18` (OE
`karat_m5s18_oe`), OE 19718/19818/19918.

Ketergantungan (plan bagian 9 "Tahap yang menunggu commit tahap lain"): controller User S17 (`ac3af70`, handoff-s17
"Progres": simpan User berfungsi) dan G2D-1 G2-fix (`c9b90c1`, `e0f57ec`; kasus revoke serentak `g2d1_*` sudah ada di
`perm_two_appstate.rs`).

## Progres

| Butir | Status | Commit |
| --- | --- | --- |
| Kerangka handoff | selesai | (commit ini) |

## Permintaan ke tahap lain dan ORCH

Diisi selama tahap.

## 1. Antarmuka nyata

Diisi selama tahap.

## 2. Cara uji

Diisi selama tahap.

## 3. Skenario

Diisi selama tahap.

## Registri

Diisi selama tahap.

## Notice

Diisi selama tahap.

## Upstream map

Diisi selama tahap.

## Ukuran dibanding plan bagian 8

Diisi selama tahap.

## Lingkungan

Diisi selama tahap.
