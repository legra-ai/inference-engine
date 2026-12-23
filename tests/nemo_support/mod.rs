//! Nemo, an independent Datalog engine: <https://github.com/knowsys/nemo>.
use datalog_structural_model::{Atom, Literal, Program, Rule, Term};
use std::{collections::BTreeSet, ffi::OsString, path::Path, process::Command};

/// The `nmo` command that `IE_NEMO` names.
pub struct Nemo(OsString);
impl Nemo {
    pub fn installed() -> Option<Self> {
        std::env::var_os("IE_NEMO").map(Self)
    }
    /// What follows from the triples of a file, as N-Triples. An atom with one term holds
    /// for `ones`, terms in the same syntax.
    #[allow(dead_code, reason = "each test uses some of this")]
    pub fn close(&self, program: &Program, input: &Path, ones: &[String]) -> String {
        let directory = tempfile::tempdir().unwrap();
        let rules = directory.path().join("rules.rls");
        let ones: String = ones.iter().map(|one| format!("zero({one}) .\n")).collect();
        std::fs::write(&rules, Self::text(program, input) + &ones).unwrap();
        let results = directory.path().join("results");
        let status = Command::new(&self.0)
            .args(["--overwrite-results", "--export-dir"])
            .args([&results, &rules])
            .status()
            .unwrap();
        assert!(status.success());
        std::fs::read_to_string(results.join("triple.nt")).unwrap()
    }
    /// The values of the variables of a rule, in their order in `variables`, for each
    /// match in what follows from the triples of a file. An atom with one term holds for
    /// the IRIs in `zeros`.
    #[allow(dead_code, reason = "each test uses some of this")]
    pub fn matches(
        &self,
        program: &Program,
        input: &Path,
        rule: &Rule,
        variables: &[&str],
        zeros: &[&str],
    ) -> BTreeSet<Vec<String>> {
        let directory = tempfile::tempdir().unwrap();
        let rules = directory.path().join("rules.rls");
        let mut text = Self::text(program, input);
        for zero in zeros {
            text += &format!("zero(<{zero}>) .\n");
        }
        let body = rule.body.iter().map(|literal| match literal {
            Literal::Positive(premise) => Self::atom(premise),
            _ => unreachable!("positive clauses"),
        });
        let head: Vec<_> = variables.iter().map(|name| format!("?{name}")).collect();
        text += &format!(
            "found({}) :- {} .\n@export found :- csv{{resource=\"found.csv\"}} .\n",
            head.join(", "),
            body.collect::<Vec<_>>().join(", ")
        );
        std::fs::write(&rules, text).unwrap();
        let results = directory.path().join("results");
        let status = Command::new(&self.0)
            .args(["--overwrite-results", "--export-dir"])
            .args([&results, &rules])
            .stdout(std::process::Stdio::null())
            .status()
            .unwrap();
        assert!(status.success());
        let rows = std::fs::read_to_string(results.join("found.csv")).unwrap();
        let term = |text: &str| text.trim_matches(['<', '>', '"']).to_owned();
        rows.lines()
            .map(|row| row.split(',').map(term).collect())
            .collect()
    }
    fn atom(atom: &Atom) -> String {
        let terms = atom.terms.iter().map(|term| match term {
            Term::Variable(name) => format!("?{}", name.as_str()),
            Term::Constant(iri) => format!("<{}>", iri.as_str()),
            _ => unreachable!("flat clauses"),
        });
        let relation = if atom.terms.len() == 3 {
            "triple"
        } else {
            "zero"
        };
        format!("{relation}({})", terms.collect::<Vec<_>>().join(", "))
    }
    /// The program in the syntax of Nemo: the triples of the input are facts.
    fn text(program: &Program, input: &Path) -> String {
        let mut text = format!(
            "@import input :- ntriples{{resource=\"{}\"}} .\n\
             @export triple :- ntriples{{resource=\"triple.nt\"}} .\n\
             triple(?s, ?p, ?o) :- input(?s, ?p, ?o) .\n",
            input.display()
        );
        for rule in &program.rules {
            let body = rule.body.iter().map(|literal| match literal {
                Literal::Positive(premise) => Self::atom(premise),
                _ => unreachable!("positive clauses"),
            });
            let head = Self::atom(rule.head.as_atom().unwrap());
            text += &format!("{head} :- {} .\n", body.collect::<Vec<_>>().join(", "));
        }
        text
    }
}
