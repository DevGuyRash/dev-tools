#![cfg(target_os = "linux")]

use nix::poll::{poll, PollFd, PollFlags};
use nix::sys::termios::{tcgetattr, LocalFlags};
use std::fs::File;
use std::io::{Read, Write};
use std::os::fd::AsFd;
use std::os::unix::process::{CommandExt, ExitStatusExt};
use std::process::{Child, Command, Stdio};
use std::time::Duration;
use wait_timeout::ChildExt;

const PROMPT: &[u8] = b"Service credential (input hidden): ";
const SAMPLE: &str = "synthetic-test-input";

const OPERATIONS: [&str; 5] = [
    "enroll-system",
    "rotate-system",
    "enroll-user",
    "rotate-user",
    "enroll",
];

fn setup(operation: &str, root: &tempfile::TempDir) -> Command {
    let mut command = Command::new(env!("CARGO_BIN_EXE_dev-auth"));
    command
        .env_clear()
        .env("HOME", root.path())
        .current_dir(root.path())
        .args((operation != "enroll").then_some("setup"))
        .arg(operation)
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    command
}

fn finish(mut child: Child) -> std::process::Output {
    if child
        .wait_timeout(Duration::from_secs(10))
        .unwrap()
        .is_none()
    {
        let _ = child.kill();
        child.wait().unwrap();
        panic!("setup did not finish");
    }
    child.wait_with_output().unwrap()
}

#[test]
fn enrollment_hides_input_before_prompt_and_restores_terminal() {
    for operation in OPERATIONS {
        for (sample, ending) in [
            (SAMPLE, b'\n'),
            (SAMPLE, 3),
            ("", b'\n'),
            (&"x".repeat(4094), b'\n'),
            ("", 4),
            (SAMPLE, 4),
            (&"x".repeat(4095), 4),
            (&"x".repeat(4095), b'\n'),
            (&"x".repeat(8192), b'\n'),
        ] {
            // Only a non-root system operation may receive a valid line.
            // All other cases must stop in the reader, before storage.
            if !sample.is_empty()
                && (ending == 4 || (ending == b'\n' && sample.len() < 4095))
                && (!operation.ends_with("-system") || nix::unistd::Uid::effective().is_root())
            {
                continue;
            }
            let root = tempfile::tempdir().unwrap();
            let pty = nix::pty::openpty(None, None).unwrap();
            let mut master = File::from(pty.master);
            let slave = File::from(pty.slave);
            let original = tcgetattr(&slave).unwrap();
            assert!(original.local_flags.contains(LocalFlags::ECHO));
            let mut command = setup(operation, &root);
            command.stdin(slave.try_clone().unwrap());
            // SAFETY: only async-signal-safe system calls before exec. The
            // child's stdin is our new PTY. It owns a fresh session.
            unsafe {
                command.pre_exec(|| {
                    if nix::libc::setsid() < 0 || nix::libc::ioctl(0, nix::libc::TIOCSCTTY, 0) < 0 {
                        return Err(std::io::Error::last_os_error());
                    }
                    Ok(())
                });
            }
            let mut child = command.spawn().unwrap();
            let mut screen = Vec::new();
            while screen.len() < PROMPT.len() {
                if poll(
                    &mut [PollFd::new(master.as_fd(), PollFlags::POLLIN)],
                    10000u16,
                )
                .unwrap()
                    == 0
                {
                    let _ = child.kill();
                    let _ = child.wait();
                    panic!("no terminal prompt for {operation}");
                }
                let mut chunk = [0; 128];
                let n = master.read(&mut chunk).unwrap();
                screen.extend_from_slice(&chunk[..n]);
            }
            let hidden = !tcgetattr(&slave)
                .unwrap()
                .local_flags
                .contains(LocalFlags::ECHO);
            master.write_all(sample.as_bytes()).unwrap();
            if ending == 4 && !sample.is_empty() {
                // Ctrl+D first releases the queued bytes, then signals EOF.
                // Neither a short fragment nor a full canonical buffer is a line.
                master.write_all(&[4, 4]).unwrap();
            } else {
                master.write_all(&[ending]).unwrap();
            }
            let output = finish(child);
            assert_eq!(tcgetattr(&slave).unwrap(), original);
            assert!(hidden);
            assert!(screen.starts_with(PROMPT));
            assert!(!output.status.success());
            assert!(output.stdout.is_empty());
            if sample.len() >= 4095 {
                assert!(String::from_utf8_lossy(&output.stderr).contains("too long"));
            } else if ending == b'\n' && !sample.is_empty() {
                assert!(String::from_utf8_lossy(&output.stderr).contains("requires root"));
            } else if ending == 4 && !sample.is_empty() {
                let message = String::from_utf8_lossy(&output.stderr);
                assert!(message.contains("Enter"));
                assert!(!message.contains("requires root"));
            } else if ending == 3 {
                assert_eq!(output.status.signal(), Some(nix::libc::SIGINT));
            } else {
                assert!(String::from_utf8_lossy(&output.stderr)
                    .contains("no service credential was entered"));
            }
            drop(command);
            drop(slave);
            // A closed PTY slave gives EIO after the last pending bytes.
            let _ = master.read_to_end(&mut screen);
            for stream in [screen, output.stderr] {
                if !sample.is_empty() {
                    assert!(!String::from_utf8_lossy(&stream).contains(&sample[..8]));
                }
            }
        }
    }
}

#[test]
fn piped_enrollment_keeps_the_input_limit_without_prompting() {
    for operation in OPERATIONS {
        let root = tempfile::tempdir().unwrap();
        for size in [65536, 65537] {
            if size == 65536
                && (!operation.ends_with("-system") || nix::unistd::Uid::effective().is_root())
            {
                continue;
            }
            let mut child = setup(operation, &root)
                .stdin(Stdio::piped())
                .spawn()
                .unwrap();
            let mut writer = child.stdin.take().unwrap();
            let feed = std::thread::spawn(move || writer.write_all(&vec![b'x'; size]));
            let output = finish(child);
            feed.join().unwrap().unwrap();
            assert_eq!(output.status.code(), Some(2));
            assert!(output.stdout.is_empty());
            let stderr = String::from_utf8(output.stderr).unwrap();
            if size == 65536 {
                assert!(stderr.contains("requires root"));
            } else {
                assert!(stderr.contains("service credential exceeds the size limit"));
            }
            assert!(!stderr.contains("xxxxxxxx"));
            assert!(!stderr.contains("input hidden"));
        }
    }
}
