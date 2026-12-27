//! Numbers with the arithmetic of XPath, which SPARQL has.
mod arithmetic;
mod decimal;
mod sum;
mod value;

pub(crate) use arithmetic::Operation;
pub(super) use decimal::Decimal;
pub(crate) use sum::Sum;
pub(crate) use value::Number;

#[cfg(test)]
mod tests;
