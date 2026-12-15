# Serah terima M5 tahap S16 (gelombang 3): Customize III (Custom Field, Property Setter, Customize Form)

S16 mengerjakan Customize Form dan kontroler kustomisasi ([plan.md](plan.md) bagian 3.2 S16, M5-D10 e, M5-D11 d,
K-M5-24, K-M5-35, U5 K3/DEV-48, U5 K4/DEV-49, U5 K9 tiru, FR-DESK-8, acceptance 1): controller Custom Field, Property
Setter, dan Customize Form `Ported` (`crates/karat-doc/src/custom/`), endpoint bantu
(`crates/karat-desk/src/customize.rs`: `get_row_size_utilization`, `get_fields_label`, `get_orphaned_columns`,
`get_link_filters_from_doc_without_customisations`, `rename_fieldname`), pemanggil pertama `clear_doctype_cache` di
jalur tulis (C14) dengan uji dua `AppState`, skenario `read/customize/*`, `desk/customize_form_open`,
`write/customize/*`, `write/custom_field/*`, `write/property_setter/rest`, serta spec acceptance 1
`e2e/tests/desk-customize.spec.ts` dan `desk-custom-field.spec.ts`. Port 19316 (proses kedua 19416), DB `karat_m5s16`,
OE 19716/19816/19916 (DB `karat_m5s16_oe`).

## Progres

| Butir | Status | Commit |
| --- | --- | --- |
| Kerangka handoff (bagian Progres) | selesai | 320708f |
| Skenario `read/customize/helpers` (shared; self-check oracle hidup 24/24 lulus, Karat 501 S-HTTP-02) | selesai | c4022aa |
| Baris owners.tsv hunk `CONTROLLER_ATTRS` di `crates/karat-desk/src/rest/mod.rs` (ORCH atas kebutuhan S16) | selesai | (commit ORCH sebelum ini) |
| Endpoint bantu `crates/karat-desk/src/customize.rs` (5 method termasuk `rename_fieldname` DEV-49); controller `crates/karat-doc/src/custom/` (Custom Field, Property Setter, Customize Form `Ported`; DocType Link/Action/State `Plain`); `read/customize/helpers` oracle hidup vs Karat 24/24 lulus | kode masuk; skenario tulis menyusul | (commit ini) |

## Permintaan ke tahap lain dan ORCH

(diisi selama tahap)

## 1. Antarmuka nyata

(diisi selama tahap)

## 2. Cara uji

(diisi selama tahap)

## 3. Skenario

(diisi selama tahap)

## Registri

(diisi selama tahap)

## Notice

(diisi selama tahap)

## Upstream map

(diisi selama tahap)

## Ukuran dibanding plan bagian 8

(diisi selama tahap)

## Lingkungan

- Mulai 15 Des 2026 malam dari HEAD `bfa4c8b`, tree bersih; `res-lock.sh status` semua slot bebas, MemAvailable ±9,5
  GiB, swap-in 0; `df -h /` 11 GB bebas, `/home` 79 GB bebas.
