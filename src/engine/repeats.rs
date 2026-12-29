//! How often a report has the same result.

/// A result that SHACL counts more than once.
///
/// The count doubles with each level at which two shapes lead to the same nested one, so a few
/// shapes can give more results than any disk has room for.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Repeats(u64);
impl Repeats {
    /// The most times that a report has the same result.
    pub const MOST: u64 = 1_000;

    /// As SHACL counts it. The largest number stands for all above it, too.
    pub const fn new(times: u64) -> Self {
        Self(times)
    }
    /// How often the report has it.
    pub const fn written(self) -> u64 {
        if self.0 < Self::MOST {
            self.0
        } else {
            Self::MOST
        }
    }
    /// What a note says if the report does not have all of them.
    pub fn note(self) -> Option<String> {
        let about = match self.0 {
            ..=Self::MOST => return None,
            u64::MAX => "at least ",
            _ => "",
        };
        Some(format!(
            "SHACL counts this result {about}{} times. The report has it {} times.",
            self.0,
            Self::MOST
        ))
    }
}
#[test]
fn a_report_has_no_more_than_the_most() {
    let of = |times| (Repeats::new(times).written(), Repeats::new(times).note());
    assert_eq!(of(1), (1, None));
    assert_eq!(of(1_000), (1_000, None));
    let (written, note) = of(1_001);
    assert_eq!(written, 1_000);
    let told = "SHACL counts this result 1001 times. The report has it 1000 times.";
    assert_eq!(note.unwrap(), told);
    assert!(of(u64::MAX).1.unwrap().contains("at least"));
}
