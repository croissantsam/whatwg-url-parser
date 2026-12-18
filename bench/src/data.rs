//! Constructor cases and workloads of the benchmark.

use super::{Case, Workload};

/// Reads the constructor cases from the copied WPT data of the brick.
pub(super) fn cases( -> Vec<Case> {
    let path =
        std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../tests/url/urltestdata.json");
    let text = std::fs::read_to_string(&path)
        .unwrap_or_else(|error| panic!("cannot read {}: {error}", path.display()));
    let json = json::parse(&text).unwrap_or_else(|error| panic!("{}: {error}", path.display()));
    let mut cases = Vec::new();
    for entry in json.as_array() {
        if matches!(entry, json::Json::Object(_)) {
            let Some(input) = entry.get("input").and_then(json::Json::as_str) else {
                continue;
            };
            let base = entry
                .get("base")
                .and_then(json::Json::as_str)
                .map(str::to_owned);
            cases.push(Case {
                input: input.to_owned(),
                base,
            });
        }
    }
    cases
}

/// Builds the workloads: the suite, its two halves and three shapes.
pub(super) fn workloads(cases: Vec<Case>) -> Vec<Workload> {
    let absolute: Vec<Case> = cases
        .iter()
        .filter(|case| case.base.is_none())
        .cloned()
        .collect();
    let relative: Vec<Case> = cases
        .iter()
        .filter(|case| case.base.is_some())
        .cloned()
        .collect();
    let long_path = format!("https://example.test/{}", "segment/".repeat(100));
    let query = format!("https://example.test/search?{}", "q=term&".repeat(50));
    let escaped = format!("https://example.test/{}", "%E2%80%A0/".repeat(50));
    vec![
        Workload {
            name: "WPT url constructor cases".to_owned(),
            cases,
        },
        Workload {
            name: "absolute URLs".to_owned(),
            cases: absolute,
        },
        Workload {
            name: "relative references".to_owned(),
            cases: relative,
        },
        Workload {
            name: "long path".to_owned(),
            cases: vec![Case {
                input: long_path,
                base: None,
            }],
        },
        Workload {
            name: "many query parameters".to_owned(),
            cases: vec![Case {
                input: query,
                base: None,
            }],
        },
        Workload {
            name: "percent escapes".to_owned(),
            cases: vec![Case {
                input: escaped,
                base: None,
            }],
        },
    ]
}

fn main() {
    let workloads = workloads(cases());
    println!("# URL parser benchmark");
    println!();
    println!(
        "One thread, release build, {RUN_SECONDS} second per parser and workload, \
         best pass on a quiet machine."
    );
    println!("Failures count as work: both parsers run every case.");
    println!("Both parsers convert a non-ASCII host with IDNA.");

    let mode = std::env::args().nth(1);
    let start = Instant::now();
    match mode.as_deref() {
        Some("mem") => report_memory(&workloads),
        Some("parts") => report_operations(&workloads[0]),
        Some("allocs") => report_allocations(&workloads),
        _ => report_speed(&workloads),
    }
    let total: Duration = start.elapsed();
    println!("\nTotal run: {:.1} s", total.as_secs_f64());
}
