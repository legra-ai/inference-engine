use super::{Shape, ShapeIndex};

/// How far the search is with a shape.
#[derive(Clone, Copy, Eq, PartialEq)]
enum State {
    New,
    /// It is on the way from the start to the current shape.
    Open,
    Done,
}

/// Finds a shape that leads back to itself.
pub(super) struct Recursion<'s> {
    shapes: &'s [Shape],
    // bounded: one per shape, as is the way.
    states: Vec<State>,
}
impl<'s> Recursion<'s> {
    pub fn find(shapes: &'s [Shape]) -> Option<ShapeIndex> {
        let mut search = Self {
            shapes,
            states: vec![State::New; shapes.len()],
        };
        (0..shapes.len()).find_map(|start| search.from(start))
    }
    /// It keeps the way itself, as shapes can be nested deeper than the stack allows.
    fn from(&mut self, start: usize) -> Option<ShapeIndex> {
        if self.states[start] != State::New {
            return None;
        }
        self.states[start] = State::Open;
        let mut way = vec![(start, 0)];
        while let Some((shape, next)) = way.last_mut() {
            let Some(target) = self.shapes[*shape].properties.get(*next) else {
                self.states[*shape] = State::Done;
                way.pop();
                continue;
            };
            *next += 1;
            match self.states[target.0] {
                State::Open => return Some(*target),
                State::Done => {}
                State::New => {
                    self.states[target.0] = State::Open;
                    way.push((target.0, 0));
                }
            }
        }
        None
    }
}
