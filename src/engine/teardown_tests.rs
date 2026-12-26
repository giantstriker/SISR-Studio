use super::*;
use std::sync::mpsc;
use std::time::{Duration, Instant};

fn ready(task: &JoinHandle<i32>) {
    let start = Instant::now();
    while !task.is_finished() {
        assert!(start.elapsed() < Duration::from_secs(3));
        thread::yield_now();
    }
}

#[test]
fn closing_run_rejects_inflight_success_and_its_queued_successor() {
    let mut engine = Engine::default();
    engine.run = Some(thread::spawn(|| 1));
    engine.switch = Some((1, 4, thread::spawn(|| 1)));
    engine.queued_mode = Some((2, 5));
    ready(engine.run.as_ref().unwrap());
    ready(&engine.switch.as_ref().unwrap().2);
    let result = engine.take_switch(true);
    let failed = engine.failed_switch();
    let exit = engine.take_exit();
    assert_eq!(result, None);
    assert_eq!(exit, Some(1));
    assert!(
        !engine.changing(),
        "an abandoned queue blocks the mode timer forever"
    );
    assert!(
        failed,
        "an optimistic UI selection must not masquerade as a confirmed switch"
    );
}

#[test]
fn dropping_engine_drains_an_outstanding_switch_even_after_run_exits() {
    let mut engine = Engine::default();
    engine.run = Some(thread::spawn(|| 0));
    ready(engine.run.as_ref().unwrap());
    let (tx, rx) = mpsc::channel();
    engine.switch = Some((
        2,
        5,
        thread::spawn(move || {
            thread::sleep(Duration::from_millis(150));
            tx.send(()).ok();
            -4
        }),
    ));
    drop(engine);
    assert_eq!(rx.try_recv(), Ok(()), "old switch is still live after drop");
}

#[test]
fn a_paused_ui_cannot_commit_an_inflight_success_or_leave_its_queue_pending() {
    let (tx, rx) = mpsc::channel();
    let mut engine = Engine::default();
    engine.run = Some(thread::spawn(move || rx.recv().unwrap()));
    engine.switch = Some((1, 4, thread::spawn(|| 1)));
    engine.queued_mode = Some((2, 2));
    ready(&engine.switch.as_ref().unwrap().2);
    assert_eq!(engine.take_switch(false), None);
    assert!(engine.failed_switch());
    assert!(!engine.changing());
    tx.send(0).unwrap();
    ready(engine.run.as_ref().unwrap());
    assert_eq!(engine.take_exit(), Some(0));
}

#[test]
fn a_late_stop_cannot_release_the_lease_to_a_new_session() {
    let (tx, rx) = mpsc::channel();
    let mut engine = Engine::default();
    engine.run = Some(thread::spawn(|| 0));
    ready(engine.run.as_ref().unwrap());
    let token = Arc::new(Token::take().unwrap());
    engine.stop_task = Some(
        token
            .spawn("late-stop", move |lease| {
                rx.recv_timeout(Duration::from_secs(5)).unwrap();
                assert!(lease.cancelled.load(Ordering::Acquire));
            })
            .unwrap(),
    );
    engine.token = Some(token);

    let start = Instant::now();
    assert!(!engine.drain(Duration::from_millis(10)));
    assert!(start.elapsed() < Duration::from_secs(2));
    assert_eq!(engine.take_exit(), None);
    assert!(Token::take().is_err());

    // Once the outer shutdown deadline expires, Rust drops its handles. A
    // blocked worker must still own the named event, even after Engine is gone.
    let worker = engine.stop_task.take().unwrap();
    drop(engine);
    assert!(Token::take().is_err());
    tx.send(()).unwrap();
    worker.join().unwrap();
    assert!(Token::take().is_ok());
}

#[test]
fn cancellation_skips_the_pending_switch_before_an_ffi_call() {
    let (tx, rx) = mpsc::channel();
    let mut engine = Engine::default();
    engine.run = Some(thread::spawn(|| 0));
    ready(engine.run.as_ref().unwrap());
    let token = Arc::new(Token::take().unwrap());
    engine.switch = Some((
        2,
        5,
        token
            .spawn("pending-switch", move |lease| {
                rx.recv_timeout(Duration::from_secs(5)).unwrap();
                if lease.cancelled.load(Ordering::Acquire) {
                    -4
                } else {
                    1
                }
            })
            .unwrap(),
    ));
    engine.token = Some(token);
    engine.queued_mode = Some((1, 4));
    assert!(!engine.drain(Duration::ZERO));
    assert!(engine.queued_mode.is_none());
    assert!(engine.failed_switch());
    tx.send(()).unwrap();
    assert_eq!(engine.switch.take().unwrap().2.join().unwrap(), -4);
    assert!(engine.drain(Duration::from_secs(1)));
    assert!(engine.token.is_none());
    assert!(Token::take().is_ok());
}
