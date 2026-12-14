-- enqueue: port RQ 2.6.1 Queue._enqueue_job + Queue.push_job_id (rq/queue.py), dipanggil RedisJobQueue::push
-- (frappe/utils/background_jobs.py:enqueue langkah 12, q.enqueue_call). Tanpa cek dedup/ukuran antrean: keduanya
-- sudah diperiksa run_enqueue saat frappe.enqueue dipanggil (M5-D9 b).
--
-- Hash job ditimpa seperti Job.create + Job.save (job_id sama tanpa deduplicate = hash ditimpa, V1), status
-- `queued`, lalu id didorong ke antrean (RPUSH; at_front: LPUSH). id yang sudah ada di antrean didorong lagi seperti
-- push_job_id RQ, jadi worker bisa menjalankannya dua kali (rq/queue.py:dequeue_any tidak memeriksa status job).
--
-- ARGV: 1 prefix `<db>|karat:jobs:`, 2 id, 3 antrean, 4 at_front ('1'/'0'), 5 envelope JSON, 6 sekarang (ms epoch),
--       7 result_ttl (detik), 8 failure_ttl (detik), 9.. semua nama antrean (registri yang dibersihkan).
-- Hasil: panjang antrean sesudah push.
local p, id, q = ARGV[1], ARGV[2], ARGV[3]
local jk = p .. 'job:' .. id
redis.call('PERSIST', jk)
redis.call('HDEL', jk, 'lease_token', 'worker', 'started_at', 'ended_at', 'exc_info')
redis.call('HSET', jk, 'envelope', ARGV[5], 'status', 'queued', 'queue', q, 'created_at', ARGV[6],
  'enqueued_at', ARGV[6], 'attempts', '0', 'result_ttl', ARGV[7], 'failure_ttl', ARGV[8])
for i = 9, #ARGV do
  redis.call('ZREM', p .. 'finished:' .. ARGV[i], id)
  redis.call('ZREM', p .. 'failed:' .. ARGV[i], id)
end
local qk = p .. 'q:' .. q
if ARGV[4] == '1' then
  return redis.call('LPUSH', qk, id)
end
return redis.call('RPUSH', qk, id)
