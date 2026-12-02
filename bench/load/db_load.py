#!/usr/bin/env python3
"""The database pools under load, with the servers killed and restarted mid-run.

    sudo python3 bench/load/db_load.py               # every part, about two minutes
    sudo python3 bench/load/db_load.py --only pg      # pg, redis or maria

Starts throwaway servers with bench/load/dbs.sh, builds bench/load/db_load.uni and runs:

1. `all`: N tasks x M statements through each pool (answers checked), transactions that must
   keep a total, 400 statements cancelled mid-flight, and a statement past its time limit;
2. `restart`: 16 tasks running statements for 20 s while the server is killed with SIGKILL at
   5 s and started again at 10 s. The program must not hang or crash, the statements in the
   gap must fail rather than wait, and the last seconds must succeed again;
3. baselines on the same servers: pgbench, redis-benchmark and mariadb-slap.
"""
import argparse
import os
import re
import subprocess
import sys
import time

HERE = os.path.dirname(os.path.abspath(__file__))
ROOT = os.path.dirname(os.path.dirname(HERE))
UNI = os.environ.get("UNI", os.path.join(ROOT, "compiler", "target", "release", "uni"))
DBS = ["sh", os.path.join(HERE, "dbs.sh")]
URLS = {
    "pg": ("PG_URL", "postgres://postgres@127.0.0.1:55711/bench"),
    "maria": ("MYSQL_URL", "mysql://bench:secret@127.0.0.1:33711/bench"),
    "redis": ("REDIS_URL", "redis://127.0.0.1:6711"),
}


def env_for(names):
    env = dict(os.environ)
    for n in names:
        k, v = URLS[n]
        env[k] = v
    return env


def restart(exe, name, seconds=20, kill_at=5, start_at=10):
    env = env_for([name])
    env["DB_ONLY"] = name
    p = subprocess.Popen([exe, "restart", str(seconds)], env=env, stdout=subprocess.PIPE, text=True)
    t0 = time.time()
    time.sleep(kill_at)
    subprocess.run(DBS + ["kill", name], check=True)
    time.sleep(start_at - (time.time() - t0))
    subprocess.run(DBS + ["start", name], check=True, stdout=subprocess.DEVNULL)
    try:
        out, _ = p.communicate(timeout=seconds + 60)
    except subprocess.TimeoutExpired:
        p.kill()
        print(f"{name} restart: HUNG (still running {seconds + 60} s after the start)")
        return False
    print(out, end="")
    ok = p.returncode == 0
    m = re.search(r"timeline \(ok/failed per second\): (.*)", out)
    if m:
        secs = [tuple(int(x) for x in s.split("/")) for s in m.group(1).split()]
        tail = secs[-5:-1]  # the last whole seconds
        recovered = all(o > 0 and f == 0 for o, f in tail)
        print(f"{name} restart: exit {p.returncode}; recovered after the restart: {recovered}")
        ok = ok and recovered
    else:
        print(f"{name} restart: no timeline (exit {p.returncode})")
        ok = False
    return ok


def baselines(only):
    print("-- baselines on the same servers, 16 connections")
    if "pg" in only:
        script = os.path.join(HERE, "work", "echo.sql")
        with open(script, "w") as f:
            f.write("\\set v random(1, 1000000)\nselect :v::bigint as v;\n")
        out = subprocess.run(["pgbench", "-n", "-M", "extended", "-c", "16", "-j", "2", "-T", "5", "-f", script,
                              URLS["pg"][1]], capture_output=True, text=True).stdout
        m = re.search(r"tps = ([\d.]+)", out)
        print(f"pgbench (libpq, extended protocol, select $1::bigint): {m.group(1) if m else out} queries/s")
    if "redis" in only:
        out = subprocess.run(["redis-benchmark", "-p", "6711", "-c", "16", "-n", "200000", "-t", "set,get", "-q"],
                             capture_output=True, text=True).stdout
        got = re.findall(r"(SET|GET): ([\d.]+) requests per second", out)
        print("redis-benchmark (no pipelining):", ", ".join(f"{k} {float(v):.0f}/s" for k, v in got))
    if "maria" in only:
        out = subprocess.run(["mariadb-slap", "--no-defaults", "-h127.0.0.1", "-P33711", "-ubench", "-psecret",
                              "--create-schema=bench", "--concurrency=16", "--iterations=1",
                              "--number-of-queries=50000", "--query=select 1"],
                             capture_output=True, text=True).stdout
        m = re.search(r"Average number of seconds to run all queries: ([\d.]+)", out)
        if m:
            print(f"mariadb-slap (select 1, 50000 queries): {50000 / float(m.group(1)):.0f} queries/s")
        else:
            print("mariadb-slap:", out)


def main():
    ap = argparse.ArgumentParser()
    ap.add_argument("--only", default="pg,maria,redis")
    ap.add_argument("--no-restart", action="store_true")
    a = ap.parse_args()
    only = a.only.split(",")
    os.makedirs(os.path.join(HERE, "work"), exist_ok=True)
    for name in only:
        subprocess.run(DBS + ["start", name], check=True, stdout=subprocess.DEVNULL)
    exe = os.path.join(HERE, "work", "db_load")
    subprocess.run([UNI, "build", "--release", os.path.join(HERE, "db_load.uni"), "-o", exe], check=True)
    ok = True
    env = env_for(only)
    out = subprocess.run([exe, "all"], env=env, capture_output=True, text=True, timeout=600)
    print(out.stdout, end="")
    if out.returncode != 0 or "WRONG" in out.stdout or "FAILED" in out.stdout or " 0 ok" in out.stdout:
        ok = False
    if not a.no_restart:
        for name in only:
            ok = restart(exe, name) and ok
    baselines(only)
    print("db load: ok" if ok else "db load: FAILED")
    sys.exit(0 if ok else 1)


if __name__ == "__main__":
    main()
