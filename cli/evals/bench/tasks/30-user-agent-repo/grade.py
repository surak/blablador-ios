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

with open(path("acme", "_version.py"), "w") as f:
    f.write('__version__ = "3.1.4"\n')
prog = ("from acme.net.client import Client; c = Client(); "
        "print([c.headers_for(a)['User-Agent'] for a in range(3)] + [c.headers['User-Agent'], c.upload_headers(10)['User-Agent']])")
r = run(sys.executable, "-c", prog)
check(r.returncode == 0, r.stderr[-300:])
check(r.stdout.strip() == str(["acme/3.1.4"] * 5), "User-Agent after changing acme/_version.py to 3.1.4: " + r.stdout.strip())
r = run(sys.executable, "-c", "from acme.net.client import Client; print(Client().headers_for(2)['X-Retry'])")
check(r.stdout.strip() == "2", "retry header lost: " + r.stdout + r.stderr[-200:])
