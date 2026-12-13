# Serah terima M5 tahap S4 (gelombang 1): fixture v5

S4 mengerjakan fixture v5 (U1, F1-F12): modul `Karat Fixtures V5`, seed `kt5-*`, patch
`karat_fixtures.patches.seed_v5`, `fixtures/verify-v5.sql`, dua uji kering independen di image kandidat, dan
prosedur jendela G1. Acuan: [plan.md](plan.md) bagian 3.2 S4, U1, M5-D5 (a, h), M5-D6 (port 19304, Redis uji kering
19804, DB `karat_m5s04`/`karat_m5s04_fx`), M5-D21, dan [acceptance.md](acceptance.md) 5.3. **Snapshot v5,
`fixtures/files.tar` v5, manifest berkas v5, dan rekaman boot belum ada di repo**: semuanya dibuat agen gerbang G1
dengan prosedur di bagian 4. Sampai saat itu `fixtures/snapshot.sql.gz` tetap v4 dan oracle hidup tetap image v4.

## Progres

| Butir | Status | Commit |
| --- | --- | --- |
| Kerangka handoff | selesai | (commit ini) |
| Pilihan rincian F1-F12 dicocokkan ke catatan pemilik (bagian 1) | berjalan | |
| Modul `Karat Fixtures V5` (DocType) | belum | |
| `seed.py:seed_v5`, patch `seed_v5`, `setup.after_install` | belum | |
| `fixtures/verify-v5.sql` | belum | |
| Uji kering 1 dan 2 (image kandidat `karat-oracle:v16.63.1-fx5rc`) | belum | |
| `docs/difftest.md` bagian "Data fixture (snapshot v5)" (draf) | belum | |
| Skenario `read/fixture/v5_users.yaml` | belum | |
| Prosedur jendela G1 dan jalan kembali (bagian 4) | belum | |
| Pembersihan | belum | |

## 1. Pilihan rincian F1-F12

(diisi)

## 2. Antarmuka nyata

(diisi)

## 3. Cara uji

(diisi)

## 4. Prosedur jendela G1 (agen gerbang)

(diisi)

## 5. Hasil uji kering

(diisi)

## 6. Skenario

(diisi)

## Registri

S4 tidak menambah atau mengubah baris `docs/stubs.md` maupun `docs/deviations.md`.

## Notice

Tidak ada teks pihak ketiga baru.

## Upstream map

(diisi)

## Lingkungan

(diisi)
