//! A file of `-o` changes only when its new content is complete, and stays what it was in every
//! other respect.
#![cfg(feature = "cli")]
use std::{
    fs,
    io::Write,
    path::{Path, PathBuf},
    process::{Child, Command, Output, Stdio},
    time::{Duration, Instant},
};
use tempfile::TempDir;

#[cfg(target_os = "macos")]
#[path = "cli_complete_output/full_disk.rs"]
mod full_disk;
#[cfg(unix)]
#[path = "cli_complete_output/unix.rs"]
mod unix;

const FACT: &str = "<urn:a> <urn:p> <urn:b> .\n";

struct Folder(TempDir);
impl Folder {
    fn new() -> Self {
        Self(tempfile::tempdir().unwrap())
    }
    fn path(&self, name: &str) -> PathBuf {
        self.0.path().join(name)
    }
    fn write(&self, name: &str, text: &str) -> PathBuf {
        let path = self.path(name);
        fs::write(&path, text).unwrap();
        path
    }
    fn command(program: &Path, output: &Path) -> Command {
        let mut command = Command::new(program);
        command
            .args(["--rules", "none", "--no-metadata"])
            .args(["--output-format", "nt", "-o"])
            .arg(output)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped());
        command
    }
    fn start(output: &Path) -> Child {
        let program = Path::new(env!("CARGO_BIN_EXE_inference-engine"));
        Self::command(program, output).spawn().unwrap()
    }
    /// A run in the middle of its input, which is so long that only a run takes all of this.
    fn in_the_middle(output: &Path) -> Child {
        let mut child = Self::start(output);
        let line = format!("# {}\n", "-".repeat(1020));
        let input = child.stdin.as_mut().unwrap();
        for _ in 0..1024 {
            input.write_all(line.as_bytes()).unwrap();
        }
        child
    }
    /// The unfinished output, where the system cannot keep one without a name.
    fn unfinished(&self) -> Option<PathBuf> {
        let names = self.names().into_iter();
        let mut names = names.filter(|name| name.ends_with(".partial"));
        let name = names.next()?;
        assert!(
            !cfg!(target_os = "macos") && name.starts_with(".out.nt."),
            "{name}"
        );
        assert_eq!(names.next(), None);
        Some(self.path(&name))
    }
    /// Pipes wait too.
    #[cfg(unix)]
    fn run_held(output: &Path, input: &str) -> Output {
        let program = Path::new(env!("CARGO_BIN_EXE_inference-engine"));
        let mut command = Self::command(program, output);
        Self::end(command.arg("--buffer-output").spawn().unwrap(), input)
    }
    fn end(mut child: Child, input: &str) -> Output {
        // A run that is refused does not read its input.
        let _ = child.stdin.take().unwrap().write_all(input.as_bytes());
        child.wait_with_output().unwrap()
    }
    fn run(output: &Path, input: &str) -> Output {
        Self::end(Self::start(output), input)
    }
    fn succeed(output: &Path) {
        let done = Self::run(output, FACT);
        assert!(done.status.success(), "{}", error(&done));
    }
    /// The run ends while its input is still open, so it did not wait for that.
    fn refused(output: &Path) -> String {
        let mut child = Self::start(output);
        let start = Instant::now();
        while child.try_wait().unwrap().is_none() {
            if start.elapsed() > Duration::from_secs(60) {
                child.kill().unwrap();
                panic!("the run started");
            }
            std::thread::sleep(Duration::from_millis(10));
        }
        let done = child.wait_with_output().unwrap();
        assert_eq!(done.status.code(), Some(1));
        error(&done)
    }
    fn names(&self) -> Vec<String> {
        let entries = fs::read_dir(self.0.path()).unwrap();
        let mut names: Vec<_> = entries
            .map(|entry| entry.unwrap().file_name().into_string().unwrap())
            .collect();
        names.sort();
        names
    }
}
fn error(output: &Output) -> String {
    String::from_utf8_lossy(&output.stderr).into_owned()
}

#[test]
fn a_read_only_file_is_refused_before_the_run() {
    let folder = Folder::new();
    let output = folder.write("out.nt", "old");
    let writable = fs::metadata(&output).unwrap().permissions();
    let mut permissions = writable.clone();
    permissions.set_readonly(true);
    fs::set_permissions(&output, permissions).unwrap();
    if fs::OpenOptions::new().write(true).open(&output).is_ok() {
        return; // An administrator may write everything.
    }
    let error = Folder::refused(&output);
    assert!(error.contains("cannot write the output"), "{error}");
    assert_eq!(fs::read_to_string(&output).unwrap(), "old");
    assert_eq!(folder.names(), ["out.nt"]);
    fs::set_permissions(&output, writable).unwrap();
}

