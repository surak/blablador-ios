"""Grades this task by outcome. Run as: python3 grade.py WORKDIR. Exit 0 pass, 1 fail, 77 skipped."""
import os, sys, subprocess, json, math
W = sys.argv[1]
# A stale .pyc written for the fixture must never stand in for the edited source.
sys.dont_write_bytecode = True
os.environ["PYTHONDONTWRITEBYTECODE"] = "1"
def path(*p): return os.path.join(W, *p)
def read(*p):
    with open(path(*p)) as f: return f.read()
def run(*cmd, timeout=60):
    return subprocess.run(cmd, cwd=W, capture_output=True, text=True, timeout=timeout)
def check(ok, why):
    if not ok:
        print("FAIL:", why); sys.exit(1)
def load(name):
    import importlib.util
    spec = importlib.util.spec_from_file_location(name, path(name + ".py"))
    m = importlib.util.module_from_spec(spec); spec.loader.exec_module(m); return m
def number(text):
    import re
    found = re.findall(r"-?\d+(?:\.\d+)?(?:[eE][-+]?\d+)?", text)
    check(found, "no number in answer.txt"); return float(found[0])

sys.path.insert(0, W)
u, p, rt, c = load("units"), load("poller"), load("retry"), load("client")
for s, want in [("250ms", 0.25), ("2s", 2.0), ("1.5m", 90.0), ("3", 3.0), ("40ms", 0.04)]:
    check(abs(u.to_seconds(s) - want) < 1e-9, f"to_seconds({s!r}) = {u.to_seconds(s)}")
cfg = {"poll": "250ms", "retry_base": "100ms", "timeout": "2s"}
check(abs(p.delay(cfg) - 0.25) < 1e-9, "poll delay")
check(abs(c.timeout(cfg) - 2.0) < 1e-9, "timeout")
for base, att, want in [("100ms", 0, 0.1), ("100ms", 3, 0.8), ("2s", 1, 4.0)]:
    got = rt.backoff(dict(cfg, retry_base=base), att)
    check(abs(got - want) < 1e-9, f"backoff with retry_base {base}, attempt {att}: {got}, want {want}")
