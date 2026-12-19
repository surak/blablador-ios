//! bla started with standard input left open as a socket (a script, cron, an editor's terminal) must not wait for
//! it to close: before, it read it to the end and did nothing at all.

#[cfg(unix)]
#[test]
fn a_prompt_with_an_open_socket_for_input_does_not_wait() {
    use std::os::unix::net::UnixStream;
    use std::process::{Command, Stdio};
    use std::time::{Duration, Instant};

    let (ours, theirs) = UnixStream::pair().unwrap();
    let home = std::env::temp_dir().join(format!("bla-stdin-{}", std::process::id()));
    let _ = std::fs::create_dir_all(&home);
    // Nothing listens there: the request fails at once, which is all this needs.
    let mut child = Command::new(env!("CARGO_BIN_EXE_bla"))
        .args(["--json", "-y", "--quiet", "-m", "m", "hello"])
        .env("BLA_HOME", &home)
        .env("BLA_NO_KEYRING", "1")
        .env("BLABLADOR_API_KEY", "test")
        .env("BLABLADOR_ENDPOINT", "http://127.0.0.1:9")
        .stdin(Stdio::from(std::os::fd::OwnedFd::from(theirs)))
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .unwrap();
    let start = Instant::now();
    let finished = loop {
        if child.try_wait().unwrap().is_some() {
            break true;
        }
        if start.elapsed() > Duration::from_secs(60) {
            let _ = child.kill();
            break false;
        }
        std::thread::sleep(Duration::from_millis(100));
    };
    drop(ours);
    let _ = std::fs::remove_dir_all(&home);
    assert!(finished, "bla waited for standard input to close");
}
