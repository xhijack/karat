-- reap: job yang lease-nya kedaluwarsa (worker mati atau macet tanpa heartbeat) diantre ulang di depan antrean sampai
-- `job_max_attempts`, lalu `failed` "AbandonedJobError" (DEV-47, SPEC FR-JOB-2 at-least-once, M5-D9 c). Upstream
-- (rq StartedJobRegistry.cleanup) langsung memindahkan job seperti itu ke FailedJobRegistry tanpa ulang.
-- Entri started yang job-nya sudah tidak `started` (selesai, ditimpa enqueue ulang, dihapus) hanya dibuang.
--
-- ARGV: 1 prefix, 2 sekarang (ms epoch), 3 batas percobaan, 4 exc_info abandon, 5.. antrean.
-- Hasil: {daftar id diantre ulang, daftar datar {id, envelope} yang menjadi failed}.

-- G3D-1 (K-M5-53, sama dengan finish.lua): job terjadwal (field sched_* ditulis skrip enqueue_scheduled) yang berakhir
-- menandai kunci slotnya `<slot>:<n>`, n = INCR penghitung akhir. Scheduler hanya menolak slot yang sama bila n lebih
-- besar dari penghitung yang dibacanya sebelum keadaan DB (pandangan last_execution basi). Kunci slot yang sudah
-- berganti slot atau hilang (restore) tidak disentuh; TTL kunci dipertahankan.
local function sched_end(jk)
  local f = redis.call('HMGET', jk, 'sched_slot_key', 'sched_slot', 'sched_ended_key')
  local sk, slot, ek = f[1], f[2], f[3]
  if not (sk and slot and ek) then
    return
  end
  local cur = redis.call('GET', sk)
  if not cur or string.match(cur, '^%-?%d+') ~= slot then
    return
  end
  local n = redis.call('INCR', ek)
  local pttl = redis.call('PTTL', sk)
  if pttl > 0 then
    redis.call('SET', sk, slot .. ':' .. n, 'PX', pttl)
  else
    redis.call('SET', sk, slot .. ':' .. n)
  end
end
local p, now, max = ARGV[1], tonumber(ARGV[2]), tonumber(ARGV[3])
local requeued, failed = {}, {}
for i = 5, #ARGV do
  local q = ARGV[i]
  local sk = p .. 'started:' .. q
  local ids = redis.call('ZRANGEBYSCORE', sk, '-inf', now)
  for _, id in ipairs(ids) do
    redis.call('ZREM', sk, id)
    local jk = p .. 'job:' .. id
    if redis.call('HGET', jk, 'status') == 'started' then
      local attempts = tonumber(redis.call('HGET', jk, 'attempts') or '0') or 0
      redis.call('HDEL', jk, 'lease_token', 'worker')
      if attempts < max then
        redis.call('HSET', jk, 'status', 'queued')
        redis.call('LPUSH', p .. 'q:' .. q, id)
        table.insert(requeued, id)
      else
        local ttl = tonumber(redis.call('HGET', jk, 'failure_ttl') or '604800') or 604800
        redis.call('HSET', jk, 'status', 'failed', 'ended_at', ARGV[2], 'exc_info', ARGV[4])
        sched_end(jk)
        local reg = p .. 'failed:' .. q
        if ttl > 0 then
          redis.call('EXPIRE', jk, ttl)
          redis.call('ZADD', reg, now + ttl * 1000, id)
        else
          redis.call('ZADD', reg, '+inf', id)
        end
        table.insert(failed, id)
        table.insert(failed, redis.call('HGET', jk, 'envelope') or '')
      end
    end
  end
end
return {requeued, failed}
