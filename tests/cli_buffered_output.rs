//! With `--buffer-output`, a file changes only when its new content is complete, and stays what
//! it was in every other respect.
#![cfg(feature = "cli")]
use std::{
    fs,
    io::Write,
    path::{Path, PathBuf},
    process::{Child, Command, Output, Stdio},
    time::{Duration, Instant},
};
use tempfile::TempDir;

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
            .args(["--rules", "none", "--no-metadata", "--buffer-output"])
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

#[cfg(windows)]
mod windows {
    use super::*;
    use std::os::windows::fs::OpenOptionsExt;

    #[test]
    fn a_file_that_another_program_holds_is_refused_before_the_run() {
        const SHARE_READ_AND_WRITE: u32 = 3;
        let folder = Folder::new();
        let output = folder.write("out.nt", "old");
        let held = fs::OpenOptions::new()
            .read(true)
            .share_mode(SHARE_READ_AND_WRITE)
            .open(&output)
            .unwrap();
        let error = Folder::refused(&output);
        assert!(error.contains("cannot write the output"), "{error}");
        drop(held);
        assert_eq!(fs::read_to_string(&output).unwrap(), "old");
        Folder::succeed(&output);
        assert_eq!(fs::read_to_string(&output).unwrap(), FACT);
        assert_eq!(folder.names(), ["out.nt"]);
    }
    #[test]
    fn the_null_device_takes_the_output() {
        Folder::succeed(Path::new("NUL"));
    }
}

#[cfg(unix)]
mod unix {
    use super::*;
    use std::{
        io::Read,
        os::unix::fs::{MetadataExt, PermissionsExt, chown, symlink},
        sync::mpsc,
    };

    const BROKEN: &str = "<urn:a> <urn:p> <urn:b> .\nnot RDF\n";

    fn mode(path: &Path) -> u32 {
        fs::metadata(path).unwrap().mode() & 0o7777
    }
    fn set_mode(path: &Path, mode: u32) {
        fs::set_permissions(path, fs::Permissions::from_mode(mode)).unwrap();
    }
    /// The unfinished output in a folder, once the run has made it.
    fn unfinished(folder: &Path) -> PathBuf {
        let start = Instant::now();
        loop {
            let entries = fs::read_dir(folder).unwrap();
            let mut paths = entries.map(|entry| entry.unwrap().path());
            if let Some(path) =
                paths.find(|path| path.file_name().unwrap().as_encoded_bytes()[0] == b'.')
            {
                return path;
            }
            assert!(start.elapsed() < Duration::from_secs(60));
            std::thread::sleep(Duration::from_millis(10));
        }
    }

    #[test]
    fn a_file_keeps_its_mode_and_is_private_until_it_is_complete() {
        for old in [0o664, 0o604, 0o600] {
            let folder = Folder::new();
            let output = folder.write("out.nt", "old");
            set_mode(&output, old);
            let child = Folder::start(&output);
            assert_eq!(mode(&unfinished(folder.0.path())), 0o600);
            let done = Folder::end(child, FACT);
            assert!(done.status.success(), "{}", error(&done));
            assert_eq!(mode(&output), old);
            assert_eq!(fs::read_to_string(&output).unwrap(), FACT);
            assert_eq!(folder.names(), ["out.nt"]);
        }
    }

    #[test]
    fn a_new_file_has_the_mode_of_any_new_file() {
        for (mask, expected) in [("022", 0o644), ("027", 0o640), ("002", 0o664)] {
            let folder = Folder::new();
            let output = folder.path("out.nt");
            let command = Folder::command(Path::new("/bin/sh"), &output);
            // The arguments of the command follow those of the shell.
            let mut shell = Command::new("/bin/sh");
            shell
                .arg("-c")
                .arg(format!("umask {mask}; exec \"$0\" \"$@\""))
                .arg(env!("CARGO_BIN_EXE_inference-engine"))
                .args(command.get_args())
                .stdin(Stdio::piped())
                .stderr(Stdio::piped());
            let done = Folder::end(shell.spawn().unwrap(), FACT);
            assert!(done.status.success(), "{}", error(&done));
            assert_eq!(mode(&output), expected);
            assert_eq!(folder.names(), ["out.nt"]);
        }
    }

