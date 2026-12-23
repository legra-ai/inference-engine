//! Finds the members of many intersections together: `cls-int1`.
//!
//! A member of an intersection is in every class of its list. One class of the list is read
//! ([`plan`], [`drives`]), and each thing in it is a candidate. The candidates of many lists are sorted by
//! the next class of their list and by the thing ([`candidate`]), so one forward pass over the
//! members of all classes tells which of them are in that class ([`worker`]). The others are
//! dropped, and the rest is asked about the class after that.
//!
//! As rules of their own, each list needs a search in the rows for each of its classes, and
//! lists with a class in common read its members again. Candidates are never collected: a
//! worker takes a limited number of them through all classes before it reads further.
mod candidate;
mod classes;
mod drives;
mod graph;
mod plan;
mod worker;
pub(in crate::cli) use graph::Intersected;
