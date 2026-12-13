# Riset M5: job queue, worker, scheduler (FR-JOB-1..3, Scheduled Job Type, Error Log, FR-CLI-5, acceptance 3)

Status dokumen: riset perencanaan M5 (13 Desember 2026), ditulis bertahap. Pemilik topik: riset `jobs`.

Penanda sumber di seluruh dokumen:

- **[ORACLE]** diverifikasi ke oracle hidup (Frappe v16.63.1 + `karat_fixtures` fixture v4, `oracle.localhost:8020`) lewat
  curl, MariaDB baca-saja, atau bench console di dalam transaksi yang di-rollback.
- **[SOURCE]** hanya dari membaca `reference/frappe` (tag `v16.63.1`, `042b5897`).
- **[KARAT]** diamati di Karat pribadi (`karat_m5r4`, binary `ede91dd`, port 18794).
- **[GERBANG]** perlu verifikasi di jendela gerbang: jalur yang dilarang diuji di oracle hidup (menyalakan scheduler,
  menjalankan job terjadwal, `execute_event`/`skip_next_execution` sebagai Administrator, `clear_error_logs` TRUNCATE,
  enqueue ke Redis oracle).

## 1. Sumber upstream yang dibaca

| Berkas | Fungsi (baris) | Isi |
| --- | --- | --- |
| `frappe/utils/background_jobs.py` | konstanta (36-47) | `RQ_JOB_FAILURE_TTL` 7 hari, `RQ_FAILED_JOBS_LIMIT` 1000, `RQ_RESULTS_TTL` 600 s, `MAX_QUEUED_JOBS` 500, `QUEUE_STARVATION_THRESHOLD` 16 |
| | `_DeferredEnqueueAfterCommit`, `defer_enqueue_after_commit` (53-95) | menahan job after-commit melewati commit tengah (tidak dipakai kode frappe v16 di luar test; **dikoreksi** K4: dipakai `setup_wizard.py:218`) |
| | `get_queues_timeout` (98-118) | `short` 300, `default` 300, `long` 1500, plus `workers` di `common_site_config` |
| | `enqueue` (121-255) | dedup `job_id`, `now`, `is_async`, timeout, `queue_args`, `at_front(_when_starved)`, `enqueue_after_commit` |
| | `enqueue_doc`, `run_doc_method` (258-282) | job method dokumen |
| | `execute_job` (285-384) | sisi worker: `init/connect`, `set_user`, `frappe.local.job`, hook `before_job`, retry deadlock/timeout maks 5, Error Log saat gagal, commit/rollback, hook `after_job` |
| | `start_worker`, `FrappeWorker`, `FrappeWorkerNoFork`, `start_worker_pool` (387-531) | worker RQ; `FrappeWorker` menyalakan thread scheduler |
| | `get_jobs`, `get_queue_list`, `get_workers`, `get_running_jobs_in_queue`, `get_queue_args`, `get_queue`, `validate_queue`, `get_redis_conn`, `generate_qname`, `is_queue_accessible` (545-714) | pembacaan antrean, nama antrean `<bench_id>:<queue>` |
| | `create_job_id`, `is_job_enqueued`, `get_job_status`, `get_job` (728-757) | id job `"<site>\|\|<job_id dengan ':' -> '\|'>"` |
| | `truncate_failed_registry`, `_check_queue_size`, `_site_count` (781-818) | batas failed registry, `QueueOverloaded` |
| `frappe/utils/scheduler.py` | `start_scheduler` (35-55), `_get_scheduler_lock_file` (58), `is_schduler_process_running` (62-76), `sleep_duration` (79-92) | loop scheduler, **FileLock** `config/scheduler_process`, tick 240 s rata jam UTC |
| | `enqueue_events_for_all_sites` (95-108), `enqueue_events_for_site` (111-130), `enqueue_events` (133-150) | iterasi site acak, `Scheduled Job Type` `stopped=0` diacak, `job_type.enqueue()` |
| | `is_scheduler_inactive` (153-167), `is_scheduler_disabled` (170-180), `toggle_scheduler`/`enable_scheduler`/`disable_scheduler` (183-192) | `maintenance_mode`, `pause_scheduler`, `disable_scheduler`, System Settings `enable_scheduler` |
| | `schedule_jobs_based_on_activity`, `is_dormant`, `_get_last_creation_timestamp` (195-240) | site dorman hanya di Frappe Cloud |
| | `activate_scheduler` (243-255), `get_scheduler_status` (258-262), `get_scheduler_tick` (265-267) | method whitelisted Desk |
| `frappe/commands/scheduler.py` | `trigger_scheduler_event` (11-34), `enable_scheduler`/`disable_scheduler` (37-72), `scheduler` (75-108), `set_maintenance_mode` (111-127), `doctor`, `show_pending_jobs`, `purge_jobs`, `start_scheduler` (175-183), `start_worker` (186-213), `start_worker_pool` | CLI bench |
| `frappe/core/doctype/scheduled_job_type/scheduled_job_type.py` | `validate` (55-69), `enqueue` (71-88), `is_event_due` (90-93), `is_job_in_queue`/`rq_job_id` (95-101), `next_execution`/`get_next_execution` (103-144), `execute` (146-164), `log_status`/`update_scheduler_log` (166-188), `get_queue_name` (190-191), `on_trash` (193-194), `execute_event` (197-202), `skip_next_execution` (205-211), `run_scheduled_job` (214-221), `sync_jobs`, `insert_events`, `insert_cron_jobs`, `insert_event_jobs`, `insert_single_event`, `clear_events` (224-315), `on_doctype_update` (318-321) | controller penuh |
| `scheduled_job_type.json`, `.js` | `actions` Execute/Skip Next Execution (Server Action), `in_create`, `track_changes`, `next_execution` `is_virtual`, `cron_format` `not_nullable` | |
| `frappe/core/doctype/scheduled_job_log/scheduled_job_log.py` + `.json` + `_list.js` | `clear_old_logs` (90 hari bawaan) | tanpa hook controller |
| `frappe/core/doctype/error_log/error_log.py` + `.json` + `.js` + `_list.js` | `validate`, `onload` (seen=1 + commit), `clear_old_logs` (30), `clear_error_logs` (TRUNCATE), `get_fingerprint_stats` (`@http_cache(max_age=300)`) | engine MyISAM |
| `frappe/utils/error.py` | `log_error` (37-98), `get_error_fingerprint` (101-125), `get_error_metadata` (128-160), `log_error_snapshot` (163-174) | metadata `background_job` vs `http_request` |
| `frappe/core/doctype/rq_job/rq_job.py` + `_list.js` + `.js` | `RQJob.load_from_db`, `get_list`, `get_matching_job_ids`, `delete`, `stop_job`, `cancel`, `get_count`, `serialize_job`, `for_current_site`, `fetch_job_ids`, `remove_failed_jobs`, `stop_job`, `get_custom_queues` | DocType virtual |
| `frappe/core/doctype/rq_worker/rq_worker.py` + `_list.js` | `RQWorker.load_from_db`, `get_list`, `get_count`, `serialize_worker`, `compute_utilization` | DocType virtual |
| `frappe/realtime/__init__.py` | `publish_progress` (19-27), `publish_realtime` (30-90), `emit_via_redis` (106-120) | realtime dari job lewat koneksi `redis_queue` |
| `frappe/hooks.py` | `scheduler_events` (279-360), `before_job`/`after_job` (550-567), `default_log_clearing_doctypes` (599-614) | |
| `frappe/__init__.py` | `only_for` (561-583) | `PermissionError` tanpa pesan bila `message=False` |
| `frappe/database/database.py` | `set_single_value` (861-894) | dipakai `toggle_scheduler` |
| `frappe/core/doctype/system_settings/system_settings.py` | `get_system_settings` (280-290) | |
| `frappe/utils/caching.py` | `http_cache` (212-252) | header `Cache-Control` |
| `frappe/utils/response.py` | `json_handler` (222-261) | callable -> `repr()` (`<function x at 0x...>`) |
| `frappe/model/delete_doc.py` | `delete_doc` (214-225, enqueue `delete_dynamic_links`), `add_to_deleted_document` (252-261) | |
| `frappe/desk/reportview.py` | `delete_items` (805-815), `delete_bulk` (818-) | enqueue langsung (bukan after-commit) |
| `frappe/desk/doctype/bulk_update/bulk_update.py` | `submit_cancel_or_update_docs` (60-77), `_bulk_action` (80-) | enqueue fungsi (`_bulk_action`) langsung, `queue="short"`, `timeout=1000` |
| `frappe/utils/dashboard.py` | `cache_source` (68-76), `update_last_synced_on` (79-81) | `deduplicate=True` |
| `frappe/core/doctype/user/user.py` | `on_update` (339-355, `create_contact` after-commit), `after_rename`, `add_roles`/`remove_roles` > 20 user (1804-1846) | enqueue di jalur acceptance 2 |
| `frappe/desk/doctype/notification_log/notification_log.py` | `enqueue_create_notification` (133-163), `make_notification_logs` (166-) | enqueue di jalur acceptance 4 (assignment, mention) |
| `frappe/custom/doctype/customize_form/customize_form.py` | `save_customization` (270-276) | enqueue `rebuild_for_doctype` after-commit (acceptance 1 bila `in_global_search` berubah) |
| `frappe/model/document.py` | `queue_action` (2190-2221) | Submission Queue (S-DOC-18) |
| `frappe/deferred_insert.py`, `frappe/model/utils/user_settings.py:sync_user_settings` (58-74), `frappe/sessions.py:clear_expired_sessions` (151-154), `frappe/core/doctype/log_settings/log_settings.py:run_log_clean_up` | job terjadwal yang menutup stub M5 |
| `frappe/public/js/frappe/form/form.js` | Server Action (566-580) | `frappe.xcall(action, {doc})`, hasil ber-`doctype` disinkronkan |
| `frappe/tests/test_background_jobs.py`, `frappe/tests/test_scheduler.py`, `core/doctype/rq_job/test_rq_job.py`, `core/doctype/scheduled_job_type/test_scheduled_job_type.py` | uji upstream | acuan uji unit Karat |
| `oracle/compose.yaml`, `oracle/up.sh` (repo Karat) | service `queue` (`bench worker --queue long,default,short`), `scheduler` (`bench schedule`), `scheduler disable` saat up | topologi oracle |

## 2. Perilaku presisi

### 2.1 `frappe.enqueue` (FR-JOB-1) [SOURCE]

Urutan `enqueue(method, queue="default", timeout=None, event=None, is_async=True, job_name=None, now=False,
enqueue_after_commit=False, *, on_success=None, on_failure=None, at_front=False, job_id=None, deduplicate=False,
at_front_when_starved=False, **kwargs)`:

1. `is_async = kwargs.pop("async", is_async)` (nama lama).
2. `deduplicate`: tanpa `job_id` -> `frappe.throw("`job_id` paramater is required for deduplication.")`
   (`ValidationError`, ejaan "paramater" asli). Dengan `job_id`: `get_job(job_id)`; bila status `queued`/`started`
   -> log error "Not queueing job ... because it is in queue already" lalu **`return None`** (tanpa error ke pemanggil).
   Bila job ada dengan status lain (finished/failed/...) -> `job.delete()` lalu lanjut.
3. `job_id = create_job_id(job_id)`: tanpa `job_id` -> `uuid4()`; `:` diganti `|`; hasil `"<site>||<job_id>"`
   **[ORACLE]** (`create_job_id("chart-last-synced:oracle.localhost:abc")` =
   `oracle.localhost||chart-last-synced|oracle.localhost|abc`). Catatan: pemeriksaan dedup di langkah 2 memanggil
   `get_job(job_id)` yang juga memanggil `create_job_id`, jadi id mentah dan id terbungkus konsisten.
4. `job_name` -> peringatan deprecation saja.
5. `call_directly = now or (not is_async and not frappe.in_test)`: dijalankan langsung `frappe.call(method,
   **kwargs)` di proses dan transaksi pemanggil; nilai kembaliannya dikembalikan. `enqueue_after_commit` diabaikan.
6. `get_queue(queue, is_async)`: `validate_queue` -> `frappe.throw("Queue should be one of short, default, long")`
   (`ValidationError`) bila nama antrean tidak dikenal. Redis tidak terjangkau -> `ConnectionError` naik (kecuali
   `in_migrate`: dijalankan sinkron). **Tidak fail-open**, beda dengan cache.
7. `_check_queue_size(q)`: `max_jobs = cint(conf.max_queued_jobs) or 500`, ditambah `50 x jumlah site`; bila
   `q.count >= max_jobs` -> `frappe.throw("Too many queued background jobs ({0}). Please retry after some time.",
   title="Queue Overloaded", exc=QueueOverloaded)` (HTTP 503 lewat `QueueOverloaded`, `primary_action` ke System
   Health Report bila user punya izin). Diperiksa **saat enqueue dipanggil**, juga untuk `enqueue_after_commit`.
8. `timeout = timeout or get_queues_timeout()[queue] or 300`.
9. `method_name` = string, atau `"<module>.<qualname>"` untuk callable (hanya untuk `job_name`).
10. `queue_args = {site, user: frappe.session.user, method (string atau objek fungsi), event, job_name, is_async,
    kwargs}` -> payload RQ dipickle (D11: tidak terbaca Rust).
11. `on_failure` bawaan `truncate_failed_registry`; `at_front_when_starved` dan `q.count > 16` -> `at_front=True`.
12. `enqueue_call` = `q.enqueue_call("frappe.utils.background_jobs.execute_job", timeout, kwargs=queue_args,
    at_front, failure_ttl = conf.rq_job_failure_ttl or 7 hari, result_ttl = conf.rq_results_ttl or 600, job_id)`.
    Job dengan id yang sudah ada (tanpa `deduplicate`) **ditimpa** (RQ `Job.create` + `save`).
13. `enqueue_after_commit`: callback ditambahkan ke `frappe.local.deferred_enqueue_after_commit` (bila di dalam
    `defer_enqueue_after_commit`) atau `frappe.db.after_commit`, lalu **`return None`**; rollback membuang job.
    Selain itu `return enqueue_call()` (objek `Job`). Tanpa after-commit, job sudah di Redis **sebelum** transaksi
    request commit: bila request kemudian rollback, job tetap jalan (contoh `delete_items` > 10, `_bulk_action`).

Antrean RQ: `"<bench_id>:<queue>"` **[ORACLE]** (`home-frappe-frappe-bench:default`; `get_bench_id()` =
`conf.bench_id` atau path bench). `get_queues_timeout()` **[ORACLE]** `{'short': 300, 'default': 300, 'long': 1500}`;
`conf.workers` kosong (`get_custom_queues` -> `[]`).

### 2.2 Worker dan `execute_job` (FR-JOB-2) [SOURCE]

- Oracle menjalankan `bench worker --queue long,default,short` (`oracle/compose.yaml`) = `start_worker` -> `rq.Worker`
  biasa (bukan `FrappeWorker`, jadi tidak ada thread scheduler di worker). Urutan antrean = prioritas (RQ `BLPOP`
  multi-kunci, strategi `default`). `set_niceness` +10. `worker.work(with_scheduler=False)`. RQ mem-fork "work horse"
  per job (kecuali `FrappeWorkerNoFork`).
- Job RQ mati karena timeout: RQ mengirim `JobTimeoutException` (turunan `Exception`) ke dalam kode job, jadi
  `execute_job` menangkapnya di cabang `except Exception` (Error Log + raise) -> status `failed`.
- Work horse/worker mati (SIGKILL, restart container): job tetap di `StartedJobRegistry` (zset, skor = kedaluwarsa
  heartbeat = `timeout + 60`); pembersihan registry memindahkannya ke `FailedJobRegistry` dengan
  "Moved to FailedJobRegistry, due to AbandonedJobError" **[ORACLE]** (job `delete_dynamic_links` 11 Des di daftar RQ
  Job, bagian 3.4). **Upstream tidak mengulang job yang ditinggalkan** (Frappe tidak memakai `rq.Retry`): perilaku
  efektifnya *at-most-once* untuk kematian worker, sedangkan SPEC FR-JOB-2 meminta *at-least-once dengan visibility
  timeout*. Lihat bagian 6 (usul DEV baru).
