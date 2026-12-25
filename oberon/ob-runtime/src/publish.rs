//! Handing what the UI draws from the simulation thread to the UI thread (Blueprint §6.1).

use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};

/// Hands the latest snapshot from the simulation thread to any number of readers. Publishing swaps one
/// `Arc` under a short lock; readers clone the `Arc` and then work without any lock.
pub struct SnapshotPublisher<T> {
    slot: Mutex<Arc<T>>,
    version: AtomicU64,
}

impl<T> SnapshotPublisher<T> {
    pub fn new(initial: T) -> SnapshotPublisher<T> {
        SnapshotPublisher {
            slot: Mutex::new(Arc::new(initial)),
            version: AtomicU64::new(0),
        }
    }

    pub fn publish(&self, value: T) {
        *self.slot.lock().unwrap_or_else(|e| e.into_inner()) = Arc::new(value);
        self.version.fetch_add(1, Ordering::SeqCst);
    }

    pub fn latest(&self) -> Arc<T> {
        Arc::clone(&self.slot.lock().unwrap_or_else(|e| e.into_inner()))
    }

    /// Counts publishes; a reader can skip redrawing when it has not changed.
    pub fn version(&self) -> u64 {
        self.version.load(Ordering::SeqCst)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_publisher_hands_over_the_latest_value_to_other_threads() {
        let p = Arc::new(SnapshotPublisher::new(0u64));
        assert_eq!((*p.latest(), p.version()), (0, 0));
        let reader = {
            let p = Arc::clone(&p);
            std::thread::spawn(move || {
                // Spin until the writer's last value shows up; values never go backwards.
                let mut last = 0;
                while last < 1000 {
                    let v = *p.latest();
                    assert!(v >= last);
                    last = v;
                }
            })
        };
        for v in 1..=1000u64 {
            p.publish(v);
        }
        reader.join().unwrap();
        assert_eq!((*p.latest(), p.version()), (1000, 1000));
    }
}
