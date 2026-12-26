use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::mpsc::channel;

use crate::ctx::CANCELLED;

/// Run `work` over `items` on up to `workers` threads. Results keep the input
/// order and the first error stops new work. `on_done` runs on the calling
/// thread with the number of finished items, so it may use a `Ctx`.
pub fn parallel<T: Sync, R: Send>(
    items: &[T],
    workers: usize,
    cancel: &AtomicBool,
    work: impl Fn(usize, &T) -> Result<R, String> + Sync,
    mut on_done: impl FnMut(usize),
) -> Result<Vec<R>, String> {
    let next = AtomicUsize::new(0);
    let stop = AtomicBool::new(false);
    let (sender, receiver) = channel();
    let mut results: Vec<Option<R>> = items.iter().map(|_| None).collect();
    let mut failure = None;

    std::thread::scope(|scope| {
        for _ in 0..workers.clamp(1, items.len().max(1)) {
            let sender = sender.clone();
            let (next, stop, work) = (&next, &stop, &work);
            scope.spawn(move || {
                while !stop.load(Ordering::Relaxed) && !cancel.load(Ordering::Relaxed) {
                    let index = next.fetch_add(1, Ordering::Relaxed);
                    let Some(item) = items.get(index) else { break };
                    let result = work(index, item);
                    if result.is_err() {
                        stop.store(true, Ordering::Relaxed);
                    }
                    let _ = sender.send((index, result));
                }
            });
        }
        drop(sender);

        let mut finished = 0;
        for (index, result) in receiver {
            match result {
                Ok(value) => {
                    results[index] = Some(value);
                    finished += 1;
                    on_done(finished);
                }
                Err(error) => {
                    failure.get_or_insert(error);
                }
            }
        }
    });

    match failure {
        Some(error) => Err(error),
        None => results
            .into_iter()
            .collect::<Option<Vec<_>>>()
            .ok_or_else(|| CANCELLED.to_owned()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Duration;

    #[test]
    fn keeps_input_order() {
        let items: Vec<u64> = (0..16).collect();
        let cancel = AtomicBool::new(false);
        let mut seen = 0;
        let results = parallel(
            &items,
            4,
            &cancel,
            |_, &item| {
                std::thread::sleep(Duration::from_millis((16 - item) % 5));
                Ok(item * 2)
            },
            |done| seen = done,
        );
        assert_eq!(results.unwrap(), (0..32).step_by(2).collect::<Vec<_>>());
        assert_eq!(seen, 16);
    }

    #[test]
    fn stops_on_cancel() {
        let items = vec![(); 100];
        let cancel = AtomicBool::new(false);
        let started = AtomicUsize::new(0);
        let results = parallel(
            &items,
            2,
            &cancel,
            |_, _| {
                started.fetch_add(1, Ordering::Relaxed);
                cancel.store(true, Ordering::Relaxed);
                Ok(())
            },
            |_| {},
        );
        assert_eq!(results.unwrap_err(), CANCELLED);
        assert!(started.load(Ordering::Relaxed) <= 2);
    }
}
