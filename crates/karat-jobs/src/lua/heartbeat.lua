-- heartbeat: extend the lease of a running job (counterpart of RQ's StartedJobRegistry heartbeat, M5-D9 c), only while
-- the lease token still belongs to this worker (a lease taken by the reaper or overwritten by another enqueue is not
-- extended).
--
-- ARGV: 1 prefix, 2 id, 3 queue, 4 lease token, 5 now (ms epoch), 6 lease (ms).
-- Result: 1 extended, 0 not, 2 a user stopped the job (stop.lua).
local jk = ARGV[1] .. 'job:' .. ARGV[2]
local f = redis.call('HMGET', jk, 'lease_token', 'stopped_token')
if f[1] ~= ARGV[4] then
  return f[2] == ARGV[4] and 2 or 0
end
redis.call('ZADD', ARGV[1] .. 'started:' .. ARGV[3], tonumber(ARGV[5]) + tonumber(ARGV[6]), ARGV[2])
return 1
