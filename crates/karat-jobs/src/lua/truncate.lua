-- truncate: padanan frappe/utils/background_jobs.py:truncate_failed_registry (on_failure bawaan enqueue):
-- `limit = (conf.rq_failed_jobs_limit or RQ_FAILED_JOBS_LIMIT) - 1`, lalu untuk setiap antrean
-- `fail_registry.get_job_ids()[limit:]` (urut skor naik) dihapus beserta hash job-nya. Quirk upstream ditiru: yang
-- dibuang adalah entri berskor (kedaluwarsa) terbesar, yaitu job gagal terbaru. Per site (antrean RQ upstream dibagi
-- semua site bench).
--
-- ARGV: 1 prefix, 2 limit-1 (indeks pertama yang dibuang), 3.. semua nama antrean. Hasil: jumlah job dibuang.
local p, from = ARGV[1], tonumber(ARGV[2])
local n = 0
for i = 3, #ARGV do
  local reg = p .. 'failed:' .. ARGV[i]
  local ids = redis.call('ZRANGE', reg, from, -1)
  for _, id in ipairs(ids) do
    redis.call('ZREM', reg, id)
    redis.call('DEL', p .. 'job:' .. id)
    n = n + 1
  end
end
return n
