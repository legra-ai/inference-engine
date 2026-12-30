//! What a file of Linux has beside its content, mode and owner.
use rustix::{
    fs::{fgetxattr, flistxattr},
    io::Errno,
};
use std::{fs::File, io, os::fd::AsFd, path::Path};

/// The extra attributes of a file, such as its access control list.
pub(super) struct Attributes;
impl Attributes {
    const RIGHTS: &[u8] = b"system.posix_acl_access";
    /// What the system calculates from the content.
    const CALCULATED: [&[u8]; 2] = [b"security.ima", b"security.evm"];

    /// Whether another file has all that the one at the path has, with the same values. It may have
    /// more, since the system gives some to each new file, but no more rights.
    pub fn are_kept(path: &Path, new: &File) -> io::Result<bool> {
        let old = File::open(path)?;
        for name in Self::names(&old)?
            .split(|byte| *byte == 0)
            .chain([Self::RIGHTS])
        {
            let counts = !name.is_empty() && !Self::CALCULATED.contains(&name);
            if counts && Self::value(&old, name)? != Self::value(new, name)? {
                return Ok(false);
            }
        }
        Ok(true)
    }
    fn names(file: &File) -> io::Result<Vec<u8>> {
        // bounded: Linux allows 64 KiB.
        let mut names = Vec::with_capacity(1 << 16);
        match flistxattr(file.as_fd(), rustix::buffer::spare_capacity(&mut names)) {
            Ok(_) | Err(Errno::NOTSUP) => Ok(names),
            Err(error) => Err(error.into()),
        }
    }
    fn value(file: &File, name: &[u8]) -> io::Result<Option<Vec<u8>>> {
        // bounded: Linux allows 64 KiB.
        let mut value = Vec::with_capacity(1 << 16);
        match fgetxattr(
            file.as_fd(),
            name,
            rustix::buffer::spare_capacity(&mut value),
        ) {
            Ok(_) => Ok(Some(value)),
            Err(Errno::NODATA | Errno::NOTSUP) => Ok(None),
            Err(error) => Err(error.into()),
        }
    }
}
