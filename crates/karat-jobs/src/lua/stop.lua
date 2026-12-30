-- stop: end a running job at a user's request (counterpart of RQ `send_stop_job_command` and `Worker.handle_job_failure`
-- of a stopped job: status `stopped`, FailedJobRegistry with failure_ttl). The lease token moves to `stopped_token`: the
-- worker that holds it learns from its next heartbeat that it must drop the job. A job enqueued again under the same id
-- gets another token, so that run is not affected.
--
-- ARGV: 1 prefix, 2 id, 3 now (ms epoch), 4 exc_info. Result: 1 stopped, 0 the job is not running.

-- G3D-1 (K-M5-53, same as finish.lua): a scheduled job (its sched_* fields are written by the enqueue_scheduled script)
-- that ends marks its slot key as `<slot>:<n>`, n = INCR of the end counter.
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
local p, id, now = ARGV[1], ARGV[2], tonumber(ARGV[3])
local jk = p .. 'job:' .. id
local f = redis.call('HMGET', jk, 'status', 'queue', 'lease_token', 'failure_ttl')
local status, q, token = f[1], f[2], f[3]
if status ~= 'started' or not q or not token then
  return 0
end
local ttl = tonumber(f[4] or '604800') or 604800
redis.call('HSET', jk, 'status', 'stopped', 'ended_at', ARGV[3], 'exc_info', ARGV[4], 'stopped_token', token)
redis.call('HDEL', jk, 'lease_token')
redis.call('ZREM', p .. 'started:' .. q, id)
sched_end(jk)
local reg = p .. 'failed:' .. q
if ttl > 0 then
  redis.call('EXPIRE', jk, ttl)
  redis.call('ZADD', reg, now + ttl * 1000, id)
else
  redis.call('ZADD', reg, '+inf', id)
end
return 1
