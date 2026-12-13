//! The WPT `url/` suite, from the case data copied into `tests/url`.
//!
//! The case files are upstream data, copied unchanged from the pinned WPT
//! revision in `tests/url/WPT-REVISION`. Never edit one.
//!
//! `known-failures.txt` lists the zero-based index of every constructor case
//! that is known to fail. The test fails on a new failure, and it also fails
//! when a listed case starts to pass, so the record stays true.

mod support;

use std::collections::BTreeSet;
use support::json::{Json, parse};
use whatwg_url_parser::Url;

/// The constructor cases, copied from WPT.
const URL_TEST_DATA: &str = include_str!("url/urltestdata.json");
/// The setters cases, which are not run yet.
const SETTERS_DATA: &str = include_str!("url/setters_tests.json");
/// The domain to ASCII cases.
const TOASCII_DATA: &str = include_str!("url/toascii.json");
/// The percent-encoding cases, which are not run yet.
const PERCENT_DATA: &str = include_str!("url/percent-encoding.json");
/// The recorded failing case indices.
const KNOWN_FAILURES: &str = include_str!("url/known-failures.txt");
/// The recorded failing domain to ASCII case indices.
const KNOWN_TOASCII_FAILURES: &str = include_str!("url/known-failures-toascii.txt");
/// The recorded failing setter case indices.
const KNOWN_SETTER_FAILURES: &str = include_str!("url/known-failures-setters.txt");
/// The upstream commit the copied data comes from.
const WPT_REVISION: &str = include_str!("url/WPT-REVISION");

const CASES: usize = 987;
const SETTERS_CASES: usize = 284;
const TOASCII_CASES: usize = 87;
const PERCENT_CASES: usize = 8;

#[test]
fn the_copied_data_pins_the_wpt_revision() {
    let revision = WPT_REVISION.trim();
    assert_eq!(revision.len(), 40, "the pin is a forty character hash");
    assert!(
        revision
            .bytes()
            .all(|byte| matches!(byte, b'0'..=b'9' | b'a'..=b'f')),
        "the pin is a lowercase hex hash: {revision}"
    );
}

#[test]
fn constructor_cases_match_the_recorded_failures() {
    let json = parse(URL_TEST_DATA).expect("the copied urltestdata.json is valid JSON");
    let entries = json.as_array();
    let expected = known_failures();
    let mut cases = 0;
    let mut failures = Vec::new();
    for (index, entry) in entries.iter().enumerate() {
        if !matches!(entry, Json::Object(_)) {
            continue;
        }
        cases += 1;
        if let Some(detail) = check_case(entry) {
            failures.push((index, detail));
        }
    }
    let actual: BTreeSet<usize> = failures.iter().map(|(index, _)| *index).collect();
    let new: Vec<&usize> = actual.difference(&expected).collect();
    let passes: Vec<&usize> = expected.difference(&actual).collect();

    let mut message = String::new();
    for index in new {
        if let Some((_, detail)) = failures.iter().find(|(position, _)| position == index) {
            message.push_str(&format!("\nnew failure, case {index}: {detail}"));
        }
    }
    for index in passes {
        message.push_str(&format!(
            "\nunexpected pass, case {index}: remove it from known-failures.txt"
        ));
    }
    assert!(message.is_empty(), "{message}");
    assert_eq!(cases, CASES, "the copied data has a new case count");
    assert_eq!(
        actual.len(),
        KNOWN_FAILURES
            .lines()
            .filter(|line| !line.trim().is_empty())
            .count()
    );
}

#[test]
fn setter_cases_match_the_recorded_failures() {
    let json = parse(SETTERS_DATA).expect("the copied setters_tests.json is valid JSON");
    let Json::Object(groups) = &json else {
        panic!("setters_tests.json is an object");
    };
    let expected = known_indices(KNOWN_SETTER_FAILURES);
    let mut cases = 0;
    let mut failing = Vec::new();
    for (setter, group) in groups {
        if setter == "comment" {
            continue;
        }
        for entry in group.as_array() {
            let Json::Object(_) = entry else {
                continue;
            };
            if let Some(detail) = check_setter_case(setter, entry) {
                failing.push((cases, detail));
            }
            cases += 1;
        }
    }
    let actual: BTreeSet<usize> = failing.iter().map(|(index, _)| *index).collect();
    let mut message = String::new();
    for index in actual.difference(&expected) {
        if let Some((_, detail)) = failing.iter().find(|(position, _)| position == index) {
            message.push_str(&format!("\nnew failure, case {index}: {detail}"));
        }
    }
    for index in expected.difference(&actual) {
        message.push_str(&format!(
            "\nunexpected pass, case {index}: remove it from known-failures-setters.txt"
        ));
    }
    assert!(message.is_empty(), "{message}");
    assert_eq!(cases, SETTERS_CASES, "the copied data has a new case count");
    assert_eq!(
        actual.len(),
        KNOWN_SETTER_FAILURES
            .lines()
            .filter(|line| {
                let line = line.trim();
                !line.is_empty() && !line.starts_with('#')
            })
            .count()
    );
}

