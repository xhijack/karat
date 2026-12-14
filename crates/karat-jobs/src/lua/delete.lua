-- delete: padanan RQ Job.delete(remove_from_queue=True) (rq/job.py): hash job dihapus, id dibuang dari antrean dan
-- semua registri. Dipakai dedup frappe.enqueue (job selesai/gagal dihapus lalu di-enqueue ulang, rq#793) dan
-- truncate_failed_registry.
--
-- ARGV: 1 prefix, 2 id, 3.. semua nama antrean. Hasil: 1.
local p, id = ARGV[1], ARGV[2]
redis.call('DEL', p .. 'job:' .. id)
for i = 3, #ARGV do
  local q = ARGV[i]
  redis.call('LREM', p .. 'q:' .. q, 0, id)
  redis.call('ZREM', p .. 'started:' .. q, id)
  redis.call('ZREM', p .. 'finished:' .. q, id)
  redis.call('ZREM', p .. 'failed:' .. q, id)
end
return 1
