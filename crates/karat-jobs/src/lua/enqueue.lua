-- enqueue: port of RQ 2.6.1 Queue._enqueue_job + Queue.push_job_id (rq/queue.py), called by RedisJobQueue::push
-- (frappe/utils/background_jobs.py:enqueue step 12, q.enqueue_call). No dedup or queue size check: run_enqueue already
-- did both when frappe.enqueue was called (M5-D9 b).
--
-- The job hash is overwritten like Job.create + Job.save (same job_id without deduplicate = overwritten hash, V1), with
-- status `queued`, then the id is pushed to the queue (RPUSH; at_front: LPUSH). An id that is already in the queue is
-- pushed again like RQ's push_job_id, so a worker may run it twice (rq/queue.py:dequeue_any does not check the job
-- status).
--
-- The first write must be a denyoom command (HSET), so that a full Redis (`maxmemory`, `noeviction`) rejects the script
-- before it has any effect (G2A-4, M5-D9 e "enqueue while Redis is OOM = error"): a script without a shebang is checked
-- for deny-oom lazily at its first write, and PERSIST/HDEL are not denyoom, so the old order (PERSIST first) got past
-- OOM. Upstream RQ writes through HSET/RPUSH (a pipeline), which OOM rejects. The order HSET, HDEL, PERSIST is equivalent
-- to the old one: a field deleted by HDEL is not written by HSET, and HSET does not touch the TTL.
--
-- The sched_* fields (slot marker of a scheduled job, G3D-1) are dropped: only the enqueue_scheduled script sets them
-- after the push, so the same job enqueued in the ordinary way (execute_event, dedup of frappe.enqueue) does not mark a
-- slot key.
--
-- ARGV: 1 prefix `<db>|karat:jobs:`, 2 id, 3 queue, 4 at_front ('1'/'0'), 5 envelope JSON, 6 now (ms epoch),
--       7 result_ttl (seconds), 8 failure_ttl (seconds), 9.. all queue names (registries to clean).
-- Result: queue length after the push.
local p, id, q = ARGV[1], ARGV[2], ARGV[3]
local jk = p .. 'job:' .. id
redis.call('HSET', jk, 'envelope', ARGV[5], 'status', 'queued', 'queue', q, 'created_at', ARGV[6],
  'enqueued_at', ARGV[6], 'attempts', '0', 'result_ttl', ARGV[7], 'failure_ttl', ARGV[8])
redis.call('HDEL', jk, 'lease_token', 'worker', 'started_at', 'ended_at', 'exc_info', 'sched_slot_key', 'sched_slot',
  'sched_ended_key')
redis.call('PERSIST', jk)
for i = 9, #ARGV do
  redis.call('ZREM', p .. 'finished:' .. ARGV[i], id)
  redis.call('ZREM', p .. 'failed:' .. ARGV[i], id)
end
local qk = p .. 'q:' .. q
if ARGV[4] == '1' then
  return redis.call('LPUSH', qk, id)
end
return redis.call('RPUSH', qk, id)
