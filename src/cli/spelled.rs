//! Tells people that the data writes some values in several ways.
use std::fmt;

/// How many values have several spellings, such as 1 and 01.
///
/// It is information and not a finding: the data is not wrong. The values are not shown,
/// because they can be personal.
#[derive(Clone, Copy, Debug)]
pub(super) struct SpelledValues(pub u64);
/// A line. Nothing if there are no such values.
impl fmt::Display for SpelledValues {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let subject = match self.0 {
            0 => return Ok(()),
            1 => "1 value is",
            _ => {
                write!(f, "{}", self.0)?;
                " values are"
            }
        };
        writeln!(
            f,
            "{subject} written in several ways, as 1 and 01 are; the rules take each as one value"
        )
    }
}

#[cfg(test)]
mod tests {
    use super::SpelledValues;

    #[test]
    fn there_is_a_line_only_if_there_are_such_values() {
        assert_eq!(SpelledValues(0).to_string(), "");
        let line = SpelledValues(1).to_string();
        assert!(line.starts_with("1 value is written in several ways") && line.ends_with('\n'));
        let line = SpelledValues(12).to_string();
        assert!(line.starts_with("12 values are written"), "{line}");
    }
}
