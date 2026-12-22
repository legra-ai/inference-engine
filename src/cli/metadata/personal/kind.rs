//! The kinds of personal data that the detector knows.

/// What a metadata value reveals. A result names the kind, never the value.
#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
pub(in crate::cli) enum PersonalKind {
    AccountName,
    HostName,
    EmailAddress,
    UrlCredential,
}
impl PersonalKind {
    pub const fn name(self) -> &'static str {
        match self {
            Self::AccountName => "local account name",
            Self::HostName => "host name",
            Self::EmailAddress => "e-mail address",
            Self::UrlCredential => "credential in a URL",
        }
    }
    pub const fn message(self) -> &'static str {
        match self {
            Self::AccountName => "The metadata holds a local account name in a path.",
            Self::HostName => "The metadata holds the host name.",
            Self::EmailAddress => "The metadata holds an e-mail address.",
            Self::UrlCredential => "The metadata holds a credential in a URL.",
        }
    }
}
