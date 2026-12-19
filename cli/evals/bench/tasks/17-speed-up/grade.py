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

import random, time
m = load("pairs")
check(m.count_pairs([1, 2, 3, 4, 3], 6) == 2, "small case")
check(m.count_pairs([2, 2, 2, 2], 4) == 6, "duplicates")
check(m.count_pairs([], 1) == 0, "empty")
# In a child with a time limit: the slow version would otherwise run for hours.
probe = """
import random, sys, time, importlib.util
from collections import Counter
spec = importlib.util.spec_from_file_location("pairs", "pairs.py"); m = importlib.util.module_from_spec(spec); spec.loader.exec_module(m)
random.seed(1)
big = [random.randint(0, 1000) for _ in range(200000)]
c = Counter(big)
want = sum(c[x] * c[1000 - x] for x in c if x < 1000 - x) + c[500] * (c[500] - 1) // 2
t = time.time(); got = m.count_pairs(big, 1000)
print(got == want, time.time() - t)
"""
try:
    r = run(sys.executable, "-c", probe, timeout=10)
except subprocess.TimeoutExpired:
    check(False, "too slow: over 10s on 200000 numbers")
ok, took = r.stdout.split()
check(ok == "True", "wrong count on the big input")
check(float(took) < 2, f"too slow: {float(took):.1f}s")
