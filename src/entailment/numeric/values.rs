use crate::reasoning::{LiteralReader, LiteralRuleSelection, SelectedLiteralRule};
use rdf_reasoning::{RdfXmlLiteralError, RdfXmlLiteralValue};
use rdf_structural_model::ModelError;
use std::{error::Error, fmt};
use xsd_datatypes::{NumericLexicalError, XSD_NUMERIC_INTERPRETATION_MAX_BYTES, XsdNumericValue};

/// One exact value of an explicitly selected optional datatype.
///
/// Distinct variants never compare equal: every numeric value space is disjoint
/// from the `rdf:XMLLiteral` space of normalized DOM fragments.
#[derive(Debug, PartialEq)]
pub(crate) enum SelectedValue {
    Numeric(XsdNumericValue),
    XmlLiteral(RdfXmlLiteralValue),
}

/// A native value operation failed; it supplies no entailment or inconsistency verdict.
#[derive(Debug)]
pub enum ValueError<E> {
    /// The selected source, term metadata or payload could not be read.
    Storage(E),
    /// Standard RDF literal metadata is invalid or unsupported.
    Metadata(ModelError),
    /// A selected numeric literal has no value under the strict shared lexical mapping.
    Lexical(NumericLexicalError),
    /// The shared interpreter cannot represent or execute this operation; never ill-typed evidence.
    Interpretation(NumericLexicalError),
    /// A selected `rdf:XMLLiteral` has no value: its content is not valid XML.
    XmlLexical(RdfXmlLiteralError),
    /// The XMLLiteral interpreter refused a resource bound; never ill-typed evidence.
    XmlInterpretation(RdfXmlLiteralError),
    /// The inspected numeric payload is not UTF-8.
    Utf8,
    /// A per-literal or cumulative attempt lexical-byte budget was exhausted.
    Bytes,
    /// The remaining shared attempt work budget was exhausted.
    Steps,
    /// The bounded recursive ground-term comparison worklist was exhausted.
    Terms,
    /// A reader reported more bytes than the supplied buffer.
    ReadContract,
    /// The per-literal buffer exceeds the shared interpreter bound.
    Configuration,
    /// The immutable attempt was cancelled or superseded.
    Cancelled,
}
impl<E: fmt::Display> fmt::Display for ValueError<E> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Storage(e) => write!(f, "datatype access failed: {e}"),
            Self::Metadata(e) => write!(f, "invalid datatype metadata: {e}"),
            Self::Lexical(e) => write!(f, "invalid selected numeric literal: {e}"),
            Self::Interpretation(e) => write!(f, "numeric interpretation did not complete: {e}"),
            Self::XmlLexical(e) => write!(f, "invalid selected XMLLiteral: {e}"),
            Self::XmlInterpretation(e) => {
                write!(f, "XMLLiteral interpretation did not complete: {e}")
            }
            Self::Utf8 => f.write_str("invalid numeric literal UTF-8"),
            Self::Bytes => f.write_str("datatype lexical byte limit exceeded"),
            Self::Steps => f.write_str("datatype work limit exceeded"),
            Self::Terms => f.write_str("datatype term worklist limit exceeded"),
            Self::ReadContract => f.write_str("datatype reader exceeded supplied buffer"),
            Self::Configuration => {
                f.write_str("datatype literal bound exceeds the shared interpreter limit")
            }
            Self::Cancelled => f.write_str("datatype attempt cancelled"),
        }
    }
}
impl<E: Error + 'static> Error for ValueError<E> {
    fn source(&self) -> Option<&(dyn Error + 'static)> {
        match self {
            Self::Storage(e) => Some(e),
            Self::Metadata(e) => Some(e),
            Self::Lexical(e) | Self::Interpretation(e) => Some(e),
            Self::XmlLexical(e) | Self::XmlInterpretation(e) => Some(e),
            _ => None,
        }
    }
}
// Bounded across the entire attempt, including repeated comparison operands.
pub(crate) struct LexicalBudget {
    pub maximum_literal: usize,
    pub maximum_total: u64,
    pub bytes: u64,
}
impl LexicalBudget {
    pub const fn new(limits: super::NumericValueLimits) -> Self {
        Self {
            maximum_literal: limits.maximum_literal,
            maximum_total: limits.maximum_total,
            bytes: 0,
        }
    }
}
pub(crate) struct Work {
    maximum: u64,
    pub used: u64,
}
impl Work {
    pub fn new(maximum: u64) -> Self {
        Self { maximum, used: 0 }
    }
    async fn reader<R: LiteralReader>(
        &mut self,
        reader: &mut R,
    ) -> Result<(), ValueError<R::Error>> {
        // Capture the exclusive reader handle: LiteralReader requires Send, not Sync.
        self.step(move || reader.is_cancelled()).await
    }
    pub async fn step<E>(
        &mut self,
        cancelled: impl Fn() -> bool + Send,
    ) -> Result<(), ValueError<E>> {
        if cancelled() {
            return Err(ValueError::Cancelled);
        }
        if self.used == self.maximum {
            return Err(ValueError::Steps);
        }
        self.used += 1;
        crate::cooperative::checkpoint(self.used).await;
        if cancelled() {
            return Err(ValueError::Cancelled);
        }
        Ok(())
    }
}

