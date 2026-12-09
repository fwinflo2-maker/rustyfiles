//! The pictures of minimized windows, kept for their restore.
//!
//! Ported from MacDock `Genie.cs` (`cache`, `CopyPlace`, `TakeCached`, `Remember`, `ForgetCached`, `SnapBytes`, `CacheBudget`) on
//! the experiment branch. A window's copy is kept for as long as the window stays minimized; restoring it starts from the same
//! picture that flew into the icon. The only limit is a budget on the pictures' bytes, so a desk full of minimized windows does
//! not grow for ever (MacDock keeps the newest entry even if it alone is over the budget).
//!
//! The C# cache is a static list behind a lock because its workers and its UI thread both touch it. Here the cache is owned by
//! the flight engine and updated only on its thread; a worker hands the finished snapshot back through a channel.

use super::motion::CACHE_BUDGET;
use super::snapshot::Snapshot;
use crate::dock::layout::Rect;

/// A window's picture, by window handle, with the identity of the copy the graphics card was given (if any): a restore
/// handed the same identity reuses that upload instead of sending the picture again (MacDock's cache holds the `Snap`
/// object that `GenieGpu.Keep` compares against).
pub struct Cache {
    entries: Vec<(isize, Snapshot, Option<u64>)>,
    bytes: u64,
    budget: u64,
}

impl Cache {
    pub fn new() -> Cache {
        Cache { entries: Vec::new(), bytes: 0, budget: CACHE_BUDGET }
    }

    /// A cache with a smaller budget, for tests that must not allocate 192 MiB.
    #[cfg(test)]
    pub(crate) fn with_budget(budget: u64) -> Cache {
        Cache { entries: Vec::new(), bytes: 0, budget }
    }

    /// The bytes all the kept pictures take.
    pub fn bytes(&self) -> u64 {
        self.bytes
    }

