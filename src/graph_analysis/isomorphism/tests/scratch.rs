//! Bounded unit scratch with exhaustive per-operation poisoning injection.
use super::super::IsomorphismScratch;
use super::fixture::{Left, Right};
use std::{collections::BTreeMap, io};
#[derive(Default)]
pub struct Scratch {
    // bounded: each unit fixture has at most 64 blanks, bindings and frames.
    pub source: Vec<Left>,
    pub target: Vec<Right>,
    pub forward: BTreeMap<Left, Right>,
    pub inverse: BTreeMap<Right, Left>,
    pub frames: BTreeMap<u64, u64>,
    pub begun: bool,
    pub finalized: bool,
    pub fail_finalize: bool,
    pub fail_bind: bool,
    pub bindings: u64,
    pub operations: u64,
    pub fail_at: Option<u64>,
    pub poisoned: bool,
    pub corrupt_frame: bool,
}
impl Scratch {
    fn operation(&mut self) -> io::Result<()> {
        assert!(!self.poisoned, "operation after poisoned scratch");
        self.operations += 1;
        if self.fail_at == Some(self.operations) {
            self.poisoned = true;
            return Err(io::Error::other("injected scratch operation"));
        }
        Ok(())
    }
}
impl IsomorphismScratch<Left, Right> for Scratch {
    type Error = io::Error;
    async fn begin(&mut self) -> io::Result<()> {
        self.operation()?;
        assert!(!self.begun);
        self.begun = true;
        Ok(())
    }
    async fn finalize(&mut self) -> io::Result<()> {
        self.finalized = true;
        if self.fail_finalize {
            return Err(io::Error::other("cleanup"));
        }
        self.forward.clear();
        self.inverse.clear();
        Ok(())
    }
    async fn insert_source(&mut self, k: &Left) -> io::Result<()> {
        self.operation()?;
        if !self.source.contains(k) {
            assert!(self.source.len() < 64);
            self.source.push(*k)
        }
        Ok(())
    }
    async fn insert_target(&mut self, k: &Right) -> io::Result<()> {
        self.operation()?;
        if !self.target.contains(k) {
            assert!(self.target.len() < 64);
            self.target.push(*k)
        }
        Ok(())
    }
    async fn counts(&mut self) -> io::Result<(u64, u64)> {
        self.operation()?;
        Ok((self.source.len() as u64, self.target.len() as u64))
    }
    async fn source_at(&mut self, n: u64) -> io::Result<Option<Left>> {
        self.operation()?;
        Ok(self.source.get(n as usize).copied())
    }
    async fn target_at(&mut self, n: u64) -> io::Result<Option<Right>> {
        self.operation()?;
        Ok(self.target.get(n as usize).copied())
    }
    async fn forward(&mut self, k: &Left) -> io::Result<Option<Right>> {
        self.operation()?;
        Ok(self.forward.get(k).copied())
    }
    async fn inverse(&mut self, k: &Right) -> io::Result<Option<Left>> {
        self.operation()?;
        Ok(self.inverse.get(k).copied())
    }
    async fn bind(&mut self, s: &Left, t: &Right) -> io::Result<()> {
        self.operation()?;
        if self.fail_bind {
            return Err(io::Error::other("bind"));
        }
        assert!(!self.forward.contains_key(s) && !self.inverse.contains_key(t));
        self.forward.insert(*s, *t);
        self.inverse.insert(*t, *s);
        self.bindings += 1;
        Ok(())
    }
    async fn unbind(&mut self, s: &Left, t: &Right) -> io::Result<()> {
        self.operation()?;
        assert_eq!(self.forward.remove(s), Some(*t));
        assert_eq!(self.inverse.remove(t), Some(*s));
        Ok(())
    }
    async fn next_candidate(&mut self, d: u64) -> io::Result<u64> {
        self.operation()?;
        if self.corrupt_frame {
            return Ok(u64::MAX);
        }
        Ok(self.frames.get(&d).copied().unwrap_or(0))
    }
    async fn set_next_candidate(&mut self, d: u64, n: u64) -> io::Result<()> {
        self.operation()?;
        self.frames.insert(d, n);
        Ok(())
    }
}
