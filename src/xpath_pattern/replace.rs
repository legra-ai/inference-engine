use super::{ReplaceError, XPathPattern};

/// A part of a replacement.
enum Part<'a> {
    Text(&'a str),
    /// What a group matched. The whole match is number 0.
    Group(usize),
}
impl XPathPattern {
    /// The text with each match replaced, as `fn:replace` of XPath has it: `$1` stands for what
    /// the first group matched, `$0` for the whole match, and `\$` and `\\` for the characters.
    /// With the flag `q`, the replacement is plain text.
    ///
    /// # Errors
    /// The pattern matches the empty text, the replacement is not valid, or a match takes too
    /// many steps.
    pub fn replace(&self, text: &str, replacement: &str) -> Result<String, ReplaceError> {
        let parts = if self.quoted {
            vec![Part::Text(replacement)]
        } else {
            self.parts(replacement).ok_or(ReplaceError::Replacement)?
        };
        if self.matches("")? {
            return Err(ReplaceError::MatchesNothing);
        }
        let mut written = String::with_capacity(text.len());
        let mut copied = 0;
        self.matcher.each(text, |groups| {
            let place = groups[0].clone().expect("a match has a place");
            written.push_str(&text[copied..place.start]);
            for part in &parts {
                written.push_str(match part {
                    Part::Text(text) => text,
                    // A group that took no part in the match has the empty text.
                    Part::Group(number) => groups[*number].clone().map_or("", |place| &text[place]),
                });
            }
            copied = place.end;
        })?;
        written.push_str(&text[copied..]);
        Ok(written)
    }
    fn parts<'a>(&self, replacement: &'a str) -> Option<Vec<Part<'a>>> {
        // bounded: the characters of one replacement.
        let mut parts = Vec::new();
        let mut rest = replacement;
        while let Some(at) = rest.find(['\\', '$']) {
            parts.push(Part::Text(&rest[..at]));
            let after = &rest[at + 1..];
            if rest[at..].starts_with('\\') {
                if !after.starts_with(['\\', '$']) {
                    return None;
                }
                parts.push(Part::Text(&after[..1]));
                rest = &after[1..];
                continue;
            }
            let digits = after.len() - after.trim_start_matches(|c: char| c.is_ascii_digit()).len();
            let (number, length) = self.group(&after[..digits])?;
            parts.extend(number.map(Part::Group));
            rest = &after[length..];
        }
        parts.push(Part::Text(rest));
        Some(parts)
    }
    /// The group that a number means, and how many of the digits belong to it. The last ones are
    /// text while the number is larger than both 9 and the last group.
    fn group(&self, digits: &str) -> Option<(Option<usize>, usize)> {
        (1..=digits.len()).rev().find_map(|length| {
            let number: usize = digits[..length].parse().ok()?;
            (number <= self.groups.max(9))
                .then(|| ((number <= self.groups).then_some(number), length))
        })
    }
}
