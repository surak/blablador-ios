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

prog = """
import os
from shop import billing, invoice, receipt
def setrate(r):
    with open("settings.ini", "w") as f: f.write("[billing]\\ntax-rate = %s\\ncurrency = EUR\\n" % r)
out = [billing.total(1000), invoice.line_total([(500, 2)]), invoice.quick_total(1000), receipt.tax_line(1000)]
setrate("0.10")
out += [billing.total(1000), invoice.line_total([(500, 2)]), invoice.quick_total(1000), receipt.tax_line(1000)]
print(out)
"""
r = run(sys.executable, "-c", prog)
check(r.returncode == 0, r.stderr[-300:])
check(r.stdout.strip() == "[1070, 1070, 1070, 70, 1100, 1100, 1100, 100]", "totals (7% then 10% after editing settings.ini): " + r.stdout.strip())
