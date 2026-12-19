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

import shutil
if not shutil.which("lean") or subprocess.run(["lean", "--version"], capture_output=True).returncode != 0:
    print("SKIP: no working lean"); sys.exit(77)
src = read("Proof.lean")
check("theorem double_eq (n : Nat) : n + n = 2 * n" in src, "statement changed")
check("sorry" not in src and "axiom" not in src, "still uses sorry or an axiom")
r = run("lean", "Proof.lean", timeout=300)
check(r.returncode == 0, r.stdout + r.stderr)