- `execute_job(site, method, event, job_name, kwargs, user=None, is_async=True, retry=0)`:
  1. `is_async`: `frappe.init(site, force=True, is_job=True)`, `frappe.connect()`, `frappe.set_user(user)`.
     `frappe.local.request` tidak ada, `frappe.form_dict` kosong, `frappe.flags` baru per job.
  2. `method` string -> `frappe.get_attr(method)` (gagal import -> `except Exception` -> Error Log).
  3. `frappe.local.job = {site, method: method_name, job_name, kwargs, user, after_job: CallbackManager()}`.
  4. hook `before_job` (`frappe.recorder.record`, `frappe.monitor.start`) dengan `transaction_type="job"`.
  5. `retval = method(**kwargs)`.
  6. `except (InternalError, QueryDeadlockError, QueryTimeoutError, RetryBackgroundJobError)`: `rollback(chain=True)`;
     bila `retry < 5` dan (deadlock/timeout/`RetryBackgroundJobError` eksplisit atau `is_deadlocked`/`is_timedout`
     1213/1205): `after_job.reset()`, `time.sleep(retry + 1)` (1, 2, 3, 4, 5 detik), rekursi `retry + 1` dengan user
     sama. Selain itu (InternalError lain, atau retry ke-6): `frappe.log_error(title=method_name)` lalu `raise`.
     Catatan: cabang ini **tidak** memanggil `frappe.db.commit()` setelah `log_error`; Error Log tetap tersimpan
     karena tabelnya MyISAM (non-transaksional).
  7. `except Exception`: `rollback(chain=True)`, `frappe.log_error(title=method_name)`, `add_data_to_monitor`,
     `commit(chain=True)`, cetak traceback, `raise` (RQ menandai `failed`, `exc_info` = traceback).
  8. sukses: `commit(chain=True)`, `return retval` (hasil disimpan RQ `result_ttl` 600 s).
  9. `finally` (bila tidak sedang retry): hook `after_job` (`frappe.recorder.dump`, `frappe.monitor.stop`,
     `frappe.utils.file_lock.release_document_locks`), `frappe.local.job.after_job.run()`, `frappe.destroy()`.
- Bahasa di job: `frappe._()` memakai bahasa `User.language` milik `frappe.local.job.user`
  (`test_job_translation_resolves_user_language`). Karat: terjemahan M7, jadi tetap `en` (S-MISC-05).

### 2.3 Error Log (FR-JOB-2 "kegagalan dicatat ke Error Log", controller Error Log) [SOURCE] + [ORACLE]

- `log_error(title=method_name)` dari `execute_job` (bagian 2.2): `traceback = frappe.get_traceback(with_context=True)`,
  `method = title`, `reference_* = None`, `trace_id = get_trace_id()` (None tanpa monitor), `metadata =
  get_error_metadata()`, `fingerprint = get_error_fingerprint()` (sha1 frame Python). Insert `ignore_permissions`,
  atau `deferred_insert` bila `flags.read_only`/`in_read_only_transaction`.
- `get_error_metadata()` di job (**[ORACLE simulasi]**, bagian 3.7): `{"type": "background_job", "job_id": job.id, "job_name": cstr(job.kwargs["method"]),
  "queue": job.origin (= "<bench_id>:<queue>"), "kwargs": sanitized_dict(job.kwargs) (seluruh queue_args: site,
  user, method, event, job_name, is_async, kwargs), "user": ...}`; untuk `run_scheduled_job` ditambah
  `"scheduled": true, "job_type": kwargs.kwargs.job_type`. `frappe.as_json` (indent 1, key terurut). Untuk job yang
  di-enqueue sebagai **fungsi** (`_bulk_action`, `seed_desktop_icons`), `job_name` dan `kwargs.method` berisi
  `repr` fungsi `"<function _bulk_action at 0x77a376fa6770>"` (alamat memori) **[ORACLE]** (kolom `arguments` RQ
  Job, bagian 3.4; `json_handler` callable -> `repr`).
- Job terjadwal **tidak** menulis Error Log saat method-nya gagal: `ScheduledJobType.execute` menangkap semua
  exception dan hanya menulis Scheduled Job Log `Failed` (dengan `details` traceback) bila `create_log`; `execute_job`
  melihat job sukses. Error Log dari job terjadwal hanya muncul bila `run_scheduled_job`/`execute` sendiri melempar
  sebelum `try` (mis. `InReadOnlyMode` saat `maintenance_mode`: ditangkap `run_scheduled_job` dan hanya dicetak;
  **dikoreksi** K1: `InReadOnlyMode` dilempar di luar `try`, jadi Error Log ditulis dan job `failed`).
- `ErrorLog.validate`: `method`/`error` di-`str()`, `method` > 140 karakter dipindah ke awal `error` (sudah di Karat,
  `error_log.rs`).
- `ErrorLog.onload`: bila `not seen and not frappe.flags.read_only` -> `db_set("seen", 1, update_modified=0)` lalu
  **`frappe.db.commit()` di dalam GET `getdoc`** **[ORACLE]** (bagian 3.3: `seen` 0 -> 1, `modified` tetap, respons
  `docs[0].seen = 1`).
- `clear_error_logs()` (whitelisted): `only_for("System Manager")` lalu `frappe.db.truncate("Error Log")` (TRUNCATE =
  DDL, commit implisit; **tidak diuji di oracle hidup**, [GERBANG]).
- `get_fingerprint_stats(fingerprint)`: `has_permission("Error Log", throw=True)`; `{count, first_seen, last_seen,
  timeline: [{day, count}]}` 30 hari; `@http_cache(max_age=300)` -> header `Cache-Control: private,max-age=300` hanya
  untuk GET **[ORACLE]**.
- `clear_old_logs(days=30)`: hapus `creation < NOW() - INTERVAL days DAY` (dipanggil Log Settings, job harian).
- Desk: `error_log_list.js` menambah menu "Clear Error Logs" dan indikator `seen`; form `disable_save`, tombol
  "Show Similar Errors" (filter `fingerprint`) dan panel statistik (memanggil `get_fingerprint_stats` GET ber-cache).

### 2.4 Scheduler (FR-JOB-3) [SOURCE]

- Proses `bench schedule` (`commands/scheduler.py:start_scheduler`): `sleep(0.5)` lalu `utils/scheduler.py:
  start_scheduler()`:
  1. `tick = cint(conf.scheduler_tick_interval) or 240`; `set_niceness()`.
  2. **Kunci proses = `FileLock(<bench>/config/scheduler_process).acquire(blocking=False)`**; bila sudah dipegang
     proses lain -> log debug "Scheduler already running" lalu **`return`** (proses kedua langsung selesai/keluar).
     Kunci berkas hanya melindungi satu mesin/bench; tidak ada kunci Redis di upstream v16.
  3. `while True: sleep(sleep_duration(tick)); enqueue_events_for_all_sites()`. `sleep_duration`: tick bawaan 240 s
     disejajarkan ke kelipatan 4 menit jam UTC (12:00, 12:04, ...); tick lain apa adanya.
- `FrappeWorker` (worker pool) juga menyalakan `start_scheduler` di thread daemon saat `work()` dan setiap
  `run_maintenance_tasks` (fail-over bila proses scheduler mati); kunci berkas yang sama memastikan hanya satu.
- `enqueue_events_for_all_sites`: `get_sites()` (direktori ber-`site_config.json`, terurut) lalu **diacak**; per site
  `enqueue_events_for_site`: `init`, `connect`, `is_scheduler_inactive()` -> lewati; `enqueue_events()`; exception
  apa pun hanya dicatat log `scheduler` (site berikutnya tetap jalan).
- `is_scheduler_inactive()`: `conf.maintenance_mode` -> inactive; `conf.pause_scheduler` -> inactive;
  `is_scheduler_disabled()`: `conf.disable_scheduler` atau `not System Settings.enable_scheduler` **[ORACLE]**
  (`enable_scheduler` = 0 di oracle, `oracle/up.sh` mematikannya; `get_scheduler_status` -> `inactive`).
- `enqueue_events()`: `schedule_jobs_based_on_activity()` (redis_cache 1 jam; `is_dormant` hanya bila
  `frappe.local.site` berakhiran domain Frappe Cloud dan bukan `developer_mode`, jadi selalu `True` di Karat) ->
  `frappe.get_all("Scheduled Job Type", filters={"stopped": 0}, fields="*")`, **diacak**, `frappe.get_doc(...)` per
  baris, `job_type.enqueue()`; `CroniterBadCronError` dicatat lalu lanjut. `CroniterBadDateError` (mis. `0 0 31 2 *`,
  lolos validasi, gagal `get_next`) **bukan** turunan `CroniterBadCronError` **[ORACLE]** (MRO bagian 3.6), jadi
  naik dan menghentikan sisa job site itu pada tick tersebut (urutan acak). Bug upstream, bagian 6.
- `ScheduledJobType.validate()` **[ORACLE]** (bagian 3.7): frekuensi selain All/Cron -> `create_log = 1`; Cron tanpa
  `cron_format` -> `ValidationError` "Cron format is required for job types with Cron frequency." (judul `Message`);
  `croniter(expr)` gagal `CroniterBadCronError` -> `ValidationError` "<expr> is not a valid Cron expression." judul
  "Bad Cron Expression" (tag `<code>` source hilang di pesan). `0 0 31 2 *` dan cron ber-detik lolos.
- `ScheduledJobType.enqueue(force=False)`: `is_event_due() or force` -> `not is_job_in_queue()` (RQ job
  `"<site>||scheduled_job||<name>"` berstatus queued/started) -> `enqueue("...scheduled_job_type.run_scheduled_job",
  queue=get_queue_name(), job_type=method, job_id=rq_job_id, scheduled_job_type=name)` tanpa `deduplicate` -> `True`;
  bila sudah antre: log error "Skipped queueing ..." -> `False`.
- `get_queue_name()`: `long` bila frekuensi memuat `Long` atau `Maintenance`, selain itu `default` **[ORACLE]**
  (`Hourly Maintenance` -> `long`).
- `is_event_due(now)`: `get_next_execution() <= now_datetime()` (waktu naive zona System Settings, `Asia/Jakarta` di
  oracle).
- `get_next_execution()`:
  - `maintenance_offset = int(sha1(site).hexdigest(), 16) % 60` (menit). **[ORACLE]** `oracle.localhost` = 38;
    dihitung lokal `karat.localhost` = 34. Nilai `next_execution` job Maintenance karena itu **berbeda antar-sisi
    difftest** (nama site beda).
  - `CRON_MAP`: Yearly/Annual `0 0 1 1 *`, Monthly(/Long) `0 0 1 * *`, Weekly(/Long) `0 0 * * 0`, Daily(/Long/
    Maintenance) `0 0 * * *`, Hourly(/Long/Maintenance) `0 * * * *`, All `*/{(conf.scheduler_interval or 240)//60}
    * * * *` (= `*/4 * * * *`).
  - **Efek samping**: bila `cron_format` kosong, `self.cron_format = CRON_MAP[frequency]` (mutasi atribut dokumen).
  - `last_execution = get_datetime(self.last_execution or self.creation)`; Hourly Maintenance: dikurangi offset;
    `croniter(cron_format).get_next(datetime, start_time=last_execution)`; Hourly/Daily Maintenance: ditambah offset.
  - `parse_cron = lru_cache(croniter)`.
- `execute()` (di worker, lewat `run_scheduled_job`): `run_scheduled_job` melempar `InReadOnlyMode("Scheduled jobs can't
  run in maintenance mode.")` bila `conf.maintenance_mode` (ditangkap `run_scheduled_job` sendiri, hanya dicetak; jadi
  job "sukses" tanpa efek; **dikoreksi** K1). `execute`: `frappe.job.frequency/cron_format` diisi;
  `log_status("Start")`; `server_script` -> `Server Script.execute_scheduled_method()` (D9: tidak didukung Karat);
  selain itu `frappe.get_attr(method)()`; `commit`; `log_status("Complete")`; `except Exception`: `rollback`,
  `log_status("Failed")`.
- `update_scheduler_log(status)`:
  - `create_log` 0 (All, Cron): `db_set("last_execution", now, update_modified=False)` + `commit` **di setiap status**
    (Start dan Complete/Failed), tanpa Scheduled Job Log.
  - `create_log` 1 (frekuensi lain dipaksa `validate`): Start -> insert Scheduled Job Log (`status` `reqd` tanpa
    `default`, jadi diisi opsi Select pertama `Scheduled` oleh default statis saat insert, **[ORACLE]**
    `frappe.new_doc("Scheduled Job Log").status` = `'Scheduled'`), lalu
    `db_set("status", "Start")` dan `db_set("last_execution", now)`;
    Complete/Failed -> `db_set("status", ...)`; Failed -> `details = get_traceback(with_context=True)`;
    `frappe.debug_log` -> `debug_log`; `commit` tiap status.
  - Catatan: opsi Select `status` Scheduled Job Log hanya `Scheduled`/`Complete`/`Failed`; `db_set("status",
    "Start")` menulis nilai di luar opsi (db_set tidak memvalidasi Select). Jadi baris yang sedang berjalan berstatus
    `Start`. [SOURCE], [GERBANG].
- `last_execution` ditulis saat job **mulai** di worker, bukan saat di-enqueue. Selama job antre/berjalan,
  dedup bergantung pada status RQ job `scheduled_job||<name>`. Celah upstream: tick membaca `last_execution` lama
  (`get_all` di awal tick), lalu job selesai cepat sebelum `is_job_in_queue()` diperiksa -> job dianggap tidak antre
  -> enqueue kedua untuk slot yang sama (bagian 6).
- `execute_event(doc)` (Server Action "Execute"): `only_for("System Manager")`, `json.loads(doc)`, `get_doc(...)
  .enqueue(force=True)` (tetap ditolak diam-diam bila job sudah antre), **mengembalikan `doc` input apa adanya**
  (Desk `frappe.model.sync` lalu alert "Execute Complete").
- `skip_next_execution(doc)`: `only_for("System Manager")`, `doc.last_execution = doc.next_execution`, `return
  doc.save()` **[ORACLE dalam transaksi rollback]** (bagian 3.5): `cron_format` kosong ikut **tersimpan** sebagai
  nilai `CRON_MAP` (`''` -> `0 * * * *` untuk Hourly) karena properti `next_execution` memutasi atribut sebelum
  `save`; `modified` diperbarui; Version dibuat (`track_changes`).
- `on_trash`: hapus Scheduled Job Log milik job. `on_doctype_update`: unique `(frequency, cron_format, method)`
  `unique_scheduled_job` **[ORACLE]** (DDL tabel, bagian 3.6).
- `sync_jobs` (dipanggil `bench migrate`): `insert_events` (Cron per `cron_format`, event lain `event_type.replace("_",
  " ").title()`, method yang tidak bisa di-import dilewati), update `frequency`/`cron_format` bila beda, `clear_events`
  menghapus job yang tidak ada lagi di hooks (kecuali ber-`server_script`/`scheduler_event`). Karat: M6
  (`karat migrate` FR-CLI-3); di M5 baris SJT berasal dari site buatan oracle.
- croniter 6.0.0 **[ORACLE]** (bagian 3.6): 5 kolom; kolom ke-6 = **detik** (di belakang, bukan di depan seperti
  Quartz), kolom ke-7 = tahun; `0/5` (awal/langkah), `*/n`, rentang, daftar, nama bulan/hari, `7` = Minggu,
  `L` di hari-bulan, `#` di hari-minggu, alias `@hourly @daily @midnight @weekly @monthly @yearly @annually`, `?`
  diterima; `R` = acak (nondeterministik), `H` butuh `hash_id` (ditolak), `W` dan `5L` ditolak; hari-bulan dan
  hari-minggu yang keduanya dibatasi digabung **OR** (`0 0 1,15 * mon` dari Senin 7 Des 07:52 -> 14 Des).

### 2.5 Endpoint Desk area ini (Administrator dan user terbatas) [ORACLE kecuali ditandai]

