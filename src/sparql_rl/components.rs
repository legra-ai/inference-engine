//! The circles of a graph.

/// The largest sets of nodes that all lead to each other, each after those that it leads to
/// (Tarjan's algorithm, without recursion).
// bounded: the nodes, which are parts of one rule set.
pub(super) struct Components {
    /// The set of each node.
    pub of: Vec<usize>,
    pub members: Vec<Vec<usize>>,
}
impl Components {
    /// `next` gives the node at the end of each edge of a node, by its place.
    pub fn new(count: usize, next: impl Fn(usize, usize) -> Option<usize>) -> Self {
        const NONE: usize = usize::MAX;
        let mut found = Self {
            of: vec![NONE; count],
            members: Vec::new(),
        };
        let mut order = vec![NONE; count];
        let mut lowest = vec![NONE; count];
        let mut number = 0;
        // bounded: each node is at most once on either stack.
        let mut open = Vec::new();
        let mut path: Vec<(usize, usize)> = Vec::new();
        for start in 0..count {
            if order[start] != NONE {
                continue;
            }
            path.push((start, 0));
            while let Some((node, edge)) = path.last_mut() {
                let node = *node;
                if *edge == 0 && order[node] == NONE {
                    order[node] = number;
                    lowest[node] = number;
                    number += 1;
                    open.push(node);
                }
                if let Some(on) = next(node, *edge) {
                    *edge += 1;
                    if order[on] == NONE {
                        path.push((on, 0));
                    } else if found.of[on] == NONE {
                        lowest[node] = lowest[node].min(order[on]);
                    }
                    continue;
                }
                path.pop();
                if let Some((reader, _)) = path.last() {
                    lowest[*reader] = lowest[*reader].min(lowest[node]);
                }
                if lowest[node] == order[node] {
                    let first = open.iter().rposition(|member| *member == node);
                    let members = open.split_off(first.unwrap_or(0));
                    for &member in &members {
                        found.of[member] = found.members.len();
                    }
                    found.members.push(members);
                }
            }
        }
        found
    }
}
