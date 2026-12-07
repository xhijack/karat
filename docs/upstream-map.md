# Peta file upstream

Diverifikasi terhadap `reference/frappe` pada tag di [UPSTREAM.md](../UPSTREAM.md) (v16.63.1).
Path relatif ke `reference/frappe/frappe/` kecuali disebut lain.

| Subsistem | File | Catatan verifikasi |
| --- | --- | --- |
| Siklus request, commit dan rollback | `app.py`, `handler.py` | ada |
| REST API | `api/__init__.py`, `api/v1.py`, `api/v2.py`, `api/utils.py`, `client.py` | ada |
| Error dan status code | `exceptions.py` | ada |
| Meta | `model/meta.py`, `model/__init__.py` | ada. Port di `karat-core::meta` (tipe, `_serialize`) dan `karat-meta` (`Meta.process`, `sort_fields`, `FormMeta` dari `desk/form/meta.py`, `get_meta_bundle` dari `desk/form/load.py`), tahap S4 |
| Dokumen | `model/document.py`, `model/base_document.py` | ada. Pemuatan controller: `model/document.py::import_controller` |
| Naming | `model/naming.py` | ada |
| Query engine | `database/query.py`, `model/db_query.py`, `model/qb_query.py`, `database/operator_map.py`, `database/utils.py` | ada. Reportview memakai `model/qb_query.py:DatabaseQuery` (bukan `db_query.py`) lalu `Engine.get_query(db_query_compat=True)`. Port di `karat-db::query` (tahap S7): `Engine.get_query`/`apply_fields`/`apply_filters`/`_build_criterion_for_simple_filter`/`_validate_and_prepare_filter_field`/`_should_apply_ifnull`/`_validate_order_by`, `DynamicTableField.parse`, `_validate_select_field`, `operator_map.func_in`/`func_not_in`/`func_is`, `qb_query.DatabaseQuery.execute`/`_add_comment_count`, `model/__init__.py:get_permitted_fields`, `model/meta.py:get_permitted_fieldnames`/`get_permlevel_access` (Administrator) |
| List view (`karat-desk::reportview`) | `desk/reportview.py` (`get`, `get_list`, `get_count`, `get_form_params`, `parse_json`, `validate_fields`, `validate_filters`, `extract_fieldnames`, `get_parenttype_and_fieldname`, `compress`), `utils/__init__.py:add_user_info`, `model/utils/user_settings.py:get_user_settings` | ada (tahap S7). `extract_fieldnames` memakai `sql_metadata`; di-port untuk bentuk kolom/alias/fungsi satu kolom (S-QUERY-03) |
| Database dan skema | `database/database.py`, `database/schema.py`, `database/mariadb/` | ada. Peta fieldtype→kolom: `database/mariadb/database.py::setup_type_map` |
| Permission | `permissions.py` | ada |
| Auth dan session | `auth.py`, `sessions.py`, `utils/password.py` | ada. Juga dipakai `karat-auth`: `core/doctype/user/user.py::User.find_by_credentials`, `translate.py::get_language`/`get_user_lang`, `website/utils.py::get_home_page`, `apps.py::get_default_app`, `handler.py::logout`, deteksi deadlock `database/mariadb/mysqlclient.py::is_deadlocked` (1213 dan 1020) |
| Boot dan Desk | `boot.py`, `desk/form/load.py` (`getdoctype`, `getdoc`), `desk/form/save.py` (`savedocs`), `desk/reportview.py`, `desk/listview.py`, `desk/search.py`, `desk/desktop.py`, `www/` | ada |
| Boot Desk (`karat-desk::boot`) | `sessions.py::get`, `boot.py::get_bootinfo` (+ `load_conf_settings`, `add_home_page`, `load_print`, `load_country_doc`, `load_currency_docs`, `get_link_*`, `get_desktop_icon_urls`, ...), `utils/user.py::UserPermissions` (`build_permissions`, `load_user`), `permissions.py::get_roles`/`get_valid_perms`, `defaults.py::get_defaults`/`get_defaults_for`, `utils/change_log.py::get_versions`/`get_change_log`/`update_last_known_versions`, `utils/island.py::get_ui_islands`, `utils/telemetry/__init__.py::add_bootinfo`, `flow/boot.py`, `flow/lib/model.py::is_enabled`, `email/inbox.py::get_email_accounts`, `desk/doctype/note/note.py::_get_unseen_notes`, `model/document.py::as_dict`/`get_valid_dict`/`_fix_numeric_types` (sempit), `database/utils.py::get_doctype_sort_info` | ada (tahap S5). Key DeskViews/sidebar/dock (`desk/desk_views.py`, `desk/doctype/sidebar/sidebar.py`, `desk/doctype/dock/dock.py`), `translate.py::get_messages_for_boot`, `utils/momentjs.py`, `www/printview.py::get_print_style` masih rekaman oracle (S-BOOT-01..16) |
| Halaman web dan aset (`karat-desk::www`, `karat-http::nginx`) | `website/serve.py`, `website/path_resolver.py` (`PathResolver.resolve`, `resolve_redirect`, `resolve_path`), `website/page_renderers/{template_page,base_template_page,base_renderer,redirect_page}.py`, `website/utils.py` (`build_response`, `get_boot_data`, `add_preload_for_bundled_assets`, `abs_url`, `get_home_page`), `website/doctype/website_settings/website_settings.py::get_website_settings`, `website/website_components/metatags.py`, `www/{login,desk,website_script}.py` + template, `templates/{base,web}.html`, `utils/jinja.py`, `utils/jinja_globals.py`, `utils/__init__.py::get_assets_json`/`get_build_version`, `apps.py::get_apps`/`get_default_path`, `locale.py`; nginx deployment oracle `/etc/nginx/conf.d/frappe.conf`, `mime.types` | ada (tahap S3). `Location` lewat `werkzeug.urls.iri_to_uri`, `urllib.parse` CPython 3.14 |
| Hooks app | `hooks.py` (frappe), `oracle/apps/karat_fixtures/karat_fixtures/hooks.py`, `__init__.py::_load_app_hooks`/`append_hook`/`get_hooks` | ada. Manifest statis `karat-sdk::hooks` (D-12) |
| Sidebar v16 | `desk/doctype/workspace_sidebar/`, `desk/doctype/workspace_sidebar_item/`, `desk/doctype/sidebar*/` | tambahan, tidak ada di lampiran A |
| User settings | `model/utils/user_settings.py` | ada. Port di `karat-meta::user_settings` (hash in-process, S-META-02), method di `karat-desk::user_settings` |
| Job dan scheduler | `utils/background_jobs.py`, `utils/scheduler.py` | ada |
| Realtime | `realtime/__init__.py` (`publish_realtime`), dan `realtime/` di root repo (server Node) | **beda dari lampiran A**: `realtime.py` sekarang paket `realtime/` |
| Angka dan tanggal | `utils/data.py` (`flt`, `cint`, `rounded`) | ada |
| Migrasi | `migrate.py`, `model/sync.py`, `modules/import_file.py`, `modules/patch_handler.py` | ada |
| Instalasi, backup, CLI | `installer.py`, `utils/backups.py`, `commands/` | ada |
| DocType inti | `core/doctype/`, `desk/doctype/`, `custom/doctype/`, `workflow/doctype/` | ada |
