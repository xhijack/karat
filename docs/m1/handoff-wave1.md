# M1: serah terima gelombang 1

Catatan dan isu terbuka dari laporan tahap S1 (fondasi), S0 (harness), S2 (auth), S3 (www), S4 (meta),
disalin dari laporan agen 7 Desember 2026. Antarmuka lengkap ada di [interfaces.md](interfaces.md).

## S1 fondasi

Catatan untuk tahap berikutnya:

- Ringkasan lengkap ada di docs/m1/interfaces.md. Pola komposisi: crate fitur mengekspor `pub fn register(reg: &mut karat_http::Registry)` dan, bila perlu, `pub fn routes() -> axum::Router<karat_http::AppState>`; karat-cli (main.rs:registry/extra_routes) sudah memanggilnya. karat-http tidak boleh bergantung pada karat-sdk atau crate fitur.
- Method: `reg.method(MethodSpec::new("frappe.x.y", handler).methods(&["GET"]).params(&[Param::required("doctype", ParamType::Str), Param::optional("filters", ParamType::Any)]).kwargs().allow_guest())`. Signature handler `fn h<'a>(ctx: &'a mut Ctx, args: Args) -> BoxFuture<'a, MethodResult>` dengan isi `Box::pin(async move {...})`. `Ok(Some(v))` menjadi {"message": v}, `Ok(None)` tanpa message. Untuk alias nama di globals handler.py: `reg.alias("logout", "frappe.handler.logout")`.
- S2 (karat-auth): implementasikan `karat_http::SessionLayer` (resume, validate_auth, on_error, finish) lalu `reg.session_layer(Arc::new(..))`. `resume` menangani login bila path == /api/method/login atau form_dict cmd == "login", mengisi ctx.response (message, home_page, full_name), dan memanggil `ctx.set_user(user, Some(user_type))`. Sesi kedaluwarsa: set ctx.response["session_expired"]=1 di resume. Cookie lewat `ctx.cookies.set_cookie(&ctx.request.clone(), key, value, SetCookie{max_age, httponly, deduplicate, ..})` dan `delete_cookie`; flush otomatis, juga pada respons error. CSRF memakai `ctx.flags.disable_traceback = true; return Err(ctx.throw(ExcType::CSRFTokenError, "Invalid Request"))`. `finish` mengembalikan future 'static untuk Session.update (bawa Arc<Site>). Objek sesi disimpan di `ctx.ext`. Token acak: `karat_core::random::generate_hash(56)`.
- Query di jalur request: `karat_db::sql(&mut ctx.db, sql, &params)` / `karat_db::execute`. Commit di tengah request (CSRF /desk, Session.update): `ctx.db.commit_and_chain().await?`. Commit di GET: `ctx.flags.commit = true`. Single: `karat_db::singles::get(&site, "System Settings")`; setelah menyimpan Single wajib `singles::invalidate`.
- Waktu: `ctx.now()?` untuk now_datetime di zona sistem; `ctx.clock.now_utc()` untuk UTC. Jangan memanggil OffsetDateTime::now_* di luar karat-core::clock.
- Encoder: respons API dan boot memakai `karat_core::json::orjson_dumps` (pipeline sudah memakainya untuk ctx.response); sessiondata dan Version.data memakai `as_json_compact`; user_settings dan last_known_versions memakai `py_json_dumps`. Value::to_json memberi bentuk JSON oracle.
- Halaman web (www/desk): `reg.web(WebMatch::Exact("/login".into()), h)`, `WebMatch::Prefix("/desk/".into())`, atau `WebMatch::Any`, dengan h: `fn(&mut Ctx) -> BoxFuture<Result<axum::response::Response, FrappeError>>`. Aset statis dan socket.io lewat `routes()` di luar siklus Frappe; pakai `any()` supaya method lain tidak menjadi 405 axum. Source app dibaca lewat `state.apps` (AppFiles); untuk handler web akses lewat AppState belum disediakan di Ctx, jadi tambahkan field/ext bila perlu.
- Error: `return Err(ctx.throw(ExcType::X, msg))`; D-4 lewat `ctx.not_implemented("fitur")` dengan baris stub di docs/stubs.md (format D-5, ID S-<AREA>-NN berikutnya); `?` pada sqlx/DbError menghasilkan 500. Header seperti Cache-Control @http_cache lewat `ctx.response_headers.insert(...)`.
- Uji: lihat crates/karat-http/tests/common/mod.rs (sites sementara dengan DB tak terjangkau, `karat_db::singles::prime`, `globals::prime_installed_apps`, FixedClock, SessionLayer uji). Uji dengan DB nyata memakai `KARAT_TEST_SITES=$PWD/var/sites-<nama>` (contoh tests/db_pipeline.rs), bukan karat_dev. Difftest ke Karat: `cargo run -p karat-difftest -- --only <teks> --karat-url http://127.0.0.1:181xx --karat-sites var/sites-<nama>`.