/// Applies one setter and returns the first difference of its case.
fn check_setter_case(setter: &str, entry: &Json) -> Option<String> {
    let href = entry.get("href").and_then(Json::as_str)?;
    let new_value = entry.get("new_value").and_then(Json::as_str)?;
    let expected = entry.get("expected")?;
    let mut url = match Url::parse(href) {
        Ok(url) => url,
        Err(error) => return Some(format!("base `{href}` does not parse: {error}")),
    };
    match setter {
        "protocol" => url.set_protocol(new_value),
        "username" => url.set_username(new_value),
        "password" => url.set_password(new_value),
        "host" => url.set_host(new_value),
        "hostname" => url.set_hostname(new_value),
        "port" => url.set_port(new_value),
        "pathname" => url.set_pathname(new_value),
        "search" => url.set_search(new_value),
        "hash" => url.set_hash(new_value),
        "href" => url.set_href(new_value),
        other => return Some(format!("unknown setter `{other}`")),
    }
    let actual = [
        ("href", url.as_str().to_owned()),
        ("protocol", format!("{}:", url.scheme())),
        ("username", url.username().unwrap_or_default().to_owned()),
        ("password", url.password().unwrap_or_default().to_owned()),
        ("host", host(&url)),
        ("hostname", url.host().unwrap_or_default().to_owned()),
        (
            "port",
            url.port().map(|port| port.to_string()).unwrap_or_default(),
        ),
        ("pathname", url.path().to_owned()),
        (
            "search",
            match url.query() {
                Some(query) if !query.is_empty() => format!("?{query}"),
                _ => String::new(),
            },
        ),
        (
            "hash",
            match url.fragment() {
                Some(fragment) if !fragment.is_empty() => format!("#{fragment}"),
                _ => String::new(),
            },
        ),
    ];
    for (field, value) in actual {
        if let Some(want) = expected.get(field).and_then(Json::as_str) {
            if want != value {
                return Some(format!(
                    "{setter} `{new_value}` on `{href}`: {field}: expected `{want}` got `{value}`"
                ));
            }
        }
    }
    None
}

#[test]
fn toascii_cases_match_the_recorded_failures() {
    let json = parse(TOASCII_DATA).expect("the copied toascii.json is valid JSON");
    let expected = known_indices(KNOWN_TOASCII_FAILURES);
    let mut cases = 0;
    let mut failing = Vec::new();
    for (index, entry) in json.as_array().iter().enumerate() {
        let Json::Object(_) = entry else {
            continue;
        };
        cases += 1;
        if let Some(detail) = check_toascii_case(entry) {
            failing.push((index, detail));
        }
    }
    let actual: BTreeSet<usize> = failing.iter().map(|(index, _)| *index).collect();
    let mut message = String::new();
    for index in actual.difference(&expected) {
        if let Some((_, detail)) = failing.iter().find(|(position, _)| position == index) {
            message.push_str(&format!("\nnew failure, case {index}: {detail}"));
        }
    }
    for index in expected.difference(&actual) {
        message.push_str(&format!(
            "\nunexpected pass, case {index}: remove it from known-failures-toascii.txt"
        ));
    }
    assert!(message.is_empty(), "{message}");
    assert_eq!(cases, TOASCII_CASES, "the copied data has a new case count");
    assert_eq!(
        actual.len(),
        KNOWN_TOASCII_FAILURES
            .lines()
            .filter(|line| {
                let line = line.trim();
                !line.is_empty() && !line.starts_with('#')
            })
            .count()
    );
}