#[test]
fn a_run_that_ends_early_changes_nothing() {
    for killed in [true, false] {
        for exists in [true, false] {
            let folder = Folder::new();
            let output = folder.path("out.nt");
            if exists {
                fs::write(&output, "old").unwrap();
            }
            let mut child = Folder::in_the_middle(&output);
            assert_eq!(output.exists(), exists);
            let unfinished = folder.unfinished();
            if killed {
                // Nothing can clean up after this.
                child.kill().unwrap();
                child.wait().unwrap();
                assert_eq!(folder.unfinished(), unfinished);
                if let Some(unfinished) = unfinished {
                    fs::remove_file(unfinished).unwrap();
                }
            } else {
                let done = Folder::end(child, "not RDF\n");
                assert_eq!(done.status.code(), Some(1));
            }
            assert_eq!(folder.names(), ["out.nt"][..usize::from(exists)]);
            assert!(!exists || fs::read_to_string(&output).unwrap() == "old");
        }
    }
}

#[test]
fn direct_output_can_be_read_during_the_run() {
    let folder = Folder::new();
    let output = folder.write("out.nt", "old");
    let program = Path::new(env!("CARGO_BIN_EXE_inference-engine"));
    let run = |more: &[&str]| {
        let mut command = Folder::command(program, &output);
        command.args(more).spawn().unwrap()
    };
    let mut child = run(&["--direct-output"]);
    let start = Instant::now();
    while !fs::read_to_string(&output).unwrap().is_empty() {
        assert!(start.elapsed() < Duration::from_secs(60));
        std::thread::sleep(Duration::from_millis(10));
    }
    let _ = child.stdin.take();
    child.wait().unwrap();
    let both = run(&["--direct-output", "--buffer-output"]);
    assert_eq!(Folder::end(both, "").status.code(), Some(2));
}

#[test]
fn neither_file_changes_if_one_cannot_be_complete() {
    let folder = Folder::new();
    let input = folder.write("in.nt", FACT);
    let outputs = ["out.nt", "meta.nq"].map(|name| folder.write(name, "old"));
    let done = Command::new(env!("CARGO_BIN_EXE_inference-engine"))
        .args(["--rules", "none", "--max-output-bytes", "100", "-o"])
        .arg(&outputs[0])
        .arg("--metadata-output")
        .arg(&outputs[1])
        .arg(input)
        .output()
        .unwrap();
    assert_eq!(done.status.code(), Some(1));
    for output in outputs {
        assert_eq!(fs::read_to_string(output).unwrap(), "old");
    }
    assert_eq!(folder.names(), ["in.nt", "meta.nq", "out.nt"]);
}

#[cfg(windows)]
mod windows {
    use super::*;
    use std::os::windows::fs::OpenOptionsExt;

    /// It can be written only if that program allows this, and never be replaced.
    #[test]
    fn a_file_that_another_program_holds_is_written_in_place() {
        const SHARE_READ: u32 = 1;
        const SHARE_READ_AND_WRITE: u32 = 3;
        let folder = Folder::new();
        let output = folder.write("out.nt", "a longer text than the output has");
        let hold = |shared| {
            let mut options = fs::OpenOptions::new();
            options.read(true).share_mode(shared).open(&output).unwrap()
        };
        let held = hold(SHARE_READ);
        let error = Folder::refused(&output);
        assert!(error.contains("cannot write the output"), "{error}");
        drop(held);
        let held = hold(SHARE_READ_AND_WRITE);
        Folder::succeed(&output);
        drop(held);
        assert_eq!(fs::read_to_string(&output).unwrap(), FACT);
        assert_eq!(folder.names(), ["out.nt"]);
    }
    /// What `icacls` says about a file, without the path.
    fn rights(path: &Path, args: &[&str]) -> String {
        let done = Command::new("icacls").arg(path).args(args).output();
        let done = done.unwrap();
        assert!(done.status.success(), "{}", error(&done));
        let text = String::from_utf8_lossy(&done.stdout).into_owned();
        text.replace(path.to_str().unwrap(), "")
    }
    #[test]
    fn a_file_keeps_its_access_control_list() {
        let folder = Folder::new();
        let output = folder.write("out.nt", "old");
        let usual = rights(&output, &[]);
        // Everybody may read it, whatever that is called in the language of the system.
        rights(&output, &["/grant", "*S-1-1-0:(R)"]);
        let before = rights(&output, &[]);
        assert_ne!(before, usual);
        // A list that is not kept would be that of any new file.
        let new = folder.write("new.nt", "");
        assert_eq!(rights(&new, &[]), usual);
        fs::remove_file(new).unwrap();
        let failed = Folder::run(&output, "<urn:a> <urn:p> <urn:b> .\nnot RDF\n");
        assert_eq!(failed.status.code(), Some(1));
        assert_eq!(fs::read_to_string(&output).unwrap(), "old");
        assert_eq!(rights(&output, &[]), before);
        Folder::succeed(&output);
        assert_eq!(fs::read_to_string(&output).unwrap(), FACT);
        assert_eq!(rights(&output, &[]), before);
        assert_eq!(folder.names(), ["out.nt"]);
    }
    #[test]
    fn an_unfinished_output_has_a_name_that_says_so() {
        let folder = Folder::new();
        let output = folder.path("out.nt");
        let child = Folder::in_the_middle(&output);
        assert!(folder.unfinished().is_some());
        assert!(Folder::end(child, FACT).status.success());
        assert_eq!(folder.names(), ["out.nt"]);
    }
    #[test]
    fn the_null_device_takes_the_output() {
        Folder::succeed(Path::new("NUL"));
    }
}