Isu terbuka:

- Cargo.lock di commit 55aa46d ikut memuat hasil resolve dependency baru milik S0 (regex, hyper client, want, try-lock), karena satu file lock dipakai bersama dan tidak bisa dipisah tanpa mengubah manifest S0. Manifest S0 sendiri belum di-commit. Akibatnya tidak berbahaya: cargo memangkas entri yatim, dan CI tidak memakai --locked.
- docs/deps.md dan CHANGELOG.md di-stage per hunk (git hash-object/update-index), jadi baris milik S0 tetap di working tree dan belum di-commit. S0 perlu meng-commit-nya sendiri.
- Cookie Guest/sesi belum ada (S-HTTP-01), sehingga skenario S0 read/ping (membandingkan set-cookie dan cookies) serta semua skenario `as: Administrator` gagal terhadap Karat sampai S2.
- Body `exc` (DEV-1) berisi satu string `<qualified>: <message>`, bukan traceback. Pesan pada `_exc_source` tidak pernah dikirim.
- Validasi tipe argumen baru mencakup subset pydantic lax (Any, Str, Int, Float, Bool slack, Dict, List, opsional None). Tipe lain perlu ditambah di registry.rs:coerce/type_display saat dibutuhkan.
- Pemindaian modul Python (S-HTTP-02) heuristik: nama hasil import (mis. frappe.utils.now dari frappe.utils.data) dijawab 501, padahal oracle menjawab 403 dengan nama modul asli. Jalur modul yang menunjuk modul (oracle 500 AttributeError) juga dijawab 501.
- Config site di-cache seumur proses oleh Sites (warisan FR-SITE-1), sedangkan upstream memakai TTL 60 detik. Sudah dicatat di S-HTTP-14.
- Data yang ditulis: DB pribadi karat_s1 dibuat (KARAT_DB=karat_s1 KARAT_SITES_DIR=var/sites-s1 scripts/karat-env.sh) beserta tabel uji karat_probe di DB itu. Ke oracle: hanya baca. Self-check difftest untuk skenario `as: Administrator` login ke oracle, sehingga menambah baris sesi/Activity Log Administrator.
- Tidak ada ADR baru: tidak ada keputusan D1–D14 atau Q1–Q5 yang tersentuh.

## S0 harness

Catatan untuk tahap berikutnya:

