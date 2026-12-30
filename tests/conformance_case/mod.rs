//! A case of a conformance suite, for a test that asks the command about it.
use owl2_conformance::conformance_core::{index::Case, suite::Suite};
use tokio::io::AsyncReadExt;

pub struct ConformanceCase<'s> {
    suite: &'s Suite,
    case: &'s Case,
}
impl<'s> ConformanceCase<'s> {
    pub fn of(suite: &'s Suite, id: &str) -> Self {
        let mut cases = suite.index().cases.iter();
        let case = cases.find(|case| case.id.as_str() == id).expect(id);
        Self { suite, case }
    }
    /// The text of one of its documents.
    pub async fn document(&self, name: &str) -> String {
        let mut documents = self.case.documents.iter();
        let document = documents.find(|known| known.name.as_str() == name);
        let mut text = String::new();
        let mut reader = self.suite.open(document.expect(name)).await.unwrap();
        reader.read_to_string(&mut text).await.unwrap();
        text
    }
}
