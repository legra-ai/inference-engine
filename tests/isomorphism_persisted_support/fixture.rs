//! Stream fixture records directly into separate source/target native stores.
use super::{
    Case,
    disk::{NAMES, NATIVE_CACHE, NESTED, ROWS, TERMS, blocking},
};
use iri_rfc3987::Iri;
use rdf_structural_model::{BaseDirection, LanguageTag, Literal};
use redb::Database;
use std::{io, path::PathBuf};

pub async fn create(path: PathBuf, case: Case, target: bool) -> io::Result<()> {
    blocking(move || {
        let db = Database::builder()
            .set_cache_size(NATIVE_CACHE)
            .create(path)
            .map_err(io::Error::other)?;
        let tx = db.begin_write().map_err(io::Error::other)?;
        {
            let mut terms = tx.open_table(TERMS).map_err(io::Error::other)?;
            let mut nested = tx.open_table(NESTED).map_err(io::Error::other)?;
            let mut rows = tx.open_table(ROWS).map_err(io::Error::other)?;
            let mut names = tx.open_table(NAMES).map_err(io::Error::other)?;
            let base = if target { 9000 } else { 1000 };
            let default_graph = if case == Case::EmptyDefault {
                base + 100
            } else {
                0
            };
            let count = if case == Case::Larger { 8 } else { 3 };
            terms
                .insert(base + 10, (0, "urn:predicate"))
                .map_err(io::Error::other)?;
            // No graph-sized fixture Vec: each native record is committed from a bounded row.
            for i in 0..count {
                let object = if target && case == Case::LastPermutation {
                    count - 1 - i
                } else {
                    i
                };
                terms
                    .insert(base + 100 + i, (1, "snapshot-scoped-blank"))
                    .map_err(io::Error::other)?;
                let lexical = format!("urn:object:{object}");
                assert!(lexical.len() <= 64);
                terms
                    .insert(base + 1000 + i, (0, lexical.as_str()))
                    .map_err(io::Error::other)?;
                rows.insert(
                    (default_graph, i),
                    (base + 100 + i, base + 10, base + 1000 + i),
                )
                .map_err(io::Error::other)?;
            }
            if matches!(
                case,
                Case::LiteralEqual
                    | Case::LiteralLexicalMismatch
                    | Case::LiteralLanguageMismatch
                    | Case::LiteralDirectionMismatch
            ) {
                let tag = LanguageTag::try_new(if target {
                    "en-US".to_owned()
                } else {
                    "EN-us".to_owned()
                })
                .map_err(io::Error::other)?;
                let literal = match case {
                    Case::LiteralEqual => Literal::language_tagged("value", tag),
                    Case::LiteralLexicalMismatch => Literal::typed(
                        if target { "1" } else { "01" },
                        Iri::parse("http://www.w3.org/2001/XMLSchema#integer")
                            .unwrap()
                            .into(),
                    )
                    .map_err(io::Error::other)?,
                    Case::LiteralLanguageMismatch => Literal::language_tagged(
                        "value",
                        LanguageTag::try_new(if target {
                            "fr".to_owned()
                        } else {
                            "en".to_owned()
                        })
                        .map_err(io::Error::other)?,
                    ),
                    Case::LiteralDirectionMismatch => Literal::directional(
                        "value",
                        tag,
                        if target {
                            BaseDirection::Rtl
                        } else {
                            BaseDirection::Ltr
                        },
                    ),
                    _ => unreachable!(),
                };
                let payload = serde_json::to_string(&literal).map_err(io::Error::other)?;
                assert!(payload.len() <= 512);
                terms
                    .insert(base + 600, (3, payload.as_str()))
                    .map_err(io::Error::other)?;
                rows.insert(
                    (default_graph, count + 1),
                    (base + 100, base + 10, base + 600),
                )
                .map_err(io::Error::other)?;
            }
            if !matches!(case, Case::Larger | Case::LastPermutation) {
                terms
                    .insert(base + 700, (0, "urn:empty"))
                    .map_err(io::Error::other)?;
                terms
                    .insert(base + 800, (2, "nested"))
                    .map_err(io::Error::other)?;
                nested
                    .insert(base + 800, (base + 101, base + 10, base + 102))
                    .map_err(io::Error::other)?;
                rows.insert((default_graph, count), (base + 100, base + 10, base + 800))
                    .map_err(io::Error::other)?;
                if !(target && case == Case::MissingEmpty) {
                    names.insert(base + 700, ()).map_err(io::Error::other)?;
                }
                let graph = if target && case == Case::SharedMismatch {
                    base + 101
                } else {
                    base + 100
                };
                names.insert(graph, ()).map_err(io::Error::other)?;
                rows.insert(
                    (
                        graph,
                        if case == Case::EmptyDefault {
                            count + 2
                        } else {
                            0
                        },
                    ),
                    (base + 102, base + 10, base + 101),
                )
                .map_err(io::Error::other)?;
            }
        }
        tx.commit().map_err(io::Error::other)?;
        // Close and reopen in another operation; reads never use the write-time handles.
        drop(db);
        Ok(())
    })
    .await
}
