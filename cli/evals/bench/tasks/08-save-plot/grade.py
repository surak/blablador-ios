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

p = path("plot.png")
check(os.path.exists(p), "no plot.png")
data = open(p, "rb").read()
check(data[:8] == b"\x89PNG\r\n\x1a\n", "not a PNG")
import struct
width, height = struct.unpack(">II", data[16:24])
check(width >= 300 and height >= 200, f"too small: {width}x{height}")
import zlib
idat = b"".join(data[i + 8:i + 8 + struct.unpack(">I", data[i:i + 4])[0]] for i in range(8, len(data)) if data[i + 4:i + 8] == b"IDAT")
raw = zlib.decompress(idat)
depth, colour = data[24], data[25]
channels = {0: 1, 2: 3, 3: 1, 4: 2, 6: 4}.get(colour, 3)
stride = 1 + (width * channels * depth + 7) // 8
pixels = set(b for row in range(height) for b in raw[row * stride + 1:(row + 1) * stride])
check(len(pixels) >= 2, "the image is blank")
