//! Disposable package database and controlled Yay process. No host package operations.
use std::{env, fs, process, thread, time::Duration};

fn main() {
    let args: Vec<_> = env::args().skip(1).collect();
    if args == ["independent"] {
        thread::sleep(Duration::from_millis(50));
        eprintln!("error: independent failure");
        process::exit(23);
    }
    let mode = env::var("CASE").unwrap();
    if mode.starts_with("conflict") && args == ["-Syu", "--noconfirm"] {
        eprintln!("error: failed to commit transaction (conflicting files)");
        eprintln!(
            "demo-debug: /usr/lib/debug/demo.debug exists in filesystem (owned by other-debug)"
        );
        eprintln!("Errors occurred, no packages were upgraded.");
        process::exit(13);
    }
    if mode.starts_with("conflict") {
        assert_eq!(args, ["-Syu", "--noconfirm", "--ignore", "demo-debug"]);
    } else {
        assert_eq!(args, ["-Syu", "--noconfirm"]);
    }
    println!("1 core/one 1.0-1 -> 2.0-1");
    println!("2 core/two 1.0-1 -> 2.0-1");
    println!("warning: two: ignoring package upgrade (1.0-1 => 2.0-1)");
    eprintln!("not a diagnostic");
    println!(":: Processing package changes...");
    println!("upgrading one...");

    if !matches!(mode.as_str(), "signal" | "before") {
        fs::write("one", "2.0-1").unwrap();
        println!(":: Running post-transaction hooks...");
    }
    if mode == "second" {
        println!("1 core/one 2.0-1 -> 3.0-1");
        println!(":: Processing package changes...");
        println!("upgrading one...");
    }
    match mode.as_str() {
        "before" | "after" | "second" | "signal" | "conflict-cancel" => {
            fs::write("pid", process::id().to_string()).unwrap();
            fs::rename("pid", "ready").unwrap();
            thread::sleep(Duration::from_secs(10));
        }
        "failure" => {
            eprintln!("error: invalid signature for a later package");
            process::exit(17);
        }
        _ => {}
    }
}
