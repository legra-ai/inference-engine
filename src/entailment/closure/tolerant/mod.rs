//! The closure of a graph whose datatype errors are reported instead of refused.
mod engine;
mod facts;
mod finding;
mod guard;
mod literals;
mod view;
pub use finding::{Rdfs12Finding, Rdfs12FindingSink, Rdfs12TolerantReport};
