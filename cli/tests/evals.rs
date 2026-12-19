//! The eval set's graders, checked without a model: each fails on its untouched fixture and passes on the
//! reference solution (evals/bench/selftest.py). Nothing here reaches the network. Skipped where python3 is missing.

use std::process::Command;

#[test]
fn eval_graders_fail_untouched_and_pass_solved() {
    if Command::new("python3").arg("--version").output().is_err() {
        eprintln!("python3 not found: eval self-test skipped");
        return;
    }
    let script = concat!(env!("CARGO_MANIFEST_DIR"), "/evals/bench/selftest.py");
    let out = Command::new("python3").arg(script).output().unwrap();
    assert!(out.status.success(), "{}{}", String::from_utf8_lossy(&out.stdout), String::from_utf8_lossy(&out.stderr));
}