| Request Desk | Administrator | User terbatas (`user_limited`) | Guest |
| --- | --- | --- | --- |
| `GET /api/method/frappe.utils.scheduler.get_scheduler_status` (list RQ Job onload) | 200 `{"message":{"status":"inactive"}}` | 200 sama (tanpa cek izin) | 403 `PermissionError` "Function ... is not whitelisted" |
| `POST frappe.utils.scheduler.activate_scheduler` | **tidak diuji** (menyalakan scheduler oracle) [SOURCE]: `maintenance_mode` -> `ValidationError` "Scheduler can not be re-enabled when maintenance mode is active."; `enable_scheduler` (set_single_value + commit request) dan `update_site_config("pause_scheduler", 0)` | 403 `PermissionError` tanpa `_server_messages` (`only_for("Administrator")`) | 403 |
| `GET frappe.core.doctype.rq_job.rq_job.get_custom_queues` | 200 `[]` | 403 "does not have doctype access via role permission for document RQ Job" | 403 |
| `GET frappe.desk.reportview.get` RQ Job | 200, `keys` = **semua** kolom `serialize_job` (field yang diminta diabaikan), isi dari Redis oracle (3 job failed, bagian 3.4) | 403 | 403 |
| `GET frappe.desk.reportview.get_count` RQ Job | 200 `3` | 403 | 403 |
| `GET frappe.desk.form.load.getdoc` RQ Job ada | 200 doc + docinfo; `creation`/`started_at` ber-offset `+07:00` | 403 | 403 |
| `getdoc` RQ Job tidak ada | 200 `{"message": []}` (`DoesNotExistError` tanpa pesan ditangkap `getdoc`) | 403 | 403 |
| `reportview.get` / `get_count` RQ Worker | 200 satu worker (`pid` 1, `queue_type` `long,default,short`, `status` `idle`, jumlah job) / `1` | **200 data sama** (juga Website User `user_website`): jalur virtual `reportview.get`/`get_list`/`get_count` memanggil `controller.get_list/get_count` **tanpa cek izin**; RQ Job hanya tertolong `get_custom_queues` (`has_permission("RQ Job", throw=True)`) di `get_matching_job_ids`. Bug keamanan (kebocoran info), bagian 6 | 403 |
| `reportview.get` RQ Job filter tanpa hasil / `get_count` status `deferred` | 200 `{"message": []}` / `0` (dapat dibandingkan difftest) | 403 "does not have doctype access ... RQ Job" (lewat `get_custom_queues`) | 403 |
| `getdoc` Scheduled Job Type `rcq39omfe0` (All) | 200; `cron_format` `""`, `next_execution` `"2026-12-07 07:52:00"` (dari `creation`), field null dibuang | 403 | 403 |
| `frappe.client.get` SJT (Daily Maintenance, Hourly Maintenance, Monthly, Cron) | `next_execution` `2026-12-08 00:38:00`, `2026-12-07 08:38:00`, `2027-01-01 00:00:00`, `2026-12-07 07:50:00`; `cron_format` tetap `""` untuk non-Cron | 403 "does not have doctype access via role permission ... Scheduled Job Type" | 403 |
| `reportview.get` SJT dengan `next_execution` di `fields` | 200; kolom virtual **dibuang diam-diam** dari `keys` | 403 "Insufficient Permission for Scheduled Job Type" | 403 |
| `GET frappe.desk.notifications.get_open_count?doctype=Scheduled Job Type&name=rcqmv46jgm` (dasbor form, `links` SJL) | 200 `{"count": {"external_links_found": [{"doctype": "Scheduled Job Log", "fieldname": "scheduled_job_type", "count": 0, "open_count": 0}], "internal_links_found": []}}` | 403 (`get_lazy_doc(check_permission=True)`) [SOURCE] | 403 |
| `POST ...scheduled_job_type.execute_event` / `skip_next_execution` | tidak diuji (enqueue ke Redis oracle / simpan SJT) [GERBANG] | 403 `PermissionError` tanpa pesan (`only_for`) [SOURCE] | 403 |
| `POST frappe.client.insert` Error Log | 200 doc (`in_create` tidak menghalangi API) | 403 [SOURCE] | 403 |
| `getdoc` Error Log `seen=0` | 200 `docs[0].seen = 1`, DB `seen` 1 di-commit, `modified` tetap | 403 | 403 |
| `GET ...error_log.get_fingerprint_stats` | 200 + `Cache-Control: private,max-age=300` | 403 "does not have doctype access via role permission for document Error Log" | 403 |
| `POST ...error_log.clear_error_logs` | tidak diuji (TRUNCATE) [GERBANG] | 403 tanpa pesan [SOURCE] | 403 |

### 2.6 Realtime dari job [SOURCE]

- `publish_progress(percent, title, doctype, docname, description, task_id)` -> `publish_realtime("progress", ...,
  user = None bila doctype dan docname, selain itu frappe.session.user)`.
- `publish_realtime` di job sama dengan di request: tanpa `after_commit` langsung `emit_via_redis` (kanal `events`,
  koneksi `redis_queue`, `namespace = site`); `task_id` -> room `task_progress:<task_id>`, `after_commit` dipaksa
  `False`. Event dari worker sampai ke socket.io lewat Redis pub/sub (FR-RT-4). `frappe.local.task_id` selalu `None`
  di v16 (tidak ada pengisi).
- Karat: penerbit realtime `karat-realtime` menerbitkan ke `<db>|events` di Redis Karat (M4-D10); worker Karat cukup
  memasang `RealtimeSink` yang sama (didaftarkan `karat_realtime::register`), lalu bridge `karat serve` meneruskan ke
  klien. Tidak perlu protokol baru.

### 2.7 Daftar `scheduler_events` frappe v16 dan klasifikasi untuk Karat

**[ORACLE]** `tabScheduled Job Type` oracle: 42 baris, `stopped` 0 semua, `create_log` 1 untuk 25 baris (semua selain
All/Cron), `last_execution` NULL semua, `creation` 2026-12-07 07:49:46.56-.66, `server_script`/`scheduler_event`
NULL, `tabScheduled Job Log` 0 baris. Snapshot fixture sama (site dibuat oracle; scheduler tidak pernah jalan).
`karat_fixtures` (v1..v4) **tidak** punya `scheduler_events`.

| Frekuensi | Method | Kelas usulan Karat M5 | Alasan / milestone |
| --- | --- | --- | --- |
| Cron `0/15` | `frappe.deferred_insert.save_to_db` | **Ported** | S-MISC-04 (`insert_queue_for_*` Route History, Access Log, API Request Log ke DB) |
| Hourly Maintenance | `frappe.model.utils.user_settings.sync_user_settings` | **Ported** | S-META-02 (`_user_settings` -> `__UserSettings`) |
| Daily Maintenance | `frappe.sessions.clear_expired_sessions` | **Ported** | S-AUTH-10 (Activity Log "Session Expired") |
| Daily Maintenance | `frappe.desk.notifications.clear_notifications` | Ported (murah) | hapus kunci Redis `notification_count:*` |
| Cron `0/15` | `frappe.utils.global_search.sync_global_search` | NoOp terjaga | antrean `global_search_queue` tidak pernah diisi Karat (S-DOC-08); pagar: antrean tidak kosong -> D-4 log |
| All | `frappe.monitor.flush` | NoOp terjaga | `conf.monitor` falsy -> no-op upstream; truthy -> D-4 log |
| Cron `0/15` | `frappe.utils.telemetry.pulse.client.send_queued_events` | NoOp terjaga | telemetri ke Frappe (PostHog/pulse) tidak di-port; pagar: telemetri aktif -> D-4 log |
| Cron `0/15` | `frappe.model.utils.link_count.update_link_count` | NoOp terjaga | cache `_link_count` tidak diisi Karat; pagar: kunci ada -> D-4 log |
| Weekly Long | `frappe.utils.change_log.check_for_update` | Unported (M6) | S-BOOT-18: memanggil GitHub API versi app; untuk binary Karat tidak bermakna; usul M6 bersama FR-CLI-12 |
| Hourly Maintenance | `frappe.desk.page.backups.backups.delete_downloadable_backups` | Unported (topik backup) | FR-CLI-9; diputuskan riset backup |
| Daily Maintenance | `frappe.core.doctype.log_settings.log_settings.run_log_clean_up` | Unported (M6) | butuh controller Log Settings dan `clear_old_logs` 14 DocType (Email Queue, Prepared Report, ...) |
| All | `frappe.email.queue.flush`, `frappe.email.queue.retry_sending_emails` | Unported (M6 FR-JOB-4) | Email Queue |
| Cron `0/10`, `0/15` | `email_account.pull`, `email_account.notify_unreplied` | Unported (M6) | Email Account `SPEC.md:412` |
| Daily, Monthly, Hourly Maint., Weekly Long | `auto_email_report.send_daily/send_monthly`, `document_follow.send_hourly/daily/weekly_updates`, `event.send_event_digest`, `notification.trigger_daily_alerts`, `notification.trigger_offset_alerts` | Unported (M6) | email/Notification (Q1 `safe_eval`) |
| Cron/Hourly/Daily Maint. | `automation_engine.*` (4), `flow.triggers.dispatch_scheduled`, `flow.knowledge.ingest.sync_due_sources` | Permanen (non-goal) | E-21 (Flow/Automation Flow) |
| Daily Maintenance, Hourly Maint. | `personal_data_deletion_request.*` (2), `web_page.check_publish_status` | Permanen (non-goal) | modul website `SPEC.md:69` |
| Hourly Maintenance | `twofactor.delete_all_barcodes_for_users`, `oauth.delete_oauth2_data` | Unported (M7) | 2FA/OAuth `SPEC.md:577` |
| Hourly Maintenance | `prepared_report.expire_stalled_report`, `desk.utils.delete_old_exported_report_files` | Unported (M6/M7) | Prepared Report, ekspor latar (S-DESK-03) |
| Daily Maintenance | `auto_repeat.make_auto_repeat_entry`, `user_invitation.mark_expired_invitations` | Unported (M6) | DocType di luar daftar M5 |
| Cron `0 */3`, `0 6` | `sqlite_search.build_index_if_not_exists`, `security_settings_alert.check_security_txt_expiry` | Unported (M6/M7) | indeks sqlite (S-DOC-08), Security Settings |
| All | `google_calendar.sync` | Unported (M7) | integrasi Google |

Arti kelas: **Ported** = handler Rust nyata. **NoOp terjaga** = handler Rust yang meniru hasil upstream pada site
Karat (tidak ada data yang diproses) dan fail-closed (D-4 di log, job `failed`) bila pagar menemukan data. **Unported/
Permanen** = scheduler Karat tidak meng-enqueue job ini (lihat bagian 7.4), mencatat `WARN` sekali per proses per
method, dan baris SJT tidak disentuh (`last_execution` tetap). Daftar dan statusnya menjadi manifest yang diuji
(seperti manifest controller ADR 0004).

### 2.8 Pemanggil `enqueue` yang relevan untuk Karat M5 [SOURCE]

| Pemanggil upstream | Opsi enqueue | Status Karat sekarang | M5 |
| --- | --- | --- | --- |
| `model/delete_doc.py:delete_doc` -> `delete_dynamic_links(doctype, name)` | `enqueue_after_commit`, `default` | sinkron setelah commit (DEV-29, `karat-doc/src/delete.rs:421`) | antrean |
| `desk/reportview.py:delete_items` > 10 -> `delete_bulk(doctype, items)` | langsung, `default` | sinkron (DEV-29, `karat-desk/src/delete_items.rs:398`) | antrean |
| `bulk_update.py:submit_cancel_or_update_docs` 20..500 -> `_bulk_action` (fungsi) | langsung, `short`, `timeout=1000` | sinkron (DEV-29, `karat-desk/src/bulk.rs:289`) | antrean |
| `utils/dashboard.py:cache_source` -> `update_last_synced_on` | langsung, `short`, `job_id`, `deduplicate` | sinkron, dedup per request (DEV-29, `karat-desk/src/nav/widgets.rs:1678`) | antrean + dedup nyata |
| `File.on_trash` -> `frappe.db.after_commit.add(self._delete_file_on_disk)` | **callback after-commit, bukan RQ** | `AfterCommit::Job` (`karat-doc/src/file/ops.rs:1145`) | tetap sinkron (callback in-process, benar terhadap upstream) |
| `User.on_update` -> `create_contact(user=self)` | `enqueue_after_commit`, kwargs **objek Document** | User `Unported` (S-DOC-12) | acceptance 2: antrean; kwargs diserialisasi nama/dict |
| `notification_log.enqueue_create_notification` -> `make_notification_logs(doc, users)` | `enqueue_after_commit` | belum (ToDo/assign/mention Unported) | acceptance 4: antrean |
| `customize_form.py:save_customization` -> `global_search.rebuild_for_doctype` | `enqueue_after_commit` | Customize Form Unported | NoOp terjaga atau Unported (topik customize) |
| `Document.queue_action` (Submission Queue, `queue_in_background`) | `enqueue_after_commit` opsional | D-4 (S-DOC-18) | dapat dibuka (topik terpisah) |
| `desk/form/linked_with.py:cancel_all_linked_docs` (antrean) -> `process_linked_docs_in_background` | langsung | D-4 (S-HTTP-02 lewat `Dispatcher::call`) | dapat dibuka |
| `user.py:add_roles/remove_roles` > 20 user | `enqueue_after_commit`, `long` | User Unported | topik users |
| `desk/page/backups/backups.py:schedule_files_backup` | `long`, cek `get_jobs` | D-4 (S-HTTP-06) | topik backup |
| `utils/legacy_gravatar_cleanup.py` (`is_job_enqueued`) | baca status job | `is_job_enqueued` palsu (`karat-desk/src/boot/keys.rs:781`) | baca antrean Karat |
| `core/doctype/deleted_document/deleted_document.py:restore`, `bulk_restore` (41, 100) | **tidak ada enqueue** (sinkron di request) | – | tidak ada yang dimigrasi; `add_to_deleted_document` di `delete_doc` juga sinkron |

## 3. Contoh request/response nyata dari oracle

Sesi cookie (`sid`), CSRF, dan alamat memori disamarkan. Semua request lewat `127.0.0.1:8020` dengan `Host:
oracle.localhost` di bawah `oracle_lock_shared`.

### 3.1 Status scheduler (jalur baca) [ORACLE]

```text
GET /api/method/frappe.utils.scheduler.get_scheduler_status          (Administrator atau user_limited)
HTTP/1.1 200 OK
{"message": {"status": "inactive"}}

GET /api/method/frappe.utils.scheduler.get_scheduler_status          (Guest)
HTTP/1.1 403 FORBIDDEN
{"exc_type": "PermissionError", "_server_messages": [{"message": "<p>You are not permitted to access this resource.
 Login to access</p><div>Function <strong>frappe.utils.scheduler.get_scheduler_status</strong> is not
 whitelisted.</div>", "as_table": false, "title": "Method Not Allowed", "indicator": "red", "raise_exception": 1,
 "__frappe_exc_id": "<hash>"}]}

POST /api/method/frappe.utils.scheduler.activate_scheduler           (user_limited, dengan CSRF)
HTTP/1.1 403 FORBIDDEN
{"exception": "frappe.exceptions.PermissionError", "exc_type": "PermissionError", "exc": "<traceback>"}

GET /api/method/frappe.core.doctype.rq_job.rq_job.get_custom_queues  (Administrator)
HTTP/1.1 200 OK
{"message": []}
GET ... (user_limited)
HTTP/1.1 403 FORBIDDEN
{"exception": "frappe.exceptions.PermissionError", "exc_type": "PermissionError", "exc": "<traceback>",
 "_server_messages": [{"message": "User <strong>user_limited@example.com</strong> does not have doctype access via
 role permission for document <strong>RQ Job</strong>", "as_table": false, "title": "Message"}],
 "_error_message": "No permission for RQ Job"}
```

### 3.2 Scheduled Job Type (jalur baca) [ORACLE]

```text
GET /api/method/frappe.desk.form.load.getdoc?doctype=Scheduled+Job+Type&name=rcq39omfe0
HTTP/1.1 200 OK
{"docs": [{"name": "rcq39omfe0", "owner": "Administrator", "creation": "2026-12-07 07:49:46.614779",
  "modified": "2026-12-07 07:49:46.614779", "modified_by": "Administrator", "docstatus": 0, "idx": 0,
  "stopped": 0, "method": "frappe.email.queue.flush", "frequency": "All", "cron_format": "", "create_log": 0,
  "next_execution": "2026-12-07 07:52:00", "doctype": "Scheduled Job Type"}],
 "docinfo": {... "permissions": {"select": 1, "read": 1, "write": 1, "create": 1, "delete": 1, "submit": 0,
  "cancel": 1, "amend": 1, ...}, "versions": [], ...}, "_link_titles": {}}
```

