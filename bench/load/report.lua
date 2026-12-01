-- wrk script: prints one machine-readable line after the run, with p99.9, which
-- `wrk --latency` leaves out. WRK_METHOD, WRK_BODY and WRK_CLOSE in the environment
-- change the request.
local method = os.getenv("WRK_METHOD")
local body = os.getenv("WRK_BODY")
if method then wrk.method = method end
if body then
  wrk.body = body
  wrk.headers["Content-Type"] = "application/json"
end
if os.getenv("WRK_CLOSE") then wrk.headers["Connection"] = "close" end

done = function(summary, latency, requests)
  local errors = summary.errors.connect + summary.errors.read + summary.errors.write
    + summary.errors.status + summary.errors.timeout
  io.write(string.format("RESULT rps=%.1f p50=%.3f p99=%.3f p999=%.3f errors=%d timeouts=%d requests=%d\n",
    summary.requests / (summary.duration / 1e6),
    latency:percentile(50) / 1000, latency:percentile(99) / 1000, latency:percentile(99.9) / 1000,
    errors, summary.errors.timeout, summary.requests))
end
