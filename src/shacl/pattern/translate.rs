use super::{
    PatternError, PatternProblem,
    flags::Flags,
    names::{CATEGORIES, NAME_MORE, NAME_START, NO_WORD, SPACE},
};
use std::fmt::Write;

/// Turns the syntax of XPath into that of the `regex` crate.
///
/// The two look alike but differ without a sign: a subtraction such as `[a-z-[aeiou]]` is
/// a union there, `[a&&b]` an intersection, and `\w` and `.` have other characters. So every
/// part is read and written anew, and nothing is passed on that was not understood.
pub(super) struct Translation<'a> {
    // bounded: one pattern.
    pub(super) input: Vec<char>,
    pub(super) at: usize,
    pub(super) output: String,
    flags: &'a Flags,
}

/// What stands after a backslash.
pub(super) enum Escape {
    One(char),
    /// Many characters, as a class of the `regex` crate.
    Set(String),
}

impl<'a> Translation<'a> {
    pub fn of(pattern: &str, flags: &'a Flags) -> Result<String, PatternError> {
        let mut translation = Self {
            input: pattern.chars().collect(),
            at: 0,
            output: String::with_capacity(pattern.len()),
            flags,
        };
        while translation.at < translation.input.len() {
            translation.part()?;
        }
        Ok(translation.output)
    }
    pub(super) fn peek(&self) -> Option<char> {
        self.input.get(self.at).copied()
    }
    pub(super) fn next(&mut self) -> Result<char, PatternError> {
        let next = self.peek();
        let next = next.ok_or_else(|| self.error(PatternProblem::Unfinished))?;
        self.at += 1;
        Ok(next)
    }
    pub(super) const fn error(&self, problem: PatternProblem) -> PatternError {
        PatternError::new(problem, self.at)
    }
    /// The same for the character that was just read.
    pub(super) const fn error_before(&self, problem: PatternProblem) -> PatternError {
        PatternError::new(problem, self.at.saturating_sub(1))
    }
    fn part(&mut self) -> Result<(), PatternError> {
        match self.next()? {
            ' ' | '\t' | '\n' | '\r' if self.flags.spaced => {}
            '.' if self.flags.dot_all => self.output.push_str(r"[\x{0}-\x{10FFFF}]"),
            '.' => self.output.push_str(r"[^\n\r]"),
            '(' => self.group()?,
            '{' => self.quantity()?,
            '[' => {
                let class = self.class(0)?;
                self.output.push_str(&class);
            }
            '\\' => match self.escape()? {
                Escape::One(character) => Self::literal(&mut self.output, character),
                Escape::Set(set) => self.output.push_str(&set),
            },
            meta @ (')' | '|' | '*' | '+' | '?' | '^' | '$') => self.output.push(meta),
            character => Self::literal(&mut self.output, character),
        }
        Ok(())
    }
    /// The character itself, whatever it means in a regular expression or a class.
    pub(super) fn literal(output: &mut String, character: char) {
        if character.is_alphanumeric() {
            output.push(character);
        } else {
            write!(output, r"\x{{{:X}}}", u32::from(character)).expect("a string takes all text");
        }
    }
    fn group(&mut self) -> Result<(), PatternError> {
        if self.peek() == Some('?') {
            self.at += 1;
            if self.peek() != Some(':') {
                return Err(self.error_before(PatternProblem::GroupExtension));
            }
            self.at += 1;
        } else if self.flags.capturing {
            self.output.push('(');
            return Ok(());
        }
        self.output.push_str("(?:");
        Ok(())
    }
    fn quantity(&mut self) -> Result<(), PatternError> {
        let rest = &self.input[self.at..];
        let length = rest.iter().position(|character| *character == '}');
        let text: Option<String> = length.map(|length| rest[..length].iter().collect());
        let digits = |text: &str| !text.is_empty() && text.bytes().all(|b| b.is_ascii_digit());
        let valid = text.filter(|text| match text.split_once(',') {
            None => digits(text),
            Some((least, most)) => digits(least) && (most.is_empty() || digits(most)),
        });
        let valid = valid.ok_or_else(|| self.error_before(PatternProblem::Quantity))?;
        self.at += valid.len() + 1;
        write!(self.output, "{{{valid}}}").expect("a string takes all text");
        Ok(())
    }
    /// What follows a backslash that was just read.
    pub(super) fn escape(&mut self) -> Result<Escape, PatternError> {
        let set = |set: String| Ok(Escape::Set(set));
        match self.next()? {
            'n' => Ok(Escape::One('\n')),
            'r' => Ok(Escape::One('\r')),
            't' => Ok(Escape::One('\t')),
            'd' => set(r"\p{Nd}".to_owned()),
            'D' => set(r"\P{Nd}".to_owned()),
            's' => set(format!("[{SPACE}]")),
            'S' => set(format!("[^{SPACE}]")),
            'w' => set(format!("[^{NO_WORD}]")),
            'W' => set(format!("[{NO_WORD}]")),
            'i' => set(format!("[{NAME_START}]")),
            'I' => set(format!("[^{NAME_START}]")),
            'c' => set(format!("[{NAME_START}{NAME_MORE}]")),
            'C' => set(format!("[^{NAME_START}{NAME_MORE}]")),
            kind @ ('p' | 'P') => {
                let category = self.category()?;
                set(format!(r"\{kind}{{{category}}}"))
            }
            '0'..='9' => Err(self.error_before(PatternProblem::BackReference)),
            // XPath only has this for characters with a meaning. People also write `\/` or
            // `\@`, which can mean nothing else.
            character if character.is_ascii_punctuation() => Ok(Escape::One(character)),
            other => Err(self.error_before(PatternProblem::UnknownEscape(other))),
        }
    }
    fn category(&mut self) -> Result<String, PatternError> {
        let start = self.at;
        let mut name = String::new();
        if self.next()? == '{' {
            loop {
                match self.next()? {
                    '}' => break,
                    character => name.push(character),
                }
            }
        }
        if CATEGORIES.contains(&name.as_str()) {
            return Ok(name);
        }
        let problem = if name.starts_with("Is") {
            PatternProblem::UnicodeBlock(name)
        } else {
            PatternProblem::UnknownCategory(name)
        };
        Err(PatternError::new(problem, start))
    }
}
