# Serah terima M5 tahap S24 (gelombang 4): integrasi acceptance M5, sapuan A7, aturan 7b, `check-m5-docs.sh`, audit method

S24 adalah tahap terakhir gelombang 4 ([plan.md](plan.md) bagian 3.2 S24, M5-D19 a, M5-D23 a dan b, K-M5-8, K-M5-37,
K-M5-52, K-M5-60): spec `@M5` di dua target (OE dan Karat dua proses), sapuan A7 `e2e/tests/desk-sweep-m5.spec.ts`,
aturan 7b registri stub, pemeriksaan jangkar dan kelas semua baris, audit method Desk admin M5
(`crates/karat-cli/tests/oracle_methods.rs`), `scripts/check-m5-docs.sh` (mode kerangka, `--final`, `--self-test`) di
tahap `rust`, perluasan `todo_registry.rs`, aturan umum K-M5-52 di ADR 0003, dan penanda status empat pengecualian
yang dihapus S23. Port 19324 (proses kedua 19424), DB `karat_m5s24`, OE `SANDBOX_STAGE=s24` 19724/19824/19924 (DB OE
`karat_m5s24_oe`). Path pemilik: baris `S24` di `docs/m5/owners.tsv`. Run oracle berpemulihan semua spec `@M5` dan
rekaman audit method adalah langkah jendela G4 (bagian "Jendela G4").

## Progres

| Butir | Status | Commit |
| --- | --- | --- |
| 0. Kerangka handoff; uji merah warisan: `oracle_methods` `REGISTER` memuat `admin` (patch handoff-s22 butir 12), penanda "baris dihapus" S-META-09, S-QUERY-05, S-DOC-15, S-WWW-09 di kedua tabel ADR 0003 (permintaan handoff-s23); aturan umum K-M5-52 di ADR 0003 | selesai | (commit ini) |