- Menjalankan: `make difftest-check` (skema), `make difftest-self` (oracle vs oracle), `make difftest ARGS='--only desk/savedocs'` (oracle vs Karat :8022), `make e2e-karat`. Saat mengembangkan tanpa mengganggu oracle: `DIFFTEST_RESTORE=karat make difftest ARGS='--only read/'` (hanya karat_difftest yang dipulihkan). `KARAT_NO_BUILD=1` memakai target/debug/karat yang ada. `--dump DIR` menulis respons ternormalisasi per langkah per sisi.
- Alur per fitur: tulis skenario di scenarios/<dir>/<nama>.yaml (name wajib sama dengan path), cek `--check`, pastikan lulus `make difftest-self`, lalu implementasi sampai `make difftest` hijau untuk skenario itu. Skema lengkap ada di docs/difftest.md.
- Skema skenario: `as`, `milestone`, `headers` (skenario), `vars`, `ts_tolerance`. Per langkah: request.{method,path,headers,query,form,json,body}, expect_same, unordered, capture {nama: path | {path, regex, secret}}, db_check [tabel | {table, where}], deviation. Variabel bawaan per sisi: ${host}, ${origin}, ${user}, ${run_id}. Sebuah string yang isinya persis ${x} diganti nilai JSON apa adanya.
- Path: status, headers.<nama> (array, set-cookie multiset), cookies[.nama] (isi jar), body[.path] dengan .key, [i], ["k.titik"], $keys, $len, serta raw (byte per byte setelah normalisasi). Tambahkan `raw` untuk endpoint JSON supaya urutan key, escape, dan format angka ikut teruji.
- Tahap boot: halaman HTML perlu skenario baru. Capture token CSRF memakai `{path: raw, regex: 'frappe.csrf_token = "([^"]+)"', secret: CSRF}`. Boot kemungkinan butuh normalisasi tambahan (metadata_version, from_cache, change_log, user.recent) dan `unordered` untuk list dari set(). Bila perlu aturan baru, tambahkan di normalize.rs beserta unit test-nya.
- Untuk karat-auth: harness login JSON (setup) dan teardown logout. Retry login hanya untuk 500/502-504, bukan 501. Password salah sengaja dipakai pada user_limited (LoginAttemptTracker oracle mengunci setelah 10 kegagalan).
- e2e-karat dan smoke CI memakai KARAT_BIND berdaftar koma, KARAT_SITES, KARAT_ASSETS, KARAT_APPS, dan Host karat.localhost. Build S1 saat ini sudah mendukung bind dual-stack. Log server ada di target/difftest/karat-serve.log dan target/e2e-karat/karat-serve.log.
- Normalisasi hash: string utuh 10 karakter [0-9a-v] dengan minimal satu huruf, atau token dalam teks yang juga memuat angka. Kata biasa seperti must-revalidate tidak disamarkan. Nilai yang muncul di kedua sisi tetap literal. Bila Karat mengeluarkan nama berbeda untuk data snapshot, perbedaannya terlihat.

Isu terbuka:

- Pemulihan DB oracle yang asli belum pernah dijalankan utuh (sengaja, karena S1 bekerja paralel). Run pertama `make difftest` atau `scripts/ci.sh difftest` akan memulihkan DB oracle dan FLUSHALL redis-cache oracle. Prosesnya ~30 detik dan menghapus data riset, sesi, dan user_settings di oracle.
- DEV-3 di docs/deviations.md ('urutan key JSON tidak dijamin sama', M0) bertentangan dengan D-11. Harness membandingkan urutan key sesuai D-11. Perlu keputusan: hapus atau ubah DEV-3.
- Milestone gerbang: tahap CI difftest memakai --milestone M1 (env KARAT_MILESTONE). Skenario M2/M3 tetap dijalankan dan dilaporkan GAGAL, tetapi tidak menggagalkan tahap. Ini keputusan desain harness saya, mohon dikonfirmasi. Self-check selalu mewajibkan semua skenario.
- Langkah tanpa filter (list Desk filters=[], get_count filters=[]) dan db_check tabel penuh hanya sama bila kedua DB baru dipulihkan. Dengan DIFFTEST_RESTORE=karat, langkah itu berbeda karena oracle hidup berisi data lain. Ini memang perilaku yang benar, bukan kelonggaran.
- Alur CSRF dan halaman HTML (/login, /desk, boot) belum punya skenario (diizinkan, ditunda ke tahap boot). Tanpa kunjungan /desk, sesi belum punya token CSRF, sehingga POST savedocs lolos tanpa header token, sama seperti di oracle.
- Tabel Perintah di CLAUDE.md masih menulis `make difftest` = 'Jalankan scenarios/' dan belum mencantumkan difftest-self/e2e-karat. Saya tidak mengubah CLAUDE.md karena di luar wewenang tahap ini.
- Data yang ditulis ke oracle: beberapa KT Simple berjudul e2e-difftest-savedocs dan e2e-difftest-satu (setiap self-check menambah 4), e2e-difftest-capture dari penangkapan payload dengan Playwright, sesi dan Activity Log, user_settings KT Simple Administrator. Dua KT Simple 'Satu' yang sempat terbuat oleh contoh lama sudah dihapus lewat API.
- Terhadap Karat saat ini: 19 skenario M1 gagal, terutama karena login 501 (karat-auth belum memasang SessionLayer). Ping Guest belum mengirim cookie Guest, dan login gagal menjawab 501, bukan 401. desk-slice e2e gagal di /login.

