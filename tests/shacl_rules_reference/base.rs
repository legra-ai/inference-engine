//! Parts of queries that read the statements of the input alone.
use super::{BASE, Choice};

/// The query with `GRAPH <urn:graph:base>` around what stands between two braces somewhere.
pub(super) fn part(choice: &mut Choice, query: &str) -> String {
    let (head, pattern) = query.split_once("WHERE").unwrap();
    let opened: Vec<_> = pattern.match_indices('{').map(|(at, _)| at).collect();
    let open = opened[choice.below(opened.len())];
    let mut depth = 0;
    let closed = pattern[open..].char_indices().find(|(_, c)| {
        match c {
            '{' => depth += 1,
            '}' => depth -= 1,
            _ => {}
        }
        depth == 0
    });
    let close = open + closed.unwrap().0;
    let (before, inside, after) = (
        &pattern[..=open],
        &pattern[open + 1..close],
        &pattern[close..],
    );
    format!("{head}WHERE{before} GRAPH <{BASE}> {{{inside}}} {after}")
}
