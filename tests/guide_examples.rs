//! Runs the examples of the guides, so that each page says what happens.
//!
//! In a page, `sh` is a command that runs here, and what follows it has to be its result:
//! `turtle` is the exact output, `text` is part of the messages or the rows of a query.
//! `turtle` or `sparql` after a line such as "`pets.ttl`:" is a file. Blocks of `bash`, such as
//! an installation, and programs in other languages are only shown.
#![cfg(feature = "cli")]
use oxigraph::{
    io::RdfFormat,
    model::{Quad, Term},
    sparql::{QueryResults, SparqlEvaluator},
    store::Store,
};
use std::{
    collections::BTreeSet,
    io::Write,
    path::Path,
    process::{Command, Output, Stdio},
};

const PREFIXES: &str = "@prefix ex: <https://example.org/> .\n\
    @prefix owl: <http://www.w3.org/2002/07/owl#> .\n\
    @prefix rdfs: <http://www.w3.org/2000/01/rdf-schema#> .\n";
/// The languages of blocks that are only shown.
const SHOWN: [&str; 5] = ["bash", "javascript", "python", "rust", "yaml"];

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
    /// The file that the text says it is, as in "`pets.ttl`:" or "Save this as `pets.ttl`:".
    fn file(&self) -> Option<&str> {
        let (_, name) = self.before.strip_suffix("`:")?.rsplit_once('`')?;
        let is_file = name.ends_with(".ttl") || name.ends_with(".srl");
        is_file.then_some(name)
    }
}

