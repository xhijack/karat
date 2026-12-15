-- truncate: padanan frappe/utils/background_jobs.py:truncate_failed_registry (on_failure bawaan enqueue):
-- `limit = (conf.rq_failed_jobs_limit or RQ_FAILED_JOBS_LIMIT) - 1`, lalu untuk setiap antrean
-- `fail_registry.get_job_ids()[limit:]` (urut skor naik) dihapus beserta hash job-nya. `get_job_ids` RQ 2.6.1
-- memanggil `cleanup()` lebih dulu (`cleanup=True` bawaan; `FailedJobRegistry.cleanup`: `zremrangebyscore(key, 0,
-- now)`), jadi entri yang sudah kedaluwarsa dibuang dari registri sebelum dihitung dan tidak memakan jatah `limit`
-- (hash job-nya sudah hilang lewat TTL). Skor Karat dalam ms epoch; job gagal tanpa kedaluwarsa berskor +inf
-- (finish.lua), sama dengan skor negatif RQ yang tidak tersentuh `cleanup`. Quirk upstream ditiru: yang dibuang
-- adalah entri berskor (kedaluwarsa) terbesar, yaitu job gagal terbaru. Per site (antrean RQ upstream dibagi semua
-- site bench).
--
-- ARGV: 1 prefix, 2 limit-1 (indeks pertama yang dibuang), 3 sekarang (ms epoch), 4.. semua nama antrean.
-- Hasil: jumlah job dibuang (tanpa entri kedaluwarsa yang hanya dibersihkan).
local p, from, now = ARGV[1], tonumber(ARGV[2]), ARGV[3]
local n = 0
for i = 4, #ARGV do
  local reg = p .. 'failed:' .. ARGV[i]
  redis.call('ZREMRANGEBYSCORE', reg, 0, now)
  local ids = redis.call('ZRANGE', reg, from, -1)
  for _, id in ipairs(ids) do
    redis.call('ZREM', reg, id)
    redis.call('DEL', p .. 'job:' .. id)
    n = n + 1
  end
end
return n
