//! Reports of throughput, memory, per-part cost and allocator calls.

use super::alloc::{ALLOCATIONS, CURRENT, PEAK};
use super::{Case, RUN_SECONDS, Speed, Workload, measure_speed, ours, servo};
use std::hint::black_box;
use std::sync::atomic::Ordering;
use std::time::Instant;

/// Reports the throughput of both parsers on every workload.
pub(super) fn report_speed(workloads: &[Workload]) {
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
pub(super) fn report_memory(workloads: &[Workload]) {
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
pub(super) fn report_operations(workload: &Workload) {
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
pub(super) fn report_allocations(workloads: &[Workload]) {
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
