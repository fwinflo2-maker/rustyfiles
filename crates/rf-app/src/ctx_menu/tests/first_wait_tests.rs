use super::{ready_first, MenuFirst, SHELL_WAIT_STEP, SHELL_WAIT_STEPS};
use futures::channel::oneshot;

/// Issues 4146, 4058: the menu waits for the shell's answer at most `SHELL_WAIT`, and what it took out to look at is still there for
/// the code that fills the menu.
#[test]
fn the_shell_answer_taken_out_is_handed_on() {
    let mut rx = ready_first((Err("none".into()), Vec::new()));
    let got = rx.try_recv().expect("open").expect("sent");
    assert!(got.0.is_err());
    let mut again = ready_first(got);
    assert!(matches!(again.try_recv(), Ok(Some(_))));
    let (tx, mut waiting) = oneshot::channel::<MenuFirst>();
    assert!(matches!(waiting.try_recv(), Ok(None)));
    drop(tx);
    assert!(waiting.try_recv().is_err());
}

#[test]
fn the_wait_is_bounded() {
    assert!(SHELL_WAIT_STEPS >= 10);
    assert!(SHELL_WAIT_STEP * SHELL_WAIT_STEPS <= std::time::Duration::from_millis(150));
}
