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
b, o, e = load("bodies"), load("orbit"), load("escape")
G = 6.674e-11
def want_period(m, r, h): return 2 * math.pi * math.sqrt((r + h) ** 3 / (G * m))
def close(x, y): return abs(x - y) <= 1e-6 * abs(y)
for name, m, r in (("EARTH", 5.972e24, 6371e3), ("MARS", 0.6417e24, 3389.5e3), ("MOON", 0.07346e24, 1737.4e3)):
    body = getattr(b, name)
    check(close(o.period(body, 420e3), want_period(m, r, 420e3)), f"period around {name}: {o.period(body, 420e3)}")
    check(close(o.speed(body, 100e3), math.sqrt(G * m / (r + 100e3))), f"orbital speed around {name}")
    check(close(e.escape_velocity(body), math.sqrt(2 * G * m / r)), f"escape velocity of {name}: {e.escape_velocity(body)}")
r = run(sys.executable, "main.py")
check(r.returncode == 0 and "92.8 min" in r.stdout and "11.19 km/s" in r.stdout, "main.py: " + r.stdout)
