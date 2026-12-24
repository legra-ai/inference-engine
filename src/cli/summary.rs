//! The first findings, for people who read stderr.
use super::{
    finding::{Finding, FindingPath},
    id::Id,
    metadata::PersonalData,
    store::Handle,
};
use crate::cli::rdf::vocab::rdf;
use std::io;

/// Prints findings without what looks like personal data. Many people can read the log
/// of a build, and not all of them may see the data.
pub(super) struct Summary {
    storage: Handle,
    personal: PersonalData,
}
impl Summary {
    pub fn new(storage: Handle) -> Self {
        Self {
            storage,
            personal: PersonalData::of_this_host(),
        }
    }
    /// List the first findings out of all.
    pub async fn print(&self, first: &[Finding], total: u64) -> io::Result<()> {
        for finding in first {
            eprintln!("- {}", self.line(finding).await?);
        }
        let others = total - first.len() as u64;
        if others > 0 {
            eprintln!("and {others} more; the validation report has all of them");
        }
        Ok(())
    }
    async fn line(&self, finding: &Finding) -> io::Result<String> {
        let mut line = format!("{}:", finding.kind.title());
        let mut add = |text: String| {
            line.push(' ');
            line.push_str(&text);
        };
        add(self.term(finding.focus()).await?);
        match finding.path() {
            Some(FindingPath::Term(path)) => add(self.term(path).await?),
            Some(FindingPath::Type) => add(rdf::TYPE.to_string()),
            None => {}
        }
        if let Some(value) = finding.value() {
            add(self.term(value).await?);
        }
        if let Some(other) = finding.contradicted() {
            add(format!("contradicts {}", self.term(other).await?));
        }
        if let Some(graph) = finding.graph.name() {
            add(format!("in graph {}", self.term(graph).await?));
        }
        Ok(line)
    }
    async fn term(&self, term: Id) -> io::Result<String> {
        Ok(self.shown(&self.storage.text(term).await?))
    }
    /// A term in N-Triples syntax as a log can have it.
    fn shown(&self, term: &str) -> String {
        match self.personal.find_in_term(term) {
            Some(kind) => format!("(withheld: {})", kind.name()),
            None => Self::printable(term),
        }
    }
    /// The start of a text, in which nothing controls a terminal or changes the order
    /// of what is shown.
    fn printable(text: &str) -> String {
        const CHARACTERS: usize = 200;
        let mut shown = String::new();
        let mut characters = text.chars();
        for character in characters.by_ref().take(CHARACTERS) {
            let reorders = matches!(
                character,
                '\u{200e}' | '\u{200f}' | '\u{202a}'..='\u{202e}' | '\u{2066}'..='\u{2069}'
            );
            if character.is_control() || reorders {
                shown.extend(character.escape_unicode());
            } else {
                shown.push(character);
            }
        }
        if characters.next().is_some() {
            shown.push_str("...");
        }
        shown
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_term_is_cut_and_cannot_control_a_terminal() {
        assert_eq!(Summary::printable("\"a b\""), "\"a b\"");
        assert_eq!(Summary::printable("\u{1b}[2J"), "\\u{1b}[2J");
        assert_eq!(Summary::printable("a\u{202e}b"), "a\\u{202e}b");
        assert_eq!(Summary::printable("a\u{9b}b"), "a\\u{9b}b");
        let (exact, longer) = ("é".repeat(200), "é".repeat(201));
        assert_eq!(Summary::printable(&exact), exact);
        assert_eq!(Summary::printable(&longer), format!("{exact}..."));
    }
}
