use super::TransferQueue;
use std::sync::{Mutex, atomic::{AtomicBool, Ordering}};
use std::time::Duration;

#[test]
fn transfer_queue_serializes_in_fifo_order() {
    let q = TransferQueue::new();
    let cancel = AtomicBool::new(false);
    let events = Mutex::new(Vec::<&'static str>::new());
    let cancel_ref = &cancel;
    let events_ref = &events;

    std::thread::scope(|s| {
        let slot1 = q.reserve();
        assert!(slot1.wait_turn(cancel_ref, || panic!("first job must not wait")));
        events_ref.lock().unwrap().push("1-start");

        let slot2 = q.reserve();
        let h2 = s.spawn(move || {
            let mut waited = false;
            assert!(slot2.wait_turn(cancel_ref, || waited = true));
            assert!(waited, "second job must wait behind first");
            events_ref.lock().unwrap().push("2-start");
        });

        std::thread::sleep(Duration::from_millis(60));
        assert_eq!(*events_ref.lock().unwrap(), vec!["1-start"]);
        events_ref.lock().unwrap().push("1-end");
        drop(slot1);
        h2.join().unwrap();
    });
    assert_eq!(*events.lock().unwrap(), vec!["1-start", "1-end", "2-start"]);
}

#[test]
fn transfer_queue_cancel_unblocks_waiting_job() {
    let q = TransferQueue::new();
    let never = AtomicBool::new(false);
    let cancel2 = AtomicBool::new(false);
    let cancel2_ref = &cancel2;

    std::thread::scope(|s| {
        let slot1 = q.reserve();
        assert!(slot1.wait_turn(&never, || {}));

        let slot2 = q.reserve();
        let h2 = s.spawn(move || slot2.wait_turn(cancel2_ref, || {}));

        std::thread::sleep(Duration::from_millis(40));
        cancel2.store(true, Ordering::Relaxed);
        assert!(!h2.join().unwrap(), "cancelled waiter must return false");

        drop(slot1);
        let slot3 = q.reserve();
        assert!(slot3.wait_turn(&never, || panic!("subsequent job must proceed")));
    });
}

#[test]
fn queued_job_waits_for_already_running_unqueued_job() {
    let q = TransferQueue::new();
    let cancel = AtomicBool::new(false);
    let events = Mutex::new(Vec::<&'static str>::new());
    let cancel_ref = &cancel;
    let events_ref = &events;

    std::thread::scope(|s| {
        // Two unqueued transfers reserve slots but do not call wait_turn, so they run concurrently.
        let unqueued1 = q.reserve();
        let unqueued2 = q.reserve();
        events_ref.lock().unwrap().push("u1-start");
        events_ref.lock().unwrap().push("u2-start");

        // A third transfer started after toggling queue_one ON must wait for both running transfers.
        let queued = q.reserve();
        let h3 = s.spawn(move || {
            let mut waited = false;
            assert!(queued.wait_turn(cancel_ref, || waited = true));
            assert!(waited, "queued job must wait for running unqueued jobs");
            events_ref.lock().unwrap().push("q-start");
        });

        std::thread::sleep(Duration::from_millis(50));
        assert_eq!(*events_ref.lock().unwrap(), vec!["u1-start", "u2-start"]);
        events_ref.lock().unwrap().push("u1-end");
        drop(unqueued1);

        std::thread::sleep(Duration::from_millis(50));
        assert_eq!(*events_ref.lock().unwrap(), vec!["u1-start", "u2-start", "u1-end"]);
        events_ref.lock().unwrap().push("u2-end");
        drop(unqueued2);
        h3.join().unwrap();
    });
    assert_eq!(*events.lock().unwrap(), vec!["u1-start", "u2-start", "u1-end", "u2-end", "q-start"]);
}

#[test]
fn fifo_order_follows_reserve_order_not_thread_start_order() {
    let q = TransferQueue::new();
    let cancel = AtomicBool::new(false);
    let events = Mutex::new(Vec::<&'static str>::new());
    let cancel_ref = &cancel;
    let events_ref = &events;

    std::thread::scope(|s| {
        let slot1 = q.reserve();
        let slot2 = q.reserve();

        // Thread 2 reaches wait_turn before thread 1, but ticket 1 was reserved first.
        let h2 = s.spawn(move || {
            let mut waited = false;
            assert!(slot2.wait_turn(cancel_ref, || waited = true));
            assert!(waited, "ticket 2 must wait for ticket 1 even if thread 2 starts first");
            events_ref.lock().unwrap().push("2-start");
        });

        std::thread::sleep(Duration::from_millis(50));
        assert!(events_ref.lock().unwrap().is_empty());

        let h1 = s.spawn(move || {
            assert!(slot1.wait_turn(cancel_ref, || panic!("ticket 1 must not wait")));
            events_ref.lock().unwrap().push("1-start");
            std::thread::sleep(Duration::from_millis(30));
            events_ref.lock().unwrap().push("1-end");
            drop(slot1);
        });

        h1.join().unwrap();
        h2.join().unwrap();
    });
    assert_eq!(*events.lock().unwrap(), vec!["1-start", "1-end", "2-start"]);
}
