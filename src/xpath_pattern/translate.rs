use super::{
    Edition, InvalidPattern, PatternProblem,
    flags::Flags,
    letters::Letters,
    names::{CATEGORIES, NAME_MORE, NAME_START, NO_WORD, SPACE},
    options::PatternOptions,
    source::Source,
};
use std::fmt::Write;

/// Turns the syntax of XPath into that of the `regex-automata` crate.
///
/// The two look alike but differ without a sign: a subtraction such as `[a-z-[aeiou]]` is a
/// union there, `[a&&b]` an intersection, and `\w` and `.` have other characters. So every part
/// is read and written anew, and nothing is passed on that was not understood.
pub(super) struct Translation<'a> {
    pub source: Source,
    pub output: String,
    pub letters: Letters,
    flags: &'a Flags,
    options: PatternOptions,
    /// For each group with a number, whether it is complete.
    // bounded: one pattern.
    groups: Vec<bool>,
    /// The groups around this place, with their numbers.
    // bounded: one pattern.
    open: Vec<Option<usize>>,
    pub refers_back: bool,
    /// Whether it has a `^` or `$` for lines.
    pub has_lines: bool,
    /// Whether it has a `^` for lines.
    pub starts_lines: bool,
    target: Target,
}

/// What a translated pattern is for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Target {
    /// The linear matcher. A line can also start at the end of the text.
    Linear,
    /// The linear matcher, for a text with a byte behind it that is in no character. No line starts
    /// there, and the search is slower in many texts.
    Exact,
    /// The backtracking matcher, which can look around.
    #[cfg(feature = "xpath-back-references")]
    Backtracking,
}

/// What stands after a backslash.
pub(super) enum Escape {
    One(char),
    /// Many characters, as a class of the `regex-automata` crate.
    Set(String),
}

