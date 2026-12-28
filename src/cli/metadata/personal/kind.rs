//! The kinds of personal data that the detector knows.

/// What a metadata value reveals. A note names the kind, never the value.
#[derive(Clone, Copy, Debug, Eq, Hash, Ord, PartialEq, PartialOrd)]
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
    pub const fn described(self) -> &'static str {
        match self {
            Self::AccountName => "a local account name in a path",
            Self::HostName => "the host name",
            Self::EmailAddress => "an e-mail address",
            Self::UrlCredential => "a credential in a URL",
        }
    }
}
