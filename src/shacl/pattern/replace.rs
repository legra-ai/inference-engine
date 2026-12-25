use super::TextPattern;
use regex::Captures;

/// A part of a replacement.
enum Part<'a> {
    Text(char),
    /// What a group matched. The whole match is number 0.
    Group(usize),
    Whole(&'a str),
}
impl TextPattern {
    /// The text with each match replaced, as `fn:replace` of XPath has it: `$1` stands for
    /// the first group, and `\\$` for a dollar. The pattern has to be a capturing one.
    ///
    /// `None` if the replacement is not valid, or the pattern matches the empty text.
    pub(crate) fn replace(&self, text: &str, replacement: &str) -> Option<String> {
        if self.compiled.is_match("") {
            return None;
        }
        let parts = if self.quoted {
            vec![Part::Whole(replacement)]
        } else {
            self.parts(replacement)?
        };
        let replaced = self.compiled.replace_all(text, |found: &Captures<'_>| {
            let mut written = String::new();
            for part in &parts {
                match part {
                    Part::Text(character) => written.push(*character),
                    Part::Whole(text) => written.push_str(text),
                    Part::Group(group) => {
                        // A group that took no part in the match has the empty text.
                        written.push_str(found.get(*group).map_or("", |found| found.as_str()));
                    }
                }
            }
            written
        });
        Some(replaced.into_owned())
    }
    fn parts<'a>(&self, replacement: &'a str) -> Option<Vec<Part<'a>>> {
        let groups = self.compiled.captures_len() - 1;
        // bounded: the characters of one replacement.
        let mut parts = Vec::new();
        let mut rest = replacement.chars().peekable();
        while let Some(character) = rest.next() {
            parts.push(match character {
                '\\' => match rest.next()? {
                    escaped @ ('\\' | '$') => Part::Text(escaped),
                    _ => return None,
                },
                '$' => {
                    let digit =
                        |character: char| character.to_digit(10).map(|digit| digit as usize);
                    let mut group = digit(rest.next()?)?;
                    // More digits belong to the number while there is such a group.
                    while let Some(more) = rest.peek().copied().and_then(digit) {
                        let longer = group * 10 + more;
                        if group == 0 || longer > groups {
                            break;
                        }
                        group = longer;
                        rest.next();
                    }
                    Part::Group(group)
                }
                character => Part::Text(character),
            });
        }
        Some(parts)
    }
}
