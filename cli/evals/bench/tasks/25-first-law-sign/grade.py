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
from thermo import work, first_law, process
from thermo.constants import R
check(abs(work.by_gas_isobaric(1e5, 0.01, 0.02) - 1000) < 1e-6, "work by gas on expansion must be +1000 J")
check(abs(work.by_gas_isobaric(1e5, 0.02, 0.01) + 1000) < 1e-6, "work by gas on compression must be -1000 J")
check(abs(first_law.delta_u(500, 200) - 300) < 1e-9, "delta_u(q_in=500, w_by=200) must be 300")
for v1, v2 in ((0.010, 0.020), (0.03, 0.012)):
    q, w, du = process.isobaric(2.0, 2e5, v1, v2)
    dT = 2e5 * (v2 - v1) / (2.0 * R)
    check(abs(du - 2.0 * 1.5 * R * dT) < 1e-6, f"isobaric dU {du}")
    check(abs(w - 2e5 * (v2 - v1)) < 1e-6, f"isobaric W {w}")
    q, w, du = process.isothermal(1.0, 300.0, v1, v2)
    check(abs(du) < 1e-9 and w * (v2 - v1) > 0, f"isothermal dU {du}, W {w}")
