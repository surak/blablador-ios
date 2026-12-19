#!/usr/bin/env python3
"""Checks the graders without a model: each must fail on its untouched fixture and pass once the task's reference
solution is copied over it. Runs in `cargo test` (tests/evals.rs) and needs only Python's standard library."""
import os, shutil, subprocess, sys, tempfile

HERE = os.path.dirname(os.path.abspath(__file__))
SKIP = 77


def grade(task, work):
    return subprocess.run([sys.executable, "-I", os.path.join(task, "grade.py"), work], capture_output=True, text=True, timeout=300)


def main():
    tasks = sorted(os.path.join(HERE, "tasks", t) for t in os.listdir(os.path.join(HERE, "tasks")))
    bad = []
    for task in tasks:
        name = os.path.basename(task)
        for need in ("prompt.txt", "fixture", "solution", "grade.py"):
            if not os.path.exists(os.path.join(task, need)):
                bad.append(f"{name}: no {need}")
        with tempfile.TemporaryDirectory() as tmp:
            work = os.path.join(tmp, "w")
            shutil.copytree(os.path.join(task, "fixture"), work)
            before = grade(task, work)
            solved = os.path.join(tmp, "s")
            shutil.copytree(os.path.join(task, "fixture"), solved)
            shutil.copytree(os.path.join(task, "solution"), solved, dirs_exist_ok=True)
            after = grade(task, solved)
        if before.returncode == SKIP or after.returncode == SKIP:
            print(f"skip  {name}: {(before.stdout + after.stdout).strip()}")
            continue
        if before.returncode == 0:
            bad.append(f"{name}: passes on the untouched fixture")
        if after.returncode != 0:
            bad.append(f"{name}: fails on the reference solution: {after.stdout.strip()} {after.stderr.strip()[-400:]}")
        print(f"{'ok  ' if before.returncode and not after.returncode else 'BAD '}  {name}")
    for b in bad:
        print("error:", b)
    print(f"{len(tasks)} tasks, {len(bad)} problems")
    return 1 if bad else 0


if __name__ == "__main__":
    sys.exit(main())
