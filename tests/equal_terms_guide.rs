//! Runs every example of `docs/equal-terms.md`, so that the page says what happens.
#![cfg(feature = "cli")]
use oxigraph::{
    io::RdfFormat,
    model::{Quad, Term},
    sparql::{QueryResults, SparqlEvaluator},
    store::Store,
};
use std::{
    collections::BTreeSet,
    path::Path,
    process::{Command, Output},
};

const PREFIXES: &str = "@prefix ex: <https://example.org/> .\n\
    @prefix owl: <http://www.w3.org/2002/07/owl#> .\n";

/// A code block of the page, with the line of text before it.
struct Example<'a> {
    language: &'a str,
    text: String,
    before: &'a str,
}
impl<'a> Example<'a> {
    fn all(page: &'a str) -> Vec<Self> {
        let mut examples = Vec::new();
        let mut before = "";
        let mut lines = page.lines();
        while let Some(line) = lines.next() {
            if let Some(language) = line.strip_prefix("```") {
                let block = lines.by_ref().take_while(|line| *line != "```");
                examples.push(Self {
                    language,
                    text: block.map(|line| format!("{line}\n")).collect(),
                    before: std::mem::take(&mut before),
                });
            } else if !line.is_empty() {
                before = line;
            }
        }
        examples
    }
    /// The file that the text says it is.
    fn file(&self) -> Option<&str> {
        self.before.strip_prefix('`')?.strip_suffix("`:")
    }
}

/// What the last command and the last query gave.
struct Reader {
    directory: tempfile::TempDir,
    output: Option<Output>,
    rows: Option<BTreeSet<String>>,
}
impl Reader {
    fn new() -> Self {
        Self {
            directory: tempfile::tempdir().unwrap(),
            output: None,
            rows: None,
        }
    }
    fn output(&self) -> &Output {
        self.output.as_ref().expect("a command comes first")
    }
    fn run(&mut self, command: &str) {
        let mut words = command.split_whitespace();
        assert_eq!(words.next(), Some("inference-engine"));
        let output = Command::new(env!("CARGO_BIN_EXE_inference-engine"))
            .args(words)
            .current_dir(&self.directory)
            .output()
            .unwrap();
        let fails = command.contains("--strict");
        assert_eq!(output.status.success(), !fails, "{command} {output:?}");
        self.output = Some(output);
        self.rows = None;
    }
    fn query(&mut self, query: &str) {
        let store = Store::new().unwrap();
        store
            .load_from_slice(RdfFormat::NQuads, &self.output().stdout)
            .unwrap();
        let results = SparqlEvaluator::new()
            .parse_query(query)
            .unwrap()
            .on_store(&store)
            .execute()
            .unwrap();
        let QueryResults::Solutions(solutions) = results else {
            panic!("not a SELECT query: {query}");
        };
        let mut rows = BTreeSet::new();
        for solution in solutions {
            let solution = solution.unwrap();
            let values = solution.iter().map(|(_, term)| match term {
                Term::Literal(value) if value.datatype().as_str().ends_with("#integer") => {
                    value.value().to_owned()
                }
                term => term.to_string(),
            });
            let row = values.collect::<Vec<_>>().join(" ");
            assert!(rows.insert(row), "{query} finds a row twice");
        }
        self.rows = Some(rows);
    }
    /// Compare a block of text with the rows of a query or the messages of a command.
    fn check_text(&self, text: &str) {
        if let Some(rows) = &self.rows {
            assert_eq!(*rows, text.lines().map(str::to_owned).collect());
            return;
        }
        let errors = String::from_utf8_lossy(&self.output().stderr);
        let errors: BTreeSet<_> = errors.lines().map(str::trim).collect();
        for line in text.lines() {
            assert!(errors.contains(line), "{line} is not in {errors:#?}");
        }
    }
    fn check_statements(&self, text: &str) {
        let text = format!("{PREFIXES}{text}");
        let expected = statements(RdfFormat::Turtle, text.as_bytes());
        assert_eq!(
            statements(RdfFormat::NQuads, &self.output().stdout),
            expected
        );
    }
}

fn statements(format: RdfFormat, text: &[u8]) -> BTreeSet<String> {
    let mut statements = BTreeSet::new();
    for statement in oxigraph::io::RdfParser::from_format(format).for_slice(text) {
        let statement: Quad = statement.unwrap();
        assert!(statements.insert(statement.to_string()), "{statement}");
    }
    statements
}

#[test]
fn every_example_gives_what_the_page_says() {
    let page = Path::new(env!("CARGO_MANIFEST_DIR")).join("docs/equal-terms.md");
    let page = std::fs::read_to_string(page).unwrap().replace('\r', "");
    let mut reader = Reader::new();
    let (mut commands, mut checks) = (0, 0);
    for example in Example::all(&page) {
        match (example.language, example.file()) {
            ("turtle", Some(name)) => {
                std::fs::write(reader.directory.path().join(name), &example.text).unwrap();
            }
            ("turtle", None) => {
                reader.check_statements(&example.text);
                checks += 1;
            }
            ("sh", None) => {
                example.text.lines().for_each(|line| reader.run(line));
                commands += 1;
            }
            ("sparql", None) => reader.query(&example.text),
            ("text", None) => {
                reader.check_text(&example.text);
                checks += 1;
            }
            (language, _) => panic!("nothing checks a block of {language}"),
        }
    }
    assert!(commands >= 9 && checks >= 9, "{commands} {checks}");
    // The last command has equality off.
    let output = String::from_utf8_lossy(&reader.output().stdout);
    assert!(!output.contains("<https://example.org/A_Smith> <https://example.org/worksFor>"));
}
