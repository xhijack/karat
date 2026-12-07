# Peta file upstream

Diverifikasi terhadap `reference/frappe` pada tag di [UPSTREAM.md](../UPSTREAM.md) (v16.63.1).
Path relatif ke `reference/frappe/frappe/` kecuali disebut lain.

| Subsistem | File | Catatan verifikasi |
| --- | --- | --- |
| Siklus request, commit dan rollback | `app.py`, `handler.py` | ada |
| REST API | `api/__init__.py`, `api/v1.py`, `api/v2.py`, `api/utils.py`, `client.py` | ada |
| Error dan status code | `exceptions.py` | ada |
| Meta | `model/meta.py`, `model/__init__.py` | ada |
| Dokumen | `model/document.py`, `model/base_document.py` | ada. Pemuatan controller: `model/document.py::import_controller` |
| Naming | `model/naming.py` | ada |
| Query engine | `database/query.py`, `model/db_query.py` | ada |
| Database dan skema | `database/database.py`, `database/schema.py`, `database/mariadb/` | ada. Peta fieldtype→kolom: `database/mariadb/database.py::setup_type_map` |
| Permission | `permissions.py` | ada |
| Auth dan session | `auth.py`, `sessions.py`, `utils/password.py` | ada. Juga dipakai `karat-auth`: `core/doctype/user/user.py::User.find_by_credentials`, `translate.py::get_language`/`get_user_lang`, `website/utils.py::get_home_page`, `apps.py::get_default_app`, `handler.py::logout`, deteksi deadlock `database/mariadb/mysqlclient.py::is_deadlocked` (1213 dan 1020) |
| Boot dan Desk | `boot.py`, `desk/form/load.py` (`getdoctype`, `getdoc`), `desk/form/save.py` (`savedocs`), `desk/reportview.py`, `desk/listview.py`, `desk/search.py`, `desk/desktop.py`, `www/` | ada |
| Sidebar v16 | `desk/doctype/workspace_sidebar/`, `desk/doctype/workspace_sidebar_item/`, `desk/doctype/sidebar*/` | tambahan, tidak ada di lampiran A |
| User settings | `model/utils/user_settings.py` | ada |
| Job dan scheduler | `utils/background_jobs.py`, `utils/scheduler.py` | ada |
| Realtime | `realtime/__init__.py` (`publish_realtime`), dan `realtime/` di root repo (server Node) | **beda dari lampiran A**: `realtime.py` sekarang paket `realtime/` |
| Angka dan tanggal | `utils/data.py` (`flt`, `cint`, `rounded`) | ada |
| Migrasi | `migrate.py`, `model/sync.py`, `modules/import_file.py`, `modules/patch_handler.py` | ada |
| Instalasi, backup, CLI | `installer.py`, `utils/backups.py`, `commands/` | ada |
| DocType inti | `core/doctype/`, `desk/doctype/`, `custom/doctype/`, `workflow/doctype/` | ada |
