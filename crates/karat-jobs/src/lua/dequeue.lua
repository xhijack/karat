-- dequeue: counterpart of RQ 2.6.1 Queue.dequeue_any (rq/queue.py) + StartedJobRegistry, with a lease (visibility
-- timeout, SPEC FR-JOB-2, M5-D9 c; DEV-47). Queues are tried in order (the order is the priority, like RQ's multi-key
-- LPOP); an id whose hash no longer exists is skipped silently (NoSuchJobError: continue). The job status is not checked,
-- as in RQ: an id that is in the queue twice runs again.
--
-- ARGV: 1 prefix, 2 now (ms epoch), 3 lease (ms), 4 lease token, 5 worker name, 6.. queues in order.
-- Result: {id, queue, envelope, attempts}, or false when every queue is empty.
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
