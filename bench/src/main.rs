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

use std::alloc::{GlobalAlloc, Layout, System};
use std::hint::black_box;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::{Duration, Instant};

/// How long one parser runs on one workload, in seconds.
const RUN_SECONDS: f64 = 1.0;

/// Counts the bytes that are allocated, so the benchmark can report the memory
/// of a parse and the allocator calls.
struct CountingAllocator;

static CURRENT: AtomicUsize = AtomicUsize::new(0);
static PEAK: AtomicUsize = AtomicUsize::new(0);
static ALLOCATIONS: AtomicUsize = AtomicUsize::new(0);

// SAFETY: every method delegates to the system allocator with the same layout,
// and updates the atomic counters. The counters stay correct on any thread.
unsafe impl GlobalAlloc for CountingAllocator {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        // SAFETY: the caller gives a valid layout, and the system allocator
        // owns the memory this returns.
        let pointer = unsafe { System.alloc(layout) };
        if !pointer.is_null() {
            ALLOCATIONS.fetch_add(1, Ordering::Relaxed);
            let current = CURRENT.fetch_add(layout.size(), Ordering::Relaxed) + layout.size();
            PEAK.fetch_max(current, Ordering::Relaxed);
        }
        pointer
    }

    unsafe fn dealloc(&self, pointer: *mut u8, layout: Layout) {
        CURRENT.fetch_sub(layout.size(), Ordering::Relaxed);
        // SAFETY: the pointer and layout come from a previous allocation of
        // this allocator.
        unsafe { System.dealloc(pointer, layout) }
    }

    unsafe fn realloc(&self, pointer: *mut u8, layout: Layout, new_size: usize) -> *mut u8 {
        // SAFETY: the caller gives a valid pointer and layout, and `new_size`
        // is the new size of the block.
        let new_pointer = unsafe { System.realloc(pointer, layout, new_size) };
        if !new_pointer.is_null() {
            ALLOCATIONS.fetch_add(1, Ordering::Relaxed);
            if new_size >= layout.size() {
                let grown = new_size - layout.size();
                let current = CURRENT.fetch_add(grown, Ordering::Relaxed) + grown;
                PEAK.fetch_max(current, Ordering::Relaxed);
            } else {
                CURRENT.fetch_sub(layout.size() - new_size, Ordering::Relaxed);
            }
        }
        new_pointer
    }
}

#[global_allocator]
static ALLOCATOR: CountingAllocator = CountingAllocator;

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

/// Reports the throughput of both parsers on every workload.
fn report_speed(workloads: &[Workload]) {
    for workload in workloads {
        let ours_speed = measure_speed(workload, |case| {
            let parsed = ours(case);
            let _ = black_box(parsed);
        });
        let servo_speed = measure_speed(workload, |case| {
            let parsed = servo(case);
            let _ = black_box(parsed);
        });
        println!("\n## {}", workload.name);
        println!(
            "{} cases, {:.1} KiB",
            workload.cases.len(),
            workload.bytes() as f64 / 1024.0
        );
        println!();
        println!("| Parser | ns/case | cases/s | vs whatwg-url-parser |");
        println!("|---|---:|---:|---:|");
        let ratio = servo_speed.cases_per_second / ours_speed.cases_per_second;
        println!(
            "| whatwg-url-parser | {:.1} | {:.0} | 1.00x |",
            ours_speed.nanoseconds_per_case, ours_speed.cases_per_second
        );
        println!(
            "| url (servo) | {:.1} | {:.0} | {ratio:.2}x |",
            servo_speed.nanoseconds_per_case, servo_speed.cases_per_second
        );
    }
}

/// Parses every case and keeps the results alive, which is the memory that a
/// suite of cases costs.
fn memory_of_suite<T>(cases: &[Case], mut parse: impl FnMut(&Case) -> Option<T>) -> (usize, usize) {
    let before = CURRENT.load(Ordering::Relaxed);
    PEAK.store(before, Ordering::Relaxed);
    let results: Vec<T> = cases.iter().filter_map(&mut parse).collect();
    let peak = PEAK.load(Ordering::Relaxed).saturating_sub(before);
    let kept = CURRENT.load(Ordering::Relaxed).saturating_sub(before);
    black_box(&results);
    drop(results);
    (kept, peak)
}

/// Reports the memory that each parser keeps for a workload.
fn report_memory(workloads: &[Workload]) {
    println!("## Memory");
    println!();
    println!("| Workload | Parser | kept | peak | kept per case |");
    println!("|---|---|---:|---:|---:|");
    for workload in workloads {
        let cases = workload.cases.len();
        if cases == 0 {
            continue;
        }
        let (ours_kept, ours_peak) = memory_of_suite(&workload.cases, ours);
        let (servo_kept, servo_peak) = memory_of_suite(&workload.cases, servo);
        println!(
            "| {} | whatwg-url-parser | {:.1} KiB | {:.1} KiB | {:.0} B |",
            workload.name,
            ours_kept as f64 / 1024.0,
            ours_peak as f64 / 1024.0,
            ours_kept as f64 / cases as f64
        );
        println!(
            "| {} | url (servo) | {:.1} KiB | {:.1} KiB | {:.0} B |",
            workload.name,
            servo_kept as f64 / 1024.0,
            servo_peak as f64 / 1024.0,
            servo_kept as f64 / cases as f64
        );
    }
}