Bench console (baca, `frappe.db.rollback()` di akhir), urutan `as_dict` memperlihatkan mutasi:

```text
A cron_format sebelum ''
A as_dict1 {'cron_format': '', 'next_execution': datetime.datetime(2026, 12, 7, 7, 52)}
A cron_format sesudah '*/4 * * * *'
A as_dict2 {'cron_format': '*/4 * * * *', 'next_execution': datetime.datetime(2026, 12, 7, 7, 52)}
B Hourly Maintenance long scheduled_job||rcqmv46jgm True 2026-12-07 08:38:00
queues {'short': 300, 'default': 300, 'long': 1500} ['short', 'default', 'long'] home-frappe-frappe-bench:default
job_id oracle.localhost||chart-last-synced|oracle.localhost|abc oracle.localhost||scheduled_job||x
tick None None None None None          # scheduler_tick_interval, scheduler_interval, pause_scheduler,
                                       # maintenance_mode, disable_scheduler
enable_scheduler 0
```

Artinya: `as_dict` pertama menyerialkan `cron_format` sebelum properti `next_execution` dihitung, `as_dict` kedua
pada objek yang sama sudah melihat nilai `CRON_MAP`. `getdoc`/`frappe.client.get` hanya memanggil `as_dict` sekali,
jadi klien melihat `""`.

`frappe.client.get` (Administrator) empat frekuensi: lihat tabel bagian 2.5. `reportview.get` dengan
`` `tabScheduled Job Type`.`next_execution` `` di `fields`:

```text
{"message": {"keys": ["name", "method", "frequency", "last_execution"],
 "values": [["rcqcb9p7k1", "frappe.desk.utils.delete_old_exported_report_files", "Hourly Maintenance", null],
            ["rcqnc7e25d", "frappe.website.doctype.web_page.web_page.check_publish_status", "Hourly Maintenance", null]],
 "user_info": {}}}
```

### 3.3 Error Log (jalur tulis aman, dokumen `research-m5-` dihapus sesudahnya) [ORACLE]

```text
POST /api/method/frappe.client.insert   doc={"doctype":"Error Log","method":"research-m5-el-2",
                                             "error":"research-m5 teks","fingerprint":"research-m5-fp"}
HTTP/1.1 200 OK
{"message": {"name": "2gcohtha4i", "owner": "Administrator", "creation": "2026-12-13 22:05:24.415825", ...,
  "seen": 0, "reference_doctype": null, "reference_name": null, "method": "research-m5-el-2",
  "error": "research-m5 teks", "trace_id": null, "fingerprint": "research-m5-fp", "metadata": null,
  "doctype": "Error Log"}}

mariadb: name=2gcohtha4i seen=0 modified=2026-12-13 22:05:24.415825

GET /api/method/frappe.desk.form.load.getdoc?doctype=Error+Log&name=2gcohtha4i
HTTP/1.1 200 OK
{"docs": [{"name": "2gcohtha4i", ..., "seen": 1, "method": "research-m5-el-2", "error": "research-m5 teks",
  "fingerprint": "research-m5-fp", "doctype": "Error Log"}], "docinfo": {...}}

mariadb: name=2gcohtha4i seen=1 modified=2026-12-13 22:05:24.415825      # GET meng-commit

GET /api/method/frappe.core.doctype.error_log.error_log.get_fingerprint_stats?fingerprint=research-m5-fp
HTTP/1.1 200 OK
Cache-Control: private,max-age=300
{"message":{"count":1,"first_seen":"2026-12-13 22:05:24.415825","last_seen":"2026-12-13 22:05:24.415825",
 "timeline":[{"day":"2026-12-13","count":1}]}}

GET ...get_fingerprint_stats?fingerprint=research-m5-none
{"message":{"count":0,"first_seen":null,"last_seen":null,"timeline":[]}}
```

Pembersihan: `frappe.client.delete` Error Log `2gcohtha4i` (200 `{}`) membuat Deleted Document `2sg92qbn7v`;
percobaan pertama riset ini (13 Des sore) meninggalkan Deleted Document `mogn0j3qr9` (Error Log `mkr7t32gd3`). Keduanya
dihapus lewat `frappe.client.delete` Deleted Document (tidak membuat Deleted Document baru); akhir:
`tabDeleted Document` 0 baris, `tabError Log` 0 baris (sama dengan keadaan awal).

### 3.4 RQ Job dan RQ Worker (DocType virtual, baca) [ORACLE]

`reportview.get` RQ Job (Administrator) mengembalikan semua kolom `serialize_job` walau `fields` hanya `name`.
Ringkasan tiga baris (traceback dipotong, daftar `docnames` diringkas):

```json
{"name": "oracle.localhost||cb48fd16-fdcf-4611-af08-69e4bc017501", "job_id": "(sama)", "queue": "short",
 "job_name": "frappe.desk.doctype.bulk_update.bulk_update._bulk_action", "status": "failed",
 "started_at": "2026-12-12 15:52:45.345386+07:00", "ended_at": "2026-12-12 15:52:45.732366+07:00",
 "time_taken": 0.38698,
 "exc_info": "Traceback ...\nfrappe.exceptions.DoesNotExistError: KT Sub Hash e2e-1797065556182201b-bsc-1 not found\n",
 "arguments": "{\n \"event\": null,\n \"is_async\": true,\n \"job_name\": \"frappe.desk.doctype.bulk_update.bulk_update._bulk_action\",\n \"kwargs\": {\"action\": \"submit\", \"data\": null, \"docnames\": [20 nama], \"doctype\": \"KT Sub Hash\", \"task_id\": null},\n \"method\": \"<function _bulk_action at 0x...>\",\n \"site\": \"oracle.localhost\",\n \"user\": \"user_limited@example.com\"\n}",
 "timeout": 1000, "creation": "2026-12-12 15:52:42.359435+07:00", "modified": "2026-12-12 15:52:45.732371+07:00",
 "_comment_count": 0, "owner": "user_limited@example.com", "modified_by": "user_limited@example.com"}

{"name": "oracle.localhost||9169a737-8b82-45f6-8fc4-bbf8008096d4", "queue": "default",
 "job_name": "frappe.model.delete_doc.delete_dynamic_links", "status": "failed",
 "started_at": "2026-12-11 10:39:28.198666+07:00", "ended_at": "", "time_taken": "",
 "exc_info": "Moved to FailedJobRegistry, due to AbandonedJobError, at 2026-12-11 06:12:45.933097+00:00",
 "arguments": "{... \"kwargs\": {\"doctype\": \"KT Simple\", \"name\": \"p0drjgurvi\"}, \"method\": \"frappe.model.delete_doc.delete_dynamic_links\", ...}",
 "timeout": 300, ...}
```

Pelajaran: (a) `get_doc` di luar `try` `_bulk_action` membuat job gagal dan menulis Error Log `background_job`
(Karat sekarang hanya mencatat log proses; bagian 4); (b) job yang ditinggalkan worker yang mati menjadi `failed`,
bukan diulang; (c) failed registry bertahan 7 hari, jadi isi daftar RQ Job oracle tidak deterministik dan **tidak
bisa dibandingkan difftest** (hanya bentuk).

`reportview.get` RQ Worker:

```json
{"keys": ["name", "queue", "queue_type", "worker_name", "status", "pid", "current_job_id", "last_heartbeat",
  "birth_date", "successful_job_count", "failed_job_count", "total_working_time", "_comment_count", "modified",
  "creation", "utilization_percent"],
 "values": [["<uuid32>", "home-frappe-frappe-bench:long, home-frappe-frappe-bench:default, home-frappe-frappe-bench:short",
   "long,default,short", "<uuid32>", "idle", 1, null, "2026-12-13 21:59:25.470255+07:00",
   "2026-12-11 19:55:50.676405+07:00", 23941, 2, 6068.722531, 0, "...", "...", 3.36]]}
```

`getdoc` RQ Job yang tidak ada: `200 {"message": []}`.

### 3.5 `skip_next_execution` di dalam transaksi yang di-rollback [ORACLE, console, tanpa DDL]

```text
sebelum '' None 1 2026-12-07 07:49:46.620880          # cron_format, last_execution, create_log, modified
db sesudah save (belum commit) {'cron_format': '0 * * * *', 'last_execution': datetime(2026, 12, 7, 8, 0),
                                'create_log': 1, 'modified': datetime(2026, 12, 13, 22, 10, 44, 485582)}
next sesudah skip 2026-12-07 09:00:00
version 1
db sesudah rollback {'cron_format': '', 'last_execution': None, 'modified': datetime(2026, 12, 7, 7, 49, 46, 620880)}
version 0
```

### 3.6 croniter 6.0.0 di container oracle (komputasi murni) [ORACLE]

```text
'*/4 * * * *'  2026-12-07 07:49:46.614779 -> 2026-12-07 07:52:00
'0/5 * * * *'  2026-12-07 07:49:46.614779 -> 2026-12-07 07:50:00
'0/5 * * * *'  2026-12-07 07:50:00        -> 2026-12-07 07:55:00     # start_time tepat di slot: slot berikutnya
'0 * * * *'    2026-12-07 08:00:00.000001 -> 2026-12-07 09:00:00
'* * * * * */2' 2026-12-07 08:00:00       -> 2026-12-07 08:00:02     # kolom ke-6 = detik
'*/10 * * * * *' 2026-12-07 07:52:00      -> 2026-12-07 08:00:00
'0 0 * * 7' / '0 0 * * sun'               -> 2026-12-13 00:00:00
'0 0 L * *'                               -> 2026-12-31 00:00:00
'0 0 * * 1#2' -> 2026-12-14; '0 0 * * fri#5' -> 2027-01-29
'0 0 1,15 * mon' -> 2026-12-14 (OR);  '0 0 1-7 * sun' -> 2026-12-13;  '0 0 1 * 1' -> 2026-12-14
'0 0 * * * * 2027' -> 2027-01-01 (kolom ke-7 = tahun);  '0 0 * * * 2027' -> BadCron (detik 2027)
'R * * * *' -> 2026-12-07 08:49:00 (acak);  'H * * * *' -> BadCron "Hashed definitions must include hash_id"
'0 0 15W * *', '0 0 * * 5L', 'a b c d e' -> CroniterNotAlphaError
'60 * * * *', '0 0 * * 8', '*/0 * * * *', '* * *', '', '@reboot' -> CroniterBadCronError
'0 0 31 2 *' -> valid saat croniter(expr), get_next -> CroniterBadDateError "failed to find next date"
'0 0 29 2 *' -> 2028-02-29;  '@midnight' -> 2026-12-08;  '0 0 ? * *' -> 2026-12-08
MRO: CroniterBadCronError < CroniterError < ValueError; CroniterBadDateError < CroniterError (bukan BadCron);
     CroniterNotAlphaError, CroniterUnsupportedSyntaxError < CroniterBadCronError
```

DDL `tabScheduled Job Type` oracle: `cron_format varchar(140) NOT NULL DEFAULT ''`, `UNIQUE KEY unique_scheduled_job
(frequency, cron_format, method)`, `KEY server_script`, `KEY creation`. `tabScheduled Job Log`: `status`,
`scheduled_job_type`, `details longtext`, `debug_log longtext`, InnoDB. `tabError Log` MyISAM (snapshot).

### 3.7 `validate` SJT dan metadata Error Log job (bench console tanpa tulis, `rollback`) [ORACLE]

`ScheduledJobType.validate()` pada dokumen di memori (`frappe.local.message_log` ditangkap):

```text
ERR ''            ValidationError [{"message": "Cron format is required for job types with Cron frequency.",
                   "as_table": false, "title": "Message", "indicator": "red", "raise_exception": 1, ...}]
OK  '0 0 31 2 *'  Cron create_log None        # lolos validasi, gagal saat get_next (BadDate)
ERR '60 * * * *'  ValidationError [{"message": "60 * * * * is not a valid Cron expression.", "as_table": false,
                   "title": "Bad Cron Expression", "indicator": "red", "raise_exception": 1, ...}]
OK  '* * * * * */2' Cron create_log None      # cron ber-detik diterima
OK  ''            Daily create_log 1          # dipaksa
OK  ''            All   create_log None
SJL default status 'Scheduled'                # frappe.new_doc("Scheduled Job Log").status
```

Catatan: tag `<code>...</code>` di pesan source **tidak muncul** di `message` (dibersihkan `msgprint`), jadi pesan
Karat harus berupa teks polos `"<expr> is not a valid Cron expression."`.

`get_error_metadata()` dengan `rq.get_current_job` di-patch ke objek tiruan (id, origin, kwargs = `queue_args`),
fungsi murni tanpa tulis DB (alamat disamarkan):

```json
{"job_id": "oracle.localhost||research-m5-uuid", "job_name": "<function f_bulk at 0x<addr>>",
 "kwargs": {"event": null, "is_async": true, "job_name": "x.f_bulk",
            "kwargs": {"api_key": "rahasia", "data": null, "doctype": "KT Sub Hash"},
            "method": "<function f_bulk at 0x<addr>>", "site": "oracle.localhost", "user": "user_limited@example.com"},
 "queue": "home-frappe-frappe-bench:short", "type": "background_job", "user": "user_limited@example.com"}

{"job_id": "...", "job_name": "frappe.core.doctype.scheduled_job_type.scheduled_job_type.run_scheduled_job",
 "job_type": "frappe.x.y", "kwargs": {..., "kwargs": {"job_type": "frappe.x.y", "scheduled_job_type": "rcqmv46jgm"}, ...},
 "queue": "home-frappe-frappe-bench:short", "scheduled": true, "type": "background_job", "user": "Administrator"}
```

`sanitized_dict` hanya menyamarkan key top-level `queue_args` (`site`, `user`, `method`, `event`, `job_name`,
`is_async`, `kwargs`), jadi `kwargs.api_key` bersarang **tidak** disamarkan (sama dengan aturan Karat sekarang,
`error_log.rs:sanitized_dict`). Format `frappe.as_json`: indent 1, key terurut.

## 4. Keadaan Karat sekarang (HEAD `56f6f30`, kode `ede91dd`)

### 4.1 Yang sudah nyata

- **Crate `karat-jobs` kosong**: `crates/karat-jobs/src/lib.rs` 3 baris ("Kerangka M0"), `Cargo.toml` tanpa dependency,
  tidak dipakai crate lain. Tidak ada `karat worker`, `karat schedule`, `karat dev`: `karat-cli` hanya punya `Serve`
  (`crates/karat-cli/src/main.rs:17-20`).
- **Antrean after-commit sinkron (M3-D4, DEV-29)**: `karat_core::after_commit::{AfterCommit, Job, JobFn}`
  (`crates/karat-core/src/after_commit.rs`) menyimpan closure `FnOnce(&mut Ctx)`; runner
  `karat_http::after_commit::run_ready` (`crates/karat-http/src/after_commit.rs:117-160`) menjalankannya sebelum
  respons, Ctx baru per job (`job_ctx`: request, jam, bahasa, IP **disalin dari request**), commit bila sukses,
  rollback bila gagal, batas 1000 item, **kegagalan hanya `tracing::error!`** (tidak ada Error Log, beda dengan
  `execute_job` oracle). Pemakai `AfterCommit::Job` (5):
  1. `karat-doc/src/delete.rs:421` `frappe.model.delete_doc.delete_dynamic_links` (RQ after-commit di upstream);
  2. `karat-doc/src/file/ops.rs:1145` `File._delete_file_on_disk` (**callback `frappe.db.after_commit`, bukan RQ**:
     sinkron sudah benar);
  3. `karat-desk/src/delete_items.rs:398` `frappe.desk.reportview.delete_bulk` (RQ langsung di upstream);
  4. `karat-desk/src/bulk.rs:289` `bulk_update._bulk_action` (RQ langsung, `short`, `timeout=1000`);
  5. `karat-desk/src/nav/widgets.rs:1678` `frappe.utils.dashboard.update_last_synced_on` (RQ langsung, dedup hanya
     per request).
  [KARAT] percobaan pertama: `submit_cancel_or_update_docs` 20 nama dengan nama yang tidak ada -> log
  `job after-commit gagal ... _bulk_action ... DoesNotExistError: KT Sub Hash research-m5-missing not found`, respons
  200, **tanpa** Error Log (oracle: Error Log `background_job`).
