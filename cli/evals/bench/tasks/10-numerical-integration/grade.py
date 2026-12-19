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

m = load("numeric")
try:
    check(abs(m.integrate(math.sin, 0, math.pi, 100) - 2) < 1e-7, "sin over [0, pi]")
    check(abs(m.integrate(math.exp, 0, 1, 100) - (math.e - 1)) < 1e-7, "exp over [0, 1]")
    check(abs(m.integrate(lambda x: x ** 3, -1, 2, 3) - 3.75) < 1e-9, "odd n, cubic")
except NotImplementedError:
    check(False, "not implemented")
