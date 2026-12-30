//! What is left when the disk is full. Only macOS makes a small disk without an administrator.
use super::*;
use std::collections::BTreeSet;

/// A small disk with room for one result and not for two.
struct Disk {
    _folder: Folder,
    place: PathBuf,
}
impl Disk {
    fn new(system: &str) -> Option<Self> {
        let folder = Folder::new();
        let (image, place) = (folder.path("disk.dmg"), folder.path("disk"));
        fs::create_dir(&place).unwrap();
        let hdiutil = |args: &[&str], paths: [&Path; 2]| {
            let mut command = Command::new("hdiutil");
            let done = command.args(args).args(paths).output().ok()?;
            done.status.success().then_some(())
        };
        let size = [
            "create", "-quiet", "-size", "30m", "-fs", system, "-volname",
        ];
        hdiutil(&size, [Path::new("small"), &image])?;
        let attach = ["attach", "-quiet", "-nobrowse", "-mountpoint"];
        hdiutil(&attach, [&place, &image])?;
        let _folder = folder;
        Some(Self { _folder, place })
    }
}
impl Drop for Disk {
    fn drop(&mut self) {
        let mut command = Command::new("hdiutil");
        let _ = command
            .args(["detach", "-quiet", "-force"])
            .arg(&self.place)
            .status();
    }
}
#[test]
fn a_full_disk_never_costs_the_only_good_result() {
    // The first can keep a file without a name, and the second cannot.
    for system in ["APFS", "HFS+"] {
        let Some(disk) = Disk::new(system) else {
            eprintln!("hdiutil does not work here");
            return;
        };
        let line = |number| format!("<urn:a{number}> <urn:p> \"{}\" .\n", "x".repeat(1000));
        let input: String = (0..18_000).map(line).collect();
        let output = disk.place.join("out.nt");
        fs::write(&output, "old").unwrap();
        // This file is copied into, and the copy does not fit.
        fs::hard_link(&output, disk.place.join("other.nt")).unwrap();
        let failed = Folder::run(&output, &input);
        let message = error(&failed);
        assert_eq!(failed.status.code(), Some(1), "{system}: {message}");
        assert!(message.contains("out.nt is incomplete"), "{message}");
        let (_, kept) = message.split_once("the complete result is in ").unwrap();
        let kept = Path::new(kept.lines().next().unwrap());
        assert_eq!(kept.parent().unwrap(), disk.place);
        assert!(kept.to_str().unwrap().ends_with(".partial"));
        let lines = |text: &str| text.lines().map(str::to_owned).collect::<BTreeSet<_>>();
        assert_eq!(lines(&fs::read_to_string(kept).unwrap()), lines(&input));
        fs::remove_file(kept).unwrap();

        // Not even one fits.
        fs::write(&output, "old").unwrap();
        fs::write(disk.place.join("full"), vec![1; 15 << 20]).unwrap();
        let failed = Folder::run(&output, &input);
        let message = error(&failed);
        assert_eq!(failed.status.code(), Some(1), "{system}: {message}");
        assert!(
            message.contains("its old content is unchanged"),
            "{message}"
        );
        assert_eq!(fs::read_to_string(&output).unwrap(), "old");
        drop(disk);
    }
}
