//! The memory and processors that this process may use.
use std::num::NonZeroUsize;

/// A container limit counts, not only what the machine has.
#[derive(Clone, Copy, Debug)]
pub(super) struct Limits {
    pub memory: u64,
    /// Whether the limit is enforced by killing the process.
    pub enforced: bool,
    pub workers: NonZeroUsize,
}
impl Limits {
    pub fn detect() -> Self {
        let machine = platform::machine_memory();
        let container = platform::container_memory().filter(|bytes| *bytes < machine);
        Self {
            memory: container.unwrap_or(machine),
            enforced: container.is_some(),
            // The standard library reads the affinity mask and the processor quota of
            // cgroups v1 and v2, rounded down but at least one.
            workers: std::thread::available_parallelism().unwrap_or(NonZeroUsize::MIN),
        }
    }
    /// The memory to plan with. An enforced limit leaves room for the allocator and
    /// for files that the system has in memory; a machine is shared with other programs.
    pub const fn budget(self) -> u64 {
        if self.enforced {
            self.memory / 100 * 75
        } else {
            self.memory / 2
        }
    }
    /// The memory that this process has in use now, where that is known.
    pub fn resident_set() -> Option<u64> {
        platform::resident_set()
    }
}

/// What to assume when the system does not tell its memory.
const UNKNOWN_MEMORY: u64 = 2 << 30;

#[cfg(target_os = "linux")]
mod platform {
    use std::path::{Path, PathBuf};

    /// Memory limits of the control groups of a process.
    struct Groups {
        /// Where the hierarchies are mounted.
        root: PathBuf,
        /// `/proc/self/cgroup`: a line with number, controllers and path for each.
        own: String,
    }
    impl Groups {
        /// Hierarchies of version 2 and 1: directory, controller and file.
        const HIERARCHIES: [[&str; 3]; 2] = [
            ["", "", "memory.max"],
            ["memory", "memory", "memory.limit_in_bytes"],
        ];
        fn path(&self, controller: &str) -> Option<&str> {
            self.own.lines().find_map(|line| {
                let mut parts = line.splitn(3, ':');
                let (_, names, path) = (parts.next()?, parts.next()?, parts.next()?);
                let named = names.split(',').any(|name| name == controller);
                named.then(|| path.trim_start_matches('/'))
            })
        }
        /// The least limit of a group and its ancestors, which all count. Inside a
        /// container the path can name directories that are not mounted; the root of
        /// the hierarchy is always looked at.
        fn limit(&self) -> Option<u64> {
            let limits = Self::HIERARCHIES
                .iter()
                .flat_map(|[place, controller, file]| {
                    let root = self.root.join(place);
                    let group = root.join(self.path(controller).unwrap_or_default());
                    let groups: Vec<_> = group
                        .ancestors()
                        .take_while(|group| group.starts_with(&root))
                        .map(|group| group.join(file))
                        .collect();
                    groups
                });
            // `max` is not a number: there is no limit.
            limits.filter_map(|file| number(&file)).min()
        }
    }
    fn number(file: &Path) -> Option<u64> {
        std::fs::read_to_string(file).ok()?.trim().parse().ok()
    }
    /// A line such as `VmRSS:   1234 kB`.
    fn kibibytes(file: &str, name: &str) -> Option<u64> {
        let text = std::fs::read_to_string(file).ok()?;
        let line = text.lines().find_map(|line| line.strip_prefix(name))?;
        let count: u64 = line.trim().strip_suffix("kB")?.trim().parse().ok()?;
        Some(count * 1024)
    }
    pub fn container_memory() -> Option<u64> {
        Groups {
            root: "/sys/fs/cgroup".into(),
            own: std::fs::read_to_string("/proc/self/cgroup").unwrap_or_default(),
        }
        .limit()
    }
    pub fn machine_memory() -> u64 {
        kibibytes("/proc/meminfo", "MemTotal:").unwrap_or(super::UNKNOWN_MEMORY)
    }
    pub fn resident_set() -> Option<u64> {
        kibibytes("/proc/self/status", "VmRSS:")
    }

    #[cfg(test)]
    mod tests {
        use super::*;
        fn groups(files: &[(&str, &str)], own: &str) -> Option<u64> {
            let root = tempfile::tempdir().unwrap();
            for (file, text) in files {
                let file = root.path().join(file);
                std::fs::create_dir_all(file.parent().unwrap()).unwrap();
                std::fs::write(file, text).unwrap();
            }
            let groups = Groups {
                root: root.path().to_owned(),
                own: own.to_owned(),
            };
            groups.limit()
        }
        #[test]
        fn version_2_takes_the_least_limit_of_the_group_and_its_ancestors() {
            let files = [
                ("memory.max", "max\n"),
                ("a/memory.max", "1000\n"),
                ("a/b/memory.max", "2000\n"),
            ];
            assert_eq!(groups(&files, "0::/a/b\n"), Some(1000));
            assert_eq!(groups(&files[..1], "0::/a/b\n"), None);
        }
        #[test]
        fn version_1_has_a_hierarchy_for_memory() {
            let files = [
                ("memory/memory.limit_in_bytes", "9223372036854771712\n"),
                ("memory/a/memory.limit_in_bytes", "5000\n"),
            ];
            assert_eq!(
                groups(&files, "3:cpu:/x\n2:hugetlb,memory:/a\n"),
                Some(5000)
            );
        }
        #[test]
        fn a_path_of_the_host_that_is_not_mounted_leaves_the_root() {
            let files = [("memory.max", "700\n")];
            assert_eq!(
                groups(&files, "0::/system.slice/docker-1.scope\n"),
                Some(700)
            );
        }
        #[test]
        fn the_resident_set_is_known() {
            assert!(resident_set().is_some_and(|bytes| bytes > 100_000));
        }
    }
}
#[cfg(not(target_os = "linux"))]
mod platform {
    use sysinfo::{MemoryRefreshKind, System};

    // macOS has no limits for a group of processes, and the memory limit of a Windows
    // job is not detected; `--max-memory` is for that.
    pub const fn container_memory() -> Option<u64> {
        None
    }
    pub fn machine_memory() -> u64 {
        let total = System::new().map(|mut system| {
            system.refresh_memory_specifics(MemoryRefreshKind::nothing().with_ram());
            system.total_memory()
        });
        total
            .ok()
            .filter(|bytes| *bytes > 0)
            .unwrap_or(super::UNKNOWN_MEMORY)
    }
    pub const fn resident_set() -> Option<u64> {
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn a_limit_is_detected() {
        let limits = Limits::detect();
        assert!(limits.memory >= 64 << 20 && limits.budget() < limits.memory);
    }
}