## S2 auth

Catatan untuk tahap berikutnya:

- Tahap www/boot, halaman /desk: panggil `karat_auth::get_or_create_csrf_token(ctx).await?` lalu render `frappe.csrf_token = "<token>";`. Fungsi ini sudah melakukan update(force=True) dan `ctx.db.commit_and_chain()`, sehingga tulisan request sebelumnya (mis. last_known_versions) ikut ter-commit, sama seperti upstream. Guest: arahkan ke /login lebih dulu (ctx.is_guest()). Cek Website User lewat `karat_auth::session(ctx).and_then(|s| s.data.get("user_type"))`.
- Halaman website (/login): `karat_auth::csrf_token(ctx)` mengembalikan None untuk Guest, lalu tulis `"None"`. Untuk redirect /login bila sudah login, pakai `!ctx.is_guest()`.
- Setelah resume, isi ctx: user, user_type (Guest = 'Website User'), lang (hasil get_language), dan request_ip. `ctx.ext.get::<karat_auth::Session>()` berisi sid mentah, local_sid, user, data (sessiondata), dan update_in_cache. `ctx.ext.get::<karat_auth::LoginManager>()` menandakan login_manager sudah ada.
- Session.update di dalam request: `karat_auth::update_session(ctx, force)`. Helper lain: `karat_auth::session::{hash_sid, expiry_period, system_expiry_seconds}` dan `karat_auth::login::{init_cookies, clear_cookies}`.
- Uji yang butuh login: lihat crates/karat-auth/tests/auth_db.rs untuk contoh AppState::with_clock dengan FixedClock, registry yang berisi karat_auth::register, dan handler web uji. Jalankan login secara serial (mutex) karena MariaDB 1020 pada login paralel user yang sama.
- Difftest ke DB pribadi tanpa memulihkan oracle: jalankan `karat serve` dengan KARAT_BIND=127.0.0.1:181xx KARAT_SITES=var/sites-<nama>, lalu `DIFFTEST_ORACLE_DB=mysql://root:karat-oracle@127.0.0.1:3320/_3e181f3821d6dfc2 target/debug/karat-difftest --karat-url http://127.0.0.1:181xx --karat-sites var/sites-<nama> --only <teks>`.
- Header Authorization dua bagian sekarang 501 (S-AUTH-07). FR-AUTH-3 di M2 harus mengganti layer.rs:validate_auth.
- GET /api/method/ping sebagai Guest kini membaca tabUser (Guest) di setiap request, jadi tahap smoke CI butuh DB yang terjangkau. Hal ini sudah dipenuhi var/sites.

Isu terbuka:

