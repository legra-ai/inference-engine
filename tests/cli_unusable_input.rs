//! An input that cannot be read is found before an output is opened, as that empties it.
#![cfg(feature = "cli")]
use std::{fs, path::Path, process::Command};

const FACT: &str = "<urn:a> <urn:p> <urn:b> .\n";

/// The output that exists keeps its text, and no new one is left.
fn an_unusable_input_changes_nothing(folder: &Path, inputs: &[&Path], unusable: &str) {
    for exists in [true, false] {
        for holding in [None, Some("--buffer-output"), Some("--direct-output")] {
            let outputs = ["out.nt", "meta.nq"].map(|name| folder.join(name));
            for output in &outputs {
                match exists {
                    true => fs::write(output, "old").unwrap(),
                    false => assert!(!output.exists()),
                }
            }
            let done = Command::new(env!("CARGO_BIN_EXE_inference-engine"))
                .args(inputs)
                .args(holding)
                .arg("-o")
                .arg(&outputs[0])
                .arg("--metadata-output")
                .arg(&outputs[1])
                .output()
                .unwrap();
            assert_eq!(done.status.code(), Some(1));
            let message = String::from_utf8_lossy(&done.stderr);
            assert!(message.contains(unusable), "{message}");
            for output in &outputs {
                assert_eq!(output.exists(), exists, "{}", output.display());
                if exists {
                    assert_eq!(fs::read_to_string(output).unwrap(), "old");
                    fs::remove_file(output).unwrap();
                }
            }
        }
    }
}

#[test]
fn an_input_that_is_absent_or_no_rdf_file_changes_nothing() {
    let folder = tempfile::tempdir().unwrap();
    let folder = folder.path();
    let usable = folder.join("in.nt");
    fs::write(&usable, FACT).unwrap();
    fs::write(folder.join("in.text"), FACT).unwrap();
    fs::create_dir(folder.join("folder.nt")).unwrap();
    for name in ["absent.nt", "in.text", "folder.nt"] {
        let input = folder.join(name);
        an_unusable_input_changes_nothing(folder, &[&input], name);
        an_unusable_input_changes_nothing(folder, &[&usable, &input], name);
        an_unusable_input_changes_nothing(folder, &[&input, &usable], name);
    }
}

#[cfg(unix)]
#[test]
fn an_input_without_permission_changes_nothing() {
    use std::os::unix::fs::PermissionsExt;
    let folder = tempfile::tempdir().unwrap();
    let folder = folder.path();
    let [usable, closed] = ["in.nt", "closed.nt"].map(|name| folder.join(name));
    fs::write(&usable, FACT).unwrap();
    fs::write(&closed, FACT).unwrap();
    fs::set_permissions(&closed, fs::Permissions::from_mode(0o000)).unwrap();
    if fs::File::open(&closed).is_ok() {
        return; // An administrator may read everything.
    }
    an_unusable_input_changes_nothing(folder, &[&closed], "closed.nt");
    an_unusable_input_changes_nothing(folder, &[&usable, &closed], "closed.nt");
}