/// Runs one operation over a list of parsed URLs and returns its nanoseconds
/// per URL, from the fastest pass.
fn measure_operation<F: FnMut(usize) -> u64>(count: usize, mut operation: F) -> f64 {
    if count == 0 {
        return 0.0;
    }
    for index in 0..count {
        let _ = black_box(operation(index));
    }
    let start = Instant::now();
    for index in 0..count {
        let _ = black_box(operation(index));
    }
    let first = start.elapsed().as_secs_f64().max(1e-9);
    let iterations = (RUN_SECONDS / first).ceil().max(1.0) as usize;
    let mut seconds = f64::MAX;
    for _ in 0..iterations {
        let start = Instant::now();
        for index in 0..count {
            let _ = black_box(operation(index));
        }
        seconds = seconds.min(start.elapsed().as_secs_f64());
    }
    seconds / count as f64 * 1e9
}

/// One operation on a URL of this crate, in nanoseconds per URL.
type OursOperation = fn(&whatwg_url_parser::Url, usize) -> u64;

/// One operation on a servo URL, in nanoseconds per URL.
type ServoOperation = fn(&url::Url) -> u64;

/// Reports the cost of each operation on a parsed URL, like the tree cost of
/// the HTML brick.
fn report_operations(workload: &Workload) {
    let ours_urls: Vec<whatwg_url_parser::Url> = workload.cases.iter().filter_map(ours).collect();
    let servo_urls: Vec<url::Url> = workload.cases.iter().filter_map(servo).collect();
    if ours_urls.is_empty() || servo_urls.is_empty() {
        return;
    }
    println!("\n## {} parts ({} URLs)", workload.name, ours_urls.len());
    println!();
    println!("| Operation | whatwg-url-parser ns | url (servo) ns | ours / servo |");
    println!("|---|---:|---:|---:|");
    let operations: [(&str, OursOperation, ServoOperation); 6] = [
        (
            "scheme",
            |url, _| url.scheme().len() as u64,
            |url| url.scheme().len() as u64,
        ),
        (
            "host",
            |url, _| url.host().map_or(0, str::len) as u64,
            |url| url.host_str().map_or(0, str::len) as u64,
        ),
        (
            "path",
            |url, _| url.path().len() as u64,
            |url| url.path().len() as u64,
        ),
        (
            "query",
            |url, _| url.query().map_or(0, str::len) as u64,
            |url| url.query().map_or(0, str::len) as u64,
        ),
        (
            "href",
            |url, _| url.as_str().len() as u64,
            |url| url.as_str().len() as u64,
        ),
        (
            "join",
            |url, _| url.join("../next").is_ok() as u64,
            |url| url.join("../next").is_ok() as u64,
        ),
    ];
    for (name, ours_op, servo_op) in operations {
        let ours_ns = measure_operation(ours_urls.len(), |index| ours_op(&ours_urls[index], index));
        let servo_ns = measure_operation(servo_urls.len(), |index| servo_op(&servo_urls[index]));
        println!(
            "| {name} | {ours_ns:.1} | {servo_ns:.1} | {:.2} |",
            ours_ns / servo_ns
        );
    }
}

/// Reports how many allocator calls one parse of each case makes.
fn report_allocations(workloads: &[Workload]) {
    println!("## Allocations per case");
    println!();
    println!("| Workload | whatwg-url-parser | url (servo) |");
    println!("|---|---:|---:|");
    for workload in workloads {
        let ours_calls = allocations_per_case(workload, |case| {
            let parsed = ours(case);
            let _ = black_box(parsed);
        });
        let servo_calls = allocations_per_case(workload, |case| {
            let parsed = servo(case);
            let _ = black_box(parsed);
        });
        println!("| {} | {ours_calls:.2} | {servo_calls:.2} |", workload.name);
    }
}

/// Returns the mean allocator calls one `parse` makes over the cases of
/// `workload`, measured on the second pass so the first one warms the caches.
fn allocations_per_case<F: FnMut(&Case)>(workload: &Workload, mut parse: F) -> f64 {
    if workload.cases.is_empty() {
        return 0.0;
    }
    for case in &workload.cases {
        parse(case);
    }
    let before = ALLOCATIONS.load(Ordering::Relaxed);
    for case in &workload.cases {
        parse(case);
    }
    let after = ALLOCATIONS.load(Ordering::Relaxed);
    (after - before) as f64 / workload.cases.len() as f64
}

/// Reads the constructor cases from the copied WPT data of the brick.
fn cases() -> Vec<Case> {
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
fn workloads(cases: Vec<Case>) -> Vec<Workload> {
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
    println!("The servo parser does IDNA work that this crate does not do yet.");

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
