use super::{Shape, ShapeIndex, ShapeProblem};

/// How far the search is with a shape.
#[derive(Clone, Copy, Eq, PartialEq)]
enum State {
    New,
    /// It is on the way from the start to the current shape.
    Open,
    /// With how many conditions there are at most on a way from it.
    Done(usize),
}

/// Finds a shape that leads back to itself, or to too many conditions one after the other.
pub(super) struct Recursion<'s> {
    shapes: &'s [Shape],
    /// The places that each shape refers to.
    // bounded: by the statements of the shapes graph.
    references: Vec<Vec<ShapeIndex>>,
    // bounded: one per shape, as is the way.
    states: Vec<State>,
}
impl<'s> Recursion<'s> {
    /// The conditions of conditions, and the shapes that targets conform to, each need a pass of
    /// their own within the one before.
    pub const DEEPEST: usize = 64;

    pub fn find(shapes: &'s [Shape]) -> Option<(ShapeIndex, ShapeProblem)> {
        let mut search = Self {
            shapes,
            references: shapes
                .iter()
                .map(|shape| shape.references().collect())
                .collect(),
            states: vec![State::New; shapes.len()],
        };
        (0..shapes.len()).find_map(|start| search.from(start))
    }
    /// It keeps the way itself, as shapes can be nested deeper than the stack allows.
    fn from(&mut self, start: usize) -> Option<(ShapeIndex, ShapeProblem)> {
        if self.states[start] != State::New {
            return None;
        }
        self.states[start] = State::Open;
        let mut way = vec![(start, 0)];
        while let Some((shape, next)) = way.last_mut() {
            let Some(target) = self.references[*shape].get(*next).copied() else {
                let depth = self.depth(*shape);
                if depth > Self::DEEPEST {
                    return Some((ShapeIndex(*shape), ShapeProblem::TooLarge));
                }
                self.states[*shape] = State::Done(depth);
                way.pop();
                continue;
            };
            *next += 1;
            match self.states[target.0] {
                State::Open => return Some((target, ShapeProblem::Recursive)),
                State::Done(_) => {}
                State::New => {
                    self.states[target.0] = State::Open;
                    way.push((target.0, 0));
                }
            }
        }
        None
    }
    /// The most conditions on a way from a shape, once those of all others that it refers to are
    /// known.
    fn depth(&self, shape: usize) -> usize {
        let of = |shape: ShapeIndex| match self.states[shape.0] {
            State::Done(depth) => depth,
            State::New | State::Open => 0,
        };
        let references = self.references[shape].iter().map(|shape| of(*shape));
        let conditions = self.shapes[shape].conforming().map(|shape| of(shape) + 1);
        references.chain(conditions).max().unwrap_or_default()
    }
}
