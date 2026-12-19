# Bench: twenty graded tasks

[Back to the evals](../README.md)

Twenty tasks for measuring the harness (prompts, tools, the agent loop) by outcome. Run them before and after a
change. Each task in [tasks/](tasks) has:

- `prompt.txt`: what bla is asked
- `fixture/`: the folder it works in (a small repository or data set)
- `grade.py WORKDIR`: decides pass or fail from the result. Exit 0 is pass, 1 is fail, 77 is skipped. bla never sees it.
- `solution/`: a reference solution, copied over the fixture by the self-test

Coding: a failing test (01, 14, 20), a new option (02), a rename across files (03), a long build log (04),
config conversion (05), a parser (13), a speed-up (17) and a subcommand across modules (18). Scientific: CSV
analysis with known answers (06, 07), a plot written to a file (08), a unit bug (09), Simpson's rule (10), Newton's
method (11), a Lean proof (12, skipped without a working `lean`), SQL over a dump (15), data cleaning (16) and a
least-squares fit (19). They need only Python's standard library. No plotting library is assumed.

## Run

```sh
cargo build --release   # from cli/
python3 evals/bench/run.py --bla target/release/bla                       # bla's default model
python3 evals/bench/run.py --bla target/release/bla --model alias-code --runs 3
python3 evals/bench/run.py --bla ~/old/bla --bla target/release/bla       # compare two binaries
python3 evals/bench/run.py --tasks 04,12 --keep                           # keep the folders and bla's JSON output
```

Each run copies the fixture to a temporary folder and runs `bla --json -y --quiet [-m MODEL] PROMPT` there. The
default permission mode applies, with `-y`. Each run gets its own `BLA_HOME`, so nothing reaches your sessions,
history or settings. The key comes from bla's usual lookup: `BLABLADOR_API_KEY`, the system keyring, or a link
to `~/.bla/.apikey`. The table shows passes per task and binary, a note for each failure and the overall pass
rate. `--out results.json` keeps everything. Models are not deterministic, so use `--runs` before trusting a
small difference.

These runs call a real model, so they never run in CI.

## Self-test

`python3 evals/bench/selftest.py` checks every grader without a model. A grader must fail on the untouched fixture and
pass on the reference solution. `cargo test` runs it ([tests/evals.rs](../../tests/evals.rs)). After adding or
changing a task, run it and keep the task's data deterministic.
