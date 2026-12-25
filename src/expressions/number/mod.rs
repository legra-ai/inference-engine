//! Numbers with the arithmetic of XPath, which SPARQL has.
mod arithmetic;
mod decimal;
mod value;

pub(crate) use arithmetic::Operation;
pub(crate) use value::Number;

#[cfg(test)]
mod tests;
