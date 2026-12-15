# Serah terima M5 tahap S17 (gelombang 3): Users II (controller User, Role, Has Role, Contact)

S17 mengerjakan Users II M5 ([plan.md](plan.md) bagian 3.2 S17, M5-D12, M5-D11 a, M5-D13, M5-D17, K-M5-8, K-M5-31,
K-M5-35, U4 a): controller User `Ported` (`frappe/core/doctype/user/user.py`), Role, Has Role (insert berdiri sendiri),
Contact sempit dan job `create_contact`, defaults tulis (`frappe/defaults.py:set_default`, `add_default`,
`clear_default`), `impersonate` dan `LoginManager.logout(user=<lain>)`, hook izin User Invitation (S-PERM-01 bagian
M5), method `bulk_add_roles`/`bulk_remove_roles` (A3), hapus User D-4 (S-DOC-21, U4 a). Port 19317 (proses kedua
19417), DB `karat_m5s17` (OE `karat_m5s17_oe`), OE 19717/19817/19917.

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
