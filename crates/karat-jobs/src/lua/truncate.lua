-- truncate: counterpart of frappe/utils/background_jobs.py:truncate_failed_registry (the default on_failure of enqueue):
-- `limit = (conf.rq_failed_jobs_limit or RQ_FAILED_JOBS_LIMIT) - 1`, then for every queue
-- `fail_registry.get_job_ids()[limit:]` (ascending score) is deleted together with its job hashes. RQ 2.6.1's
-- `get_job_ids` calls `cleanup()` first (`cleanup=True` by default; `FailedJobRegistry.cleanup`: `zremrangebyscore(key,
-- 0, now)`), so expired entries leave the registry before counting and do not use up `limit` (their job hashes are
-- already gone through the TTL). Karat scores are in ms epoch; a failed job without expiry has the score +inf
-- (finish.lua), equal to RQ's negative score that `cleanup` does not touch. The upstream quirk is replicated: what gets
-- dropped is the entries with the highest score (expiry), that is the newest failed jobs. Per site (upstream RQ queues
-- are shared by all sites of a bench).
--
-- ARGV: 1 prefix, 2 limit-1 (first index to drop), 3 now (ms epoch), 4.. all queue names.
-- Result: number of jobs dropped (without the expired entries that were only cleaned up).
local p, from, now = ARGV[1], tonumber(ARGV[2]), ARGV[3]
local n = 0
for i = 4, #ARGV do
  local reg = p .. 'failed:' .. ARGV[i]
  redis.call('ZREMRANGEBYSCORE', reg, 0, now)
  local ids = redis.call('ZRANGE', reg, from, -1)
  for _, id in ipairs(ids) do
    redis.call('ZREM', reg, id)
    redis.call('DEL', p .. 'job:' .. id)
    n = n + 1
  end
end
return n
