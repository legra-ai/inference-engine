//! The first findings, for people who read stderr.
use super::{
    finding::{Finding, FindingPath, FirstFindings},
    id::Id,
    metadata::PersonalData,
    store::Handle,
};
use crate::{
    cli::rdf::vocab::rdf,
    engine::{HiddenTerms, ShapeResult},
    shacl::ReadablePath,
};
use shacl_structural_model::Severity;
use std::io;

/// Prints findings without what looks like personal data. Many people can read the log
/// of a build, and not all of them may see the data.
pub(super) struct Summary {
    storage: Handle,
    terms: ShownTerms,
}
impl Summary {
    pub fn new(storage: Handle) -> Self {
        Self {
            storage,
            terms: ShownTerms::new(),
        }
    }
    /// List the first findings out of all.
    pub async fn print(
        &self,
        first: &[Finding],
        shapes: &[ShapeResult],
        total: u64,
    ) -> io::Result<()> {
        for finding in first {
            eprintln!("- {}", self.line(finding).await?);
        }
        let shapes = &shapes[..shapes.len().min(FirstFindings::COUNT - first.len())];
        for result in shapes {
            eprintln!("- {}", self.shape_line(result));
        }
        let others = total - (first.len() + shapes.len()) as u64;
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
        if let Some(hidden) = finding.hidden() {
            let names = match hidden {
                HiddenTerms::Equal([a, b]) => {
                    HiddenTerms::Equal([self.term(a).await?, self.term(b).await?])
                }
                HiddenTerms::Literal(literal) => HiddenTerms::Literal(self.term(literal).await?),
            };
            add(names.part());
        }
        if let Some(graph) = finding.graph.name() {
            add(format!("in graph {}", self.term(graph).await?));
        }
        Ok(line)
    }
    fn shape_line(&self, result: &ShapeResult) -> String {
        let title = match result.severity() {
            Severity::Violation => "Violation of a shape",
            Severity::Warning => "Warning of a shape",
            _ => "Note of a shape",
        };
        let path = result.path();
        let path = path.map(|path| ReadablePath(&path).to_string());
        let terms = [Some(&result.focus), path.as_ref(), result.value.as_ref()];
        // bounded: three.
        let terms: Vec<_> = terms
            .into_iter()
            .flatten()
            .map(|term| self.shown(term))
            .collect();
        let mut line = format!("{title}: {}", terms.join(" "));
        if let Some(message) = result.messages().first() {
            line.push_str(": ");
            line.push_str(&self.shown(message.lexical()));
        }
        if let Some(graph) = &result.graph {
            line.push_str(" In graph ");
            line.push_str(&self.shown(graph));
        }
        line
    }
    async fn term(&self, term: Id) -> io::Result<String> {
        Ok(self.shown(&self.storage.text(term).await?))
    }
    /// A term in N-Triples syntax as a log can have it.
    pub fn shown(&self, term: &str) -> String {
        self.terms.shown(term)
    }
}

/// Terms in texts that people read, without what looks like personal data.
pub(super) struct ShownTerms {
    personal: PersonalData,
}
impl ShownTerms {
    pub fn new() -> Self {
        Self {
            personal: PersonalData::of_this_host(),
        }
    }
    /// A term in N-Triples syntax as a log can have it.
    pub fn shown(&self, term: &str) -> String {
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
        assert_eq!(ShownTerms::printable("\"a b\""), "\"a b\"");
        assert_eq!(ShownTerms::printable("\u{1b}[2J"), "\\u{1b}[2J");
        assert_eq!(ShownTerms::printable("a\u{202e}b"), "a\\u{202e}b");
        assert_eq!(ShownTerms::printable("a\u{9b}b"), "a\\u{9b}b");
        let (exact, longer) = ("é".repeat(200), "é".repeat(201));
        assert_eq!(ShownTerms::printable(&exact), exact);
        assert_eq!(ShownTerms::printable(&longer), format!("{exact}..."));
    }
}