impl<'a> Translation<'a> {
    pub fn of(
        pattern: &str,
        flags: &'a Flags,
        options: PatternOptions,
        target: Target,
    ) -> Result<Self, InvalidPattern> {
        let mut translation = Self {
            source: Source::new(pattern, flags.spaced && !flags.quoted),
            output: String::with_capacity(pattern.len()),
            letters: Letters {
                ignore_case: flags.ignore_case,
            },
            flags,
            options,
            groups: Vec::new(),
            open: Vec::new(),
            refers_back: false,
            has_lines: false,
            starts_lines: false,
            target,
        };
        if flags.quoted {
            pattern.chars().for_each(|c| translation.character(c));
            return Ok(translation);
        }
        while translation.source.peek().is_some() {
            translation.part()?;
        }
        if translation.open.is_empty() {
            Ok(translation)
        } else {
            Err(translation.source.error(PatternProblem::OpenGroup))
        }
    }
    /// How many groups have a number.
    pub fn groups(&self) -> usize {
        self.groups.len()
    }
    /// One part with its quantity, or a sign that has none.
    fn part(&mut self) -> Result<(), InvalidPattern> {
        match self.source.next()? {
            '|' => {
                self.output.push('|');
                return Ok(());
            }
            '(' => return self.open_group(),
            ')' => self.close_group()?,
            '?' | '*' | '+' | '{' => {
                return Err(self.source.error_before(PatternProblem::NothingToRepeat));
            }
            end @ (']' | '}') if !self.options.harmless_deviations => {
                return Err(self.source.error_before(PatternProblem::Unopened(end)));
            }
            '.' if self.flags.dot_all => self.output.push_str(r"[\x{0}-\x{10FFFF}]"),
            '.' if self.options.edition == Edition::V20 => self.output.push_str(r"[^\n]"),
            '.' => self.output.push_str(r"[^\n\r]"),
            sign @ ('^' | '$') => self.anchor(sign),
            '[' => {
                let class = self.class(0)?;
                self.output.push_str(&class);
            }
            '\\' => match self.source.peek() {
                Some('1'..='9') => self.back_reference()?,
                _ => match self.escape()? {
                    Escape::One(character) => self.character(character),
                    Escape::Set(set) => self.output.push_str(&set),
                },
            },
            character => self.character(character),
        }
        self.quantity()
    }
    /// The start or end of the text, or with the flag `m` of a line. A line end that ends the
    /// text starts no other line. Each is a group, so that it can be repeated.
    fn anchor(&mut self, sign: char) {
        let is_start = sign == '^';
        self.output.push_str(match (is_start, self.target) {
            (true, _) if !self.flags.lines => r"(?:\A)",
            (false, _) if !self.flags.lines => r"(?:\z)",
            (true, Target::Linear) => "(?m:^)",
            // Neither `\b` nor `\B` is there before a byte that is in no character.
            (true, Target::Exact) => r"(?:(?m:^)(?:\b|\B))",
            (false, Target::Linear | Target::Exact) => "(?m:$)",
            #[cfg(feature = "xpath-back-references")]
            (true, Target::Backtracking) => r"(?:\A|(?<=\n)(?!\z))",
            #[cfg(feature = "xpath-back-references")]
            (false, Target::Backtracking) => r"(?:(?=\n)|(?<!\n)\z)",
        });
        self.has_lines |= self.flags.lines;
        self.starts_lines |= self.flags.lines && is_start;
    }
    fn open_group(&mut self) -> Result<(), InvalidPattern> {
        if self.source.take('?') {
            if !self.source.take(':') {
                return Err(self.source.error_before(PatternProblem::GroupExtension));
            }
            self.open.push(None);
            self.output.push_str("(?:");
        } else {
            self.open.push(Some(self.groups.len()));
            self.groups.push(false);
            self.output.push('(');
        }
        Ok(())
    }
    fn close_group(&mut self) -> Result<(), InvalidPattern> {
        let group = self.open.pop();
        let group = group.ok_or_else(|| self.source.error_before(PatternProblem::Unopened(')')))?;
        if let Some(number) = group {
            self.groups[number] = true;
        }
        self.output.push(')');
        Ok(())
    }
    /// How often the part before it comes, if that is said.
    fn quantity(&mut self) -> Result<(), InvalidPattern> {
        match self.source.peek() {
            Some(sign @ ('?' | '*' | '+')) => {
                self.source.next()?;
                self.output.push(sign);
            }
            Some('{') => {
                self.source.next()?;
                self.numbers()?;
            }
            _ => return Ok(()),
        }
        if self.source.take('?') {
            self.output.push('?');
        }
        Ok(())
    }
    fn numbers(&mut self) -> Result<(), InvalidPattern> {
        let wrong = self.source.error_before(PatternProblem::Quantity);
        let mut text = String::new();
        loop {
            match self.source.next().map_err(|_| wrong.clone())? {
                '}' => break,
                character => text.push(character),
            }
        }
        // Larger numbers are written as this one, which is always too large.
        let number = |text: &str| {
            let digits = !text.is_empty() && text.bytes().all(|byte| byte.is_ascii_digit());
            digits.then(|| text.parse::<u32>().unwrap_or(u32::MAX))
        };
        let valid = match text.split_once(',') {
            None => number(&text).map(|count| format!("{{{count}}}")),
            Some((least, "")) => number(least).map(|least| format!("{{{least},}}")),
            Some((least, most)) => number(least)
                .zip(number(most))
                .filter(|(least, most)| least <= most)
                .map(|(least, most)| format!("{{{least},{most}}}")),
        };
        self.output.push_str(&valid.ok_or(wrong)?);
        Ok(())
    }
    /// The number after a backslash that was just read. Further digits belong to it while so
    /// many groups have started.
    fn back_reference(&mut self) -> Result<(), InvalidPattern> {
        let mut number = 0;
        while let Some(digit) = self.source.peek().and_then(|next| next.to_digit(10)) {
            let longer = number * 10 + digit as usize;
            if number > 0 && longer > self.groups.len() {
                break;
            }
            number = longer;
            self.source.next()?;
        }
        if self.groups.get(number - 1) != Some(&true) {
            return Err(self.source.error_before(PatternProblem::NoSuchGroup));
        }
        self.refers_back = true;
        // A group that matched nothing has the empty text.
        let case = if self.flags.ignore_case { "i" } else { "" };
        write!(self.output, r"(?({number})(?{case}:\{number})|)").expect("a string takes all text");
        Ok(())
    }
    /// What follows a backslash that was just read.
    pub(super) fn escape(&mut self) -> Result<Escape, InvalidPattern> {
        let set = |set: String| Ok(Escape::Set(set));
        match self.source.next()? {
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
            kind @ ('p' | 'P') => self.category(kind == 'P').map(Escape::Set),
            character @ ('\\' | '|' | '.' | '?' | '*' | '+' | '(' | ')' | '{' | '}' | '$' | '-'
            | '[' | ']' | '^') => Ok(Escape::One(character)),
            character if self.options.harmless_deviations && character.is_ascii_punctuation() => {
                Ok(Escape::One(character))
            }
            other => Err(self
                .source
                .error_before(PatternProblem::UnknownEscape(other))),
        }
    }
    fn category(&mut self, negated: bool) -> Result<String, InvalidPattern> {
        let start = self.source.error(PatternProblem::Unfinished).at();
        let mut name = String::new();
        if self.source.take('{') {
            while !self.source.take('}') {
                name.push(self.source.next()?);
            }
        }
        let not = if negated { "^" } else { "" };
        if CATEGORIES.contains(&name.as_str()) {
            return Ok(format!(r"[{not}\p{{{name}}}]"));
        }
        let problem = match name.strip_prefix("Is") {
            Some(block) => match Self::block(block) {
                Some(set) => return Ok(format!("[{not}{set}]")),
                None => PatternProblem::UnknownBlock(block.to_owned()),
            },
            None => PatternProblem::UnknownCategory(name),
        };
        Err(InvalidPattern::new(problem, start.unwrap_or_default()))
    }
}
