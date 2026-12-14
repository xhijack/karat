-- finish: akhiri job bertoken (padanan RQ Worker.handle_job_success / handle_job_failure: FinishedJobRegistry dengan
-- result_ttl, FailedJobRegistry dengan failure_ttl; M5-D9 c). Token lease wajib cocok: worker lambat yang lease-nya
-- sudah diambil reaper (atau job-nya ditimpa enqueue ulang) tidak boleh menimpa status (token basi ditolak).
--
-- result_ttl 0 = job dihapus segera, negatif = tanpa kedaluwarsa (semantik result_ttl RQ). Entri registri yang sudah
-- kedaluwarsa dibuang (BaseRegistry.cleanup).
--
-- ARGV: 1 prefix, 2 id, 3 antrean, 4 token lease, 5 sukses ('1'/'0'), 6 sekarang (ms epoch), 7 exc_info.
-- Hasil: 1 selesai dicatat, 0 token basi.
local p, id, q = ARGV[1], ARGV[2], ARGV[3]
local now = tonumber(ARGV[6])
local jk = p .. 'job:' .. id
if redis.call('HGET', jk, 'lease_token') ~= ARGV[4] then
  return 0
end
redis.call('ZREM', p .. 'started:' .. q, id)
redis.call('HDEL', jk, 'lease_token')
local reg, ttl
if ARGV[5] == '1' then
  ttl = tonumber(redis.call('HGET', jk, 'result_ttl') or '600') or 600
  redis.call('HSET', jk, 'status', 'finished', 'ended_at', ARGV[6])
  reg = p .. 'finished:' .. q
else
  ttl = tonumber(redis.call('HGET', jk, 'failure_ttl') or '604800') or 604800
  redis.call('HSET', jk, 'status', 'failed', 'ended_at', ARGV[6], 'exc_info', ARGV[7])
  reg = p .. 'failed:' .. q
end
redis.call('ZREMRANGEBYSCORE', reg, '-inf', '(' .. now)
if ttl == 0 then
  redis.call('DEL', jk)
elseif ttl > 0 then
  redis.call('EXPIRE', jk, ttl)
  redis.call('ZADD', reg, now + ttl * 1000, id)
else
  redis.call('PERSIST', jk)
  redis.call('ZADD', reg, '+inf', id)
end
return 1
