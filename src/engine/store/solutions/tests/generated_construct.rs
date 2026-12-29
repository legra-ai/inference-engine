//! Random templates, compared with those of another SPARQL engine.
use super::{
    Data,
    generator::{Generator, Random, TERMS, Writer},
    node, prepared,
    random::data,
    reference::Reference,
    tight, triples, variables,
};
use crate::{engine::Settings, shacl::tests::PREFIXES, sparql_syntax::query::Prebound};
use std::{
    collections::{BTreeMap, BTreeSet},
    hash::{DefaultHasher, Hash as _, Hasher as _},
};

/// Triples without the labels of their new blank nodes. Each has a name made from what is said
/// about it, and there are as many triples as before.
pub(super) fn without_labels(triples: &BTreeSet<[String; 3]>) -> Vec<String> {
    let mut lines: Vec<String> = triples.iter().map(|triple| triple.join(" ")).collect();
    // The labels of the data are single letters.
    let mut names = BTreeMap::new();
    for line in &lines {
        for part in line.split("_:").skip(1) {
            let is_label = |c: char| c.is_alphanumeric() || c == '_';
            let label: String = part.chars().take_while(|c| is_label(*c)).collect();
            if label.len() > 1 {
                names.insert(format!("_:{label}"), "new".to_owned());
            }
        }
    }
    let rename = |line: &str, own: &str, names: &BTreeMap<String, String>| {
        let mut renamed = line.to_owned();
        for (label, name) in names {
            if renamed.contains(label.as_str()) {
                let name = if label == own { "this" } else { name };
                renamed = renamed.replace(label.as_str(), name);
            }
        }
        renamed
    };
    for _ in 0..3 {
        let next = names.keys().map(|own| {
            let about = lines.iter().filter(|line| line.contains(own.as_str()));
            let mut about: Vec<_> = about.map(|line| rename(line, own, &names)).collect();
            about.sort();
            let mut hasher = DefaultHasher::new();
            about.hash(&mut hasher);
            (own.clone(), format!("new{:x}", hasher.finish()))
        });
        names = next.collect();
    }
    for line in &mut lines {
        *line = rename(line, "", &names);
    }
    lines.sort();
    lines
}
struct Template<'r>(&'r mut Random);
impl Template<'_> {
    fn node(&mut self) -> String {
        let terms = [
            "?a", "?b", "?c", "?n0", "$this", "?that", ":a", "_:x", "_:x", "_:y", "?m", "?m",
        ];
        self.0.one(&terms).to_owned()
    }
    fn object(&mut self) -> String {
        match self.0.below(8) {
            0 => format!("<<( {} :p {} )>>", self.node(), self.node()),
            1 => "1".to_owned(),
            2 => format!("[ :made {} ]", self.node()),
            _ => self.node(),
        }
    }
    fn text(&mut self) -> String {
        let mut text = String::new();
        for _ in 0..=self.0.below(3) {
            let predicate = self.0.one(&[":new", ":other", ":p", "?a", "?p"]);
            text += &format!("{} {predicate} {} . ", self.node(), self.object());
        }
        text
    }
}
async fn compare(seeds: std::ops::Range<u64>, has_values: bool) {
    let (mut nonempty, mut with_new) = (0, 0);
    for seed in seeds {
        let mut random = Random(seed.wrapping_mul(0x9e37_79b9_7f4a_7c15) | 1);
        let turtle = data(&mut random);
        let settings = if seed % 4 == 0 {
            tight()
        } else {
            Settings::default()
        };
        let loaded = Data::load(settings, &triples(&turtle)).await;
        let reference = Reference::new(&format!("{PREFIXES}{turtle}"));
        for _ in 0..8 {
            let count = if has_values { 1 + random.below(2) } else { 0 };
            let names = &["?this", "?that"][..count];
            // Equal starts have the same new terms, so each is there once.
            let starts: BTreeSet<Vec<&str>> = (0..1 + random.below(5))
                .map(|_| (0..count).map(|_| random.one(&TERMS[..9])).collect())
                .collect();
            let starts: Vec<_> = starts.into_iter().collect();
            let template = Template(&mut random).text();
            let mut generator = Generator {
                random: &mut random,
                variables: ["?a", "?b", "?c"]
                    .iter()
                    .chain(names)
                    .map(|name| (*name).to_owned())
                    .collect(),
                bound: 0,
                has_values,
                has_paths: false,
                is_asked: false,
                nodes: &[],
            };
            let mut pattern = generator.group(2);
            if random.is_one_of(2) {
                let place = random.below(pattern.len() + 1);
                let value = random.one(&["BNODE()", "COALESCE(?a + 1, BNODE())"]);
                let bind = super::generator::Element::Bind(value.to_owned(), "?m".to_owned());
                pattern.insert(place, bind);
            }
            let head = format!("CONSTRUCT {{ {template}}} WHERE");
            let mut query = format!("{head} ");
            let writer = Writer {
                values: None,
                constants: Vec::new(),
                has_alternatives: true,
            };
            writer.group(&pattern, &mut query);
            let prebound = Prebound {
                columns: variables(&names.iter().map(|name| &name[1..]).collect::<Vec<_>>()),
                ..Prebound::default()
            };
            let plan = prepared(&query, &prebound).unwrap_or_else(|e| panic!("{e}: {query}"));
            let terms: Vec<Vec<_>> = starts
                .iter()
                .map(|start| start.iter().map(|value| node(value)).collect())
                .collect();
            let found = loaded.construct(&plan, count, &terms).await;
            let found: BTreeSet<_> = found.into_iter().map(|(_, triple)| triple).collect();
            let expected = reference.construct((&head, ""), &pattern, names, &starts);
            nonempty += usize::from(!expected.is_empty());
            let (found, expected) = (without_labels(&found), without_labels(&expected));
            with_new += usize::from(expected.iter().any(|line| line.contains("new")));
            assert!(
                found == expected,
                "seed {seed}\n{turtle}\n{query}\n{starts:?}\nfound {found:#?}\nexpected \
                 {expected:#?}"
            );
        }
    }
    assert!(
        nonempty > 100 && with_new > 50,
        "{nonempty} with triples, {with_new} with blank nodes"
    );
}
#[tokio::test]
async fn templates_have_the_triples_of_another_engine() {
    compare(1..80, false).await;
}
#[tokio::test]
async fn templates_with_values_have_the_triples_of_one_evaluation_for_each_start() {
    compare(100..220, true).await;
}