- auth/csrf belum bisa lulus terhadap Karat sampai /desk dirender (tahap www/boot) dan memanggil karat_auth::get_or_create_csrf_token.
- desk/login langkah 3 butuh get_session_default_values (tahap misc). Jalur S-HTTP-02 menjawab 501 untuk Administrator.
- Header Authorization dua bagian dijawab D-4 (501), padahal auth.md §5.2 menyebut 'diabaikan'. Alasan: D-4 mengikat dan fail-closed lebih aman. Sudah dicatat di auth.md §8.2. Mohon dikonfirmasi bila yang diinginkan memang diabaikan.
- Login paralel untuk user yang sama 500 di Karat, sama seperti oracle (MariaDB 1020 lalu rollback seluruh transaksi). Bedanya: Karat mengirim exc_type 'Exception' dan tanpa field 'exception', sedangkan oracle mengirim 'OperationalError' dengan traceback, karena ctx.user belum diisi saat start(). Perbedaan ini hanya muncul pada balapan.
- Argon2 (DEV-7) perlu ADR sebelum M2: tetap diverifikasi sebagai deviasi, atau meniru kegagalan oracle (auth.md §6.25).
- Data yang ditulis: DB pribadi karat_s2 dan var/sites-s2 (dibuat lewat karat-env.sh). Uji DB menambah baris tabSessions, membuat lalu menghapus User sementara karat-auth-disabled@example.com, dan menggeser last_active Administrator di karat_s2 ke masa depan karena FixedClock maju 7 hari.
- Data di oracle: sesi dan Activity Log dari self-check, enam login serentak (lima di antaranya 500) untuk memverifikasi akar J1, serta satu login user_limited. Tidak ada dokumen yang dibuat, dan DB oracle tidak dipulihkan.
- Perbedaan di DB yang memang disengaja: kolom tabSessions.session_ip berbeda (oracle 10.0.2.1 lewat nginx, Karat memakai IP peer), dan Activity Log tidak ada (S-AUTH-01). db_check tidak boleh membandingkan tabSessions atau tabActivity Log.

## S3 www

Catatan untuk tahap berikutnya:

- Tahap boot: isi `karat_desk::www::desk::session_boot(ctx) -> FrappeResult<Json>` (crates/karat-desk/src/www/desk.rs) dengan frappe.sessions.get(), lalu hapus stub S-WWW-12. Fungsi `render(ctx, "desk")` sudah menangani Guest (301) dan Website User (PermissionError), lalu memanggil `render_with_boot(ctx, page_name, boot)`: token CSRF dibuat lewat karat_auth::get_or_create_csrf_token (commit), konteks desk.py disusun (hooks app_include_*, sounds, desk_theme dari boot.desk_theme), www/desk.html dirender, dan header Link/X-Page-Name diisi. Boot ditulis orjson_dumps apa adanya lewat BootJson (urutan key serde_json, int dan float terjaga, tanpa escape </script>). Upstream membungkus error boot sebagai SessionBootFailed; putuskan di tahap boot.
- Untuk isi boot: `karat_sdk::hooks::site_hooks(&ctx.site).await?` memberi hooks gabungan (`list`, `strs`, `dict`, `get`) untuk extend_bootinfo, calendars, treeviews, app_logo_url, sounds, dan lainnya. `WwwEnv::for_ctx(ctx).await?.manifest.as_map()` memberi boot.assets_json, dan `manifest.build_version()` juga tersedia. `www::settings::get_apps(ctx)` memberi apps_data.apps, hasilnya [] untuk frappe + karat_fixtures. `www::settings::{website_setting, system_setting}` membaca Single dengan tipe seperti doc upstream.
- Uji render tanpa DB: `www::env::build(AppFiles, assets_dir, &installed)`, `www::desk::{desk_context, render_desk}`, `www::template_context(&RenderVars, &Map)`. Contohnya di crates/karat-desk/tests/www_render.rs, termasuk fixture HTML oracle di tests/data/. Uji ini dilewati bila var/apps atau var/assets tidak ada.
- Handler web lain mendapat path proses lewat `karat_http::ServerPaths::of(ctx)` (apps, assets, sites). File statis lain yang harus dilayani gaya nginx (mis. /files atau /private/files di M4) bisa memakai `karat_http::static_files::{stat_file, serve}` dan `karat_http::nginx::error_page`.
- Difftest /desk dengan sesi belum ada, selain auth/csrf. Tahap boot sebaiknya menulis scenarios/www/desk_*.yaml beserta normalisasi boot. Token CSRF bisa di-capture dari raw HTML /desk dengan regex `frappe.csrf_token = "([0-9a-f]{56})"`.
- Project Playwright `www` sudah masuk `make e2e` dan scripts/e2e-karat.sh (urutan reach, www, desk). Untuk menguji harness tanpa menyentuh karat_dev: `E2E_KARAT_PORT=181xx E2E_KARAT_DB=karat_<nama> E2E_KARAT_SITES_DIR=var/sites-<nama> E2E_KARAT_FORCE=0 scripts/e2e-karat.sh`.
- Setelah var/assets atau var/apps berubah (karat-env.sh), Karat harus di-restart (S-WWW-13). karat serve gagal start bila template M1 tidak bisa dikompilasi.

