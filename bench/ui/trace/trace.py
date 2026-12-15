# The steps of starting a ui program, timed: runs PROGRAM RUNS times with UNI_UI_TRACE=1 (and
# NAME=VALUE ...), and prints each step's median duration and the median time from just before
# the program was started to the end of the step. python3 -I trace.py ./list 7 UNI_UI_HEADLESS=1
import os, sys, time, statistics, subprocess, resource
prog = sys.argv[1]; runs = int(sys.argv[2]); extra = dict(a.split('=',1) for a in sys.argv[3:])
env = dict(os.environ, UNI_UI_TRACE='1', **extra)
steps = {}; order = []; totals = []; rss = []
for r in range(runs):
    t0 = time.time_ns() // 1000
    p = subprocess.Popen([prog], env=env, stderr=subprocess.PIPE, stdout=subprocess.DEVNULL, text=True)
    _, err = p.communicate()
    t1 = time.time_ns() // 1000
    ru = resource.getrusage(resource.RUSAGE_CHILDREN)
    rss.append(ru.ru_maxrss)
    totals.append((t1 - t0) / 1000)
    seen = {}
    for line in err.splitlines():
        if not line.startswith('ui-trace '): continue
        parts = line.split()
        name = parts[1]; us = int(parts[2][:-2]); at = int(parts[3][3:])
        k = seen.get(name, 0); seen[name] = k + 1
        key = f"{name}#{k}" if k else name
        if key not in steps: steps[key] = ([], [], ' '.join(parts[4:])); order.append(key)
        steps[key][0].append(us); steps[key][1].append(at - t0)
for k in order:
    d, a, detail = steps[k]
    print(f"{k:14s} {statistics.median(d)/1000:8.2f} ms   end {statistics.median(a)/1000:8.2f} ms  {detail}")
print(f"{'exit':14s} {'':8s}      end {statistics.median(totals):8.2f} ms  maxrss(children, cumulative max) {max(rss)/1024:.1f} MB")
