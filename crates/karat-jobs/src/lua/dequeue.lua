-- dequeue: padanan RQ 2.6.1 Queue.dequeue_any (rq/queue.py) + StartedJobRegistry, dengan lease (visibility timeout,
-- SPEC FR-JOB-2, M5-D9 c; DEV-47). Antrean dicoba berurutan (urutan = prioritas, seperti LPOP multi-kunci RQ); id
-- yang hash-nya sudah tidak ada dilewati diam-diam (NoSuchJobError: continue). Status job tidak diperiksa, sama dengan
-- RQ: id ganda di antrean dijalankan lagi.
--
-- ARGV: 1 prefix, 2 sekarang (ms epoch), 3 lease (ms), 4 token lease, 5 nama worker, 6.. antrean berurutan.
-- Hasil: {id, antrean, envelope, attempts} atau false bila semua antrean kosong.
local p, now, lease = ARGV[1], tonumber(ARGV[2]), tonumber(ARGV[3])
for i = 6, #ARGV do
  local q = ARGV[i]
  local qk = p .. 'q:' .. q
  while true do
    local id = redis.call('LPOP', qk)
    if not id then
      break
    end
    local jk = p .. 'job:' .. id
    local env = redis.call('HGET', jk, 'envelope')
    if env then
      redis.call('PERSIST', jk)
      local attempts = redis.call('HINCRBY', jk, 'attempts', 1)
      redis.call('HSET', jk, 'status', 'started', 'started_at', ARGV[2], 'lease_token', ARGV[4], 'worker', ARGV[5])
      redis.call('ZADD', p .. 'started:' .. q, now + lease, id)
      return {id, q, env, attempts}
    end
  end
end
return false