Isu terbuka:

- /desk untuk user yang sudah login masih 501 (S-WWW-12, D-4 di session_boot), sehingga auth/csrf langkah 2-13 dan project Playwright desk gagal sampai tahap boot. Login lewat helper Playwright sendiri sudah sampai /desk.
- desk/login langkah 3 (get_session_default_values) dan read/lifecycle_type_errors (M2) masih gagal terhadap Karat, sama seperti laporan S2. Keduanya bukan cakupan tahap ini.
- Teks template www selalu bahasa Inggris (S-WWW-03). Atribut lang dan boot.lang sudah mengikuti bahasa yang dinegosiasikan karat-auth, sedangkan oracle menerjemahkan teksnya (mis. de -> Anmelden). Terjemahan ada di M7.
- Halaman error web (D-4 dan error lain) masih melewati app.py:handle_exception (stub S-HTTP-04): halaman HTML minimal "Server Error", bukan ErrorPage website. Bila Accept meminta JSON, jawabannya JSON, padahal upstream selalu HTML untuk halaman website.
- Path website yang tidak di-port, termasuk /assets/../x dan /favicon.ico, dijawab 501 (D-4); oracle menjawab 404. Browser tidak meminta /favicon.ico karena halaman sudah punya link rel=icon.
- Tidak ada ADR baru: tidak ada keputusan D1-D14 atau Q1-Q5 yang tersentuh.
- Data yang ditulis: DB pribadi karat_s3 dan var/sites-s3 dibuat lewat karat-env.sh, berisi baris uji DB karat-auth dan tabel karat_probe. Ke oracle hanya baca, ditambah sesi dan Activity Log Administrator dari self-check difftest, Playwright www, dan beberapa login curl. Satu sesi Administrator di oracle tertinggal karena logout POST ditolak CSRF setelah /desk. Tidak ada dokumen yang dibuat di oracle.

## S4 meta

Catatan untuk tahap berikutnya:

