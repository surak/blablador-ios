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
g = load("geometry")
yes = [(0.3, 0.4, 0.5), (3, 4, 5), (0.5, 0.3, 0.4), (13, 5, 12), (3.3e7, 4.4e7, 5.5e7), (3e-10, 4e-10, 5e-10),
       (0.1 * 3, 0.1 * 4, 0.1 * 5), (1.1, 6.0, 6.1)]
no = [(1, 1, 1), (3, 4, 5.001), (1e-10, 1e-10, 1e-10), (2e-10, 3e-10, 4e-10), (0.3, 0.4, 0.6), (4e7, 5e7, 6e7)]
for t in yes:
    check(g.is_right_triangle(*t) is True or g.is_right_triangle(*t) == True, f"{t} is a right triangle")
for t in no:
    check(not g.is_right_triangle(*t), f"{t} is not a right triangle")
