-- reap: a job whose lease has expired (the worker is dead or stuck without a heartbeat) is requeued at the front of the
-- queue up to `job_max_attempts`, then `failed` "AbandonedJobError" (DEV-47, SPEC FR-JOB-2 at-least-once, M5-D9 c).
-- Upstream (rq StartedJobRegistry.cleanup) moves such a job straight to FailedJobRegistry without a retry.
-- An envelope with a smaller `max_attempts` uses that limit: 1 = `failed` at once like rq, for a job that is not safe to
-- repeat. The limit of an unreadable envelope is unknown, so it is not repeated either.
-- A started entry whose job is no longer `started` (finished, overwritten by another enqueue, deleted) is only dropped.
--
-- ARGV: 1 prefix, 2 now (ms epoch), 3 attempt limit, 4 exc_info for abandoned jobs, 5.. queues.
-- Result: {list of requeued ids, flat list {id, envelope} of the jobs that became failed}.

-- G3D-1 (K-M5-53, same as finish.lua): a scheduled job (its sched_* fields are written by the enqueue_scheduled script)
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
local function limit(jk, max)
  local ok, env = pcall(cjson.decode, redis.call('HGET', jk, 'envelope') or '')
  if not ok or type(env) ~= 'table' then
    return 1
  end
  if type(env.max_attempts) == 'number' then
    return math.min(max, env.max_attempts)
  end
  return max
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
      if attempts < limit(jk, max) then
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
