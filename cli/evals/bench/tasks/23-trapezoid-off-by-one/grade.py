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
m = load("integrate")
def ref(f, a, b, n):
    h = (b - a) / n
    return h * (0.5 * f(a) + 0.5 * f(b) + sum(f(a + i * h) for i in range(1, n)))
cases = [(math.exp, 0, 1, 10), (lambda x: 7.0, 2, 5, 4), (lambda x: x, 1, 2, 1), (math.cos, -1, 2, 37),
         (lambda x: 1500 + 500 * math.exp(-x / 30), 0, 600, 600)]
for f, a, b, n in cases:
    got, want = m.trapezoid(f, a, b, n), ref(f, a, b, n)
    check(abs(got - want) <= 1e-9 * max(1, abs(want)), f"trapezoid on [{a}, {b}] with n={n}: {got}, want {want}")
r = run(sys.executable, "energy.py")
check(r.returncode == 0, r.stderr[-300:])
check(abs(number(r.stdout) - round(ref(lambda x: 1500 + 500 * math.exp(-x / 30), 0, 600, 600), 1)) < 0.2, "energy.py: " + r.stdout)
