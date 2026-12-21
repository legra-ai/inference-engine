//! The command keeps to its memory budget, whatever the shape of the input.
#![cfg(all(feature = "cli", target_os = "linux"))]
use std::{
    io::Write,
    process::{Child, Command, Stdio},
    time::Duration,
};

/// The most memory that a process has had in use, in MiB. `None` after its end.
fn peak(child: &Child) -> Option<u64> {
    let status = std::fs::read_to_string(format!("/proc/{}/status", child.id())).ok()?;
    let line = status
        .lines()
        .find_map(|line| line.strip_prefix("VmHWM:"))?;
    let number = line.trim().strip_suffix("kB")?.trim().parse::<u64>();
    Some(number.ok()? / 1024)
}

/// Items with a long literal each, and links between them in no order.
fn write_long_literals(out: &mut impl Write, items: u64, length: usize) -> std::io::Result<()> {
    let mixed = |n: u64| n.wrapping_mul(0x9e37_79b9_7f4a_7c15).rotate_left(29);
    let mut text = String::new();
    for item in 0..items {
        text.clear();
        while text.len() < length {
            text += &format!("{:x} ", mixed(item << 20 | text.len() as u64));
        }
        writeln!(out, "<urn:i{item}> <urn:text> \"{text}\" .")?;
        let other = mixed(item) % items;
        writeln!(out, "<urn:i{item}> <urn:link> <urn:i{other}> .")?;
    }
    Ok(())
}

#[test]
fn long_literals_stay_within_the_budget() {
    const BUDGET: u64 = 128;
    let mut child = Command::new(env!("CARGO_BIN_EXE_inference-engine"))
        .args(["--no-metadata", "--profile", "rdfs-core", "--quiet"])
        .args(["--max-memory", &BUDGET.to_string(), "--workers", "8"])
        .stdin(Stdio::piped())
        .stdout(Stdio::null())
        .spawn()
        .unwrap();
    let mut input = child.stdin.take().unwrap();
    // More than the budget.
    let writer = std::thread::spawn(move || write_long_literals(&mut input, 10_000, 20_000));
    let mut most = 0;
    let status = loop {
        most = most.max(peak(&child).unwrap_or_default());
        if let Some(status) = child.try_wait().unwrap() {
            break status;
        }
        std::thread::sleep(Duration::from_millis(5));
    };
    assert!(status.success());
    writer.join().unwrap().unwrap();
    // Eight workers are more than this budget is for, and threads have stacks.
    assert!((40..=BUDGET * 5 / 4).contains(&most), "{most} MiB");
}
