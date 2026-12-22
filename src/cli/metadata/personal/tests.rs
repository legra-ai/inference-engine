use super::{detector::PersonalData, kind::PersonalKind};

fn find(text: &str) -> Option<PersonalKind> {
    PersonalData::with_host("Build-Host").find(text)
}

#[test]
fn account_folders_are_found_in_paths_and_file_iris() {
    for text in [
        "/Users/alice/Work/a.ttl",
        "/home/bob/a.ttl",
        "C:\\Users\\carol\\a.ttl",
        "file:///Users/alice/a.ttl",
        "file:///C:/Users/carol/a.ttl",
        "file:///home/b%6Fb/a%20b.ttl",
        "file:///%55sers/alice/a.ttl",
        "/root/a.ttl",
        "file:///root",
    ] {
        assert_eq!(find(text), Some(PersonalKind::AccountName), "{text}");
    }
    for text in [
        "https://example.org/home/x",
        "/Users",
        "/srv/data/a.ttl",
        "a/Users/x",
        "file:///tmp/home/x.ttl",
        "file:///r.ttl#me",
        "file:///a/r.ttl#me",
        "file:///b%20c/r.ttl",
    ] {
        assert_eq!(find(text), None, "{text}");
    }
}

#[test]
fn the_host_name_is_found_only_as_a_whole_label() {
    for text in ["build-host.local", "/srv/BUILD-HOST/a.ttl", "build-host"] {
        assert_eq!(find(text), Some(PersonalKind::HostName), "{text}");
    }
    for text in ["build-hosts", "my-build-host", "build_host"] {
        assert_eq!(find(text), None, "{text}");
    }
    assert_eq!(PersonalData::with_host("localhost").find("localhost"), None);
    assert_eq!(PersonalData::with_host(" ").find("a b"), None);
}

#[test]
fn email_addresses_have_a_domain_with_a_top_level_label() {
    for text in ["alice@example.org", "a.b+c@mail.example.co"] {
        assert_eq!(find(text), Some(PersonalKind::EmailAddress), "{text}");
    }
    for text in ["@example.org", "alice@localhost", "alice@example.1", "a@b."] {
        assert_eq!(find(text), None, "{text}");
    }
}

#[test]
fn credentials_in_urls_are_found() {
    for text in [
        "https://user:token@github.com/o/r.git",
        "ssh://git@example.org/r.git",
        "http://example.org/r?a=1&Token=x",
        "https://example.org/r?access_token=x#f",
        "https://example.org/r?private_token=x",
        "https://example.org/r?password=x",
        "https://example.org/r?key=x",
        "https://example.org/r?secret=x",
        "https://example.org/r?sig=x",
    ] {
        assert_eq!(find(text), Some(PersonalKind::UrlCredential), "{text}");
    }
    for text in [
        "https://github.com/o/r.git",
        "https://example.org/r?keys=x",
        "https://example.org/a@b",
        "github.com:o/r.git",
    ] {
        assert_eq!(find(text), None, "{text}");
    }
}