- **Error Log**: `Internal(InternalInsert)` + controller sempit `validate` (`crates/karat-doc/src/error_log.rs`,
  K-2); `log_error(ctx, title, err)` menulis `metadata` `http_request` (DEV-37); `delete_notification_count_for`
  Error Log di-port (G3). Insert dari klien [KARAT]: `frappe.client.insert` Error Log -> 501 "Karat M1: simpan Error Log
  (controller Python)". `getdoc` Error Log -> D-4 (`onload`, S-DOC-12).
- **Redis Karat**: `127.0.0.1:6320` (container `karat-redis-cache-1`, redis 7.2.16, **`allkeys-lru` 256 MB, tanpa
  persistensi**, `scripts/redis/compose.yaml`); `scripts/karat-env.sh` sudah menulis `redis_queue` =
  `redis://127.0.0.1:6320` di `common_site_config.json` (dicek di `var/sites-karat_m5r4`). Cache Karat fail-open
  (`karat_db::cache::RedisBackend`, DEV-24): **tidak cocok untuk antrean** (enqueue harus gagal keras).
- **Realtime lintas proses**: penerbit `<db>|events` (`karat-realtime`, M4-D10) + bridge per proses `karat serve`;
  worker cukup mendaftarkan `RealtimeSink` yang sama.
- **Jam**: `karat_core::clock::{Clock, SystemClock, FixedClock}` (FixedClock bisa `advance`) dan `utc_to_zone`
  zona System Settings: dasar jam virtual untuk uji scheduler.
- **Site config dibaca ulang** setelah TTL (`karat_db::Sites::get`, `config_ttl`), jadi `pause_scheduler`/
  `maintenance_mode` yang ditulis CLI terlihat proses lain tanpa restart.
- **Helper yang bisa dipakai ulang**: `karat_perm::roles::only_for` (`crates/karat-perm/src/roles.rs:147`),
  `karat_db::query::dbutil::set_single_value` (`dbutil.rs:1064`), `ExcType::{QueryDeadlockError, QueryTimeoutError,
  RetryBackgroundJobError, InReadOnlyMode, QueueOverloaded}` (`crates/karat-core/src/error.rs:102-117`) dan pemetaan
  errno 1213/1020/1205 (`error.rs:447-463`).
- **Daftar SJT** [KARAT]: `reportview.get` Scheduled Job Type sama dengan oracle (kolom virtual `next_execution`
  dibuang); `reportview.get` Scheduled Job Log `[]`.

### 4.2 Yang stub (ID `docs/stubs.md`) [KARAT]

| Jalur | Respons Karat sekarang | Stub |
| --- | --- | --- |
| `frappe.utils.scheduler.get_scheduler_status`, `activate_scheduler` | 501 "Karat M1: method ..." | S-HTTP-02 |
| `frappe.core.doctype.rq_job.rq_job.get_custom_queues`, `remove_failed_jobs`, `stop_job` | 501 | S-HTTP-02 |
| `...scheduled_job_type.execute_event`, `skip_next_execution` | 501 (juga untuk user terbatas; oracle 403) | S-HTTP-02 |
| `...error_log.get_fingerprint_stats`, `clear_error_logs` | 501 | S-HTTP-02 |
| `getdoc` Scheduled Job Type | 501 "getdoc Scheduled Job Type (onload controller Python)" (SJT `Unported`) | S-DOC-12 |
| `frappe.client.get` Scheduled Job Type | 501 "field virtual Scheduled Job Type.next_execution" | S-DOC-16 (field virtual, M7) |
| simpan/hapus SJT (`stopped`), `getdoc`/simpan Error Log, insert Scheduled Job Log | D-4 (`Unported`) | S-DOC-12 |
| `reportview.get`/`get_count` RQ Job, RQ Worker | 501 "reportview DocType virtual RQ Job/RQ Worker" (semua user) | S-QUERY-04 (M7) |
| Error Log 5xx (`log_error_snapshot`) | hanya log proses | S-HTTP-12 (M5) |
| `has_app_updates` (job `check_for_update`) | selalu `false` | S-BOOT-18 (M5) |
| `_user_settings` -> `__UserSettings` (job `sync_user_settings`) | tidak pernah tersinkron | S-META-02 (M5) |
| `clear_expired_sessions` | baris kedaluwarsa hanya dihapus saat sid dipakai lagi | S-AUTH-10 (M5) |
| `insert_queue_for_*` -> DB (`save_to_db`), fallback `insert_record` | tidak pernah sampai DB | S-MISC-04 (M5) |
| `queue_in_background` / Submission Queue | D-4 | S-DOC-18 (M5) |
| Error Log dari `attach_files_to_document` gagal | D-4 | S-DOC-17 (M5) |
| Error Log "Workspace Missing", `check_completion` enqueue `mark_as_completed` | D-4 | S-DESK-05 (M5 untuk Error Log/enqueue) |
| `maintenance_mode` (scheduler `is_scheduler_inactive`, `run_scheduled_job` `InReadOnlyMode`) | request 503, mode baca-saja belum | S-HTTP-05 (M5 FR-CLI-10) |
| `cancel_all_linked_docs` lewat antrean | D-4 | S-HTTP-02 (`linked_with.rs:753`) |
| `frappe.desk.notifications.get_open_count` (dasbor form SJT/Error Log/User; lintas topik) | 501 "Karat M1: method ..." | S-HTTP-02 |
| `is_job_enqueued` (prompt gravatar) | selalu `False` | tanpa baris (komentar `boot/keys.rs:781`) |

### 4.3 Yang salah atau berbeda dari oracle sekarang

1. Job yang gagal tidak menulis Error Log (oracle: Error Log `background_job`, `method` = path method atau
   `"<module>.<qualname>"` untuk fungsi). Terlihat di DB (`tabError Log` MyISAM) bila ada skenario job gagal.
2. Ctx job menyalin `request` HTTP: kode yang memeriksa `frappe.request` (metadata Error Log, `http_cache`,
   `doctype.py` `now = not frappe.request`) melihat request, padahal di worker oracle `frappe.request` = None
   (sumber DEV-37 bagian job).
3. Waktu: job selesai sebelum respons (DEV-29), sehingga realtime `progress`/`list_update`/`task_progress` tiba
   sebelum respons HTTP; oracle sesudahnya.
4. `update_last_synced_on` dedup hanya per request, oracle membuang enqueue kedua selama job pertama antre (DEV-29).
5. `delete_bulk`/`_bulk_action` di upstream di-enqueue **langsung** (sudah di Redis sebelum request commit; tetap
   jalan walau request rollback); Karat mengikatnya ke commit (dibuang bila rollback). Perbedaan hanya terlihat bila
   request gagal setelah enqueue (tidak ada jalur seperti itu di dua handler ini setelah enqueue).
6. Endpoint SJT/RQ yang hanya `only_for("System Manager")` menjawab 501 untuk user terbatas (oracle 403).

## 5. Kebutuhan M5

### 5.1 Wajib nyata

| # | Kebutuhan | Acuan |
| --- | --- | --- |
| W1 | `enqueue` penuh: queue `short`/`default`/`long` (+ `workers` conf), timeout bawaan per queue, `job_id` + `deduplicate` (return None saat antre, hapus job selesai/gagal lalu antre ulang), `enqueue_after_commit` (dibuang saat rollback), `now=True` (sinkron di transaksi pemanggil), `at_front`, `at_front_when_starved`, `validate_queue` ("Queue should be one of ..."), `_check_queue_size` (`QueueOverloaded` 503), Redis antrean tidak terjangkau = error (bukan fail-open) | FR-JOB-1 `SPEC.md:367`, bagian 2.1 |
| W2 | Worker at-least-once: lease/visibility timeout + heartbeat, reaper yang mengantre ulang job yang ditinggalkan (batas percobaan), timeout per job -> `failed` + Error Log, retry in-process deadlock/lock-wait/`RetryBackgroundJobError` maks 5 dengan jeda `retry+1` s, commit/rollback per job, Ctx tanpa request + `JobInfo` (padanan `frappe.local.job`), user peng-enqueue, realtime dari job lewat bridge Redis | FR-JOB-2 `SPEC.md:368`, bagian 2.2 |
| W3 | Error Log saat job gagal (`title` = method, `metadata` `background_job` termasuk `scheduled`/`job_type` untuk `run_scheduled_job`), controller Error Log penuh (`onload` seen + commit di GET, `validate`, `clear_error_logs`, `get_fingerprint_stats` ber-`Cache-Control`, `clear_old_logs` sebagai fungsi untuk job pembersih), juga menutup S-HTTP-12 (`log_error_snapshot` respons >= 500, `defer_insert=True` -> `deferred_insert` Error Log) | FR-JOB-2, controller Error Log `SPEC.md:411` |
| W4 | Scheduler: `karat schedule` (proses), tick (`scheduler_tick_interval`, bawaan 240 s rata 4 menit UTC), semua site di direktori sites, `is_scheduler_inactive` (maintenance_mode, pause_scheduler, disable_scheduler, `enable_scheduler`), SJT `stopped=0`, `is_event_due`/`get_next_execution` (CRON_MAP, offset Maintenance, cron), dedup `scheduled_job||<name>`, **lock Redis** (lease pemimpin per site + slot atomik per SJT) supaya dua proses tidak meng-enqueue ganda | FR-JOB-3 `SPEC.md:369`, acceptance 3 `SPEC.md:560` |
| W5 | Controller Scheduled Job Type `Ported`: `validate` (create_log paksa, cron wajib/valid, pesan dan judul persis), `next_execution` virtual (dengan mutasi `cron_format` setelah diserialisasi), `on_trash`, `execute`/`log_status`/`update_scheduler_log` (Scheduled Job Log `Scheduled`->`Start`->`Complete`/`Failed`, `last_execution` per `create_log`), `run_scheduled_job` (InReadOnlyMode saat maintenance ditelan), `execute_event`, `skip_next_execution` (quirk `cron_format` tersimpan), simpan form (`stopped`) dengan Version | controller SJT `SPEC.md:411` |
| W6 | Scheduled Job Log `Plain` (insert internal, list, form baca) | turunan W5 |
| W7 | Port cron croniter 6.0.0 (subset yang divalidasi oracle: 5/6/7 kolom, `*`, `,`, `-`, `/`, `a/b`, nama, `L`, `#`, alias `@...`, `?`, `R`; `H`/`W`/`nL` ditolak; DOM/DOW OR; error BadCron vs BadDate) | W4, W5 |
| W8 | Method Desk: `get_scheduler_status` (semua user login), `activate_scheduler` (Administrator; tulis System Settings + `pause_scheduler` site config), `get_custom_queues` (izin RQ Job); `get_open_count` untuk dasbor form SJT (bila belum dikerjakan topik users/timeline, yang juga butuh untuk form User/ToDo) | FR-JOB-3; Desk list RQ Job memanggilnya saat onload; form SJT memanggil `get_open_count` |
| W9 | CLI: `karat worker` dan `karat schedule` (FR-CLI-1 ditarik dari M6 karena acceptance 3 butuh dua proses scheduler; lihat pertanyaan P1), `karat dev` (serve + worker + scheduler satu proses), `karat scheduler enable/disable/pause/resume/status` (teks keluaran bench) | FR-CLI-5 `SPEC.md:392`, FR-CLI-10 `SPEC.md:397` |
| W10 | Migrasi empat job DEV-29 ke antrean (`delete_dynamic_links` after-commit; `delete_bulk`, `_bulk_action`, `update_last_synced_on` langsung), `File._delete_file_on_disk` tetap callback sinkron; DEV-29 dipersempit/ditutup | FR-JOB-1, DEV-29 |
| W11 | Job terjadwal yang menutup stub M5: `deferred_insert.save_to_db` (S-MISC-04, juga fallback `insert_record`), `sync_user_settings` (S-META-02), `clear_expired_sessions` (S-AUTH-10), `clear_notifications`; NoOp terjaga untuk `monitor.flush`, `sync_global_search`, `send_queued_events`, `update_link_count`; manifest status semua method `scheduler_events` | stub M5, FR-JOB-3 |
| W12 | Job yang dibutuhkan topik lain M5: `create_contact` (acceptance 2, kwargs Document diserialisasi), `make_notification_logs` (acceptance 4), `rebuild_for_doctype` (acceptance 1, bila global search di-port; bila tidak: NoOp terjaga) | acceptance 1, 2, 4 |
| W13 | Acceptance 3 di CI: uji hitam dua proses `karat schedule` + worker pada DB pribadi, cron ber-detik, `scheduler_tick_interval=1`, pengalihan pemimpin, nol duplikat per slot | `SPEC.md:560` |

### 5.2 Boleh ditunda

| Item | Ke | Jangkar | Alasan |
| --- | --- | --- | --- |
| DocType virtual RQ Job/RQ Worker (list, getdoc, `remove_failed_jobs`, `stop_job`, `cancel`, `delete`) di atas registri Karat | M7, atau M5 bila waktu cukup (disarankan, ±450 baris) | S-QUERY-04 `SPEC.md:83` (Virtual DocType) | Bukan FR-JOB; observabilitas admin. Bila ditunda, list RQ Job tetap 501 (fail-closed) walau `get_scheduler_status`/`get_custom_queues` nyata |
| `sync_jobs` (`insert_events`, `clear_events`, unique index) | M6 | FR-CLI-3 `SPEC.md:388`, FR-SDK-1 `SPEC.md:383` | Sampai M5 site dibuat oracle (`SPEC.md:133`), baris SJT sudah ada; app Rust ber-`scheduler_events` baru M6 |
| `run_log_clean_up` (Log Settings, `clear_old_logs` 14 DocType) | M6 | controller M6 `SPEC.md:412` | Butuh controller Log Settings dan banyak DocType M6 |
| `email.queue.flush`/`retry_sending_emails`, Email Account, Notification, Auto Email Report, document follow, event digest | M6 | FR-JOB-4 `SPEC.md:370`, `SPEC.md:412` | Email |
| `check_for_update` (S-BOOT-18) | M6 | FR-CLI-12 `SPEC.md:399` | GitHub API versi app tidak bermakna untuk binary Karat; putuskan bersama versi binary. Konsekuensi: baris S-BOOT-18 yang sekarang ber-"Dihapus di" M5 harus dijangkar ulang ke M6 (perubahan registri, butuh keputusan) |
| Server Script di SJT (`server_script`) | Q1/M6 | D9 `SPEC.md:34`, Q1 `SPEC.md:45` | Server Script tidak dieksekusi |
| `doctor`, `show-pending-jobs`, `purge-jobs`, `trigger-scheduler-event`, `worker-pool` | M6 | FR-CLI-4/13 `SPEC.md:390`, `:400` | Bukan FR M5; `trigger-scheduler-event` berguna untuk uji tetapi bisa diganti `execute_event` |
| `before_job`/`after_job` hook app (recorder, monitor) | M6/M7 | FR-SDK-1 | Recorder/monitor tidak di-port; `release_document_locks` ikut Submission Queue |
| 2FA/OAuth/Prepared Report/ekspor latar/Google Calendar/website/Flow | M6/M7/permanen | tabel bagian 2.7 | DocType di luar M5 |
| Terjemahan bahasa user di job | M7 | S-MISC-05, `SPEC.md:80` | Desk `en` |

### 5.3 Baris stub yang terhapus, terpecah, atau berubah

- **Dihapus** bila W11 selesai: S-META-02 (`sync_user_settings`), S-AUTH-10 (bagian `clear_expired_sessions`;
  `setup_boot_cache` tetap diam tanpa pembaca: pecah ke baris baru atau jangkar M6), S-MISC-04 (`save_to_db` +
  `insert_record`), S-HTTP-12 (Error Log snapshot 5xx).
- **Dipersempit**: S-HTTP-02 (keluar: `get_scheduler_status`, `activate_scheduler`, `get_custom_queues`,
  `execute_event`, `skip_next_execution`, `get_fingerprint_stats`, `clear_error_logs`; `remove_failed_jobs`/`stop_job`
  ikut RQ Job virtual), S-DOC-12 (keluar: Scheduled Job Type, Error Log `onload`, Scheduled Job Log), S-DOC-16 (keluar:
  `next_execution` SJT sebagai field virtual pertama yang di-port), S-DOC-17 (Error Log `attach_files_to_document`
  menjadi nyata bila log_error bertraceback gaya Karat diterima: DEV-37), S-DESK-05 (Error Log "Workspace Missing" dan
  enqueue `mark_as_completed` menjadi bisa dibuka; sisanya tetap), S-DOC-18 (bila Submission Queue dibuka).