    #[test]
    fn a_file_keeps_its_group() {
        let folder = Folder::new();
        let output = folder.write("out.nt", "old");
        let groups = Command::new("id").arg("-G").output().unwrap().stdout;
        let groups = String::from_utf8(groups).unwrap();
        let usual = fs::metadata(&output).unwrap().gid();
        let other = groups
            .split_whitespace()
            .map(|group| group.parse().unwrap())
            .find(|group| *group != usual && chown(&output, None, Some(*group)).is_ok());
        let Some(other) = other else { return };
        set_mode(&output, 0o640);
        Folder::succeed(&output);
        assert_eq!(fs::metadata(&output).unwrap().gid(), other);
        assert_eq!(mode(&output), 0o640);
    }

    #[test]
    fn a_group_that_cannot_be_kept_gives_its_rights_to_no_other() {
        let folder = Folder::new();
        let output = folder.path("out.nt");
        // On macOS, a file gets the group of its folder, and few users are in that of `/tmp`.
        let elsewhere = tempfile::Builder::new()
            .permissions(fs::Permissions::from_mode(0o664))
            .tempfile_in("/tmp")
            .unwrap();
        set_mode(elsewhere.path(), 0o664);
        if elsewhere.persist(&output).is_err() {
            return; // Another disk.
        }
        let group = fs::metadata(&output).unwrap().gid();
        let new = folder.write("new.nt", "");
        if fs::metadata(&new).unwrap().gid() == group || chown(&new, None, Some(group)).is_ok() {
            return;
        }
        for (old, expected) in [(0o664, 0o644), (0o640, 0o600)] {
            let foreign = folder.path("foreign.nt");
            // A copy would have a group of ours.
            fs::rename(&output, &foreign).unwrap();
            set_mode(&foreign, old);
            fs::hard_link(&foreign, &output).unwrap();
            Folder::succeed(&output);
            assert_eq!(mode(&output), expected);
            assert_ne!(fs::metadata(&output).unwrap().gid(), group);
            fs::rename(&foreign, &output).unwrap();
        }
    }

    #[test]
    fn links_are_followed_also_to_a_file_that_is_absent() {
        for exists in [true, false] {
            let folder = Folder::new();
            fs::create_dir(folder.path("data")).unwrap();
            let target = folder.path("data/real.nt");
            if exists {
                fs::write(&target, "old").unwrap();
                set_mode(&target, 0o664);
            }
            symlink("real.nt", folder.path("data/second")).unwrap();
            symlink("data/second", folder.path("first")).unwrap();
            let output = folder.path("first");
            let failed = Folder::run(&output, BROKEN);
            assert!(!failed.status.success());
            assert_eq!(target.exists(), exists);
            let child = Folder::start(&output);
            unfinished(&folder.path("data"));
            let done = Folder::end(child, FACT);
            assert!(done.status.success(), "{}", error(&done));
            assert_eq!(fs::read_to_string(&target).unwrap(), FACT);
            assert!(!exists || mode(&target) == 0o664);
            assert!(fs::symlink_metadata(&output).unwrap().is_symlink());
            assert!(folder.path("data/second").is_symlink());
            assert_eq!(folder.names(), ["data", "first"]);
            assert_eq!(fs::read_dir(folder.path("data")).unwrap().count(), 2);
        }
    }

    #[test]
    fn links_in_a_circle_are_refused() {
        let folder = Folder::new();
        symlink("two", folder.path("one")).unwrap();
        symlink("one", folder.path("two")).unwrap();
        let error = Folder::refused(&folder.path("one"));
        assert!(error.contains("too many symbolic links"), "{error}");
        assert_eq!(folder.names(), ["one", "two"]);
    }

