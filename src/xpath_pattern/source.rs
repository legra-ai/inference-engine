use super::{InvalidPattern, PatternProblem, names::SPACES};

/// The characters of a pattern, each with its place. The flag `x` leaves some out.
pub(super) struct Source {
    // bounded: one pattern.
    characters: Vec<(usize, char)>,
    at: usize,
}
impl Source {
    pub fn new(pattern: &str, spaced: bool) -> Self {
        let mut characters: Vec<_> = pattern.chars().enumerate().collect();
        if spaced {
            // Only whitespace in a class counts. It is left out before anything is read, so
            // also from `\ d` and `{2, 3}`.
            let (mut classes, mut escaped) = (0_usize, false);
            characters.retain(|(_, character)| {
                if classes == 0 && SPACES.contains(character) {
                    return false;
                }
                match character {
                    _ if escaped => escaped = false,
                    '\\' => escaped = true,
                    '[' => classes += 1,
                    ']' => classes = classes.saturating_sub(1),
                    _ => {}
                }
                true
            });
        }
        Self { characters, at: 0 }
    }
    pub fn peek(&self) -> Option<char> {
        self.ahead(0)
    }
    pub fn ahead(&self, count: usize) -> Option<char> {
        self.characters
            .get(self.at + count)
            .map(|(_, character)| *character)
    }
    pub fn next(&mut self) -> Result<char, InvalidPattern> {
        let next = self.peek();
        let next = next.ok_or_else(|| self.error(PatternProblem::Unfinished))?;
        self.at += 1;
        Ok(next)
    }
    pub fn take(&mut self, wanted: char) -> bool {
        let found = self.peek() == Some(wanted);
        self.at += usize::from(found);
        found
    }
    /// A problem with the character that comes next.
    pub fn error(&self, problem: PatternProblem) -> InvalidPattern {
        self.error_at(self.at, problem)
    }
    /// A problem with the character that was just read.
    pub fn error_before(&self, problem: PatternProblem) -> InvalidPattern {
        self.error_at(self.at.saturating_sub(1), problem)
    }
    fn error_at(&self, at: usize, problem: PatternProblem) -> InvalidPattern {
        let end = || self.characters.last().map_or(0, |(place, _)| place + 1);
        let place = self
            .characters
            .get(at)
            .map_or_else(end, |(place, _)| *place);
        InvalidPattern::new(problem, place)
    }
}
