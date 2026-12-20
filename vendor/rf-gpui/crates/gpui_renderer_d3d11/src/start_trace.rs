//! Start-up trace marks, for finding what a program waits for before its first frame.
//!
//! With the environment variable `GPUI_TRACE_START` set, [`mark`] prints one line to stderr,
//! `gpui start: <step> at <ms> ms (cpu <ms> ms, <n> Mcycles, private <n> MB)`: the milliseconds counted from the creation of the
//! process (so the time before `main` and the loader are in it), then the CPU time the process has
//! used so far, all its threads together, also in millions of cycles. Without the variable a mark is one atomic read and
//! nothing else.

use std::sync::{
    Mutex,
    atomic::{AtomicU8, Ordering},
};

use windows::Win32::{
    Foundation::FILETIME,
    System::{
        ProcessStatus::{
            GetProcessMemoryInfo, PROCESS_MEMORY_COUNTERS, PROCESS_MEMORY_COUNTERS_EX,
        },
        SystemInformation::GetSystemTimePreciseAsFileTime,
        Threading::{GetCurrentProcess, GetProcessTimes},
    },
};

/// 0 not looked at yet, 1 off, 2 on, 3 on and kept in memory (`GPUI_TRACE_START=quiet`).
static STATE: AtomicU8 = AtomicU8::new(0);

/// The marks of the quiet mode, printed together at the first frame and again once the interface has
/// moved to the card (a line written to stderr at every mark was enough to make the card's device
/// take twice as long to make, which changed the very race the trace was meant to show).
static KEPT: Mutex<Vec<String>> = Mutex::new(Vec::new());

/// Steps that [`mark_once`] already printed.
static SEEN: Mutex<Vec<&'static str>> = Mutex::new(Vec::new());

#[cold]
fn look() -> bool {
    let value = std::env::var_os("GPUI_TRACE_START");
    let state = match value.as_deref().and_then(|value| value.to_str()) {
        None => 1,
        Some("quiet") => 3,
        Some(_) => 2,
    };
    STATE.store(state, Ordering::Relaxed);
    state != 1
}

/// Whether the marks are printed.
#[inline]
pub(crate) fn enabled() -> bool {
    match STATE.load(Ordering::Relaxed) {
        1 => false,
        2 | 3 => true,
        _ => look(),
    }
}

fn ticks(time: FILETIME) -> u64 {
    (u64::from(time.dwHighDateTime) << 32) | u64::from(time.dwLowDateTime)
}

/// Milliseconds since the process was created, and the CPU time the process has used (all its
/// threads) in milliseconds.
fn clocks_ms() -> (f64, f64, f64) {
    let (mut created, mut exited, mut kernel, mut user) = (
        FILETIME::default(),
        FILETIME::default(),
        FILETIME::default(),
        FILETIME::default(),
    );
    let known = unsafe {
        GetProcessTimes(
            GetCurrentProcess(),
            &mut created,
            &mut exited,
            &mut kernel,
            &mut user,
        )
    };
    if known.is_err() {
        return (-1.0, -1.0, -1.0);
    }
    let now = unsafe { GetSystemTimePreciseAsFileTime() };
    // (FILETIME counts 100 ns)
    // (the CPU time above counts in clock ticks of 15.6 ms; the cycles are exact)
    let mut cycles = 0u64;
    unsafe {
        _ = windows::Win32::System::WindowsProgramming::QueryProcessCycleTime(
            GetCurrentProcess(),
            &mut cycles,
        );
    }
    (
        ticks(now).saturating_sub(ticks(created)) as f64 / 10_000.0,
        (ticks(kernel) + ticks(user)) as f64 / 10_000.0,
        cycles as f64 / 1e6,
    )
}

/// The memory the process has committed for itself (what the task manager calls commit size), in
/// MB.
fn private_mb() -> f64 {
    let mut counters = PROCESS_MEMORY_COUNTERS_EX::default();
    counters.cb = std::mem::size_of::<PROCESS_MEMORY_COUNTERS_EX>() as u32;
    let known = unsafe {
        GetProcessMemoryInfo(
            GetCurrentProcess(),
            std::ptr::from_mut(&mut counters).cast::<PROCESS_MEMORY_COUNTERS>(),
            counters.cb,
        )
    };
    if known.is_err() {
        return -1.0;
    }
    counters.PrivateUsage as f64 / 1_048_576.0
}

/// Prints `gpui start: <step> at <ms> ms` when `GPUI_TRACE_START` is set.
#[inline]
pub fn mark(step: &'static str) {
    if enabled() {
        let (wall, cpu, mcycles) = clocks_ms();
        let line = format!(
            "gpui start: {step} at {wall:.1} ms (cpu {cpu:.0} ms, {mcycles:.0} Mcycles, private {:.1} MB)",
            private_mb()
        );
        if STATE.load(Ordering::Relaxed) != 3 {
            eprintln!("{line}");
            return;
        }
        let mut kept = KEPT.lock().unwrap_or_else(|e| e.into_inner());
        kept.push(line);
        if step == "first frame present returns" || step == "move: the new swap chain is shown" {
            for line in kept.drain(..) {
                eprintln!("{line}");
            }
        }
    }
}

/// Like [`mark`], for a step that happens again and again (a window, a frame): only the first
/// one is printed.
#[inline]
pub fn mark_once(step: &'static str) {
    if !enabled() {
        return;
    }
    {
        let mut seen = SEEN.lock().unwrap_or_else(|e| e.into_inner());
        if seen.contains(&step) {
            return;
        }
        seen.push(step);
    }
    mark(step);
}
