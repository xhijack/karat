-- finish: end a job that has a token (counterpart of RQ Worker.handle_job_success / handle_job_failure:
-- FinishedJobRegistry with result_ttl, FailedJobRegistry with failure_ttl; M5-D9 c). The lease token must match: a slow
-- worker whose lease was already taken by the reaper (or whose job was overwritten by another enqueue) must not overwrite
-- the status (a stale token is rejected).
--
-- result_ttl 0 = the job is deleted at once, negative = no expiry (RQ's result_ttl semantics). Expired registry entries
-- are dropped (BaseRegistry.cleanup).
--
-- ARGV: 1 prefix, 2 id, 3 queue, 4 lease token, 5 success ('1'/'0'), 6 now (ms epoch), 7 exc_info.
-- Result: 1 end recorded, 0 stale token.

-- G3D-1 (K-M5-53, same as reap.lua): a scheduled job (its sched_* fields are written by the enqueue_scheduled script)
-- that ends marks its slot key as `<slot>:<n>`, n = INCR of the end counter. The scheduler rejects the same slot only
-- when n is greater than the counter it read before the DB state (a stale view of last_execution). A slot key that has
-- moved to another slot or is gone (restore) is not touched; the TTL of the key is kept.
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
sched_end(jk)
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
