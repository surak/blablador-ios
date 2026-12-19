#!/usr/bin/env python3
"""Runs the eval tasks with one or two bla binaries and prints a pass-rate table.

    python3 evals/bench/run.py --model alias-code                      # the bla on PATH
    python3 evals/bench/run.py --bla ./old/bla --bla target/release/bla  # compare two binaries
    python3 evals/bench/run.py --tasks 01,09 --runs 3                  # some tasks, three tries each

Each run copies a task's fixture to a new temporary folder, runs `bla --json -y MODEL PROMPT` there with its own
BLA_HOME (so no session reaches your history), then grades the folder with the task's grade.py, which bla never
sees. The key comes from bla's normal lookup (BLABLADOR_API_KEY or the system keyring); it is never printed.
"""
import argparse, json, os, shutil, subprocess, sys, tempfile, time

HERE = os.path.dirname(os.path.abspath(__file__))
SKIP = 77


def run_one(bla, model, task, timeout, keep):
    tmp = tempfile.mkdtemp(prefix="bla-eval-")
    work, home = os.path.join(tmp, "work"), os.path.join(tmp, "home")
    shutil.copytree(os.path.join(task, "fixture"), work)
    os.makedirs(home)
    # A key kept only in ~/.bla/.apikey would be lost with a fresh BLA_HOME: link to it rather than copy it.
    real = os.path.join(os.path.expanduser("~"), ".bla", ".apikey")
    if os.path.exists(real) and "BLABLADOR_API_KEY" not in os.environ:
        os.symlink(real, os.path.join(home, ".apikey"))
    env = dict(os.environ, BLA_HOME=home, BLA_NO_AUTO_UPDATE="1", BLA_NO_UPDATE_CHECK="1", PYTHONDONTWRITEBYTECODE="1")
    prompt = open(os.path.join(task, "prompt.txt")).read()
    cmd = [bla, "--json", "-y", "--quiet"] + (["-m", model] if model else []) + [prompt]
    start = time.time()
    note = ""
    try:
        r = subprocess.run(cmd, cwd=work, env=env, capture_output=True, text=True, timeout=timeout, stdin=subprocess.DEVNULL)
        with open(os.path.join(tmp, "bla.jsonl"), "w") as f:
            f.write(r.stdout)
        if r.returncode != 0:
            note = f"bla exited {r.returncode}: {r.stderr.strip()[-200:]}"
    except subprocess.TimeoutExpired:
        note = f"timed out after {timeout}s"
    took = time.time() - start
    g = subprocess.run([sys.executable, "-I", os.path.join(task, "grade.py"), work], capture_output=True, text=True, timeout=600)
    verdict = {0: "pass", SKIP: "skip"}.get(g.returncode, "fail")
    if verdict != "pass":
        said = (g.stdout + g.stderr).strip().splitlines()
        note = (note + " " + (said[-1] if said else "")).strip()
    if not keep:
        shutil.rmtree(tmp, ignore_errors=True)
    return {"verdict": verdict, "seconds": round(took, 1), "note": note, "dir": tmp if keep else None}


def main():
    p = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    p.add_argument("--bla", action="append", help="a bla binary (repeat to compare two); default: bla on PATH")
    p.add_argument("--model", help="model id; default: bla's own default")
    p.add_argument("--tasks", help="comma-separated task prefixes, e.g. 01,12")
    p.add_argument("--runs", type=int, default=1, help="tries per task and binary")
    p.add_argument("--timeout", type=int, default=900, help="seconds per run")
    p.add_argument("--jobs", type=int, default=4, help="runs at once")
    p.add_argument("--keep", action="store_true", help="keep the work folders and bla's JSON output")
    p.add_argument("--out", help="also write all results as JSON here")
    a = p.parse_args()
    blas = [os.path.abspath(b) if os.sep in b else b for b in (a.bla or ["bla"])]
    names = sorted(os.listdir(os.path.join(HERE, "tasks")))
    if a.tasks:
        wanted = a.tasks.split(",")
        names = [n for n in names if any(n.startswith(w) for w in wanted)]
    from concurrent.futures import ThreadPoolExecutor
    jobs = {}
    with ThreadPoolExecutor(a.jobs) as pool:
        for b in blas:
            for n in names:
                for i in range(a.runs):
                    jobs[(b, n, i)] = pool.submit(run_one, b, a.model, os.path.join(HERE, "tasks", n), a.timeout, a.keep)
    results = {k: f.result() for k, f in jobs.items()}
    width = max(len(n) for n in names)
    print(f"{'task':<{width}}  " + "  ".join(f"{os.path.basename(b) if len(blas) == 1 else f'bla {i + 1}':>10}" for i, b in enumerate(blas)))
    for n in names:
        cells = []
        for b in blas:
            vs = [results[(b, n, i)]["verdict"] for i in range(a.runs)]
            cell = "skip" if all(v == "skip" for v in vs) else "%d/%d" % (vs.count("pass"), len(vs))
            cells.append(f"{cell:>10}")
        print(f"{n:<{width}}  " + "  ".join(cells))
        for b in blas:
            for i in range(a.runs):
                r = results[(b, n, i)]
                if r["note"]:
                    print(f"{'':<{width}}    {'' if len(blas) == 1 else f'bla {blas.index(b) + 1}: '}{r['note'][:160]}")
    print()
    for i, b in enumerate(blas):
        graded = [r for (bb, _, _), r in results.items() if bb == b and r["verdict"] != "skip"]
        passed = sum(r["verdict"] == "pass" for r in graded)
        rate = 100 * passed / len(graded) if graded else 0
        print(f"bla {i + 1} ({b}): {passed}/{len(graded)} passed, {rate:.0f}%  model: {a.model or 'default'}")
    if a.out:
        with open(a.out, "w") as f:
            json.dump([{"bla": b, "task": n, "run": i, **r} for (b, n, i), r in results.items()], f, indent=1)


if __name__ == "__main__":
    main()
