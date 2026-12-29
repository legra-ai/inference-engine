//! What people should know about functions that do nothing, or not what they seem to do.
use super::{call::Progress, declared::Function, known::Known};
use crate::shacl::{
    ShapeError,
    expression::{Expression, Reading},
    functions::Scope,
    sparql::{Ignored, IgnoredReason},
    values::Values,
    vocabulary as v,
};
use iri_rfc3987::Iri;
use rdf_structural_model::Term;
use std::collections::{HashMap, HashSet};

/// Something in an expression that has no value there, and gives nothing.
#[derive(Clone, Debug, Eq, Ord, PartialEq, PartialOrd)]
pub(in crate::shacl) enum Nothing<'g> {
    /// A variable. Whether it is an argument for a parameter, which sees no variables.
    Variable(&'g str, bool),
    /// The key of an argument. Whether it is inside an argument for a parameter.
    Argument(&'g Term, bool),
}
impl Nothing<'_> {
    fn note(&self, node: &Term, property: &str) -> Ignored {
        Ignored {
            shape: node.clone(),
            component: Iri::<String>::known(property),
            reason: IgnoredReason::NoValue(match self {
                Self::Variable(name, _) => format!("the variable \"{name}\""),
                Self::Argument(Term::Iri(iri), _) => format!("the argument <{iri}>"),
                Self::Argument(Term::Literal(number), _) => {
                    format!("the argument {}", number.lexical())
                }
                Self::Argument(..) => "an argument".to_owned(),
            }),
        }
    }
}
impl<'g> Known<'g> {
    /// One note for each function that nothing can call, and for each part of a body that gives
    /// nothing. A shape with a body has a note already.
    pub fn ignored(&self, is_shape: impl Fn(&Term) -> bool) -> Vec<Ignored> {
        // bounded: by the statements of the shapes graph.
        let mut notes = Vec::new();
        let mut note = |node: &Term, reason| {
            notes.push(Ignored {
                shape: node.clone(),
                component: Iri::<String>::known(v::BODY),
                reason,
            });
        };
        for node in self.others.iter().filter(|node| !is_shape(node)) {
            note(node, IgnoredReason::NoFunction);
        }
        for node in &self.standard {
            note(node, IgnoredReason::StandardFunction);
        }
        let lists = self.lists.values().map(|function| (function, true));
        let named = self.named.iter().map(|function| (function, false));
        // bounded: as the notes.
        let mut nothing = Vec::new();
        for (function, is_list) in lists.chain(named) {
            if let Err(error) = self.read(function, is_list) {
                let reason = IgnoredReason::UnusableFunction(error.to_string());
                note(function.values.id, reason);
                continue;
            }
            for body in function.values.all(v::BODY) {
                for part in self.nothing_below(function.values, body) {
                    let has_value = match &part {
                        Nothing::Variable(..) | Nothing::Argument(_, true) => false,
                        Nothing::Argument(Term::Iri(name), _) => {
                            !is_list && function.parameters.contains(&name)
                        }
                        Nothing::Argument(..) => is_list,
                    };
                    if !has_value {
                        nothing.push(part.note(function.values.id, v::BODY));
                    }
                }
            }
        }
        notes.extend(nothing);
        notes
    }
    /// Read a function as a call would.
    fn read(&self, function: &Function<'g>, is_list: bool) -> Result<(), ShapeError> {
        let reading = Reading {
            owner: function.values,
            known: self,
            scope: Scope::FocusNode,
            progress: &Progress::default(),
            open: None,
        };
        let depth = Expression::MAX_DEPTH;
        match is_list {
            true => reading.know_body(function, depth),
            false => {
                let read = reading.with_parameters(function, &HashMap::new(), depth);
                read.map(|_| ())
            }
        }
    }
    /// The notes about a value of a property of a shape. `value` may have a value there.
    pub fn without_value(
        &self,
        shape: Values<'g>,
        (property, node): (&'static str, &'g Term),
    ) -> Vec<Ignored> {
        let nothing = self.nothing_below(shape, node).into_iter();
        let notes = nothing.filter_map(|part| match part {
            Nothing::Variable(name, is_inside) => {
                let is_known = name == v::VALUE_NAME && property == v::EXPRESSION && !is_inside;
                (!is_known).then(|| Ignored {
                    shape: shape.id.clone(),
                    component: Iri::<String>::known(property),
                    reason: IgnoredReason::NoVariable(name.to_owned()),
                })
            }
            Nothing::Argument(..) => Some(part.note(shape.id, property)),
        });
        // bounded: by the statements of the shapes graph.
        notes.collect()
    }
    /// The variables in an expression but for that of the focus node, and the arguments.
    fn nothing_below(&self, owner: Values<'g>, expression: &'g Term) -> Vec<Nothing<'g>> {
        // bounded: by the statements of the shapes graph, as the other ones.
        let mut found = Vec::new();
        let mut open = vec![(expression, false)];
        let mut seen = HashSet::new();
        while let Some((node, is_inside)) = open.pop() {
            // What has a name is no part of the expression, but a node that it gives.
            if !matches!(node, Term::BlankNode(_)) || !seen.insert((node, is_inside)) {
                continue;
            }
            let about = owner.graph.about(node);
            let mut keys = about.iter();
            let calls = keys.any(|(name, _)| self.by_key(name.as_str()).is_some());
            for (property, value) in about {
                match property.as_str() {
                    v::VAR => {
                        let name = owner.typed(value, v::XSD_STRING);
                        let name = name.filter(|name| *name != "focusNode");
                        found.extend(name.map(|name| Nothing::Variable(name, is_inside)));
                    }
                    v::ARG => found.push(Nothing::Argument(value, is_inside)),
                    _ => open.push((value, is_inside || calls)),
                }
            }
        }
        found.sort_unstable();
        found.dedup();
        found
    }
}
