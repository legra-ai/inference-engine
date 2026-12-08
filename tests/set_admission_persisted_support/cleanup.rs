//! Abort deletes at most one indexed row in each native transaction.
use super::disk::{COUNTS, Db, MEMBERS, META, NAMES, error};
use redb::ReadableTable;
use std::io;

pub async fn clear(db: &Db, limit: u64, commits: &mut u64) -> io::Result<()> {
    let mut remaining = limit;
    loop {
        charge(&mut remaining)?;
        let changed = db
            .operation(|db| {
                let tx = db.begin_write().map_err(error)?;
                let removed = {
                    let mut table = tx.open_table(MEMBERS).map_err(error)?;
                    let key = table
                        .iter()
                        .map_err(error)?
                        .next()
                        .transpose()
                        .map_err(error)?
                        .map(|(k, _)| k.value());
                    if let Some(key) = key {
                        table.remove(key).map_err(error)?;
                        true
                    } else {
                        false
                    }
                };
                tx.commit().map_err(error)?;
                Ok(removed)
            })
            .await?;
        *commits += 1;
        if !changed {
            break;
        }
    }
    loop {
        charge(&mut remaining)?;
        let changed = db
            .operation(|db| {
                let tx = db.begin_write().map_err(error)?;
                let removed = {
                    let mut table = tx.open_table(NAMES).map_err(error)?;
                    let key = table
                        .iter()
                        .map_err(error)?
                        .next()
                        .transpose()
                        .map_err(error)?
                        .map(|(k, _)| k.value());
                    if let Some(key) = key {
                        table.remove(key).map_err(error)?;
                        true
                    } else {
                        false
                    }
                };
                tx.commit().map_err(error)?;
                Ok(removed)
            })
            .await?;
        *commits += 1;
        if !changed {
            break;
        }
    }
    loop {
        charge(&mut remaining)?;
        let changed = db
            .operation(|db| {
                let tx = db.begin_write().map_err(error)?;
                let removed = {
                    let mut table = tx.open_table(COUNTS).map_err(error)?;
                    let key = table
                        .iter()
                        .map_err(error)?
                        .next()
                        .transpose()
                        .map_err(error)?
                        .map(|(k, _)| k.value());
                    if let Some(key) = key {
                        table.remove(key).map_err(error)?;
                        true
                    } else {
                        false
                    }
                };
                tx.commit().map_err(error)?;
                Ok(removed)
            })
            .await?;
        *commits += 1;
        if !changed {
            break;
        }
    }
    // bounded: metadata has exactly two scalar keys; remove one per transaction too.
    for key in [0, 1] {
        charge(&mut remaining)?;
        db.operation(move |db| {
            let tx = db.begin_write().map_err(error)?;
            tx.open_table(META)
                .map_err(error)?
                .remove(key)
                .map_err(error)?;
            tx.commit().map_err(error)
        })
        .await?;
        *commits += 1;
    }
    Ok(())
}

fn charge(remaining: &mut u64) -> io::Result<()> {
    *remaining = remaining
        .checked_sub(1)
        .ok_or_else(|| io::Error::other("cleanup transaction cap"))?;
    Ok(())
}
