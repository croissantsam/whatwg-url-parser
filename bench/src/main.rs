//! Benchmark of `whatwg-url-parser` against the servo `url` crate.
//!
//! Every parser does the same work: parse the base URL, then resolve the
//! input. The report has four modes, the same as the HTML parser brick:
//!
//! - the default mode reports throughput per workload,
//! - `mem` reports the bytes kept and the peak, for one input and the suite,
//! - `parts` reports the nanoseconds of each operation on a parsed URL,
//! - `allocs` reports the allocator calls per case.
//!
//! Run it from this directory:
//!
//! ```sh
//! cargo run --release
//! cargo run --release mem
//! cargo run --release parts
//! cargo run --release allocs
//! ```

#[allow(dead_code)]
#[path = "../../tests/support/json.rs"]
mod json;

use std::hint::black_box;
use std::time::{Duration, Instant};

mod alloc;
mod data;
mod report;

/// How long one parser runs on one workload, in seconds.
const RUN_SECONDS: f64 = 1.0;

/// One constructor case: the input and its optional base URL.
#[derive(Clone)]
struct Case {
    input: String,
    base: Option<String>,
}

/// One input set of the benchmark.
struct Workload {
    name: String,
    cases: Vec<Case>,
}

impl Workload {
    fn bytes(&self) -> usize {
        self.cases
            .iter()
            .map(|case| case.input.len() + case.base.as_ref().map_or(0, String::len))
            .sum()
    }
}

/// The speed of one parser on one workload.
struct Speed {
    nanoseconds_per_case: f64,
    cases_per_second: f64,
}

/// Runs `parse` over every case and returns the best pass of the run.
fn measure_speed<F: FnMut(&Case)>(workload: &Workload, mut parse: F) -> Speed {
    if workload.cases.is_empty() {
        return Speed {
            nanoseconds_per_case: 0.0,
            cases_per_second: 0.0,
        };
    }
    let start = Instant::now();
    for case in &workload.cases {
        parse(case);
    }
    let first = start.elapsed().as_secs_f64().max(1e-6);
    let iterations = (RUN_SECONDS / first).ceil().max(1.0) as usize;

    // The machine changes its clock speed while a run goes on, so the fastest
    // pass is the one least disturbed: report it, like the HTML brick does.
    let mut seconds = f64::MAX;
    for _ in 0..iterations {
        let start = Instant::now();
        for case in &workload.cases {
            parse(case);
        }
        seconds = seconds.min(start.elapsed().as_secs_f64());
    }
    let cases = workload.cases.len() as f64;
    Speed {
        nanoseconds_per_case: seconds / cases * 1e9,
        cases_per_second: cases / seconds,
    }
}

/// Parses one case with this crate.
fn ours(case: &Case) -> Option<whatwg_url_parser::Url> {
    whatwg_url_parser::Url::parse_with_base(case.base.as_deref(), &case.input).ok()
}

/// Parses one case with the servo crate.
fn servo(case: &Case) -> Option<url::Url> {
    match &case.base {
        Some(base) => url::Url::parse(base)
            .ok()
            .and_then(|base| base.join(&case.input).ok()),
        None => url::Url::parse(&case.input).ok(),
    }
}

fn main() {
    let workloads = data::workloads(data::cases());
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
        Some("mem") => report::report_memory(&workloads),
        Some("parts") => report::report_operations(&workloads[0]),
        Some("allocs") => report::report_allocations(&workloads),
        _ => report::report_speed(&workloads),
    }
    let total: Duration = start.elapsed();
    println!("\nTotal run: {:.1} s", total.as_secs_f64());
}
