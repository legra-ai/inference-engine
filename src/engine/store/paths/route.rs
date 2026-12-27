use super::{
    super::{Env, key::Order, run::Run},
    joined::Joined,
};
use crate::engine::id::Id;
use iri_rfc3987::Iri;
use shacl_structural_model::ShaclPath;
use std::{io, sync::Arc};

/// What the values of a shape are.
#[derive(Debug)]
pub(in crate::engine::store) enum Path {
    /// The focus node itself.
    Itself,
    /// Values of a property that no statement has.
    Nothing,
    Property(Step),
    Route(Route),
}
/// From the subjects of a property to the objects, or back.
#[derive(Clone, Copy, Debug)]
pub(in crate::engine::store) struct Step {
    property: Id,
    inverse: bool,
}
/// A path whose inverse parts are single steps.
#[derive(Debug)]
pub(in crate::engine::store) enum Route {
    /// `None` for a property that no statement has.
    Step(Option<Step>),
    // bounded: by the statements of the shapes graph, as is the other one.
    Sequence(Vec<Route>),
    Alternative(Vec<Route>),
    Repeated {
        route: Box<Route>,
        /// Whether it has to be followed once at least.
        once: bool,
    },
    Optional(Box<Route>),
    /// One statement whose property is not among these.
    Others {
        // bounded: by the text of one query.
        properties: Vec<Id>,
        inverse: bool,
    },
}
impl From<Route> for Path {
    fn from(route: Route) -> Self {
        match route {
            Route::Step(None) => Self::Nothing,
            Route::Step(Some(step)) => Self::Property(step),
            route => Self::Route(route),
        }
    }
}
impl Step {
    pub const fn new(property: Id, inverse: bool) -> Self {
        Self { property, inverse }
    }
    pub const fn property(self) -> Id {
        self.property
    }
    pub const fn order(self) -> Order {
        if self.inverse { Order::Pos } else { Order::Pso }
    }
    /// Inferred tuples can have a literal as subject, and facts of RDF cannot.
    pub(super) fn can_start_at(self, node: u64) -> bool {
        self.inverse || !Id::from_number(node).class().is_literal()
    }
    pub(super) async fn open(self, env: &Arc<Env>, runs: &[Arc<Run>]) -> io::Result<Joined> {
        Joined::open(env, runs, self.order(), self.property.number()).await
    }
}
impl Route {
    pub fn new(path: &ShaclPath, inverse: bool, id: &dyn Fn(&Iri<String>) -> Option<Id>) -> Self {
        let inner = |path: &ShaclPath| Box::new(Self::new(path, inverse, id));
        let all = |paths: &[ShaclPath]| {
            let paths = paths.iter();
            paths.map(|path| Self::new(path, inverse, id)).collect()
        };
        match path {
            ShaclPath::Predicate(iri) => {
                Self::Step(id(iri).map(|property| Step { property, inverse }))
            }
            ShaclPath::Sequence(paths) => {
                let mut parts: Vec<_> = all(paths);
                if inverse {
                    parts.reverse();
                }
                Self::Sequence(parts)
            }
            ShaclPath::Alternative(paths) => Self::Alternative(all(paths)),
            ShaclPath::Inverse(path) => Self::new(path, !inverse, id),
            ShaclPath::ZeroOrMore(path) => Self::Repeated {
                route: inner(path),
                once: false,
            },
            ShaclPath::OneOrMore(path) => Self::Repeated {
                route: inner(path),
                once: true,
            },
            ShaclPath::ZeroOrOne(path) => Self::Optional(inner(path)),
        }
    }
}
