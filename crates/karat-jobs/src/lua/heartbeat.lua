-- heartbeat: perpanjang lease job yang sedang berjalan (padanan StartedJobRegistry heartbeat RQ, M5-D9 c), hanya bila
-- token lease masih milik worker ini (lease yang sudah diambil reaper atau ditimpa enqueue ulang tidak diperpanjang).
--
-- ARGV: 1 prefix, 2 id, 3 antrean, 4 token lease, 5 sekarang (ms epoch), 6 lease (ms). Hasil: 1 diperpanjang, 0 tidak.
local jk = ARGV[1] .. 'job:' .. ARGV[2]
if redis.call('HGET', jk, 'lease_token') ~= ARGV[4] then
  return 0
end
redis.call('ZADD', ARGV[1] .. 'started:' .. ARGV[3], tonumber(ARGV[5]) + tonumber(ARGV[6]), ARGV[2])
return 1
