use std::{collections::HashMap, fmt::Write, sync::LazyLock};

/// Characters that have others with the same small or the same capital letter, sorted.
// bounded: the letters with case in Unicode, about 3,000.
static VARIANTS: LazyLock<Vec<(char, Vec<char>)>> = LazyLock::new(|| {
    let mut small: HashMap<String, Vec<char>> = HashMap::new();
    let mut capital: HashMap<String, Vec<char>> = HashMap::new();
    let mut letters = Vec::new();
    for character in '\0'..=char::MAX {
        let (lower, upper) = (character.to_lowercase(), character.to_uppercase());
        if !lower.clone().eq([character]) || !upper.clone().eq([character]) {
            small.entry(lower.collect()).or_default().push(character);
            capital.entry(upper.collect()).or_default().push(character);
            letters.push(character);
        }
    }
    let mut variants = Vec::new();
    for letter in letters {
        let mut same = small[&letter.to_lowercase().collect::<String>()].clone();
        same.extend(&capital[&letter.to_uppercase().collect::<String>()]);
        same.retain(|other| *other != letter);
        same.sort_unstable();
        same.dedup();
        if !same.is_empty() {
            variants.push((letter, same));
        }
    }
    variants
});

/// Writes characters as the content of a class of the `regex-automata` crate.
pub(super) struct Letters {
    pub ignore_case: bool,
}
impl Letters {
    /// The characters from the first to the last one, with the flag `i` also their variants:
    /// those for which `fn:lower-case` or `fn:upper-case` gives the same.
    pub fn write(&self, output: &mut String, first: char, last: char) {
        Self::range(output, first, last);
        if !self.ignore_case {
            return;
        }
        let start = VARIANTS.partition_point(|(letter, _)| *letter < first);
        let within = VARIANTS[start..]
            .iter()
            .take_while(|(letter, _)| *letter <= last);
        for other in within.flat_map(|(_, variants)| variants) {
            if !(first..=last).contains(other) {
                Self::range(output, *other, *other);
            }
        }
    }
    /// As numbers, as nearly every sign has a meaning somewhere.
    pub fn range(output: &mut String, first: char, last: char) {
        write!(output, r"\x{{{:X}}}", u32::from(first)).expect("a string takes all text");
        if first != last {
            write!(output, r"-\x{{{:X}}}", u32::from(last)).expect("a string takes all text");
        }
    }
    /// One character for all that differ in case only, to compare what a group matched.
    #[cfg(feature = "xpath-back-references")]
    pub fn folded(character: char) -> char {
        let one = |mut found: Vec<char>| (found.len() == 1).then(|| found.remove(0));
        let capital = one(character.to_uppercase().collect()).unwrap_or(character);
        one(capital.to_lowercase().collect()).unwrap_or(capital)
    }
}
