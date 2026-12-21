//! Care for the free space of the volume with the scratch files.
use std::{
    fmt, io,
    path::PathBuf,
    sync::atomic::{AtomicU64, Ordering},
};

/// Free and total bytes of a volume.
#[derive(Clone, Copy, Debug)]
struct Space {
    free: u64,
    total: u64,
}
impl Space {
    /// Never ask for more free space than this.
    const MOST: u64 = 10 << 30;
    /// The space that scratch leaves to everything else on the volume.
    const fn reserve(self) -> u64 {
        let part = self.total / 20;
        if part < Self::MOST { part } else { Self::MOST }
    }
    const fn is_low(self) -> bool {
        self.free < self.reserve()
    }
}

/// Stops a run before its scratch files fill their volume.
#[derive(Debug)]
pub(super) struct Volume {
    directory: PathBuf,
    /// Bytes written since the last look at the free space.
    unchecked: AtomicU64,
}
impl Volume {
    /// How much is written between two looks. A run with less scratch than this
    /// never fails for lack of a reserve.
    const INTERVAL: u64 = 64 << 20;

    pub const fn new(directory: PathBuf) -> Self {
        Self {
            directory,
            unchecked: AtomicU64::new(0),
        }
    }
    /// Take note of written bytes.
    pub fn written(&self, bytes: u64) -> io::Result<()> {
        if self.is_due(bytes) {
            self.check(self.space()?)?;
        }
        Ok(())
    }
    /// Count written bytes, and answer whether it is time to look again.
    fn is_due(&self, bytes: u64) -> bool {
        let due = self.unchecked.fetch_add(bytes, Ordering::Relaxed) + bytes >= Self::INTERVAL;
        if due {
            self.unchecked.store(0, Ordering::Relaxed);
        }
        due
    }
    fn space(&self) -> io::Result<Space> {
        let space = fs4::statvfs(&self.directory)?;
        Ok(Space {
            free: space.available_space(),
            total: space.total_space(),
        })
    }
    fn check(&self, space: Space) -> io::Result<()> {
        if !space.is_low() {
            return Ok(());
        }
        let error = LowSpace {
            space,
            directory: self.directory.clone(),
        };
        Err(io::Error::new(io::ErrorKind::StorageFull, error))
    }
}

#[derive(Debug)]
struct LowSpace {
    space: Space,
    directory: PathBuf,
}
impl fmt::Display for LowSpace {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        const MIB: u64 = 1 << 20;
        write!(
            f,
            "stopped before the scratch files fill the disk: {} MiB is free at {}, and {} MiB \
             is kept free; free some space or use --scratch-dir for another disk",
            self.space.free / MIB,
            self.directory.display(),
            self.space.reserve() / MIB,
        )
    }
}
impl std::error::Error for LowSpace {}

#[cfg(test)]
mod tests {
    use super::*;
    const GIB: u64 = 1 << 30;

    #[test]
    fn the_reserve_is_a_part_of_a_small_volume_and_fixed_for_a_large_one() {
        let low = |free, total| Space { free, total }.is_low();
        assert!(low(GIB / 4, 10 * GIB) && !low(GIB, 10 * GIB));
        assert!(low(9 * GIB, 4000 * GIB) && !low(11 * GIB, 4000 * GIB));
    }
    #[test]
    fn a_low_volume_stops_the_run_with_the_place_and_a_remedy() {
        let volume = Volume::new(PathBuf::from("/scratch"));
        let error = volume
            .check(Space {
                free: GIB,
                total: 1000 * GIB,
            })
            .unwrap_err();
        assert_eq!(error.kind(), io::ErrorKind::StorageFull);
        let message = error.to_string();
        for part in [
            "1024 MiB is free at /scratch",
            "10240 MiB is kept",
            "--scratch-dir",
        ] {
            assert!(message.contains(part), "{message}");
        }
    }
    #[test]
    fn the_volume_is_looked_at_once_per_interval() {
        let volume = Volume::new(std::env::temp_dir());
        assert!(!volume.is_due(Volume::INTERVAL - 1));
        assert!(!volume.is_due(0));
        assert!(volume.is_due(1));
        assert!(!volume.is_due(1));
        let space = volume.space().unwrap();
        assert!(space.total > 0 && space.free <= space.total);
    }
}
