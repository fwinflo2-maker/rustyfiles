//! The free space of the SFTP folder shown, for the status bar (issue 1379): the server's `statvfs@openssh.com`, asked off the
//! interface's thread and kept a short while. A server that does not list the extension shows nothing, as before.
//!
//! WHY kept per folder and not per server: a server's folders can sit on different disks (a home, a mounted data disk), and
//! statvfs answers for the disk of the path asked about.

use std::collections::HashMap;
use std::sync::Mutex;
use std::time::{Duration, Instant};

use gpui_kit::{App, AppContext};

/// How long an answer is shown before it is asked again: a copy or a delete on the server changes it, and nothing tells us.
const FRESH: Duration = Duration::from_secs(30);

/// Per folder address: when it was last asked about, and the answer (free, total), None until one came or where there is none.
type Asked = HashMap<String, (Instant, Option<(u64, u64)>)>;

static ASKED: Mutex<Option<Asked>> = Mutex::new(None);

/// The free and the total bytes for the SFTP folder `url`, as far as known now. An unknown or old answer is asked for in the
/// background, and the windows are drawn again when it comes.
pub fn of(url: &str, cx: &mut App) -> Option<(u64, u64)> {
    let (shown, ask) = {
        let mut asked = ASKED.lock().unwrap();
        look(asked.get_or_insert_default(), url, Instant::now())
    };
    if ask {
        let url = url.to_string();
        cx.spawn(async move |cx| {
            let got = cx.background_spawn({
                let url = url.clone();
                async move { rf_win::sftp::space(&url).map_err(|e| log::debug!("free space of {url}: {e}")).ok().flatten() }
            });
            let got = got.await;
            let changed = {
                let mut asked = ASKED.lock().unwrap();
                let slot = asked.get_or_insert_default().entry(url).or_insert((Instant::now(), None));
                let changed = slot.1 != got;
                slot.1 = got;
                changed
            };
            if changed {
                let _ = cx.update(|cx| cx.refresh_windows());
            }
        })
        .detach();
    }
    shown
}

/// What `url` shows now and whether to ask again. Asking marks the time at once, so that the many draws before the answer comes
/// ask once; the old answer is shown until the new one is there.
fn look(asked: &mut Asked, url: &str, now: Instant) -> (Option<(u64, u64)>, bool) {
    match asked.get_mut(url) {
        Some((at, shown)) if now.duration_since(*at) < FRESH => (*shown, false),
        Some((at, shown)) => {
            *at = now;
            (*shown, true)
        }
        None => {
            asked.insert(url.to_string(), (now, None));
            (None, true)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A folder is asked about once, shows its answer while fresh, keeps showing it while it is asked again, and each folder on its
    /// own (issue 1379).
    #[test]
    fn a_folder_is_asked_once_and_again_when_old() {
        let mut asked = Asked::new();
        let t0 = Instant::now();
        let home = "sftp://me@host/~";
        assert_eq!(look(&mut asked, home, t0), (None, true), "first draw asks");
        assert_eq!(look(&mut asked, home, t0 + Duration::from_millis(50)), (None, false), "the next draws wait for that answer");
        asked.get_mut(home).unwrap().1 = Some((5, 10));
        assert_eq!(look(&mut asked, home, t0 + Duration::from_secs(1)), (Some((5, 10)), false));
        assert_eq!(look(&mut asked, home, t0 + FRESH + Duration::from_secs(1)), (Some((5, 10)), true), "old: shown and asked again");
        assert_eq!(look(&mut asked, home, t0 + FRESH + Duration::from_secs(2)), (Some((5, 10)), false), "asked once");
        assert_eq!(look(&mut asked, "sftp://me@host/data", t0 + Duration::from_secs(1)), (None, true), "another folder asks for itself");
    }
}
