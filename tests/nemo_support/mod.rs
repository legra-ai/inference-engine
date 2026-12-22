//! Nemo, an independent Datalog engine: <https://github.com/knowsys/nemo>.
use datalog_structural_model::{Atom, Literal, Program, Term};
use std::{ffi::OsString, path::Path, process::Command};

/// The `nmo` command that `IE_NEMO` names.
pub struct Nemo(OsString);
impl Nemo {
    pub fn installed() -> Option<Self> {
        std::env::var_os("IE_NEMO").map(Self)
    }
    /// What follows from the triples of a file, as N-Triples.
    pub fn close(&self, program: &Program, input: &Path) -> String {
        let directory = tempfile::tempdir().unwrap();
        let rules = directory.path().join("rules.rls");
        std::fs::write(&rules, Self::text(program, input)).unwrap();
        let results = directory.path().join("results");
        let status = Command::new(&self.0)
            .args(["--overwrite-results", "--export-dir"])
            .args([&results, &rules])
            .status()
            .unwrap();
        assert!(status.success());
        std::fs::read_to_string(results.join("triple.nt")).unwrap()
    }
    /// The program in the syntax of Nemo: the triples of the input are facts.
    fn text(program: &Program, input: &Path) -> String {
        let atom = |atom: &Atom| {
            let terms = atom.terms.iter().map(|term| match term {
                Term::Variable(name) => format!("?{}", name.as_str()),
                Term::Constant(iri) => format!("<{}>", iri.as_str()),
                _ => unreachable!("flat clauses"),
            });
            format!("triple({})", terms.collect::<Vec<_>>().join(", "))
        };
        let mut text = format!(
            "@import input :- ntriples{{resource=\"{}\"}} .\n\
             @export triple :- ntriples{{resource=\"triple.nt\"}} .\n\
             triple(?s, ?p, ?o) :- input(?s, ?p, ?o) .\n",
            input.display()
        );
        for rule in &program.rules {
            let body = rule.body.iter().map(|literal| match literal {
                Literal::Positive(premise) => atom(premise),
                _ => unreachable!("positive clauses"),
            });
            let head = atom(rule.head.as_atom().unwrap());
            text += &format!("{head} :- {} .\n", body.collect::<Vec<_>>().join(", "));
        }
        text
    }
}