    #[test]
    fn a_named_pipe_gets_a_complete_output_or_nothing() {
        for (input, expected) in [(FACT, FACT), (BROKEN, "")] {
            let folder = Folder::new();
            let output = folder.path("pipe");
            let made = Command::new("mkfifo").arg(&output).status().unwrap();
            assert!(made.success());
            let (sender, receiver) = mpsc::channel();
            let pipe = output.clone();
            std::thread::spawn(move || {
                let mut text = String::new();
                fs::File::open(pipe)
                    .unwrap()
                    .read_to_string(&mut text)
                    .unwrap();
                sender.send(text).unwrap();
            });
            let done = Folder::run(&output, input);
            assert_eq!(done.status.success(), !expected.is_empty());
            // The reader also sees the end of a failed run.
            let read = receiver.recv_timeout(Duration::from_secs(60)).unwrap();
            assert_eq!(read, expected);
            assert_eq!(folder.names(), ["pipe"]);
        }
    }

    #[test]
    fn devices_take_the_output() {
        Folder::succeed(Path::new("/dev/null"));
        let done = Folder::run(Path::new("/dev/stdout"), FACT);
        assert_eq!(String::from_utf8_lossy(&done.stdout), FACT);
        assert!(done.status.success(), "{}", error(&done));
        let failed = Folder::run(Path::new("/dev/stdout"), BROKEN);
        assert!(!failed.status.success() && failed.stdout.is_empty());
    }

    #[test]
    fn a_descriptor_of_the_shell_takes_the_output() {
        let folder = Folder::new();
        let copy = folder.write(
            "copy.nt",
            "a longer text than the output has, so nothing of it may stay",
        );
        let input = folder.write("in.nt", FACT);
        for (script, expected) in [
            (
                "exec 5>&1; \"$0\" --rules none --no-metadata --buffer-output --output-format nt -o /dev/fd/5 \"$1\"",
                FACT,
            ),
            (
                "exec 5<>\"$2\"; \"$0\" --rules none --no-metadata --buffer-output --output-format nt -o /dev/fd/5 \"$1\"",
                "",
            ),
            (
                "cat \"$1\" | \"$0\" --rules none --no-metadata --buffer-output --input-format nt /dev/fd/0 -o \"$2\"",
                "",
            ),
        ] {
            let done = Command::new("/bin/sh")
                .args(["-c", script, env!("CARGO_BIN_EXE_inference-engine")])
                .args([&input, &copy])
                .output()
                .unwrap();
            assert!(done.status.success(), "{script}: {}", error(&done));
            assert_eq!(String::from_utf8_lossy(&done.stdout), expected);
            if expected.is_empty() {
                assert_eq!(fs::read_to_string(&copy).unwrap(), FACT);
                fs::write(&copy, "again a text that is longer than the output").unwrap();
            }
        }
    }

    #[test]
    fn a_folder_that_takes_no_files_is_an_error_before_the_run() {
        let folder = Folder::new();
        fs::create_dir(folder.path("closed")).unwrap();
        let output = folder.write("closed/out.nt", "old");
        set_mode(&folder.path("closed"), 0o555);
        if fs::write(folder.path("closed/other"), "").is_err() {
            let error = Folder::refused(&output);
            let closed = folder.path("closed");
            assert!(error.contains(closed.to_str().unwrap()), "{error}");
            assert!(error.contains("leave --buffer-output out"), "{error}");
            assert_eq!(fs::read_to_string(&output).unwrap(), "old");
        }
        set_mode(&folder.path("closed"), 0o755);
    }

    #[test]
    fn the_file_of_the_metadata_is_treated_alike() {
        let folder = Folder::new();
        let metadata = folder.write("real.nq", "old");
        set_mode(&metadata, 0o664);
        symlink("real.nq", folder.path("meta.nq")).unwrap();
        let input = folder.write("in.nt", FACT);
        let done = Command::new(env!("CARGO_BIN_EXE_inference-engine"))
            .args(["--rules", "none", "--buffer-output", "--metadata-output"])
            .arg(folder.path("meta.nq"))
            .arg("-o")
            .arg(folder.path("out.nt"))
            .arg(input)
            .output()
            .unwrap();
        assert!(done.status.success(), "{}", error(&done));
        assert!(folder.path("meta.nq").is_symlink());
        assert_eq!(mode(&metadata), 0o664);
        assert!(fs::read_to_string(&metadata).unwrap().contains("prov#"));
    }
}
