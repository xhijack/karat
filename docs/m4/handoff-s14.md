# Serah terima S14: registri stub, pipeline, dan web block (gelombang 3)

Tahap S14 rencana M4 (`docs/m4/plan.md` bagian 3.2 "S14"), port 18314, DB `karat_m4s14`. Mulai 12 Des 2026
14:52Z (lihat bagian "Progres").

## Progres

Selesai dan di-commit:

| Butir | Commit | Catatan |
| --- | --- | --- |
| Temuan review G2 A-3 (tabel ADR 0003 S-WWW-10, S-BOOT-26) | `fc096f2` | Status "baris dihapus S7 (`c4d1eb2`)" |
| Temuan review G2 C-5 (batas body `upload_file`) | `36bdcf5` | `pipeline.rs:max_content_length` |
| H10 `stub_registry` aturan 7–9, `KARAT_STUB_REPORT` | `27a3979` | Tegas bila gerbang ≥ M4 |
| Jangkar kolom "Dihapus di" 33 baris, kelas, pengecualian U4b, pembukaan registri, ADR 0003 | `d671709` | K-G1-6 diputuskan (bagian "Keputusan") |
| `todo_registry` (M4-D23 a) | `2283d2b` | |
| `owners.tsv` path skenario baru S14 | `11e7e95` (`-s ORCH`) | Izin orchestrator dalam tugas |
| S-HTTP-13 dipecah: CORS di-port, `monitor`/logger/replica D-4 | `519b1c1` | Skenario `www/cors_well_known` |

Belum (urutan kerja): S-HTTP-08 (`log_api_requests`), ekor S-MISC-01, hook S-PERM-01 Notification Settings dan
Event, U4a (web block/footer dan top bar, S-WWW-02/04), G4 `d4_paths.rs`.