- **Baru** (diusulkan): `S-JOB-01` scheduler tidak meng-enqueue method `scheduler_events` berstatus Unported (daftar
  manifest, kelas diam+log, Dihapus di M6/M7/Permanen per method; `execute_event` untuk method itu dijawab D-4);
  `S-JOB-02` NoOp terjaga (pagar D-4 bila data ditemukan); `S-JOB-03` RQ Job/RQ Worker virtual (bila ditunda,
  memecah S-QUERY-04 supaya jelas); `S-JOB-04` `sync_jobs` (M6). Aturan registri 7–9 berlaku (jangkar SPEC per baris).
- **S-BOOT-18**: jangkar ulang ke M6 (lihat 5.2) atau port `check_for_update` sebagai NoOp terjaga yang tidak pernah
  menulis set `update-info` (nilai `has_app_updates` tetap `false`, sama dengan oracle yang scheduler-nya mati).

### 5.4 Kebutuhan fixture v5

Tidak ada kebutuhan wajib untuk topik ini: 42 baris SJT bawaan (snapshot) sudah cukup, dan uji acceptance 3 memakai
SJT Cron tambahan yang disisipkan uji ke DB pribadinya sendiri (bukan ke snapshot). Opsional:

- DocType fixture ber-`queue_in_background` (mis. `KT Queued Submit`) hanya bila S-DOC-18 dibuka di M5 (Submission
  Queue memakai antrean ini).
- **Jangan** menambah `scheduler_events` ke `karat_fixtures`: `bench migrate` oracle akan menyisipkan baris SJT baru
  (mengubah snapshot) padahal method Python-nya tidak punya padanan Rust (app Rust baru M6).

### 5.5 Kebutuhan harness

1. **Worker Karat di difftest dan E2E**: `scripts/difftest.sh` (Karat 8022) dan `scripts/e2e-karat.sh` (8021/8023)
   menyalakan `karat worker` untuk DB yang sama (atau `karat serve --with-worker`, keputusan P2); log worker masuk
   atribusi D-4 (H5) dan H9. Tanpa worker, job Karat menumpuk seperti oracle tanpa worker.
2. **`karat_jobs_idle`** di runner difftest (simetris `oracle_jobs_idle`, `crates/karat-difftest/src/oracle_jobs.rs`):
   baca `LLEN <db>|karat:jobs:q:*` + `ZCARD <db>|karat:jobs:started:*` di Redis Karat (perintah baca), dua pembacaan
   nol berturut-turut, sebelum `settle`, checksum dbdiff, dan reset.
3. **Normalisasi dbdiff/respons**: `tabError Log.metadata` `background_job` (`job_id` uuid, `site`, prefix bench di
   `queue`, alamat `0x...` repr fungsi), `tabScheduled Job Log` (`name` hash, `creation`/`modified`),
   `tabScheduled Job Type.last_execution` (waktu), `next_execution` job Maintenance (offset per nama site: `ignore`
   dengan alasan, atau variabel per sisi `${maint_offset}`).
4. **Isolasi**: skenario yang menulis SJT (simpan `stopped`, `skip_next_execution`), `execute_event` (enqueue ke Redis
   oracle + worker oracle menjalankan job), dan `clear_error_logs` (TRUNCATE) wajib `isolation: reset` (jendela
   eksklusif); Error Log `research`/`e2e` biasa boleh `shared` (hash, dihapus, Deleted Document ikut dihapus).
   Tidak ada DDL di topik ini (SJT tidak membuat kolom).
5. **Multi-proses deterministik (acceptance 3)**: skrip/uji hitam yang menyalakan 2x `karat schedule` + 1..2x
   `karat worker` pada DB pribadi baru dari snapshot, menulis `scheduler_tick_interval: 1` ke `common_site_config`
   salinan, mengaktifkan scheduler lewat `karat scheduler enable`, menyisipkan SJT Cron `* * * * * */2`, menjalankan
   ±30 s dengan satu `SIGSTOP`/`SIGCONT` pemimpin di tengah, lalu memeriksa invarian (bagian 7.6). Ditambah uji
   in-process ber-`FixedClock` (deterministik penuh) di `karat-jobs`.
6. **Redis**: kunci antrean per site `<db>|karat:jobs:*` dan `<db>|karat:sched:*` supaya `flush_karat_redis <db>`
   membersihkannya dan agen paralel terisolasi; antrean tidak boleh memakai Redis oracle (ditolak seperti
   `_check_karat_redis_url`).
7. **Backup**: tidak ada kebutuhan dari topik ini selain `delete_downloadable_backups` (topik backup).
8. **E2E admin**: spec Playwright admin (bagian 7.7) butuh worker berjalan; spec yang menyalakan scheduler hanya di
   Karat (oracle tetap `enable_scheduler = 0`).

## 6. Jebakan, kasus tepi, bug upstream

### 6.1 Perbedaan SPEC vs oracle yang butuh keputusan

1. **At-least-once vs at-most-once** [ORACLE]: job yang ditinggalkan worker mati di oracle menjadi `failed`
   ("AbandonedJobError"), tidak diulang. FR-JOB-2 meminta at-least-once dengan visibility timeout. Usul: ikuti SPEC,
   catat **DEV baru (DEV-47 bila nomor itu masih kosong sesudah DEV-46)**: job yang lease-nya kedaluwarsa diantre
   ulang di depan antrean sampai `job_max_attempts` (bawaan 3, conf), lalu `failed` dengan `exc_info`
   "AbandonedJobError ..." dan Error Log (`title` = method). Konsekuensi: job yang tidak idempoten (mis.
   `make_notification_logs`, `_bulk_action` submit) bisa jalan dua kali bila worker mati **setelah commit tetapi
   sebelum ack**; jendela itu dipersempit dengan ack segera setelah commit. Tidak terlihat di difftest (butuh kill
   worker).
2. **Lock scheduler** [SOURCE]: upstream v16 memakai FileLock per bench (proses kedua langsung keluar), bukan Redis.
   FR-JOB-3 meminta lock Redis. Usul: lease pemimpin per site di Redis + slot atomik per SJT (bagian 7.4); proses kedua
   tetap hidup sebagai cadangan (fail-over) alih-alih keluar. Tidak terlihat dari klien; dicatat di keputusan, bukan
   DEV (**dikoreksi** K3: terlihat oleh operator, menjadi DEV-53).
3. **Celah duplikat upstream** [SOURCE]: tick yang membaca `last_execution` lama lalu memeriksa status RQ setelah job
   selesai cepat akan meng-enqueue slot yang sama dua kali. Karat tidak meniru (slot atomik). Tidak deterministik di
   oracle, jadi bukan "bug yang terlihat dari luar" yang wajib ditiru; cukup dicatat di keputusan.

### 6.2 Quirk yang harus ditiru

1. `get_next_execution` memutasi `cron_format`; `as_dict` menyerialkan `cron_format` **sebelum** `next_execution`,
   jadi respons `getdoc`/`frappe.client.get` memuat `"cron_format": ""` untuk non-Cron [ORACLE]; `skip_next_execution`
   menyimpan nilai `CRON_MAP` ke kolom [ORACLE rollback]; simpan form SJT dari Desk mengirim `cron_format: ""` kembali
   (tidak berubah). Version (`track_changes`) mencatat perubahan `cron_format` pada `skip_next_execution`.
2. `next_execution` dihitung dari `creation` bila `last_execution` kosong; semua baris snapshot NULL, jadi nilai
   deterministik dan bisa dibandingkan difftest (kecuali job Maintenance: offset `sha1(site) % 60`, oracle 38 vs Karat
   34).
3. Offset Hourly Maintenance dikurangkan dari `last_execution` lalu ditambahkan ke hasil; Daily Maintenance hanya
   ditambahkan (bukan dikurangkan) [SOURCE] — salinan persis, termasuk asimetrinya.
4. `create_log` 0: `last_execution` ditulis dua kali per run (Start dan Complete/Failed, `update_modified=False`,
   commit masing-masing). `create_log` 1: hanya saat Start.
5. Scheduled Job Log berstatus `Start` (di luar opsi Select) selama job berjalan; `Failed` menyimpan `details`
   traceback (Karat: teks error gaya Karat, perluasan DEV-37).
6. Job terjadwal yang gagal **tidak** membuat Error Log (`execute` menelan exception); hanya SJL `Failed` bila
   `create_log`. Error Log job hanya untuk job non-terjadwal (dan `run_scheduled_job` yang melempar sebelum `try`).
7. `run_scheduled_job` saat `maintenance_mode`: `InReadOnlyMode` ditelan, job selesai "sukses" tanpa menyentuh
   `last_execution`, jadi job langsung jatuh tempo lagi setelah maintenance berakhir.
8. `execute_event` mengembalikan JSON input (echo) dan tetap menolak diam-diam bila job sudah antre.
9. `get_scheduler_status` tanpa cek izin (semua user login, termasuk Website User); Guest 403 "not whitelisted".
10. `only_for` tanpa `message`: `PermissionError` tanpa `_server_messages` (bentuk respons 403 berbeda dari 403
    `has_permission`).
11. `getdoc` RQ Job tidak ada -> `200 {"message": []}`; `reportview.get` virtual mengabaikan `fields` dan
    mengembalikan semua kolom `serialize_job`; datetime ber-offset zona (`+07:00`).
12. `deduplicate` tanpa `job_id` -> `ValidationError` dengan ejaan "paramater".
13. Job yang di-enqueue sebagai fungsi: `job_name`/`method` di metadata Error Log dan `arguments` RQ Job berisi
    `repr` fungsi beralamat memori -> normalisasi wajib.
14. `enqueue` langsung (tanpa after-commit) sudah di antrean sebelum request commit; worker bisa mulai sebelum commit
    request (balapan baca). Karat meniru (push saat dipanggil) supaya urutan sama.
15. `_check_queue_size` dihitung **per antrean** dengan `max_queued_jobs + 50 x jumlah site`; antrean per site di
    Karat berarti `q.count` per site, sedangkan upstream menghitung antrean bersama bench (semua site). Pilih: jumlahkan
    semua site yang dilayani direktori sites (setara), atau per site (lebih ketat). Usul: jumlah semua site (setara).
16. croniter: kolom ke-6 adalah detik di **belakang**; crate cron Rust umum (`cron`, `croner`) memakai detik di
    depan atau semantik DOM/DOW AND -> jangan dipakai tanpa adaptor; port sendiri dengan golden oracle (bagian 3.6).
    `R` acak (nilai berbeda tiap parse, upstream meng-cache parse lewat `lru_cache(croniter)` per proses: acak sekali
    per proses).
17. `CroniterBadDateError` (`0 0 31 2 *`) lolos `validate`, lalu menghentikan sisa loop site pada tick itu (urutan
    acak). Usul Karat: catat error dan lanjut ke job berikutnya (beda hanya pada kasus rusak dan urutan upstream acak);
    catat sebagai DEV kecil bila reviewer menilai terlihat.
18. Zona waktu: `now_datetime()` = waktu naive zona System Settings; croniter bekerja di waktu naive (tanpa DST).
    `sleep_duration` memakai jam UTC (tick 4 menit rata menit UTC).
19. Scheduler memakai `frappe.connect()` = Administrator: job terjadwal berjalan sebagai Administrator (`queue_args.user`).
20. `ErrorLog.onload` meng-commit di dalam GET: pipeline Karat me-rollback GET, jadi onload harus memanggil commit
    eksplisit (pola Notification Settings `GET /desk`). `frappe.flags.read_only` (endpoint `@frappe.read_only`,
    replika) mencegahnya.
21. Kwargs berisi objek (`create_contact(user=self)`, `make_notification_logs(doc=frappe._dict)`): pickle menyimpan
    snapshot objek saat enqueue. Karat menyimpan JSON (`as_dict` + `doctype`) dan handler membangun ulang dokumen dari
    snapshot, bukan membaca ulang DB (beda bila dokumen berubah di antara enqueue dan eksekusi).
22. Ctx job tanpa request: semua `if frappe.request` (metadata Error Log, `http_cache`, `doctype.py` `now = not
    frappe.request`) harus melihat None; `form_dict` kosong; `flags` baru.
23. Redis Karat 6320 `allkeys-lru` tanpa persistensi: kunci antrean bisa terusir saat memori penuh dan hilang saat
    restart. Upstream memisahkan `redis_queue` (tanpa eviction). Usul: dev/CI tetap 6320 (256 MB, ±2,5 MB terpakai),
    produksi wajib `redis_queue` terpisah `noeviction` (dokumentasi + `karat doctor` M6); enqueue saat OOM Redis harus
    error, bukan diam.
24. Antrean oracle bersama agen lain: `execute_event` di jendela gerbang menunggu `oracle_jobs_idle`, yang menghitung
    semua job oracle termasuk milik agen lain (sudah ada di M4).

### 6.3 Bug keamanan upstream (usul tiru atau DEV fail-safe)

1. **RQ Worker terbaca semua user login** [ORACLE]: `frappe.desk.reportview.get`/`get_list`/`get_count` untuk DocType
   virtual memanggil `controller.get_list`/`get_count` tanpa `has_permission` (pemeriksaan hanya ada di
   `model/qb_query.py` 123-132, yang dilewati jalur `reportview`). `user_limited` dan Website User `user_website`
   mendapat 200 berisi nama worker, nama antrean (path bench), pid, heartbeat, jumlah job sukses/gagal. RQ Job
   tertolong kebetulan oleh `get_custom_queues` (`has_permission("RQ Job", throw=True)`). Virtual lain (Recorder,
   System Health Report, Permission Inspector, User Session Display) belum diperiksa: tugas pemilik S-QUERY-04.
   **Usul: DEV fail-safe (preseden DEV-25/42/45/46; nomor sementara DEV-48, nomor final dibagikan plan karena topik
   riset lain juga mengusulkan DEV)**: bila RQ Worker/RQ Job virtual di-port, Karat memeriksa
   `has_permission(doctype, "read"/"select", throw=True)` di jalur virtual `reportview` (403 bentuk
   `has_permission`), ditandai `deviation:` di skenario `read/jobs/rq_worker_limited`, dan dimasukkan daftar GHSA
   yang disiapkan orchestrator. Selama RQ Worker tetap D-4 (501 untuk semua), tidak ada kebocoran di Karat.
2. Tidak ditemukan bug keamanan lain di jalur job: `execute_event`/`skip_next_execution`/`clear_error_logs`/
   `remove_failed_jobs` memakai `only_for`; `stop_job`/`delete`/`cancel` RQ Job memeriksa site (`for_current_site`);
   antrean per site di Karat membuat kebocoran lintas site mustahil. `get_scheduler_status` membocorkan status
   scheduler ke semua user (informasi rendah): tiru.
3. Data sensitif di payload: `arguments` RQ Job dan `metadata.kwargs` Error Log memuat kwargs job (mis. `docnames`,
   isi `data` aksi massal). Upstream hanya menyamarkan key top-level ber-`password/secret/token/key/pwd` di Error Log
   (`sanitized_dict`), tidak di `arguments` RQ Job (hanya System Manager). Tiru (sudah ada `sanitized_dict` di Karat).

## 7. Usulan desain Rust, skenario difftest, E2E, unit test

### 7.1 Pembagian crate (di atas yang ada)

