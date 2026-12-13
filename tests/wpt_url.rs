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
/// The domain to ASCII cases, which are not run yet.
const TOASCII_DATA: &str = include_str!("url/toascii.json");
/// The percent-encoding cases, which are not run yet.
const PERCENT_DATA: &str = include_str!("url/percent-encoding.json");
/// The recorded failing case indices.
const KNOWN_FAILURES: &str = include_str!("url/known-failures.txt");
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
fn the_skipped_files_keep_their_case_counts() {
    for (name, text, expected) in [
        ("setters_tests.json", SETTERS_DATA, SETTERS_CASES),
        ("toascii.json", TOASCII_DATA, TOASCII_CASES),
        ("percent-encoding.json", PERCENT_DATA, PERCENT_CASES),
    ] {
        let json = parse(text).unwrap_or_else(|error| panic!("{name}: {error}"));
        assert_eq!(count_cases(&json), expected, "{name} case count");
    }
}

/// Reads the recorded failing case indices.
fn known_failures() -> BTreeSet<usize> {
    let mut indices = BTreeSet::new();
    for line in KNOWN_FAILURES.lines() {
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
            url.query()
                .map(|query| format!("?{query}"))
                .unwrap_or_default(),
        ),
        (
            "hash",
            url.fragment()
                .map(|fragment| format!("#{fragment}"))
                .unwrap_or_default(),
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
