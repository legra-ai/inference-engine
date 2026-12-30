//! What only systems with modes, links and pipes have.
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
fn inode(path: &Path) -> u64 {
    fs::metadata(path).unwrap().ino()
}

#[test]
fn a_file_keeps_its_mode_and_is_private_until_it_is_complete() {
    for old in [0o664, 0o604, 0o600] {
        let folder = Folder::new();
        let output = folder.write("out.nt", "old");
        set_mode(&output, old);
        let before = inode(&output);
        let child = Folder::in_the_middle(&output);
        if let Some(unfinished) = folder.unfinished() {
            assert_eq!(mode(&unfinished), 0o600);
        }
        let done = Folder::end(child, FACT);
        assert!(done.status.success(), "{}", error(&done));
        assert_eq!(mode(&output), old);
        assert_eq!(fs::read_to_string(&output).unwrap(), FACT);
        assert_ne!(inode(&output), before, "it is replaced in one step");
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
fn a_file_whose_group_cannot_be_kept_is_written_in_place() {
    let folder = Folder::new();
    let output = folder.path("out.nt");
    // On macOS, a file gets the group of its folder, and few users are in that of `/tmp`.
    let elsewhere = tempfile::NamedTempFile::new_in("/tmp").unwrap();
    if elsewhere.persist(&output).is_err() {
        return; // Another disk.
    }
    let group = fs::metadata(&output).unwrap().gid();
    let new = folder.write("new.nt", "");
    if fs::metadata(&new).unwrap().gid() == group || chown(&new, None, Some(group)).is_ok() {
        return;
    }
    set_mode(&output, 0o640);
    let before = inode(&output);
    Folder::succeed(&output);
    assert_eq!(inode(&output), before);
    assert_eq!(fs::metadata(&output).unwrap().gid(), group);
    assert_eq!(mode(&output), 0o640);
    assert_eq!(fs::read_to_string(&output).unwrap(), FACT);
}

#[test]
fn all_names_of_a_file_have_the_new_content() {
    let folder = Folder::new();
    let output = folder.write("out.nt", "a longer text than the output has");
    let other = folder.path("other.nt");
    fs::hard_link(&output, &other).unwrap();
    let failed = Folder::run(&output, BROKEN);
    assert!(!failed.status.success());
    assert!(fs::read_to_string(&other).unwrap().starts_with("a longer"));
    Folder::succeed(&output);
    assert_eq!(fs::read_to_string(&other).unwrap(), FACT);
    assert_eq!(inode(&output), inode(&other));
    assert_eq!(folder.names(), ["other.nt", "out.nt"]);
}

/// Runs a tool that is not on every machine.
#[cfg(any(target_os = "linux", target_os = "macos"))]
fn tool(name: &str, args: &[&str], path: &Path) -> Option<String> {
    let done = Command::new(name).args(args).arg(path).output().ok()?;
    let text = String::from_utf8(done.stdout).unwrap();
    done.status.success().then_some(text)
}
#[cfg(target_os = "linux")]
#[test]
fn a_file_keeps_its_access_control_list_and_attributes() {
    let show = |path: &Path| {
        let rights = tool("getfacl", &["-pn"], path);
        [rights, tool("getfattr", &["-d", "--absolute-names"], path)]
    };
    let named: [(&str, &[&str]); 2] = [
        ("setfacl", &["-m", "u:65534:r"]),
        ("setfattr", &["-n", "user.note", "-v", "kept"]),
    ];
    for (name, args) in named {
        let folder = Folder::new();
        let output = folder.write("out.nt", "old");
        if tool(name, args, &output).is_none() {
            eprintln!("{name} does not work here");
            continue;
        }
        let (before, shown) = (inode(&output), show(&output));
        Folder::succeed(&output);
        assert_eq!(fs::read_to_string(&output).unwrap(), FACT);
        assert_eq!(show(&output), shown);
        assert_eq!(inode(&output), before);
    }
    // Each new file of this folder gets a list, which the old file does not have.
    let folder = Folder::new();
    let output = folder.write("out.nt", "old");
    set_mode(&output, 0o640);
    if tool("setfacl", &["-dm", "u:65534:rw"], folder.0.path()).is_some() {
        let shown = show(&output);
        Folder::succeed(&output);
        assert_eq!(show(&output), shown);
        // A file that has the usual list is replaced.
        let usual = folder.write("usual.nt", "old");
        let (before, shown) = (inode(&usual), show(&usual));
        Folder::succeed(&usual);
        assert_eq!(show(&usual), shown);
        assert_ne!(inode(&usual), before);
    }
}

#[cfg(target_os = "macos")]
#[test]
fn a_file_keeps_its_access_control_list_and_attributes() {
    let show = |path: &Path| {
        let rights = Command::new("ls").arg("-le").arg(path).output().unwrap();
        let rights = String::from_utf8(rights.stdout).unwrap();
        // The first line has the size and the time.
        let rights: Vec<_> = rights.lines().skip(1).map(str::to_owned).collect();
        (rights, tool("xattr", &["-p", "user.note"], path))
    };
    let folder = Folder::new();
    let output = folder.write("out.nt", "a longer text than the output has");
    set_mode(&output, 0o640);
    tool("chmod", &["+a", "everyone deny execute"], &output).unwrap();
    tool("xattr", &["-w", "user.note", "kept"], &output).unwrap();
    let (before, shown) = (inode(&output), show(&output));
    assert_eq!(shown.0.len(), 1);
    assert!(shown.1.is_some());
    assert!(!Folder::run(&output, BROKEN).status.success());
    assert_eq!(inode(&output), before);
    Folder::succeed(&output);
    assert_eq!(fs::read_to_string(&output).unwrap(), FACT);
    assert_eq!((show(&output), mode(&output)), (shown, 0o640));
    assert_ne!(inode(&output), before, "it is replaced in one step");
    assert_eq!(folder.names(), ["out.nt"]);
}

/// It cannot be cloned, or its clone could not be renamed or deleted.
#[cfg(target_os = "macos")]
#[test]
fn a_file_that_cannot_be_read_or_deleted_is_written_in_place() {
    let folder = Folder::new();
    let output = folder.write("out.nt", "a longer text than the output has");
    let before = inode(&output);
    let check = |allow: &dyn Fn(), forbid: &dyn Fn()| {
        for (input, text) in [(BROKEN, "a longer text than the output has"), (FACT, FACT)] {
            forbid();
            let done = Folder::run(&output, input);
            assert_eq!(done.status.success(), input == FACT, "{}", error(&done));
            allow();
            assert_eq!(fs::read_to_string(&output).unwrap(), text);
            assert_eq!(inode(&output), before);
            assert_eq!(folder.names(), ["out.nt"]);
        }
        fs::write(&output, "a longer text than the output has").unwrap();
    };
    check(&|| set_mode(&output, 0o600), &|| set_mode(&output, 0o200));
    let list = |args: &[&str]| tool("chmod", args, &output).map(drop).unwrap();
    for entry in ["everyone deny read", "everyone deny delete"] {
        check(&|| list(&["-N"]), &|| list(&["+a", entry]));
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
        let done = Folder::run(&output, FACT);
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
        let done = Folder::run_held(&output, input);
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
    for (held, expected) in [(true, ""), (false, FACT)] {
        let run = if held { Folder::run_held } else { Folder::run };
        let failed = run(Path::new("/dev/stdout"), BROKEN);
        assert!(!failed.status.success());
        assert_eq!(String::from_utf8_lossy(&failed.stdout), expected);
    }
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
            "exec 5>&1; \"$0\" --rules none --no-metadata --output-format nt -o /dev/fd/5 \"$1\"",
            FACT,
        ),
        (
            "exec 5<>\"$2\"; \"$0\" --rules none --no-metadata --output-format nt -o /dev/fd/5 \"$1\"",
            "",
        ),
        (
            "cat \"$1\" | \"$0\" --rules none --no-metadata --input-format nt /dev/fd/0 -o \"$2\"",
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
fn a_file_in_a_folder_that_takes_no_files_is_written_in_place() {
    let folder = Folder::new();
    let closed = folder.path("closed");
    fs::create_dir(&closed).unwrap();
    let output = folder.write("closed/out.nt", "a longer text than the output has");
    let before = inode(&output);
    set_mode(&closed, 0o555);
    if fs::write(folder.path("closed/other"), "").is_err() {
        assert!(!Folder::run(&output, BROKEN).status.success());
        assert!(fs::read_to_string(&output).unwrap().starts_with("a longer"));
        Folder::succeed(&output);
        assert_eq!(fs::read_to_string(&output).unwrap(), FACT);
        assert_eq!(inode(&output), before);
        let error = Folder::refused(&folder.path("closed/absent.nt"));
        assert!(error.contains("absent.nt"), "{error}");
    }
    set_mode(&closed, 0o755);
}

#[test]
fn the_file_of_the_metadata_is_treated_alike() {
    let folder = Folder::new();
    let metadata = folder.write("real.nq", "old");
    set_mode(&metadata, 0o664);
    symlink("real.nq", folder.path("meta.nq")).unwrap();
    let input = folder.write("in.nt", FACT);
    let done = Command::new(env!("CARGO_BIN_EXE_inference-engine"))
        .args(["--rules", "none", "--metadata-output"])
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
