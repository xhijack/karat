-- delete: counterpart of RQ Job.delete(remove_from_queue=True) (rq/job.py): the job hash is deleted, the id is dropped
-- from the queue and from every registry. Used by the dedup of frappe.enqueue (a finished/failed job is deleted and then
-- enqueued again, rq#793) and by truncate_failed_registry.
--
-- ARGV: 1 prefix, 2 id, 3.. all queue names. Result: 1.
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
