//! Which shapes or constraints have rows.
use super::{output::Rows, pass::Pass};
use sort_governor::ColumnRow;
use std::io;

impl Pass {
    /// The numbers that rows start with, once each. An estimate counts whole blocks, so it finds
    /// rows for nearly every shape of a large shapes graph.
    pub async fn numbers<const N: usize>(rows: &Rows<N>) -> io::Result<Vec<u64>>
    where
        [u64; N]: ColumnRow<N>,
    {
        let mut rows = rows.cursor();
        let mut first = [0; N];
        // bounded: by the shapes or constraints that the numbers are for.
        let mut numbers = Vec::new();
        while let Some(found) = rows.seek(&first).await? {
            let number = found[0][0];
            numbers.push(number);
            first[0] = number + 1;
        }
        Ok(numbers)
    }
}
