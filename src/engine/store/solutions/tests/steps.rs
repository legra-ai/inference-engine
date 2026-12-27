//! Random paths.
use super::generator::Random;

const PROPERTIES: [&str; 4] = [":p", ":q", ":r", ":s"];

pub(super) enum RandomPath {
    One(&'static str),
    Inverse(&'static str),
    Sequence(Box<[Self; 2]>),
    Alternative(Box<[Self; 2]>),
    /// `*`, `+` or `?`.
    Repeated(Box<Self>, char),
}
impl RandomPath {
    pub fn new(random: &mut Random, depth: usize) -> Self {
        let one = random.one(&PROPERTIES);
        if depth == 0 {
            return Self::One(one);
        }
        let kind = random.below(8);
        let mut part = || Self::new(random, depth - 1);
        match kind {
            0 => Self::Inverse(one),
            1 => Self::Sequence(Box::new([part(), part()])),
            2 => Self::Alternative(Box::new([part(), part()])),
            3 => Self::Repeated(Box::new(part()), '*'),
            4 => Self::Repeated(Box::new(part()), '+'),
            5 => Self::Repeated(Box::new(part()), '?'),
            _ => Self::One(one),
        }
    }
    pub fn text(&self) -> String {
        match self {
            Self::One(one) => (*one).to_owned(),
            Self::Inverse(one) => format!("^{one}"),
            Self::Sequence(parts) => format!("({}/{})", parts[0].text(), parts[1].text()),
            Self::Alternative(parts) => format!("({}|{})", parts[0].text(), parts[1].text()),
            Self::Repeated(part, sign) => format!("({}){sign}", part.text()),
        }
    }
    /// The paths whose solutions together are those of this one. "ppeval(X, Alt(ppe1, ppe2), Y) =
    /// Union(ppeval(X, ppe1, Y), ppeval(X, ppe2, Y))" of SPARQL 1.2, 18.5, keeps equal solutions,
    /// and the other engine does not where an alternative is a part of a path. What repeats is a
    /// set for both.
    pub fn alternatives(&self) -> Vec<String> {
        match self {
            Self::Alternative(parts) => parts.iter().flat_map(Self::alternatives).collect(),
            Self::Sequence(parts) => {
                let [first, second] = [&parts[0], &parts[1]].map(Self::alternatives);
                let pairs = first
                    .iter()
                    .flat_map(|a| second.iter().map(move |b| format!("({a}/{b})")));
                pairs.collect()
            }
            _ => vec![self.text()],
        }
    }
}
