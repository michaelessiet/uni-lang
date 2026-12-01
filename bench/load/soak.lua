-- wrk script for the soak tests: cycles through the server's routes, and every 50th request
-- asks for the connection to close, so connections come and go as well. SOAK_PATHS in the
-- environment replaces the list of paths (comma-separated; a path starting with "POST " is a
-- POST with a JSON body).
local paths = {}
for p in string.gmatch(os.getenv("SOAK_PATHS") or "/plaintext,POST /echo,/sleep,/stream", "([^,]+)") do
  table.insert(paths, p)
end
local body = '{"id":7,"name":"Ada","tags":["a","b"],"nested":{"x":1.5}}'
local n = 0

request = function()
  n = n + 1
  local p = paths[(n % #paths) + 1]
  local headers = {}
  if n % 50 == 0 then headers["Connection"] = "close" end
  if string.sub(p, 1, 5) == "POST " then
    headers["Content-Type"] = "application/json"
    return wrk.format("POST", string.sub(p, 6), headers, body)
  end
  return wrk.format("GET", p, headers)
end

done = function(summary, latency, requests)
  local errors = summary.errors.connect + summary.errors.read + summary.errors.write
    + summary.errors.status + summary.errors.timeout
  io.write(string.format("RESULT rps=%.1f p50=%.3f p99=%.3f p999=%.3f errors=%d timeouts=%d requests=%d\n",
    summary.requests / (summary.duration / 1e6),
    latency:percentile(50) / 1000, latency:percentile(99) / 1000, latency:percentile(99.9) / 1000,
    errors, summary.errors.timeout, summary.requests))
end