/// What the last command and the last query gave.
struct Reader {
    directory: tempfile::TempDir,
    output: Option<Output>,
    /// The statements that the command wrote, to standard output or the file of `-o`.
    written: (RdfFormat, Vec<u8>),
    rows: Option<BTreeSet<String>>,
}
impl Reader {
    fn new() -> Self {
        Self {
            directory: tempfile::tempdir().unwrap(),
            output: None,
            written: (RdfFormat::NQuads, Vec::new()),
            rows: None,
        }
    }
    fn output(&self) -> &Output {
        self.output.as_ref().expect("a command comes first")
    }
    /// Run a line such as `cat a.ttl | inference-engine - b.ttl -o c.nq`.
    fn run(&mut self, line: &str) {
        let (piped, command) = match line.split_once(" | ") {
            Some((source, command)) => {
                let name = source.strip_prefix("cat ").expect("a pipe starts with cat");
                (
                    std::fs::read(self.directory.path().join(name)).unwrap(),
                    command,
                )
            }
            None => (Vec::new(), line),
        };
        let words: Vec<_> = command.split_whitespace().collect();
        assert_eq!(words[0], "inference-engine");
        let mut child = Command::new(env!("CARGO_BIN_EXE_inference-engine"))
            .args(&words[1..])
            .current_dir(&self.directory)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .unwrap();
        child.stdin.take().unwrap().write_all(&piped).unwrap();
        let output = child.wait_with_output().unwrap();
        let fails = line.contains("--strict") || words[1] == "check";
        assert_eq!(output.status.success(), !fails, "{line} {output:?}");
        self.written = match words.iter().position(|word| *word == "-o") {
            Some(option) => {
                let path = self.directory.path().join(words[option + 1]);
                let format = path.extension().and_then(|extension| extension.to_str());
                let format = RdfFormat::from_extension(format.unwrap()).unwrap();
                (format, std::fs::read(path).unwrap())
            }
            None => (RdfFormat::NQuads, output.stdout.clone()),
        };
        self.output = Some(output);
        self.rows = None;
    }
    fn query(&mut self, query: &str) {
        let store = Store::new().unwrap();
        store
            .load_from_slice(self.written.0, &self.written.1)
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
                Term::Literal(value) if value.value().parse::<i64>().is_ok() => {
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
        assert_eq!(statements(self.written.0, &self.written.1), expected);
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

/// Follow a page from top to bottom. Returns the reader and the numbers of commands and checks.
fn follow(name: &str) -> (Reader, usize, usize) {
    let page = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("docs")
        .join(name);
    let page = std::fs::read_to_string(page).unwrap().replace('\r', "");
    let mut reader = Reader::new();
    let (mut commands, mut checks) = (0, 0);
    for example in Example::all(&page) {
        match (example.language, example.file()) {
            ("turtle" | "sparql", Some(name)) => {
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
            (language, None) if SHOWN.contains(&language) => {}
            (language, _) => panic!("{name}: nothing checks a block of {language}"),
        }
    }
    (reader, commands, checks)
}

#[test]
fn equal_terms() {
    let (reader, commands, checks) = follow("equal-terms.md");
    assert!(commands >= 9 && checks >= 9, "{commands} {checks}");
    // The last command has equality off.
    let output = String::from_utf8_lossy(&reader.output().stdout);
    assert!(!output.contains("<https://example.org/A_Smith> <https://example.org/worksFor>"));
}

#[test]
fn get_started() {
    let (reader, commands, checks) = follow("home/get-started.md");
    assert_eq!((commands, checks), (2, 1));
    // "It has many small facts", such as "every dog is a dog".
    let output = String::from_utf8_lossy(&reader.written.1);
    let dog = "<https://example.org/Dog>";
    let subclass = "<http://www.w3.org/2000/01/rdf-schema#subClassOf>";
    assert!(output.contains(&format!("{dog} {subclass} {dog} .")));
}

#[test]
fn sparql_rl() {
    let (reader, commands, checks) = follow("sparql-rl.md");
    assert_eq!((commands, checks), (6, 6));
    assert!(reader.output().stdout.is_empty());
}

#[test]
fn what_is_inference() {
    let (_, commands, checks) = follow("guides/what-is-inference.md");
    assert_eq!((commands, checks), (1, 1));
}

#[test]
fn forward_and_backward() {
    let (_reader, commands, checks) = follow("guides/forward-and-backward.md");
    assert_eq!((commands, checks), (2, 2));
}

#[test]
fn hidden_connection() {
    let (reader, commands, checks) = follow("guides/hidden-connection.md");
    assert_eq!((commands, checks), (1, 1));
    // The landing page shows this statement, and no source alone leads to it.
    let class = "<https://example.org/ControlledBySanctionedPerson>";
    let found = format!(
        "<https://example.org/AcmeParts> <http://www.w3.org/1999/02/22-rdf-syntax-ns#type> {class} ."
    );
    for left_out in ["", "suppliers.ttl", "register.ttl", "sanctions.ttl"] {
        let files = [
            "suppliers.ttl",
            "register.ttl",
            "sanctions.ttl",
            "meaning.ttl",
        ];
        let output = Command::new(env!("CARGO_BIN_EXE_inference-engine"))
            .args(files.iter().filter(|file| **file != left_out))
            .arg("--no-metadata")
            .current_dir(&reader.directory)
            .output()
            .unwrap();
        let output = String::from_utf8(output.stdout).unwrap();
        assert_eq!(
            output.contains(&found),
            left_out.is_empty(),
            "without {left_out:?}"
        );
    }
}

#[test]
fn choose_rules() {
    let (reader, commands, checks) = follow("guides/choose-rules.md");
    assert_eq!((commands, checks), (4, 3));
    assert!(reader.output().status.success());
}

#[test]
fn files() {
    let (_, commands, checks) = follow("guides/files.md");
    assert_eq!((commands, checks), (5, 4));
}

#[test]
fn check_data() {
    let (_, commands, checks) = follow("guides/check-data.md");
    assert_eq!((commands, checks), (4, 3));
}

#[test]
fn rule_examples() {
    let (_, commands, checks) = follow("guides/rule-examples.md");
    assert_eq!((commands, checks), (9, 9));
}

#[test]
fn shape_examples() {
    let (_, commands, checks) = follow("guides/shape-examples.md");
    assert_eq!((commands, checks), (10, 10));
}

#[test]
fn share_output() {
    let (reader, commands, checks) = follow("guides/share-output.md");
    assert_eq!((commands, checks), (4, 1));
    // `--record-paths` adds the full path.
    assert!(String::from_utf8_lossy(&reader.written.1).contains("<file:///"));
}