/// Returns the first difference of one domain to ASCII case.
fn check_toascii_case(entry: &Json) -> Option<String> {
    let input = entry.get("input").and_then(Json::as_str)?;
    let expected = entry.get("output")?;
    match (whatwg_url_parser::domain_to_ascii(input), expected) {
        (Ok(value), Json::String(text)) if value == *text => None,
        (Err(_), Json::Null) => None,
        (Ok(value), Json::String(text)) => {
            Some(format!("input `{input}`: expected `{text}` got `{value}`"))
        }
        (Ok(value), _) => Some(format!("input `{input}`: expected failure, got `{value}`")),
        (Err(error), _) => Some(format!("input `{input}`: unexpected error: {error}")),
    }
}

#[test]
fn the_skipped_file_keeps_its_case_count() {
    let json = parse(PERCENT_DATA).unwrap_or_else(|error| panic!("percent-encoding.json: {error}"));
    assert_eq!(
        count_cases(&json),
        PERCENT_CASES,
        "percent-encoding.json case count"
    );
}

/// Reads the recorded failing case indices.
fn known_failures() -> BTreeSet<usize> {
    known_indices(KNOWN_FAILURES)
}

/// Reads the indices of a known-failure file.
fn known_indices(text: &str) -> BTreeSet<usize> {
    let mut indices = BTreeSet::new();
    for line in text.lines() {
        let line = line.trim();
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        let index = line
            .parse()
            .unwrap_or_else(|_| panic!("invalid known failure: {line}"));
        indices.insert(index);
    }
    indices
}

/// Returns the first difference of one case, or `None` when it passes.
fn check_case(entry: &Json) -> Option<String> {
    let Some(input) = entry.get("input").and_then(Json::as_str) else {
        return Some("malformed case: missing input".to_owned());
    };
    let base = entry.get("base").and_then(Json::as_str);
    if entry.get("failure").and_then(Json::as_bool) == Some(true) {
        return match Url::parse_with_base(base, input) {
            Ok(url) => Some(format!("expected failure, parsed as `{url}`")),
            Err(_) => None,
        };
    }
    let url = match Url::parse_with_base(base, input) {
        Ok(url) => url,
        Err(error) => return Some(format!("unexpected error: {error}")),
    };
    let actual = [
        ("href", url.as_str().to_owned()),
        ("origin", origin(&url)),
        ("protocol", format!("{}:", url.scheme())),
        ("username", url.username().unwrap_or_default().to_owned()),
        ("password", url.password().unwrap_or_default().to_owned()),
        ("host", host(&url)),
        ("hostname", url.host().unwrap_or_default().to_owned()),
        (
            "port",
            url.port().map(|port| port.to_string()).unwrap_or_default(),
        ),
        ("pathname", url.path().to_owned()),
        (
            "search",
            match url.query() {
                Some(query) if !query.is_empty() => format!("?{query}"),
                _ => String::new(),
            },
        ),
        (
            "hash",
            match url.fragment() {
                Some(fragment) if !fragment.is_empty() => format!("#{fragment}"),
                _ => String::new(),
            },
        ),
    ];
    for (field, value) in actual {
        if let Some(expected) = entry.get(field).and_then(Json::as_str) {
            if expected != value {
                return Some(format!(
                    "input `{input}` base `{}`: {field}: expected `{expected}` got `{value}`",
                    base.unwrap_or("<none>")
                ));
            }
        }
    }
    None
}

/// The host and the port, as the `host` member reports them.
fn host(url: &Url) -> String {
    let mut host = url.host().unwrap_or_default().to_owned();
    if let Some(port) = url.port() {
        host.push(':');
        host.push_str(&port.to_string());
    }
    host
}

/// The origin, as the `origin` member reports it.
fn origin(url: &Url) -> String {
    match url.scheme() {
        "http" | "https" | "ws" | "wss" | "ftp" => {
            let mut origin = format!("{}://", url.scheme());
            origin.push_str(url.host().unwrap_or_default());
            if let Some(port) = url.port() {
                origin.push(':');
                origin.push_str(&port.to_string());
            }
            origin
        }
        _ => "null".to_owned(),
    }
}

/// Counts the cases of a data file.
fn count_cases(json: &Json) -> usize {
    match json {
        Json::Array(items) => items
            .iter()
            .filter(|item| matches!(item, Json::Object(_)))
            .count(),
        Json::Object(entries) => entries
            .iter()
            .filter(|(key, _)| key != "comment")
            .map(|(_, value)| value.as_array().len())
            .sum(),
        _ => 0,
    }
}
