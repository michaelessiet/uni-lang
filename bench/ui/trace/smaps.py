# Memory by mapping (Linux): runs PROGRAM with HOLD=1 (scroll.uni waits after printing HOLD)
# and NAME=VALUE ..., and sums the PSS and RSS of /proc/PID/smaps by file. python3 -I smaps.py ./scroll RENDER=1
import os, sys, subprocess, collections, time
env = dict(os.environ, HOLD='1', **dict(a.split('=',1) for a in sys.argv[2:]))
p = subprocess.Popen([sys.argv[1]], env=env, stdout=subprocess.PIPE, text=True)
for line in p.stdout:
    if line.strip() == 'HOLD': break
agg = collections.Counter(); rss = collections.Counter(); cur = None
for line in open(f'/proc/{p.pid}/smaps'):
    f = line.split()
    if '-' in f[0] and len(f) >= 5 and ':' not in f[0]:
        name = f[5] if len(f) > 5 else '[anon]'
        cur = os.path.basename(name)
    elif f[0] == 'Pss:': agg[cur] += int(f[1])
    elif f[0] == 'Rss:': rss[cur] += int(f[1])
roll = open(f'/proc/{p.pid}/smaps_rollup').read()
p.wait()
print([l for l in roll.splitlines() if l.startswith(('Rss','Pss:','Pss_Anon','Pss_File','Private'))])
tot = sum(agg.values())
for k, v in agg.most_common(14): print(f"{v/1024:8.1f} MB PSS  {rss[k]/1024:8.1f} MB RSS  {k}")
print(f"{tot/1024:8.1f} MB PSS total")