```text
karat-core   jobs.rs        EnqueueRequest, QueueName, JobEnvelope, JobInfo (frappe.local.job), trait JobQueue
                            (bridge, seperti RealtimeSink), Ctx::enqueue() = langkah 1-13 bagian 2.1
             after_commit   AfterCommit::Job -> AfterCommit::Callback (in-process, File._delete_file_on_disk) +
                            AfterCommit::Enqueue(JobEnvelope) (enqueue_after_commit); RequestHead::none()/ctx.job()
karat-jobs   (deps: karat-core, karat-db, redis, sha1, getrandom: semuanya sudah dependency workspace)
             cron.rs        port croniter 6.0.0 (parse, get_next naive, BadCron/BadDate/NotAlpha)
             queue.rs       RedisJobQueue: JobQueue (klien Redis ketat, bukan fail-open) + skrip Lua
             worker.rs      loop worker multi-site, lease/heartbeat, reaper, shutdown hangat
             execute.rs     port execute_job (retry deadlock, timeout, Error Log lewat trait JobHooks)
             scheduler.rs   tick, is_scheduler_inactive, lease pemimpin, enqueue_events (SQL langsung)
             sjt.rs         CRON_MAP, maintenance_offset, get_next_execution, get_queue_name (dipakai karat-doc)
             manifest.rs    status method scheduler_events (Ported/NoOpGuarded/Unported/Permanent) + uji manifest
karat-http   registry       Registry::job(JobSpec) / get_job(); bridge JobQueue; JobExecutor impl (bangun Ctx
                            tanpa request, bridge::install, Dispatcher::install, set_user); runner after-commit
                            mendorong AfterCommit::Enqueue ke antrean
karat-doc    SJT Ported, Error Log Ported penuh, SJL Plain, handler run_scheduled_job + delete_dynamic_links
karat-desk   method scheduler/rq_job/error_log, migrasi delete_bulk/_bulk_action/update_last_synced_on,
             job terjadwal (save_to_db, ...), opsional RQ Job/Worker virtual
karat-auth   clear_expired_sessions; karat-meta: sync_user_settings
karat-cli    worker, schedule, dev, scheduler enable|disable|pause|resume|status
```

`karat-jobs` tidak bergantung pada `karat-http`/`karat-doc` (menghindari siklus: `karat-doc` memakai `cron`/`sjt`
dari `karat-jobs`); eksekusi job dan penulisan Error Log disuntik lewat trait (`JobExecutor`, `JobHooks`) yang
diimplementasikan `karat-http`/`karat-doc` dan dirangkai di `karat-cli`, pola yang sama dengan `RealtimeSink`/
`PermBridge`. Dependency baru: **tidak ada**. `redis` 1.8 workspace sengaja tanpa fitur `script`
(`Cargo.toml:54-56`), jadi skrip Lua dikirim sebagai perintah mentah `redis::cmd("EVALSHA")`/`"EVAL"` (fallback
`NOSCRIPT` -> `SCRIPT LOAD`), tanpa mengubah fitur crate; bila tahap memilih `redis::Script`, menyalakan fitur
`script` wajib dicatat di `docs/deps.md`. Acak (`uuid4` id job, pengacakan site/SJT seperti upstream, cron `R`) memakai
`getrandom` lewat `karat_core::random`; `sha1` (offset Maintenance) sudah dependency workspace.

### 7.2 Model data Redis (D11; semua kunci berprefiks site `<db>|` sesuai M2-D1)

| Kunci | Tipe | Isi |
| --- | --- | --- |
| `<db>\|karat:jobs:q:<queue>` | LIST | id job antre (`RPUSH`; `at_front` -> `LPUSH`; worker `LPOP`) |
| `<db>\|karat:jobs:job:<id>` | HASH | `envelope` (JSON: `method`, `callable`, `kwargs`, `user`, `queue`, `timeout`, `job_name`, `event`, `is_async`, `site`), `status` (`queued/started/finished/failed/canceled`), `created_at`, `enqueued_at`, `started_at`, `ended_at`, `attempts`, `worker`, `lease_token`, `exc_info`, `result`, `slot` (hanya job terjadwal, di luar `kwargs` supaya `arguments`/metadata tetap sama dengan upstream); `EXPIRE` `result_ttl` (600 s) saat finished, `failure_ttl` (7 hari) saat failed |
| `<db>\|karat:jobs:started:<queue>` | ZSET | id -> tenggat lease (ms epoch): visibility timeout |
| `<db>\|karat:jobs:{finished,failed,canceled}:<queue>` | ZSET | id -> kedaluwarsa (padanan registry RQ; failed dipangkas ke `rq_failed_jobs_limit` 1000) |
| `<db>\|karat:jobs:workers` + `<db>\|karat:jobs:worker:<name>` | ZSET + HASH ber-TTL | registri worker (queues, pid, host, birth, heartbeat, jumlah sukses/gagal, total waktu, job berjalan) untuk RQ Worker |
| `<db>\|karat:jobs:notify` | pub/sub | bangunkan worker setelah enqueue (cadangan polling 1 s) |
| `<db>\|karat:sched:leader` | STRING PX | token proses pemimpin site (lease) |
| `<db>\|karat:sched:slot:<sjt_name>` | STRING | slot terakhir yang di-enqueue (ISO naive) |

Id job = `create_job_id` persis (`<site>||<job_id dengan ':'->'|'>` atau `<site>||<uuid4>`), sehingga nama dokumen
RQ Job dan `is_job_enqueued` sama bentuknya dengan oracle. Skrip Lua atomik:

- `enqueue(id, envelope, queue, at_front, dedup)`: dedup (status queued/started -> 0; ada selain itu -> hapus
  hash dan entri registry) lalu `HSET` + `RPUSH/LPUSH` + `PUBLISH notify`.
- `dequeue(queues..., now, lease_ms, token, worker)`: `LPOP` antrean pertama yang berisi (urutan = prioritas),
  `ZADD started` tenggat, `HSET status=started started_at attempts+1 worker lease_token`.
- `heartbeat(id, token, now, lease_ms)`: `ZADD XX` hanya bila `lease_token` cocok.
- `finish(id, token, ok, exc_info, ttl)`: hanya bila token cocok (pagar terhadap worker lambat yang lease-nya sudah
  diambil reaper); pindah ke registry finished/failed, `EXPIRE`.
- `reap(now, max_attempts)`: tenggat lewat -> `attempts < max` ? `LPUSH` antrean + `status=queued` : failed
  "AbandonedJobError" (DEV-47) + penanda supaya worker yang menemukannya menulis Error Log.
