//! Exact patterns, without guessing: account folders, this host's name, e-mail
//! addresses and credentials in URLs.
use super::{home::HomeFolder, kind::PersonalKind};

/// Query parameters whose value is a secret.
const SECRET_PARAMETERS: [&str; 7] = [
    "token",
    "access_token",
    "private_token",
    "password",
    "key",
    "secret",
    "sig",
];

/// Finds personal data in one text, such as an IRI or a literal value.
pub(in crate::cli) struct PersonalData {
    /// This machine's name, lowercase; none when it has no usable one.
    host: Option<String>,
}
impl PersonalData {
    /// The detector for this machine.
    pub fn of_this_host() -> Self {
        Self::with_host(&gethostname::gethostname().to_string_lossy())
    }
    pub fn with_host(host: &str) -> Self {
        let host = host.trim().to_ascii_lowercase();
        let usable = !host.is_empty() && host != "localhost";
        Self {
            host: usable.then_some(host),
        }
    }
    /// The first kind of personal data in `text`.
    pub fn find(&self, text: &str) -> Option<PersonalKind> {
        let decoded = Self::percent_decoded(text);
        if Self::has_url_credential(text) {
            return Some(PersonalKind::UrlCredential);
        }
        if Self::has_account(&decoded) {
            return Some(PersonalKind::AccountName);
        }
        if self.has_host(&decoded) {
            return Some(PersonalKind::HostName);
        }
        Self::has_email(&decoded).then_some(PersonalKind::EmailAddress)
    }
    /// The first kind of personal data in a term in N-Triples syntax: in its IRIs, its
    /// lexical forms, and those of the terms within it.
    pub fn find_in_term(&self, term: &str) -> Option<PersonalKind> {
        let text = Self::unescaped(term);
        text.split(['"', '<', '>']).find_map(|part| self.find(part))
    }
    /// The text without the escapes of N-Triples.
    fn unescaped(term: &str) -> String {
        let mut text = String::with_capacity(term.len());
        let mut characters = term.chars();
        while let Some(character) = characters.next() {
            if character != '\\' {
                text.push(character);
                continue;
            }
            let digits = match characters.next() {
                Some('u') => 4,
                Some('U') => 8,
                Some('t' | 'b' | 'n' | 'r' | 'f') => {
                    text.push(' ');
                    continue;
                }
                other => {
                    text.extend(other);
                    continue;
                }
            };
            let code: String = characters.by_ref().take(digits).collect();
            let code = u32::from_str_radix(&code, 16).ok();
            text.extend(code.and_then(char::from_u32));
        }
        text
    }
    /// Whether `text`, percent-decoded, names a home folder from the root.
    pub fn names_an_account(text: &str) -> bool {
        Self::has_account(&Self::percent_decoded(text))
    }
    fn percent_decoded(text: &str) -> String {
        let bytes = text.as_bytes();
        // bounded: one metadata value.
        let mut out = Vec::with_capacity(bytes.len());
        let mut index = 0;
        while index < bytes.len() {
            let hex = |at: usize| bytes.get(at).and_then(|b| (*b as char).to_digit(16));
            if bytes[index] == b'%'
                && let (Some(high), Some(low)) = (hex(index + 1), hex(index + 2))
            {
                out.push((high * 16 + low) as u8);
                index += 3;
                continue;
            }
            out.push(bytes[index]);
            index += 1;
        }
        String::from_utf8_lossy(&out).into_owned()
    }
    /// `/Users/<x>`, `/home/<x>`, `/root` or `C:\\Users\\<x>`, also inside `file:` IRIs.
    fn has_account(text: &str) -> bool {
        let unified = text.replace('\\', "/");
        // bounded: the segments of one metadata value.
        let segments: Vec<&str> = unified.split('/').collect();
        (0..segments.len()).any(|index| {
            let below = &segments[index + 1..];
            match segments[index] {
                "" => HomeFolder::length(below, false).is_some(),
                drive if Self::is_drive(drive) => HomeFolder::length(below, true).is_some(),
                _ => false,
            }
        })
    }
    fn is_drive(segment: &str) -> bool {
        let bytes = segment.as_bytes();
        bytes.len() == 2 && bytes[0].is_ascii_alphabetic() && bytes[1] == b':'
    }
    /// The host name as a whole label: not inside a longer name.
    fn has_host(&self, text: &str) -> bool {
        let Some(host) = &self.host else {
            return false;
        };
        let text = text.to_ascii_lowercase();
        let is_name = |c: char| c.is_ascii_alphanumeric() || c == '-' || c == '_';
        text.match_indices(host.as_str()).any(|(start, _)| {
            let before = text[..start].chars().next_back();
            let after = text[start + host.len()..].chars().next();
            !before.is_some_and(is_name) && !after.is_some_and(is_name)
        })
    }
    /// `local@domain.tld`.
    fn has_email(text: &str) -> bool {
        let is_local = |c: char| c.is_ascii_alphanumeric() || "._%+-".contains(c);
        text.match_indices('@').any(|(at, _)| {
            let local = text[..at]
                .chars()
                .rev()
                .take_while(|c| is_local(*c))
                .count();
            let domain: String = text[at + 1..]
                .chars()
                .take_while(|c| c.is_ascii_alphanumeric() || *c == '-' || *c == '.')
                .collect();
            let domain = domain.trim_end_matches('.');
            let labels: Vec<&str> = domain.split('.').collect();
            let tld = labels.last().copied().unwrap_or_default();
            local > 0
                && labels.len() >= 2
                && labels.iter().all(|label| !label.is_empty())
                && tld.len() >= 2
                && tld.chars().all(|c| c.is_ascii_alphabetic())
        })
    }
    /// A user or password before the host of an http(s) or ssh URL, or a query
    /// parameter that holds a secret.
    fn has_url_credential(text: &str) -> bool {
        let lower = text.to_ascii_lowercase();
        ["http://", "https://", "ssh://"].iter().any(|scheme| {
            lower.match_indices(scheme).any(|(start, _)| {
                let rest = &text[start + scheme.len()..];
                let end = rest
                    .find(['/', '?', '#', ' ', '>', '"'])
                    .unwrap_or(rest.len());
                if rest[..end].contains('@') {
                    return true;
                }
                let url = &rest[end..];
                let url = url.split([' ', '>', '"']).next().unwrap_or_default();
                let Some((_, query)) = url.split_once('?') else {
                    return false;
                };
                let query = query.split('#').next().unwrap_or_default();
                query.split(['&', ';']).any(|parameter| {
                    let name = parameter.split('=').next().unwrap_or_default();
                    SECRET_PARAMETERS.contains(&name.to_ascii_lowercase().as_str())
                })
            })
        })
    }
}
