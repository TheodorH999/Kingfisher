//! A pass over many items on several threads, the results in the order of the items.
use std::ops::Range;

/// The results of `f` over `0..n`, cut into one range for each thread and put together in order. Small jobs run on the
/// calling thread.
pub(crate) fn ranges<T: Send>(n: usize, f: impl Fn(Range<usize>) -> Vec<T> + Sync) -> Vec<T> {
    let threads = std::thread::available_parallelism().map_or(1, |t| t.get()).clamp(1, 32);
    if n < 8192 || threads == 1 {
        return f(0..n);
    }
    let chunk = n.div_ceil(threads);
    let f = &f;
    std::thread::scope(|scope| {
        let parts: Vec<_> = (0..n).step_by(chunk).map(|from| scope.spawn(move || f(from..(from + chunk).min(n)))).collect();
        let mut out = Vec::with_capacity(n);
        for part in parts {
            out.extend(part.join().expect("a worker thread"));
        }
        out
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_results_come_in_the_order_of_the_items_for_any_size() {
        for n in [0, 1, 100, 8191, 8192, 100_003] {
            let out = ranges(n, |r| r.map(|i| i * 2).collect());
            assert_eq!(out, (0..n).map(|i| i * 2).collect::<Vec<_>>(), "{n}");
        }
        // A worker may give more or fewer results than items.
        let out = ranges(50_000, |r| r.filter(|i| i % 3 == 0).collect());
        assert_eq!(out.len(), 16_667);
        assert!(out.windows(2).all(|w| w[0] < w[1]));
    }
}