    pub fn len(&self) -> usize {
        self.entries.len()
    }

    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }

    /// Keeps `snapshot` for `hwnd`, replacing an older picture of the same window. `keep` is the identity the card was given
    /// the picture under, if it was uploaded. The oldest pictures go while the budget is exceeded and more than one is left
    /// (MacDock `Remember`).
    pub fn remember(&mut self, hwnd: isize, snapshot: Snapshot, keep: Option<u64>) {
        self.forget(hwnd);
        self.bytes = self.bytes.saturating_add(snapshot.bytes());
        self.entries.push((hwnd, snapshot, keep));
        while self.bytes > self.budget && self.entries.len() > 1 {
            let (_, oldest, _) = self.entries.remove(0);
            self.bytes = self.bytes.saturating_sub(oldest.bytes());
        }
    }

    /// Takes the picture of `hwnd` for a restore, with the identity it was uploaded under. It is removed either way; a picture
    /// of another size than the window now is of no use (MacDock `TakeCached`).
    pub fn take(&mut self, hwnd: isize, size: (i32, i32)) -> Option<(Snapshot, Option<u64>)> {
        let index = self.entries.iter().position(|(h, _, _)| *h == hwnd)?;
        let (_, snapshot, keep) = self.entries.remove(index);
        self.bytes = self.bytes.saturating_sub(snapshot.bytes());
        if (snapshot.width, snapshot.height) == size {
            Some((snapshot, keep))
        } else {
            None
        }
    }

    /// The place a window's picture was taken and the dock spot it went into, without taking it (MacDock `CopyPlace`).
    pub fn place(&self, hwnd: isize) -> Option<(Rect, (i32, i32))> {
        self.entries.iter().find(|(h, _, _)| *h == hwnd).map(|(_, s, _)| (s.at, s.into))
    }

    /// The window is gone, or no longer minimized: its picture is of no use any more (MacDock `ForgetCached`).
    pub fn forget(&mut self, hwnd: isize) {
        let mut removed = 0;
        self.entries.retain(|(h, snapshot, _)| {
            if *h == hwnd {
                removed += snapshot.bytes();
                false
            } else {
                true
            }
        });
        self.bytes = self.bytes.saturating_sub(removed);
    }

    /// Puts a taken picture back (a restore that could not start must not lose it).
    pub fn put_back(&mut self, hwnd: isize, snapshot: Snapshot, keep: Option<u64>) {
        self.remember(hwnd, snapshot, keep);
    }

    /// The dock is ending: every picture goes.
    pub fn clear(&mut self) {
        self.entries.clear();
        self.bytes = 0;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn snapshot(width: i32, height: i32) -> Snapshot {
        Snapshot::sample(width, height, Rect::new(10, 20, 10 + width, 20 + height), (0, 0))
    }

    #[test]
    fn a_picture_is_taken_by_window_and_size() {
        let mut cache = Cache::new();
        cache.remember(11, snapshot(40, 30), Some(7));
        assert_eq!(cache.len(), 1);
        assert_eq!(cache.bytes(), 40 * 30 * 4);
        assert!(cache.take(11, (41, 30)).is_none(), "another size is not this window's picture");
        assert!(cache.take(12, (40, 30)).is_none(), "another window");
        assert!(cache.is_empty());
        assert_eq!(cache.bytes(), 0);
    }

    #[test]
    fn a_second_picture_of_a_window_replaces_the_first() {
        let mut cache = Cache::new();
        cache.remember(11, snapshot(40, 30), None);
        cache.remember(11, snapshot(20, 10), Some(9));
        assert_eq!(cache.len(), 1);
        assert_eq!(cache.bytes(), 20 * 10 * 4);
        let (_, keep) = cache.take(11, (20, 10)).expect("the newer picture");
        assert_eq!(keep, Some(9), "the upload identity goes with the picture");
    }

    #[test]
    fn the_oldest_pictures_go_when_the_budget_is_exceeded_but_one_stays() {
        // (a small budget: a 20 x 10 picture is 800 bytes)
        let mut cache = Cache::with_budget(1000);
        cache.remember(1, snapshot(20, 10), None);
        cache.remember(2, snapshot(20, 10), None);
        assert_eq!(cache.len(), 1, "the oldest was evicted");
        assert_eq!(cache.bytes(), 20 * 10 * 4);
        assert!(cache.place(1).is_none());
        assert!(cache.place(2).is_some());
        // one picture larger than the budget is still kept
        let mut cache = Cache::with_budget(100);
        cache.remember(3, snapshot(20, 10), None);
        assert_eq!(cache.len(), 1);
        assert!(cache.place(3).is_some());
    }

    #[test]
    fn forgetting_a_window_removes_only_its_picture() {
        let mut cache = Cache::new();
        cache.remember(1, snapshot(10, 10), None);
        cache.remember(2, snapshot(20, 20), None);
        cache.forget(1);
        assert!(cache.place(1).is_none());
        assert!(cache.place(2).is_some());
        assert_eq!(cache.bytes(), 20 * 20 * 4);
    }

    #[test]
    fn the_place_and_the_icon_are_kept_without_taking_the_picture() {
        let mut cache = Cache::new();
        let mut s = snapshot(40, 30);
        s.into = (800, 1000);
        cache.remember(11, s, None);
        assert_eq!(cache.place(11), Some((Rect::new(10, 20, 50, 50), (800, 1000))));
        assert_eq!(cache.len(), 1, "still there for the restore");
        cache.clear();
        assert!(cache.place(11).is_none());
    }

    #[test]
    fn a_taken_picture_can_be_put_back() {
        let mut cache = Cache::new();
        cache.remember(11, snapshot(40, 30), Some(5));
        let (taken, keep) = cache.take(11, (40, 30)).expect("the picture");
        assert!(cache.is_empty());
        cache.put_back(11, taken, keep);
        let (_, again) = cache.take(11, (40, 30)).expect("the picture again");
        assert_eq!(again, Some(5));
    }
}
