# Changelog

## Unreleased

### M0
- Workspace Cargo 14 crate, `karat serve` menjawab `/api/method/ping` (FR-CLI-1, sebagian).
- Upstream dipatok ke frappe v16.63.1 (`scripts/fetch-upstream.sh`, UPSTREAM.md).
- Oracle docker compose + app `karat_fixtures`.
- Kerangka `karat-difftest`: memuat skenario YAML, melaporkan pending.
- `karat serve`: log JSON dengan satu span per request (NFR-4), berhenti rapi pada SIGINT/SIGTERM (NFR-3).
- Playwright: skenario slice Desk M1 dan perekam HAR; `scripts/har-to-contract.py`.
- Oracle hidup (`make oracle-up`, idempoten), `fixtures/snapshot.sql.gz`, `docs/desk-contract.md`
  dari HAR (208 request, 18 endpoint backend, socket.io). Slice Desk M1 lulus terhadap oracle.

### Infrastruktur
- CI lokal menggantikan GitHub Actions (ADR 0001): `scripts/ci.sh`, `make ci`, `make ci-full`, hook
  `pre-push` lewat `make hooks`. `.github/workflows/ci.yml` dihapus.

### Catatan M0 untuk M1
- Desk v16.63 memanggil `frappe.desk.reportview.get` dan `frappe.model.utils.user_settings.save`
  dengan HTTP method `QUERY`, bukan GET/POST. Router Karat harus menerima method ini.
- Route form memuat prefix modul: `/desk/karat-fixtures/kt-simple/<name>`.
- Setup wizard harus selesai di site, kalau tidak Desk membelokkan semua rute ke setup-wizard.
