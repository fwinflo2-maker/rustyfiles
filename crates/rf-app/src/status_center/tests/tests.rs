/// Issues 5064 and 4376: an empty folder of the temp folder (FileZilla's and WinSCP's drag) goes to Windows' engine; a folder
/// with something in it, or one outside the temp folder, does not.
#[test]
fn empty_temp_folders_of_a_remote_drag_go_to_windows_engine() {
    let temp = std::env::temp_dir().join(format!("rf-stand-in-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&temp);
    let (empty, full) = (temp.join("fz3temp-2"), temp.join("photos"));
    std::fs::create_dir_all(&empty).unwrap();
    std::fs::create_dir_all(&full).unwrap();
    std::fs::write(full.join("a.jpg"), b"x").unwrap();
    assert!(super::copy_hook_stand_ins(&[empty.clone()], &temp));
    assert!(super::copy_hook_stand_ins(&[empty.clone()], std::path::Path::new(&format!("{}\\", temp.display().to_string().to_uppercase()))), "any case, a closing backslash");
    assert!(!super::copy_hook_stand_ins(&[full.clone()], &temp));
    assert!(!super::copy_hook_stand_ins(&[empty.clone(), full.join("a.jpg")], &temp));
    assert!(!super::copy_hook_stand_ins(&[temp.clone()], &temp), "the temp folder itself");
    assert!(!super::copy_hook_stand_ins(&[empty.clone()], &empty.join("deeper")));
    assert!(!super::copy_hook_stand_ins(&[], &temp));
    let _ = std::fs::remove_dir_all(&temp);
}

use super::plan_upload;
use super::{Glance, OpPhase, OpState, Ops, Ordering, Question, fmt_duration_with, glance_of, shown_in};
use rf_core::transfer::{self as xfer, Stage};
use rf_win::fastcopy::Resolve;
use std::time::{Duration, Instant};

#[test]
fn a_finished_job_says_how_long_it_took() {
    let t = |ms| super::took_text_with(ms, ("s", "min", "h"), '.');
    assert_eq!(t(0), "0 ms");
    assert_eq!(t(200), "200 ms");
    assert_eq!(t(999), "999 ms");
    assert_eq!(t(1000), "1.0 s");
    assert_eq!(t(4249), "4.2 s");
    assert_eq!(t(9_960), "10.0 s");
    assert_eq!(t(10_000), "10 s");
    assert_eq!(t(42_400), "42 s");
    assert_eq!(t(60_000), "1 min");
    assert_eq!(t(185_000), "3 min 5 s");
    assert_eq!(t(3_600_000), "1 h");
    assert_eq!(t(3_720_000), "1 h 2 min");
    assert_eq!(super::took_text_with(4249, ("sn", "dk", "sa"), ','), "4,2 sn");
}

#[test]
fn a_transfer_says_the_whole_paths_it_works_between() {
    use std::path::Path;
    let dir = Path::new("disk").join("Downloads");
    let to = Path::new("backup").join("2026");
    let text = |p: &Path| Some(p.to_string_lossy().into_owned());
    let one = super::route_of(&[dir.join("file.zip")], &to);
    assert_eq!((one.from, one.to), (text(&dir.join("file.zip")), text(&to)), "one item is named itself");
    let two = super::route_of(&[dir.join("a.txt"), dir.join("b.txt")], &to);
    assert_eq!(two.from, text(&dir), "several items: the folder they are in");
    let apart = super::route_of(&[dir.join("a.txt"), to.join("b.txt")], &dir);
    assert_eq!(apart.from.as_deref(), Some(crate::t!("Birden çok klasör")), "a search's results can come from anywhere");
    assert_eq!(super::route_of(&[], &to).from, None);
    // an FTP address may carry a password, and a phone's folder has no path to read
    let ftp = super::route_of(&[dir.join("a.txt")], Path::new("ftp://me:secret@host/pub"));
    assert_eq!(ftp.to.as_deref(), Some("ftp://me@host/pub"));
    let phone = Path::new("::{20D04FE0-3AEA-1069-A2D8-08002B30309D}").join("a.jpg");
    assert_eq!(super::route_of(&[phone], &to), super::Route { from: None, to: text(&to) });
}

#[test]
fn a_long_path_keeps_its_drive_and_its_last_folder() {
    assert_eq!(super::path_lines("D:\\Backup"), "D:\\\u{200B}Backup", "it may wrap after a folder only");
    let deep = format!("C:\\{}Backup", "a long folder name\\".repeat(12));
    let shown = super::path_lines(&deep).replace('\u{200B}', "");
    assert!(shown.chars().count() <= 100 && shown.starts_with("C:\\") && shown.ends_with("\\Backup"), "{shown}");
}

#[test]
fn the_verifying_label_is_translated_and_a_file_name_is_left_alone() {
    assert_eq!(super::progress_current(rf_win::fastcopy::VERIFYING.to_string()), crate::t!("Doğrulanıyor…"));
    assert_eq!(super::progress_current("photo.jpg".to_string()), "photo.jpg");
}

#[test]
fn an_operation_is_named_by_its_item_and_a_long_name_keeps_both_ends() {
    use std::path::PathBuf;
    assert_eq!(super::named(&[PathBuf::from("C:/x/archive.zip")]), "archive.zip");
    let five: Vec<PathBuf> = (1..=5).map(|i| PathBuf::from(format!("C:/x/photo{i}.jpg"))).collect();
    let said = super::named(&five);
    assert!(said.starts_with("photo1.jpg") && said.contains('4'), "{said}");
    let long = super::short_name("a-very-long-name-that-goes-on-and-on-and-on-for-ever-and-a-day.tar.gz", 44);
    assert_eq!(long.chars().count(), 44);
    assert!(long.starts_with("a-very-long-name") && long.ends_with(".tar.gz") && long.contains('…'), "{long}");
    assert_eq!(super::short_name("kısa.txt", 44), "kısa.txt");
}

#[test]
fn an_item_a_running_copy_makes_is_still_arriving_and_older_ones_are_not() {
    let dir = std::env::temp_dir().join(format!("rf-arriving-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let old = dir.join("old.txt");
    std::fs::write(&old, b"x").unwrap();
    std::thread::sleep(Duration::from_millis(1500));
    let job = super::Arriving::bringing(&dir, &[]);
    let new = dir.join("x - Copy");
    std::fs::create_dir(&new).unwrap();
    assert!(super::still_arriving(&new), "made by the running copy");
    assert!(!super::still_arriving(&old), "there before the copy began");
    assert!(!super::still_arriving(&std::env::temp_dir().join("elsewhere")), "not in the destination");
    drop(job);
    assert!(!super::still_arriving(&new), "the copy is over");
    let _ = std::fs::remove_dir_all(&dir);
}

fn op(id: u64, title: &str, phase: OpPhase, done: u32, total: u32) -> OpState {
    OpState { total, done, phase, ..OpState::new(id, title.into(), Default::default(), Default::default(), Default::default()) }
}

#[test]
fn a_window_without_a_status_button_sees_the_running_operation_and_the_failure() {
    assert_eq!(glance_of(&[]), Glance::default());
    let ops = [
        op(1, "old", OpPhase::Failed("access denied".into()), 3, 3),
        op(2, "copy", OpPhase::Done, 5, 5),
        op(3, "move", OpPhase::Running, 1, 4),
        op(4, "later", OpPhase::Running, 0, 0),
    ];
    let g = glance_of(&ops);
    assert_eq!(g.running, Some(("later".into(), None)), "the newest running one; no percentage before the first report");
    assert_eq!(g.failed, Some((1, "access denied".into())));
    let g = glance_of(&ops[..3]);
    assert_eq!(g.running, Some(("move".into(), Some(25))));
    // a download is one item until it ends: its bytes say how far it is
    assert_eq!(super::percent_of(0, 1, (170, 309)), Some(55));
    assert_eq!(super::percent_of(1, 4, (0, 0)), Some(25), "no bytes counted: by the items");
    assert_eq!(super::percent_of(0, 0, (0, 0)), None);
    assert_eq!(super::fraction_of(0, 1, (170, 340)), Some(0.5));
    assert_eq!(super::fraction_of(1, 4, (0, 0)), Some(0.25));
    // the newest failure wins, and a finished operation is not "running"
    let ops = [op(1, "a", OpPhase::Failed("x".into()), 0, 1), op(2, "b", OpPhase::Failed("y".into()), 0, 1), op(3, "c", OpPhase::Cancelled, 0, 1)];
    assert_eq!(glance_of(&ops), Glance { running: None, failed: Some((2, "y".into())) });
    // done past total does not exceed 100
    assert_eq!(glance_of(&[op(1, "z", OpPhase::Running, 9, 4)]).running, Some(("z".into(), Some(100))));
}

#[test]
fn durations() {
    let u = ("sn", "dk", "sa");
    assert_eq!(fmt_duration_with(0.2, u), "~1 sn");
    assert_eq!(fmt_duration_with(45.0, u), "~45 sn");
    assert_eq!(fmt_duration_with(150.0, u), "~3 dk");
    assert_eq!(fmt_duration_with(3580.0, u), "~1 sa 0 dk");
    assert_eq!(fmt_duration_with(3900.0, u), "~1 sa 5 dk");
}

fn ago(ms: u64) -> Instant {
    Instant::now().checked_sub(Duration::from_millis(ms)).expect("the clock is far enough from its start")
}

#[test]
fn a_run_that_was_over_before_anyone_could_see_it_leaves_no_ring_and_no_pulse_at_the_end() {
    let mut o = Ops::blank();
    o.began();
    assert!(o.ring_state().pulse.is_some(), "a start pulses at once");
    o.ops.push(op(1, "a", OpPhase::Done, 1, 1));
    o.ended_one();
    assert_eq!(o.all_done, None);
    assert_eq!(o.ring_state().since_end_ms, None);
    assert_eq!(o.busy_since, None, "the run is over");
}

#[test]
fn a_long_run_closes_its_ring_and_pulses_once_more_when_the_last_operation_ends() {
    let mut o = Ops::blank();
    o.began();
    let first = o.pulse_count;
    o.busy_since = Some(ago(3000));
    o.ops.push(op(1, "a", OpPhase::Running, 1, 2));
    o.began();
    assert_eq!(o.busy_since.map(|t| t.elapsed() >= Duration::from_millis(2900)), Some(true), "a second operation does not restart the run");
    assert!(o.pulse_count > first, "each start pulses");
    // one of the two ends: the other still runs
    o.ops.push(op(2, "b", OpPhase::Running, 0, 0));
    o.ops[0].phase = OpPhase::Done;
    o.ended_one();
    assert_eq!(o.all_done, None);
    assert!(o.ring_state().running);
    // the last one ends
    o.ops[1].phase = OpPhase::Done;
    let before = o.pulse_count;
    o.ended_one();
    assert!(o.all_done.is_some() && o.pulse_count == before + 1 && o.done_epoch == o.pulse_count);
    let r = o.ring_state();
    assert!(!r.running && r.since_end_ms.is_some() && r.end_epoch == o.done_epoch);
    // a new run takes the fade away
    o.began();
    assert_eq!(o.all_done, None);
}

#[test]
fn the_ring_has_no_amount_until_a_total_is_known() {
    let mut o = Ops::blank();
    assert_eq!(o.ring_state().fraction, None);
    o.ops.push(op(1, "git", OpPhase::Running, 0, 0));
    let r = o.ring_state();
    assert!(r.running && r.fraction.is_none(), "an unknown total turns the short arc");
    o.ops.push(op(2, "copy", OpPhase::Running, 1, 4));
    // the overall progress is the mean of the running ones (the unknown counts as nothing done)
    assert_eq!(o.ring_state().fraction, Some(0.125));
}

#[test]
fn the_strip_and_cards_see_what_runs_what_just_ended_and_failures_nobody_looked_at() {
    let mut o = Ops::blank();
    let mut old = op(1, "old", OpPhase::Done, 1, 1);
    old.ended = Some(ago(11_000));
    let mut recent = op(2, "recent", OpPhase::Done, 1, 1);
    recent.ended = Some(ago(500));
    let failed = op(3, "failed", OpPhase::Failed("x".into()), 0, 1);
    let mut seen = op(4, "seen", OpPhase::Failed("y".into()), 0, 1);
    seen.dismissed = true;
    let running = op(5, "running", OpPhase::Running, 1, 3);
    o.ops = vec![old, recent, failed, seen, running];
    let ids: Vec<u64> = o.views(|_| true).iter().map(|v| v.id).collect();
    assert_eq!(ids, [2, 3, 5]);
    // the real thing the button calls
    o.dismissed(3);
    assert_eq!(o.views(|_| true).iter().map(|v| v.id).collect::<Vec<_>>(), [2, 5]);
}

#[test]
fn a_paste_shows_in_its_own_window_until_that_closes() {
    // issue 1814: windows 1 and 2 are open, a paste began in 1
    let open = [1, 2];
    assert!(shown_in(Some(1), 1, &open));
    assert!(!shown_in(Some(1), 2, &open));
    // not a paste (a delete, an extraction): every window shows it
    assert!(shown_in(None, 1, &open));
    assert!(shown_in(None, 2, &open));
    // window 1 closed mid-copy: the window that is left shows the paste
    assert!(shown_in(Some(1), 2, &[2]));
}

type Replies = std::sync::mpsc::Receiver<Option<Vec<Resolve>>>;

/// An operation waiting on a question about `count` names, and where its answer will arrive.
fn asking(id: u64, count: usize) -> (OpState, Replies) {
    let (tx, rx) = std::sync::mpsc::channel();
    let mut o = op(id, "asking", OpPhase::Running, 0, 1);
    o.question = Some(Question { count, list: Vec::new(), reply: std::rc::Rc::new(std::cell::RefCell::new(Some(tx))) });
    (o, rx)
}

#[test]
fn an_answer_goes_to_the_operation_that_asked_and_the_first_answer_wins() {
    let mut o = Ops::blank();
    let ((a, rx_a), (b, rx_b)) = (asking(1, 2), asking(2, 3));
    o.ops = vec![a, b];
    // the second operation is answered: only its channel hears, with one answer per name
    assert!(o.answered(2, Resolve::Replace).is_some());
    assert_eq!(rx_b.try_recv().unwrap(), Some(vec![Resolve::Replace; 3]));
    assert!(rx_a.try_recv().is_err(), "the first operation's question is still open");
    assert!(o.ops[0].question.is_some() && o.ops[1].question.is_none());
    // a second answer for it finds nothing to answer
    assert!(o.answered(2, Resolve::Skip).is_none());
    assert!(rx_b.try_recv().is_err());
    // the dialog answered the first one before the strip: the strip's answer is not sent
    let taken = o.ops[0].question.as_ref().unwrap().reply.borrow_mut().take();
    taken.unwrap().send(Some(vec![Resolve::KeepBoth; 2])).unwrap();
    assert!(o.answered(1, Resolve::Skip).is_none());
    assert_eq!(rx_a.try_recv().unwrap(), Some(vec![Resolve::KeepBoth; 2]));
    assert!(rx_a.try_recv().is_err());
    // an operation that is not there
    assert!(o.answered(99, Resolve::Skip).is_none());
}

#[test]
fn cancelling_stops_that_operation_and_answers_its_question_cancel() {
    let mut o = Ops::blank();
    let ((a, rx_a), (b, rx_b)) = (asking(1, 2), asking(2, 2));
    o.ops = vec![a, b, op(3, "plain", OpPhase::Running, 1, 4)];
    assert!(o.cancelled(1).is_some());
    assert!(o.ops[0].cancel.load(Ordering::Relaxed));
    assert_eq!(rx_a.try_recv().unwrap(), None, "a cancelled copy is told to stop");
    // the others were not touched
    assert!(!o.ops[1].cancel.load(Ordering::Relaxed) && o.ops[1].question.is_some());
    assert!(rx_b.try_recv().is_err());
    // one without a question is only flagged
    assert!(o.cancelled(3).is_none());
    assert!(o.ops[2].cancel.load(Ordering::Relaxed));
    assert!(o.cancelled(99).is_none());
}

#[test]
fn cancel_breaks_the_archive_pause_hold() {
    use super::wait_while_paused;
    use std::sync::Arc;
    use std::sync::atomic::AtomicBool;
    let paused = Arc::new(AtomicBool::new(true));
    let cancel = Arc::new(AtomicBool::new(false));
    let (p, c) = (paused.clone(), cancel.clone());
    let held = std::thread::spawn(move || wait_while_paused(&p, &c));
    std::thread::sleep(Duration::from_millis(120));
    assert!(!held.is_finished());
    cancel.store(true, Ordering::Relaxed);
    held.join().unwrap();
}

#[test]
fn pausing_flips_the_operation_and_hides_its_pace() {
    let mut o = Ops::blank();
    let mut running = op(1, "copy", OpPhase::Running, 0, 1000);
    let mut t = 0.0;
    while t < 4.0 {
        t += 0.1;
        running.stats.update(t, (0, 1000), ((t * 1_000_000.0) as u64, 8_000_000));
    }
    o.ops = vec![running, op(2, "other", OpPhase::Running, 0, 10)];
    assert!(!o.ops[0].paused.load(Ordering::Relaxed));
    o.pause_toggled(1);
    assert!(o.ops[0].paused.load(Ordering::Relaxed));
    assert!(!o.ops[1].paused.load(Ordering::Relaxed), "only the one asked about");
    let pace = o.ops[0].stats.pace(t, (0, 1000), ((t * 1_000_000.0) as u64, 8_000_000));
    assert_eq!(pace.speed, None, "no speed while it waits");
    o.pause_toggled(1);
    assert!(!o.ops[0].paused.load(Ordering::Relaxed));
    o.pause_toggled(99);
}

#[test]
fn a_failure_stays_unseen_until_the_last_one_is_sent_away() {
    let mut o = Ops::blank();
    o.ops = vec![op(1, "a", OpPhase::Failed("x".into()), 0, 1), op(2, "b", OpPhase::Failed("y".into()), 0, 1)];
    o.unseen_failure = true;
    o.dismissed(1);
    assert!(o.ops[0].dismissed && !o.ops[1].dismissed);
    assert!(o.unseen_failure, "another failure is still waiting");
    o.dismissed(2);
    assert!(!o.unseen_failure);
    o.collapsed_toggled(1);
    assert!(o.ops[0].collapsed && !o.ops[1].collapsed);
    o.collapsed_toggled(1);
    assert!(!o.ops[0].collapsed);
}

#[test]
fn the_wake_up_runs_once_per_run_and_only_for_work_that_is_not_waiting() {
    let mut o = Ops::blank();
    assert!(!o.wants_tick(), "nothing runs");
    assert!(o.began(), "the first operation starts the wake-up");
    assert!(!o.began(), "a second one does not start another");
    o.ops = vec![op(1, "a", OpPhase::Running, 0, 1)];
    assert!(o.wants_tick());
    o.ops[0].paused.store(true, Ordering::Relaxed);
    assert!(!o.wants_tick(), "a paused operation changes nothing by the clock");
    o.ops[0].paused.store(false, Ordering::Relaxed);
    o.ops[0].phase = OpPhase::Done;
    assert!(!o.wants_tick());
}

#[test]
fn the_pc_is_kept_awake_only_for_work_that_waits_for_nobody() {
    let mut o = Ops::blank();
    assert!(!o.works(), "nothing runs");
    o.ops = vec![op(1, "a", OpPhase::Running, 0, 1), op(2, "b", OpPhase::Done, 1, 1)];
    assert!(o.works());
    o.ops[0].paused.store(true, Ordering::Relaxed);
    assert!(!o.works(), "paused");
    o.ops[0].paused.store(false, Ordering::Relaxed);
    o.ops[0].asking.store(true, Ordering::Relaxed);
    assert!(!o.works(), "a question is open");
    o.ops[1].phase = OpPhase::Running;
    assert!(o.works(), "the other one goes on");
    o.ops[0].asking.store(false, Ordering::Relaxed);
    o.ops[0].phase = OpPhase::Failed("x".into());
    o.ops[1].phase = OpPhase::Cancelled;
    assert!(!o.works());
}

#[test]
fn a_card_waits_for_the_operation_to_have_run_a_moment_and_a_question_does_not() {
    let mut slow = op(1, "slow", OpPhase::Running, 1, 4);
    slow.started = ago(2000);
    assert_eq!(slow.view().stage, Stage::Running);
    let fresh = op(2, "fresh", OpPhase::Running, 1, 4);
    assert_eq!(fresh.view().stage, Stage::Hidden);
    // a question
    let (tx, _rx) = std::sync::mpsc::channel();
    let mut asking = op(3, "asking", OpPhase::Running, 0, 1);
    asking.question = Some(Question { count: 3, list: Vec::new(), reply: std::rc::Rc::new(std::cell::RefCell::new(Some(tx))) });
    let v = asking.view();
    assert_eq!((v.stage, v.question), (Stage::Asking, Some(3)));
    assert!(v.brief.asking);
    // answered elsewhere (the dialog took the reply): the question is gone
    if let Some(q) = &asking.question {
        q.reply.borrow_mut().take();
    }
    let v = asking.view();
    assert_eq!(v.question, None);
    assert!(!v.brief.asking);
}

#[test]
fn a_finished_operations_card_lives_by_how_long_ago_it_ended() {
    let mut done = op(1, "done", OpPhase::Done, 1, 1);
    done.started = ago(10_000);
    done.ended = Some(ago(1000));
    assert_eq!(done.view().stage, Stage::Result(xfer::Outcome::Done));
    done.ended = Some(ago(5000));
    assert_eq!(done.view().stage, Stage::Hidden);
    // a failure stays however long ago it was, until it is sent away
    let mut bad = op(2, "bad", OpPhase::Failed("disk full".into()), 0, 1);
    bad.started = ago(3_600_000);
    bad.ended = Some(ago(3_000_000));
    assert_eq!(bad.view().stage, Stage::Result(xfer::Outcome::Failed));
    bad.dismissed = true;
    assert_eq!(bad.view().stage, Stage::Hidden);
}

/// An upload onto a server asks about the names already there, as a copy on this PC does (#1716: it wrote over them).
#[test]
fn an_upload_asks_about_names_already_on_the_server() {
    use rf_core::{Entry, EntryKind};
    let dir = std::env::temp_dir().join(format!("rf-plan-upload-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(dir.join("docs")).unwrap();
    for f in ["a.txt", "new.txt", "b.txt", "c.txt", "d.txt"] {
        std::fs::write(dir.join(f), b"here").unwrap();
    }
    let src = |n: &str| dir.join(n);
    let dest = std::path::Path::new("sftp://me@h/srv");
    let there = vec![
        Entry::new("a.txt", EntryKind::File, 9, 1_600_000_000_000, 0, 0),
        Entry::new("a (2).txt", EntryKind::File, 1, 0, 0, 0),
        Entry::new("b.txt", EntryKind::File, 9, 0, 0, 0),
        Entry::new("c.txt", EntryKind::Dir, 0, 0, 0, 0),
        Entry::new("d.txt", EntryKind::File, 9, 0, 0, 0),
        Entry::new("docs", EntryKind::Dir, 0, 0, 0, 0),
        Entry::new("NEW.TXT", EntryKind::File, 9, 0, 0, 0),
    ];
    let exact = |a: &str, b: &str| a == b;
    let sources: Vec<_> = ["a.txt", "new.txt", "b.txt", "c.txt", "d.txt", "docs"].iter().map(|n| src(n)).collect();
    let asked = std::cell::RefCell::new(Vec::new());
    let ask = |list: &[rf_win::fastcopy::Conflict]| {
        asked.borrow_mut().extend(list.iter().map(|c| (c.dst.file_name().unwrap().to_string_lossy().into_owned(), c.src_dir, c.dst_dir, c.dst_size)));
        // a.txt kept beside, b.txt skipped, c.txt (a folder there) "replaced", d.txt under a taken name of the user's (numbered from it, as
        // on this PC), docs written into
        Some(vec![Resolve::KeepBoth, Resolve::Skip, Resolve::Replace, Resolve::As("a (2).txt".into()), Resolve::Replace])
    };
    let plan = plan_upload(&sources, dest, &there, &exact, &ask).expect("not cancelled");
    assert_eq!(
        *asked.borrow(),
        [
            ("a.txt".to_string(), false, false, 9),
            ("b.txt".to_string(), false, false, 9),
            ("c.txt".to_string(), false, true, 0),
            ("d.txt".to_string(), false, false, 9),
            ("docs".to_string(), true, true, 0),
        ],
        "only the names already there are asked about; NEW.TXT is another name on SFTP"
    );
    let got: Vec<(String, String)> =
        plan.iter().map(|(s, n)| (s.file_name().unwrap().to_string_lossy().into_owned(), n.clone())).collect();
    let want = [("new.txt", "new.txt"), ("a.txt", "a (3).txt"), ("c.txt", "c (2).txt"), ("d.txt", "a (2) (2).txt"), ("docs", "docs")];
    assert_eq!(got, want.map(|(a, b)| (a.to_string(), b.to_string())), "skipped b.txt is not sent; a file cannot replace a folder");
    // a cancelled question sends nothing
    assert!(plan_upload(&sources, dest, &there, &exact, &|_| None).is_none());
    // on FTP the case does not tell names apart: new.txt is asked about too
    let any_case = |a: &str, b: &str| a.to_lowercase() == b.to_lowercase();
    let n = std::cell::Cell::new(0);
    let count = |list: &[rf_win::fastcopy::Conflict]| {
        n.set(list.len());
        Some(vec![Resolve::Skip; list.len()])
    };
    assert!(plan_upload(&sources, dest, &there, &any_case, &count).unwrap().is_empty());
    assert_eq!(n.get(), 6);
    let _ = std::fs::remove_dir_all(&dir);
}
