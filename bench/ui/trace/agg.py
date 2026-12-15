# The UNI_UI_TRACE=1 lines of a run (a file of standard error), by step: how many, the median
# and 95th percentile after the first five, and the first. python3 -I agg.py trace.txt
import sys, statistics, collections
d = collections.defaultdict(list); det = {}
for line in open(sys.argv[1]):
    if not line.startswith('ui-trace '): continue
    p = line.split(); d[p[1]].append(int(p[2][:-2])); det[p[1]] = ' '.join(p[4:])
for k, v in d.items():
    v2 = sorted(v[5:] or v)
    print(f"{k:12s} n={len(v):4d} median {statistics.median(v2)/1000:7.3f} ms  p95 {v2[int(len(v2)*.95)]/1000:7.3f} ms  first {v[0]/1000:7.3f} ms  {det[k][:150]}")