// A selected value is interpreted only after its immutable reader reaches EOF.
// The temporary lexical buffer is explicitly capped; no graph-sized cache exists.
pub(crate) async fn inspect<R: LiteralReader>(
    reader: &mut R,
    selected: LiteralRuleSelection,
    budget: &mut LexicalBudget,
    work: &mut Work,
) -> Result<Option<SelectedValue>, ValueError<R::Error>> {
    if budget.maximum_literal > XSD_NUMERIC_INTERPRETATION_MAX_BYTES {
        return Err(ValueError::Configuration);
    }
    work.reader(reader).await?;
    let rule = {
        let metadata = reader.metadata();
        metadata.validate_standard().map_err(ValueError::Metadata)?;
        // The caller's explicit selection is the only recognition gate.
        match selected.find_rule(metadata.datatype().as_str()) {
            Some(rule) => rule,
            None => return Ok(None),
        }
    };
    // bounded: one configured lexical form, at most the shared 1 MiB limit.
    let mut lexical = Vec::new();
    let mut buffer = [0u8; 4096];
    loop {
        work.reader(reader).await?;
        let remaining = (budget.maximum_literal - lexical.len()) as u64;
        let remaining = remaining.min(budget.maximum_total - budget.bytes);
        let capacity = remaining.saturating_add(1).min(buffer.len() as u64) as usize;
        let n = reader
            .read(&mut buffer[..capacity])
            .await
            .map_err(ValueError::Storage)?;
        if reader.is_cancelled() {
            return Err(ValueError::Cancelled);
        }
        if n > capacity {
            return Err(ValueError::ReadContract);
        }
        if n as u64 > remaining {
            return Err(ValueError::Bytes);
        }
        if n == 0 {
            break;
        }
        budget.bytes += n as u64;
        lexical.extend_from_slice(&buffer[..n]);
    }
    let text = std::str::from_utf8(&lexical).map_err(|_| ValueError::Utf8)?;
    work.reader(reader).await?;
    let value = match rule {
        SelectedLiteralRule::Numeric(id) => id
            .xsd_datatype()
            .parse_lexical(text)
            .map(SelectedValue::Numeric)
            .map_err(lexical_error)?,
        SelectedLiteralRule::XmlLiteral(id) => id
            .interpret(text)
            .map(SelectedValue::XmlLiteral)
            .map_err(xml_error)?,
    };
    if reader.is_cancelled() {
        return Err(ValueError::Cancelled);
    }
    Ok(Some(value))
}

fn xml_error<E>(error: RdfXmlLiteralError) -> ValueError<E> {
    match error {
        RdfXmlLiteralError::InvalidLexical => ValueError::XmlLexical(error),
        RdfXmlLiteralError::InputTooLarge
        | RdfXmlLiteralError::TooDeep
        | RdfXmlLiteralError::TooManyNodes => ValueError::XmlInterpretation(error),
    }
}

fn lexical_error<E>(error: NumericLexicalError) -> ValueError<E> {
    match error {
        NumericLexicalError::InvalidLexicalForm | NumericLexicalError::OutOfRange => {
            ValueError::Lexical(error)
        }
        NumericLexicalError::RepresentationOverflow | NumericLexicalError::UnsupportedDatatype => {
            ValueError::Interpretation(error)
        }
    }
}

#[cfg(test)]
#[path = "values_tests.rs"]
mod tests;