- `enqueue_scheduled(id, envelope, queue, slot_key, slot)`: tolak bila job `queued/started` (log "Skipped queueing
  ...") atau slot tersimpan >= slot; selain itu set slot dan enqueue, dalam satu skrip.

### 7.3 Worker dan eksekusi

- `karat worker [--queue short,default,long] [--concurrency N] [--burst] [--sites DIR]`: bawaan semua antrean urutan
  `short, default, long` (urutan `get_queues_timeout`), konkurensi 1 (setara satu worker RQ), `--burst` keluar saat
  semua antrean kosong (untuk uji deterministik dan harness). Site dibaca dari direktori sites (pindai ulang berkala);
  round-robin antar site.
- Lease = `job_visibility_timeout` (bawaan 60 s, conf), heartbeat tiap lease/3; timeout job ditegakkan
  `tokio::time::timeout(timeout)` -> diperlakukan seperti `JobTimeoutException`: rollback, Error Log, `failed`.
- `execute` (port `execute_job`): Ctx baru tanpa request (`RequestHead::none()`), `ctx.ext` `JobInfo{site, method,
  job_name, kwargs, user, after_job}`, `set_user(user)` (user_type dari DB), handler dari `Registry::get_job(method)`;
  method tidak terdaftar -> galat `ImportError`-setara (Error Log + failed) kecuali method Unported yang dikenal
  manifest -> D-4 (`NotImplementedError` "Karat M5: job <method>", Error Log, failed, baris log `D4-LOG` untuk H5).
  Galat `QueryDeadlockError`/`QueryTimeoutError`/`RetryBackgroundJobError` -> rollback, `sleep(retry+1)`, Ctx baru,
  maks 5. Galat lain -> rollback, `log_error(title=method_name)` dengan metadata `background_job`, commit, `failed`.
  Sukses -> commit, `finished`. Lalu `after_job` dan antrean after-commit Ctx job (realtime, invalidasi, enqueue
  bertingkat lewat antrean, callback).
- Shutdown hangat (SIGTERM/SIGINT): berhenti `dequeue`, tunggu job berjalan sampai `--grace` (bawaan 30 s), lalu
  keluar; job yang terputus kembali lewat reaper (at-least-once).

### 7.4 Scheduler (acceptance 3)

Per proses `karat schedule` (juga di `karat dev`):

1. Tidur `sleep_duration(tick)` (port persis: tick 240 rata kelipatan 4 menit UTC; tick lain apa adanya; `FixedClock`
   di uji).
2. Untuk setiap site di direktori sites (diacak seperti upstream): ambil/perpanjang **lease pemimpin**
   `SET <db>|karat:sched:leader <token> NX PX L` atau perpanjang bila nilainya token sendiri (Lua),
   `L = max(3 x tick, 10 s)`. Bukan pemimpin -> lewati site (proses lain yang bertugas). Pemimpin mati -> proses lain
   mengambil alih paling lambat `L`.
3. `is_scheduler_inactive`: config site (dibaca ulang lewat TTL) + `SELECT value FROM tabSingles` `enable_scheduler`
   langsung (tanpa cache, satu query per tick).
4. `SELECT * FROM tabScheduled Job Type WHERE stopped = 0` (diacak); per baris hitung `next_execution` (`sjt.rs`,
   zona System Settings); jatuh tempo -> method Unported: lewati + `WARN` sekali per proses/method (S-JOB-01);
   selain itu skrip `enqueue_scheduled` dengan slot = `next_execution` (job `run_scheduled_job`, `job_id`
   `scheduled_job||<name>`, queue `get_queue_name`, kwargs `{job_type, scheduled_job_type}`, user Administrator).
   `CroniterBadCronError` dicatat dan lanjut; `BadDate` dicatat dan lanjut (6.2 butir 17).
5. Invarian yang dijamin: (a) per (SJT, slot) paling banyak satu enqueue walau dua pemimpin sempat tumpang tindih
   (slot atomik); (b) slot tidak di-enqueue saat job yang sama masih antre/berjalan; (c) slot berikutnya dihitung dari
   `last_execution` yang ditulis worker saat Start (semantik upstream: slot yang terlewat karena keterlambatan
   digabung, bukan dikejar).

`execute_event` (force) melewati cek jatuh tempo dan slot, tetap tunduk pada (b).

### 7.5 Controller dan method

- **Scheduled Job Type** `Ported` (`karat-doc/src/scheduled_job_type.rs`): `validate`; `on_trash`; field virtual
  `next_execution` lewat titik kait serializer baru (penyedia nilai virtual per `(doctype, fieldname)`, dipanggil saat
  `as_dict` mencapai field itu, boleh memutasi dokumen: mutasi `cron_format` terjadi setelah `cron_format` diserialkan,
  seperti oracle); `execute`, `update_scheduler_log` (insert SJL `Internal`/`Plain` + `db_set` tanpa validasi Select);
  handler job `frappe.core.doctype.scheduled_job_type.scheduled_job_type.run_scheduled_job`; method whitelisted
  `execute_event` dan `skip_next_execution` (`only_for` System Manager, `save` penuh dengan Version).
- **Error Log** `Ported` penuh: `onload` (seen, `db_set update_modified=0`, commit), `log_error` dengan metadata
  `background_job` saat `ctx.job()` ada (`job_id`, `job_name`, `queue` = `<bench_id>:<queue>`, `kwargs` =
  `sanitized_dict(queue_args)`, `scheduled`/`job_type`), `clear_error_logs` (`TRUNCATE`), `get_fingerprint_stats`
  (+ header `Cache-Control` hanya GET dan hanya bila path memuat nama method), `log_error_snapshot` untuk 5xx
  (S-HTTP-12; `defer_insert=True` -> antrean `insert_queue_for_Error Log`, lalu `save_to_db`). `bench_id` Karat =
  `conf.bench_id` atau path induk direktori sites (`/` -> `-`).
- **Scheduled Job Log** `Plain` (manifest tanpa hook).
- **Method**: `frappe.utils.scheduler.get_scheduler_status`, `activate_scheduler` (butuh `update_site_config` yang
  juga dipakai FR-CLI-10: kunci berkas + tulis atomik), `frappe.core.doctype.rq_job.rq_job.get_custom_queues`.
- Opsional: **RQ Job / RQ Worker virtual** di atas registri Karat (`serialize_job`/`serialize_worker` dengan format
  datetime ber-offset zona), dengan cek izin fail-safe (6.3).

### 7.6 Skenario difftest (nama berkas, isi, isolasi)

| Berkas | Isi singkat | Isolasi |
| --- | --- | --- |
| `read/jobs/scheduler_status.yaml` | `get_scheduler_status` Administrator, `user_limited`, `user_website`, Guest (403 not whitelisted) | shared |
| `read/jobs/rq_permissions.yaml` | `get_custom_queues` admin `[]`/limited 403; `reportview.get`/`get_count` RQ Job limited 403; admin RQ Job filter tanpa hasil `[]`, `get_count` status `deferred` `0`; `getdoc` RQ Job tidak ada `[]`; `activate_scheduler`, `execute_event`, `skip_next_execution`, `clear_error_logs`, `remove_failed_jobs` sebagai limited (403 tanpa pesan) | shared (butuh RQ Job virtual untuk langkah admin; tanpa itu langkah admin ditunda bersama S-JOB-03) |
| `read/jobs/rq_worker_limited.yaml` | `reportview.get` RQ Worker limited: oracle 200, Karat 403 `deviation: DEV-48` (fail-safe) | shared; hanya bila RQ Worker di-port |
| `read/jobs/scheduled_job_type_getdoc.yaml` | `getdoc` + `frappe.client.get` SJT All, Cron `0/5`, Cron `0 */3`, Hourly, Daily, Weekly Long, Monthly (`cron_format` `""`, `next_execution` dari `creation`); Hourly/Daily Maintenance dengan `ignore` `next_execution` (nama site); limited 403 | shared |
| `read/jobs/scheduled_job_type_list.yaml` | `reportview.get` dengan `next_execution` di fields (dibuang), filter frequency, `get_count`, sidebar `get_group_by_count` frequency; limited 403 "Insufficient Permission" | shared |
| `read/jobs/scheduled_job_log_list.yaml` | list/count SJL kosong, `getdoctype` SJL (list settings) | shared |
| `read/jobs/error_log_fingerprint.yaml` | `get_fingerprint_stats` fingerprint tak ada (GET: header `Cache-Control: private,max-age=300`; POST: tanpa header), limited 403 | shared |
| `write/jobs/error_log_seen.yaml` | insert Error Log `e2e-` (admin), `getdoc` -> `seen` 1 + `db_check` `tabError Log` (commit di GET), `reportview.get` indikator, hapus + hapus Deleted Document-nya | shared |
| `write/jobs/error_log_insert_limited.yaml` | `frappe.client.insert` Error Log sebagai limited 403; `validate` method > 140 karakter (admin) | shared |
| `write/jobs/scheduled_job_type_stop.yaml` | `savedocs` SJT `stopped` 1 lalu 0 (Version, `create_log` paksa, respons `cron_format`/`next_execution`); validasi Cron kosong/tidak sah (pesan, judul "Bad Cron Expression") lewat `frappe.client.save` | reset |
| `write/jobs/skip_next_execution.yaml` | `skip_next_execution` admin: respons doc, `cron_format` tersimpan, `last_execution`, Version | reset |
| `write/jobs/execute_event.yaml` | `execute_event` admin untuk `sync_user_settings` (Hourly Maintenance, `long`, `create_log` 1): respons echo, lalu `db_check` `settle` SJL `Complete` + `last_execution` (dimask) di kedua sisi (worker oracle dan worker Karat) | reset [GERBANG] |
| `write/jobs/error_log_clear.yaml` | `clear_error_logs` admin: `tabError Log` kosong | reset |
| `write/bulk/submit_missing_doc_error_log.yaml` | `submit_cancel_or_update_docs` 20 nama dengan nama tak ada: respons "enqueued", job gagal, Error Log `method` `frappe.desk.doctype.bulk_update.bulk_update._bulk_action` + metadata `background_job` (normalisasi) | reset (Error Log MyISAM tertinggal) |
| `write/bulk/*`, `write/delete/*`, `write/desk/workspace_widgets_admin.yaml` (ada) | dijalankan ulang dengan worker Karat asinkron; `settle` + `karat_jobs_idle`; hapus `deviation: DEV-29` di langkah yang kini sama | sesuai berkas |
| `desk/jobs_rq_job_list.yaml` | urutan request Desk saat membuka list RQ Job (onload: `get_custom_queues`, `get_scheduler_status`; `reportview.get`/`get_count`): status dan bentuk, nilai diabaikan | shared |
| `desk/jobs_scheduled_job_type_form.yaml` | urutan Desk membuka form SJT (`getdoc`, `getdoctype`) | shared |

Perkiraan: 13–17 skenario baru (7 read, 6–8 write, 2 desk), ±60–80 langkah.

### 7.7 E2E Playwright (TARGET=karat; TARGET=oracle hanya langkah baca)

- `e2e/jobs-scheduler.spec.ts` (`@M5`, Karat saja untuk langkah tulis): admin membuka list Scheduled Job Type,
  membuka `sync_user_settings`, menekan Actions > Execute -> alert "Execute Complete"; menunggu list Scheduled Job Log
  menampilkan entri `Complete`; membuka list RQ Job (bila di-port) -> job `finished`; indikator "Scheduler: Inactive"
  dan tombol "Enable Scheduler" (konfirmasi) -> indikator Active (hanya Karat; oracle dilarang).
- `e2e/error-log.spec.ts`: admin membuka Error Log `e2e-` -> indikator list berubah `Not Seen` -> `Seen`;
  tombol "Show Similar Errors" memfilter fingerprint; panel statistik terisi.
- Limited: `user_limited` membuka `/desk/scheduled-job-type` -> halaman tidak diizinkan (403 Desk).

### 7.8 Uji unit dan integrasi

- `karat-jobs::cron`: korpus golden dari croniter oracle (bagian 3.6 + ±200 kasus acak yang dibangkitkan di
  container oracle sekali, disimpan sebagai data uji), termasuk detik, tahun, `L`, `#`, OR DOM/DOW, 29 Feb, BadDate,
  BadCron, NotAlpha, `R` dalam rentang.
- `karat-jobs::sjt`: `maintenance_offset` (`oracle.localhost` 38, `karat.localhost` 34), CRON_MAP, cold start dari
  `creation`, `scheduler_interval`, Hourly vs Daily Maintenance (uji upstream `test_scheduled_job_type.py` di-port).
- `karat-jobs::queue` (Redis 6320, prefix uji): dedup (queued/started ditolak, finished/failed diganti, uji upstream
  `test_auto_job_dedup`), `at_front` (posisi), `enqueue_after_commit` (commit vs rollback, `test_enqueue_after_commit`),
  `QueueOverloaded`, lease kedaluwarsa -> antre ulang -> batas percobaan -> failed, token basi ditolak `finish`.
- `karat-jobs::execute`: retry deadlock (1 retry, jeda 1 s via jam tokio terjeda), user dipertahankan, `after_job`
  hanya sekali setelah retry (`test_async_job_retry_keeps_cleanup_context`), timeout -> failed + Error Log.
- `karat-jobs::scheduler` deterministik: dua instans scheduler + satu worker in-process, `FixedClock` dimajukan per
  tick, interleaving eksplisit (A tick, B tick, worker Start, worker selesai, tick dengan `last_execution` basi):
  invarian nol duplikat per slot; proptest urutan acak kejadian dengan seed tercetak.
- `karat-doc` (DB): SJT `validate`, `skip_next_execution`, SJL status `Start`, Error Log `onload` commit, `log_error`
  metadata `background_job`.
- **Uji hitam acceptance 3** (`crates/karat-cli/tests/scheduler_two_procs.rs` atau `scripts/acceptance-scheduler.sh`,
  bergerbang DB seperti uji integrasi): DB pribadi dari snapshot, `scheduler_tick_interval: 1`, `karat scheduler
  enable`, SJT Cron `* * * * * */2` `frappe.deferred_insert.save_to_db` `create_log` 1 (lewat `frappe.client.insert`
  admin ke `karat serve` agar `validate` jalan), 2x `karat schedule` + 2x `karat worker`, 30 s, `SIGSTOP` pemimpin 8 s
  di tengah lalu `SIGCONT` (**dikoreksi** K2: jeda 8 detik < L 10 detik tidak memicu pengalihan). Periksa: (1) tidak ada
  dua eksekusi dengan slot sama (worker mencatat baris log terstruktur `job selesai id=... slot=...`; hash job ber-id
  tetap `scheduled_job||<name>` ditimpa setiap enqueue, jadi registri finished tidak cukup), jumlah baris log = jumlah
  SJL, dan tidak ada dua `creation` SJL di jendela slot 2 detik yang sama (syarat perlu); (2) jumlah SJL `Complete` >=
  70 % slot yang lewat (toleransi start-up dan fail-over), (3) kedua proses scheduler hidup sampai akhir dan log
  memperlihatkan pengalihan pemimpin, (4) tidak ada job `failed`. Durasi ±40 s.

## 8. Perkiraan ukuran dan urutan kerja

### 8.1 Ukuran per tahap (produksi Rust di luar uji; dikalibrasi laju M4: realisasi 1,0–1,9x batas atas plan)

| Tahap | Isi | Produksi | Uji (unit + integrasi) | Skenario/spec | Agen-jam |
| --- | --- | --- | --- | --- | --- |
| J0 kontrak | `karat_core::jobs` (`EnqueueRequest`, `JobEnvelope`, `JobInfo`, trait `JobQueue`, `Ctx::enqueue` langkah 1–13), `AfterCommit::{Callback, Enqueue}`, `RequestHead::none`, `Registry::job`/`get_job`, bridge; `docs/m5/interfaces.md` bagian jobs | 400–600 | 200–300 | – | 1,0–1,5 |
| J1 cron | port croniter + golden oracle, `sjt.rs` (CRON_MAP, offset, `get_next_execution`, `get_queue_name`) | 600–800 | 400–600 (+ data golden) | – | 1,0–1,5 |
| J2 antrean + worker | `RedisJobQueue` + 6 skrip Lua, worker (lease, heartbeat, reaper, shutdown), `execute` (retry, timeout, Error Log `background_job`), `karat worker`, migrasi 4 job DEV-29, harness (worker di difftest/E2E, `karat_jobs_idle`, normalisasi) | 1.600–2.200 (+ harness 300–500) | 700–1.000 | 2–3 write ulang + `submit_missing_doc_error_log` | 2,0–3,0 |
| J3 controller + Desk | SJT `Ported` (validate, virtual `next_execution` + titik kait serializer, execute/log, `run_scheduled_job`, `execute_event`, `skip_next_execution`), Error Log penuh (+ S-HTTP-12), SJL `Plain`, `get_scheduler_status`/`activate_scheduler`/`get_custom_queues`, `update_site_config` (bersama FR-CLI-10) | 900–1.300 | 400–600 | 9–11 (read/write/desk) + 2 spec E2E | 1,5–2,5 |
| J4 scheduler + CLI | `scheduler.rs` (tick, lease pemimpin, slot atomik, inactive, manifest Unported), `karat schedule`, `karat dev` (FR-CLI-5), `karat scheduler enable/disable/pause/resume/status`, uji `FixedClock` + proptest, uji hitam acceptance 3 | 800–1.100 | 600–900 | uji hitam acceptance 3 | 1,5–2,5 |
| J5 job terjadwal | `save_to_db` (+ `insert_record`), `sync_user_settings`, `clear_expired_sessions`, `clear_notifications`, 4 NoOp terjaga, manifest + uji manifest, hapus/pecah baris stub | 500–800 | 300–500 | 2–3 (efek job lewat `execute_event` di jendela) | 1,0–1,5 |
| J6 opsional | RQ Job/RQ Worker virtual + cek izin fail-safe (DEV-48), `remove_failed_jobs`/`stop_job`/`cancel`/`delete` | 400–600 | 200–300 | 2–3 | 0,8–1,2 |
| **Jumlah** | | **±4.800–6.800** (J0–J5; +400–600 J6) | **±2.600–3.900** | **±15–20 skenario + 2 spec + 1 uji hitam** | **±8–12,5** |

Dengan faktor koreksi M4 (realisasi 1,17–1,55x waktu plan), area ini ±1,2–2,0 H kerja paralel di dalam proyeksi M5
5,1–10,1 H. Ambang "lebih dari tiga kali perkiraan" (CLAUDE.md) per FR: FR-JOB-1 (J0 + bagian J2) ±1.000 baris, FR-JOB-2
±1.800, FR-JOB-3 ±2.000.

### 8.2 Urutan kerja dan ketergantungan

1. **Gelombang 1 (awal M5, paralel)**: J0 (kontrak; menjadi syarat topik users/timeline/customize karena
   `create_contact`, `make_notification_logs`, `rebuild_for_doctype` memakai `ctx.enqueue`) dan J1 (cron, tanpa
   ketergantungan). DEV-46 (keputusan Gate 2) tidak bersinggungan.
2. **Gelombang 2**: J2 (antrean + worker + harness). Setelah J2 masuk, semua skenario lama yang menyentuh job
   (`write/delete/*`, `write/bulk/*`, `workspace_widgets_admin`) dijalankan dengan worker; DEV-29 dipersempit pada
   commit yang sama. Topik lain boleh meng-enqueue sejak J0 (antrean `Inline` sementara untuk uji unit:
   `karat_jobs::testing::drain`).
3. **Gelombang 3 (paralel)**: J3 (controller + Desk + skenario) dan J4 (scheduler + CLI + acceptance 3), keduanya di
   atas J1/J2; J4 butuh SJT `execute` dari J3 untuk uji hitam, jadi J4 menulis loop scheduler + uji `FixedClock` lebih
   dulu dan menyambung uji hitam setelah J3.
4. **Gelombang 4**: J5 (job terjadwal + stub), J6 opsional; skenario `execute_event`/`skip_next_execution`/
   `clear_error_logs` dijalankan di jendela gerbang (isolasi `reset`).

### 8.3 Pertanyaan untuk perencana/user (dengan default)

- **P1** FR-CLI-1 (`karat worker`, `karat schedule`) tercatat M6 di SPEC (`SPEC.md:381`, `:387`), tetapi acceptance 3
  M5 butuh dua proses scheduler. Default: tarik `worker`/`schedule` ke M5 (biaya kecil setelah `karat dev`), catat
  di keputusan plan; alternatif: acceptance 3 diuji dengan dua proses `karat dev`.
- **P2** Harness: `karat worker` terpisah (default, mirip topologi oracle) atau `karat serve --with-worker`.
- **P3** DEV-47 at-least-once (job yang ditinggalkan diulang, maks 3) menggantikan perilaku oracle (gagal tanpa
  ulang). Default: ikuti SPEC FR-JOB-2.
- **P4** DEV-48 fail-safe izin DocType virtual RQ Worker/RQ Job (bug keamanan oracle, 6.3) bila J6 dikerjakan; masuk
  daftar GHSA. Default: fail-safe.
- **P5** `redis_queue` produksi: Redis terpisah `noeviction` (default rekomendasi) vs tetap 6320 `allkeys-lru` di dev/CI.
- **P6** S-BOOT-18 (`check_for_update`) dijangkar ulang ke M6 atau di-port NoOp terjaga di M5. Default: NoOp terjaga
  (hasil sama dengan oracle yang scheduler-nya mati, `has_app_updates` `false`) dan baris S-BOOT-18 dihapus.
- **Q2** (pilot, `SPEC.md:705`): default SPEC (tidak ada pilot); job M5 diuji dengan DocType fixture generik dan job
  bawaan frappe.

### 8.4 Risiko

- Perubahan sinkron -> asinkron menyentuh skenario M3/M4 yang lulus berkat DEV-29 (waktu, urutan realtime): butuh
  `karat_jobs_idle` dan beberapa `settle` tambahan; risiko flake H9 di CI gerbang (mitigasi: `--burst` di uji, worker
  konkurensi 1 di harness).
- Uji hitam multi-proses berbasis waktu nyata (±40 s) bisa flaky di server bersama layanan produksi; invarian keras
  hanya "nol duplikat", jumlah eksekusi bertoleransi; uji `FixedClock` memikul determinisme.
- Redis `allkeys-lru` tanpa persistensi: kehilangan job saat restart container (dev) tidak terdeteksi.
- At-least-once memperkenalkan eksekusi ganda job non-idempoten saat worker mati (DEV-47); jendela kecil.
- Anggaran CI 45 menit: +1 uji hitam (±40 s) + ±15 skenario; masih di dalam bila tugas optimasi CI M5 berjalan.

## 9. Lampiran: jejak riset

- Skrip probe kecil di `/tmp/claude-1001/s/655688306844/scratchpad/m5-plan/jobs/` (`console1.py`, `console2.py`,
  `console3.py`, `cron_probe.py` + `cron_probe.out`, pembantu curl `oc.sh`/`oq.sh`/`login.sh`); keluaran mentah,
  cookie, dan binary sudah dihapus, isi penting disalin ke bagian 3. Scratch bisa hilang saat reboot.
- Keadaan oracle sesudah riset (dicek MariaDB): `tabError Log` 0, `tabDeleted Document` 0, `tabScheduled Job Type`
  `max(modified)` tetap 2026-12-07, `last_execution` NULL semua, Version SJT 0, `enable_scheduler` 0,
  `tabScheduled Job Log` 0. Sesi `Administrator`, `user_limited`, `user_website` di-logout. Karat pribadi
  (`karat_m5r4`, port 18794) dihentikan; DB dan user MariaDB di-drop, `var/sites-karat_m5r4` dihapus,
  `flush_karat_redis karat_m5r4` (20 kunci).
- Dokumen oracle yang dibuat lalu dihapus: Error Log `2gcohtha4i` (`research-m5-el-2`), Deleted Document `2sg92qbn7v`;
  sisa percobaan pertama Deleted Document `mogn0j3qr9` (Error Log `mkr7t32gd3`) ikut dihapus. Tidak ada DDL, tidak ada
  User/Role/System Settings yang diubah, scheduler oracle tidak disentuh, Redis oracle tidak dibaca maupun ditulis.

## Catatan koreksi (13 Des 2026, revisi 1 rencana M5)

Klaim di atas yang terbukti salah saat review independen rencana (`docs/m5/plan.md` bagian "Riwayat revisi", revisi 1).
Teks asli dibiarkan; penanda "dikoreksi" menunjuk ke butir di bawah.

- **K1 (bagian 2.3 dan 2.4, `run_scheduled_job` saat maintenance):** `raise frappe.InReadOnlyMode("Scheduled jobs can't
  run in maintenance mode.")` berada **di luar** `try`
  (`core/doctype/scheduled_job_type/scheduled_job_type.py:214-221`). Exception itu merambat ke `execute_job`
  (`utils/background_jobs.py:362-368`). Di sana worker rollback, menjalankan `frappe.log_error(title=method_name)`
  (Error Log dengan metadata `background_job`, `scheduled: true`, `job_type`), commit, lalu raise, sehingga job
  berstatus failed. Yang hanya dicetak adalah exception dari `execute()` di dalam `try`. Rencana: S11.
- **K2 (bagian 7.8, uji hitam acceptance 3):** dengan `scheduler_tick_interval: 1`, lease `L = max(3 × tick, 10 s)` = 10
  detik. `SIGSTOP` 8 detik (atau detik 12 sampai 20 di `acceptance.md` 5.1) lebih pendek dari L: lease terakhir yang
  diperpanjang sekitar detik 12 baru habis sekitar detik 22, sehingga pengalihan tidak pernah terjadi dan butir (3) "log
  memperlihatkan pengalihan" gagal atau lulus kosong. Desain pengganti: `docs/m5/plan.md` M5-D2 (3), yaitu durasi 40
  detik, `SIGSTOP` di detik 8, `SIGCONT` di detik 22, I0 pengalihan wajib, dan I2 per slot dengan pengecualian slot
  gabung.
- **K3 (bagian 6 butir 2, "proses kedua tetap hidup sebagai cadangan ... bukan DEV"):** perilaku proses CLI terlihat
  operator. `bench schedule` kedua keluar segera (exit 0) karena FileLock non-blocking (`utils/scheduler.py:35-53`).
  Karat mencatatnya sebagai DEV-53 (diminta SPEC FR-JOB-3 dan acceptance 3). `CroniterBadDateError` menjadi DEV-52,
  karena upstream menghentikan sisa SJT site pada tick itu (`scheduler.py:111-150`).
- **K4 (bagian 1, tabel sumber):** `defer_enqueue_after_commit` dipakai di luar test oleh
  `desk/page/setup_wizard/setup_wizard.py:218` (wilayah M6; tidak memengaruhi M5).