- Boot: panggil karat_meta::get_meta_bundle(ctx, "Page").await? lalu masukkan hasilnya ke boot.docs. Hasilnya meta Page (__js dari page.js) dan Has Role, identik byte demi byte dengan oracle, tanpa getdoctype ekstra. Error dikonversi ke FrappeError lewat ?.
- Meta untuk tahap dokumen/reportview: karat_meta::get_meta(ctx, dt) -> Arc<DocMeta> (cache per site). Pakai meta.valid_fields() untuk urutan key as_dict, meta.valid_columns(), get_field(fieldname) -> MetaRow (fieldtype(), options(), get_int, truthy), table_fields(include_computed), table_doctypes(), istable(), issingle(), is_submittable(). DocType tidak ada -> MetaError::NotFound -> 404 DoesNotExistError 'DocType X not found'.
- save_user_settings di reportview: karat_meta::user_settings::update_user_settings(ctx, doctype, &json). Bacanya lewat get_user_settings(ctx, doctype, for_update). Semuanya string berformat json.dumps Python.
- SQL dinamis: bangun dengan sea_query::Query (fitur thread-safe, aman melewati .await), lalu karat_db::qb::select(&mut ctx.db, &stmt).await atau qb::build(&stmt) -> (sql, Vec<Value>). Untuk ignore_ddl gunakan DbError::is_missing_table_or_column().
- Uji FormMeta di luar pipeline perlu Arc<karat_http::ServerPaths> di ctx.ext. Contohnya di crates/karat-meta/tests/meta_db.rs: Ctx::new + singles::get + set_user Administrator.
- Registry: argumen dengan default bukan None pakai Param::with_default(name, ty) (None ditolak, pesan tanpa '| None'). Untuk anotasi int | bool pakai ParamType::IntOrBool.
- Tahap dokumen sebaiknya mengganti karat_desk::listview::document_as_dict (S-DESK-01) dengan serializer as_dict umum, lalu menghapus stubnya.
- Uji DB: KARAT_TEST_SITES=$PWD/var/sites-s4 cargo test -p karat-meta --test meta_db. Fixture dibangkitkan ulang dengan crates/karat-meta/tests/data/gen_bundle_fixtures.py (bench console, baca saja).
- Cache meta in-process tidak ikut ter-invalidasi saat DB dipulihkan; Karat wajib di-restart (G7). karat_meta::clear_cache(site, Option<dt>) tersedia untuk penyimpan DocType/Custom Field di masa depan.

Isu terbuka:

- DISK KRITIS: sisa disk root tinggal sekitar 850 MB (99-100%). target/debug/incremental sekitar 4 GB. Perintah rm saya ditolak izin, jadi tidak ada yang dibersihkan. Tahap berikutnya kemungkinan gagal build bila disk tidak dikosongkan (mis. cargo clean atau hapus target/debug/incremental).
- Dalam mode DIFFTEST_RESTORE=karat (oracle tidak dipulihkan), langkah getdoctype KT Simple di read/getdoctype, desk/form_new, dan desk/list_view bisa berbeda di user_settings. Redis oracle sudah menyimpan setelan KT Simple::Administrator, sedangkan Karat yang baru di-restart memberi "{}". Langkah itu sama bila make difftest penuh (restore dan FLUSHALL) atau bila desk/list_view jalan lebih dulu. Ini bergantung pada state, bukan bug.
- Belum ada data oracle untuk Property Setter, Custom DocPerm, Client Script, Print Format, Kanban Board, maupun Workflow (semuanya 0 baris). Cabang itu hanya diuji dengan unit test dan uji transaksi rollback di karat_s4, tidak dibandingkan dengan oracle.
- __kanban_column_fields memakai urutan kemunculan pertama, sedangkan list(set()) Python tidak deterministik. __templates memakai urutan read_dir; untuk Audit Trail urutannya sama dengan oracle.
- Data yang ditulis: DB pribadi karat_s4 dan var/sites-s4 (lewat karat-env.sh). Uji kustomisasi selalu di-rollback, jadi tidak ada perubahan permanen.
- Data yang ditulis ke oracle: sesi dan Activity Log Administrator (curl dan harness), entri cache Redis _user_settings bernilai "{}" untuk sekitar 30 DocType yang dibuka lewat getdoctype (termasuk 'kt simple'), serta key e2e-difftest-us-<run_id> dari skenario user_settings. Job per jam oracle akan menyinkronkan entri itu ke __UserSettings. Tidak ada dokumen yang dibuat, dan DB oracle tidak dipulihkan.
- Tidak ada ADR baru: tidak ada keputusan D1–D14 atau pertanyaan Q1–Q5 yang tersentuh.
