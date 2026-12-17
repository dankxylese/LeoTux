#[cfg(test)]
mod tests {
    use super::{Drain, Work, opted_value, push, wait_all};
    use std::sync::{Arc, Mutex};

    #[test]
    fn opt_in_parsing_accepts_expected_values() {
        assert!(opted_value("1"));
        assert!(opted_value(" 1 "));
        assert!(opted_value("on"));
        assert!(opted_value("ON"));
        assert!(opted_value("true"));
        assert!(!opted_value("0"));
        assert!(!opted_value("off"));
        assert!(!opted_value("false"));
        assert!(!opted_value(""));
        assert!(!opted_value("2"));
    }

    /// Calls run in strict FIFO order even past a full line, and `wait_all` waits for completion.
    #[test]
    fn calls_run_in_order_and_a_drain_waits_for_them() {
        let seen = Arc::new(Mutex::new(Vec::new()));
        for i in 0..200u32 {
            let seen = Arc::clone(&seen);
            push(Work::Call(Box::new(move || {
                if i % 50 == 0 {
                    std::thread::sleep(std::time::Duration::from_millis(2));
                }
                seen.lock().unwrap().push(i);
            })));
        }
        wait_all(Drain::Other);
        assert_eq!(*seen.lock().unwrap(), (0..200).collect::<Vec<_>>());
    }

    /// A drain does not return while a call enqueued before it still runs.
    #[test]
    fn a_drain_waits_for_a_slow_call_enqueued_before_it() {
        let done = Arc::new(Mutex::new(false));
        let inner = Arc::clone(&done);
        push(Work::Call(Box::new(move || {
            std::thread::sleep(std::time::Duration::from_millis(40));
            *inner.lock().unwrap() = true;
        })));
        let began = std::time::Instant::now();
        wait_all(Drain::Present);
        assert!(
            began.elapsed() >= std::time::Duration::from_millis(20),
            "the drain returned after {:?} while the call slept 40 ms",
            began.elapsed()
        );
        assert!(*done.lock().unwrap());
    }
}
