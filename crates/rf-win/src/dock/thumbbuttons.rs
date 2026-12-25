//! The buttons programs put under their taskbar preview (a player's previous / play / next, a call's mute): the dock's hover preview
//! shows them under the window's picture.
//!
//! HOW THEY COME. The way badges do (`badges`, which tells how the calls of `ITaskbarList3` reach our taskband window):
//! [`MSG_ADD`] and [`MSG_UPDATE`] with the program's window in `wParam` and, in `lParam`, a block of shared memory made for the process
//! that owns the taskband window (`SHLockShared` with our own process id). The block is a count and that many records of [`RECORD`]
//! bytes: `THUMBBUTTON` with its icon handle cut to 32 bits and no padding. The format is not documented; it was read on Windows 11
//! 26300 from a test program's calls. The block and the icons are gone when the call returns, so both are read at once.
//!
//! A press is what `ITaskbarList3` documents: `WM_COMMAND` with `THBN_CLICKED` and the button's number, to the program's window.
//!
//! THE PICTURES come with the buttons as icons, or before them as one image list ([`MSG_IMAGES`], `ThumbBarSetImageList`: Spotify),
//! whose pictures the buttons name by number. That block is a length and what `ImageList_Write` makes of the list.
//!
//! As with badges, a program that was already running may have to be restarted.

use std::collections::HashMap;
use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};

use crate::trayhost::IconBitmap;

/// `ITaskbarList3::ThumbBarAddButtons` and `ThumbBarUpdateButtons`, as the taskbar buttons' window gets them.
pub const MSG_ADD: u32 = 0x0400 + 76;
pub const MSG_UPDATE: u32 = 0x0400 + 77;
/// `ITaskbarList3::ThumbBarSetImageList`.
pub const MSG_IMAGES: u32 = 0x0400 + 78;

/// The most buttons a window can have (Windows' own limit).
pub const MAX_BUTTONS: usize = 7;
/// One button in the block, and the count before the first.
const RECORD: usize = 540;
const HEADER: usize = 4;
/// The longest block: below a page, the least that shared memory maps, so a block that claims more than it holds is still readable.
pub const MAX_BLOCK: usize = HEADER + MAX_BUTTONS * RECORD;

const THB_BITMAP: u32 = 1;
const THB_ICON: u32 = 2;
const THB_FLAGS: u32 = 8;
const THBF_DISABLED: u32 = 1;
const THBF_DISMISSONCLICK: u32 = 2;
const THBF_HIDDEN: u32 = 8;
const THBF_NONINTERACTIVE: u32 = 16;
const THBN_CLICKED: usize = 0x1800;

/// One record of the block. `None`: the call does not speak of that part (an update then leaves it as it was).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Record<I> {
    pub id: u32,
    pub icon: Option<I>,
    /// The picture's number in the window's image list.
    pub image: Option<u32>,
    pub flags: Option<u32>,
}

/// How many bytes a block that starts with these holds; `None` for a count that no program can ask for.
pub fn block_len(count: u32) -> Option<usize> {
    let n = count as usize;
    (1..=MAX_BUTTONS).contains(&n).then_some(HEADER + n * RECORD)
}

/// The records of a block, with their icons' handles.
pub fn parse(block: &[u8]) -> Option<Vec<Record<isize>>> {
    let u32_at = |at: usize| block.get(at..at + 4).map(|b| u32::from_le_bytes([b[0], b[1], b[2], b[3]]));
    let len = block_len(u32_at(0)?)?;
    block.get(..len)?;
    (HEADER..len)
        .step_by(RECORD)
        .map(|at| {
            let mask = u32_at(at)?;
            // (handles are 32-bit numbers, widened with their sign)
            let icon = u32_at(at + 12)? as i32 as isize;
            Some(Record {
                id: u32_at(at + 4)?,
                icon: (mask & THB_ICON != 0 && icon != 0).then_some(icon),
                image: if mask & THB_BITMAP != 0 { Some(u32_at(at + 8)?) } else { None },
                flags: if mask & THB_FLAGS != 0 { Some(u32_at(at + RECORD - 4)?) } else { None },
            })
        })
        .collect()
}

/// A button as it is kept. `generation` is new for every picture, so a reader knows a changed one without comparing pixels.
#[derive(Clone, Debug)]
pub struct Button {
    pub id: u32,
    pub picture: Option<IconBitmap>,
    pub generation: u64,
    image: Option<u32>,
    flags: u32,
}

impl Button {
    /// Whether it can be pressed (one that is only for show is drawn like the others, a disabled one greyed).
    pub fn presses(&self) -> bool {
        self.flags & (THBF_DISABLED | THBF_NONINTERACTIVE) == 0
    }
    pub fn disabled(&self) -> bool {
        self.flags & THBF_DISABLED != 0
    }
    /// The program asks for the preview to close when it is pressed.
    pub fn dismisses(&self) -> bool {
        self.flags & THBF_DISMISSONCLICK != 0
    }
    fn shows(&self) -> bool {
        self.flags & THBF_HIDDEN == 0 && self.picture.is_some()
    }
}

static ON: AtomicBool = AtomicBool::new(false);
static NEXT: AtomicU64 = AtomicU64::new(1);
/// Bumped at every change: an open preview looks at this and reads the buttons again only when it moved.
static CHANGES: AtomicU64 = AtomicU64::new(0);
static BUTTONS: Mutex<Option<HashMap<isize, Bar>>> = Mutex::new(None);

/// What one window has sent.
#[derive(Default)]
pub struct Bar {
    buttons: Vec<Button>,
    images: Vec<Option<IconBitmap>>,
}

/// Puts one call's records into a window's buttons. A number that is not there yet joins at the end, for an update too: the buttons
/// were added before this dock ran, and programs send all of them with each update.
pub fn apply(bar: &mut Bar, records: Vec<Record<IconBitmap>>, mut generation: impl FnMut() -> u64) {
    let Bar { buttons, images } = bar;
    for r in records {
        let at = match buttons.iter().position(|b| b.id == r.id) {
            Some(at) => at,
            None if buttons.len() < MAX_BUTTONS => {
                buttons.push(Button { id: r.id, picture: None, generation: 0, image: None, flags: 0 });
                buttons.len() - 1
            }
            None => continue,
        };
        let b = &mut buttons[at];
        if let Some(p) = r.icon {
            b.picture = Some(p);
            b.image = None;
            b.generation = generation();
        } else if let Some(n) = r.image
            && b.image != Some(n)
        {
            b.picture = images.get(n as usize).cloned().flatten();
            b.image = Some(n);
            b.generation = generation();
        }
        if let Some(f) = r.flags {
            b.flags = f;
        }
    }
}

/// A window's image list: the buttons that take their picture from it get the new one.
pub fn apply_images(bar: &mut Bar, images: Vec<Option<IconBitmap>>, mut generation: impl FnMut() -> u64) {
    bar.images = images;
    for b in &mut bar.buttons {
        if let Some(n) = b.image {
            b.picture = bar.images.get(n as usize).cloned().flatten();
            b.generation = generation();
        }
    }
}

/// Turns the buttons on or off (the setting). Turning them off forgets them.
pub fn set_enabled(on: bool) {
    if ON.swap(on, Ordering::SeqCst) && !on {
        clear();
    }
}

/// Whether the setting asks for them.
pub fn enabled() -> bool {
    ON.load(Ordering::SeqCst)
}

/// A call for window `hwnd`, its icons read. Called by the tray host. Windows that are gone lose their buttons on the way.
pub fn received(hwnd: isize, records: Vec<Record<IconBitmap>>, alive: impl Fn(isize) -> bool) {
    change(hwnd, alive, |bar| apply(bar, records, || NEXT.fetch_add(1, Ordering::Relaxed)));
}

/// The same for a window's image list.
pub fn received_images(hwnd: isize, images: Vec<Option<IconBitmap>>, alive: impl Fn(isize) -> bool) {
    change(hwnd, alive, |bar| apply_images(bar, images, || NEXT.fetch_add(1, Ordering::Relaxed)));
}

fn change(hwnd: isize, alive: impl Fn(isize) -> bool, what: impl FnOnce(&mut Bar)) {
    if !enabled() || hwnd == 0 {
        return;
    }
    let mut guard = BUTTONS.lock().unwrap_or_else(|e| e.into_inner());
    let all = guard.get_or_insert_with(HashMap::new);
    all.retain(|h, _| alive(*h));
    let bar = all.entry(hwnd).or_default();
    let shown = |bar: &Bar| bar.buttons.iter().filter(|b| b.shows()).count();
    let before = shown(bar);
    what(bar);
    if shown(bar) != before {
        log::info!("dock: window {hwnd:#x} has {} preview buttons, {} to show", bar.buttons.len(), shown(bar));
    }
    CHANGES.fetch_add(1, Ordering::SeqCst);
}

/// Forgets every button (the setting went off, the tray host stopped).
pub fn clear() {
    BUTTONS.lock().unwrap_or_else(|e| e.into_inner()).take();
    CHANGES.fetch_add(1, Ordering::SeqCst);
}

/// A number that is another one after any change.
pub fn changes() -> u64 {
    CHANGES.load(Ordering::SeqCst)
}

/// The buttons to draw for a window, in the program's order.
pub fn of(hwnd: isize) -> Vec<Button> {
    let guard = BUTTONS.lock().unwrap_or_else(|e| e.into_inner());
    guard.as_ref().and_then(|all| all.get(&hwnd)).map(|b| b.buttons.iter().filter(|b| b.shows()).cloned().collect()).unwrap_or_default()
}

/// What a press sends in `wParam`.
fn click_wparam(id: u32) -> usize {
    (THBN_CLICKED << 16) | (id as usize & 0xFFFF)
}

/// Tells the program that its button was pressed. Posted: the program's answer is not waited for.
pub fn press(hwnd: isize, id: u32) {
    use windows::Win32::Foundation::{HWND, LPARAM, WPARAM};
    use windows::Win32::UI::WindowsAndMessaging::{PostMessageW, WM_COMMAND};
    if let Err(e) = unsafe { PostMessageW(Some(HWND(hwnd as *mut _)), WM_COMMAND, WPARAM(click_wparam(id)), LPARAM(0)) } {
        log::debug!("dock: a preview button's press could not be sent: {e}");
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn pic() -> IconBitmap {
        IconBitmap::new(1, 1, vec![0, 0, 255, 255]).unwrap()
    }

    /// A block as Windows 11 26300 sent it: mask, number, image index, icon, tip, flags.
    fn block(records: &[(u32, u32, u32, u32)]) -> Vec<u8> {
        let mut out = (records.len() as u32).to_le_bytes().to_vec();
        for (mask, id, icon, flags) in records {
            for v in [*mask, *id, 0, *icon] {
                out.extend(v.to_le_bytes());
            }
            out.extend([0x50, 0].iter().chain([0u8; 518].iter()));
            out.extend(flags.to_le_bytes());
        }
        out
    }

    #[test]
    fn a_block_is_read_record_by_record() {
        let b = block(&[(14, 0x1111, 0x4B02A9, 0), (14, 0x2222, 0x0FE1_0497, 1), (8, 3, 0x77, 8)]);
        assert_eq!(b.len(), 4 + 3 * 540);
        assert_eq!(
            parse(&b).unwrap(),
            [
                Record { id: 0x1111, icon: Some(0x4B02A9), image: None, flags: Some(0) },
                Record { id: 0x2222, icon: Some(0x0FE1_0497), image: None, flags: Some(1) },
                Record { id: 3, icon: None, image: None, flags: Some(8) },
            ]
        );
        assert_eq!(parse(&block(&[(2, 1, 5, 1)])).unwrap()[0].flags, None, "flags that were not given are not read");
    }

    #[test]
    fn a_block_that_is_cut_off_or_counts_wrong_is_refused() {
        let b = block(&[(14, 1, 5, 0), (14, 2, 5, 0)]);
        assert_eq!(parse(&b[..b.len() - 1]), None);
        assert_eq!(parse(&[]), None);
        assert_eq!(parse(&block(&[])), None);
        assert_eq!(block_len(8), None);
        assert_eq!(block_len(u32::MAX), None);
        assert_eq!(block_len(7), Some(MAX_BLOCK));
        assert!(MAX_BLOCK < 4096 - 64);
    }

    #[test]
    fn an_update_changes_only_what_it_speaks_of() {
        let mut n = 0;
        let mut next = || {
            n += 1;
            n
        };
        let mut bar = Bar::default();
        apply(&mut bar, vec![Record { id: 1, icon: Some(pic()), image: None, flags: Some(0) }, Record { id: 2, icon: Some(pic()), image: None, flags: Some(1) }], &mut next);
        let b = &bar.buttons;
        assert!(b[0].presses() && b[0].shows());
        assert!(!b[1].presses() && b[1].disabled() && b[1].shows());
        // the flags alone: the picture stays
        apply(&mut bar, vec![Record { id: 1, icon: None, image: None, flags: Some(8) }], &mut next);
        let b = &bar.buttons;
        assert!(!b[0].shows() && b[0].picture.is_some());
        assert_eq!(b[0].generation, 1);
        // the picture alone: the flags stay
        apply(&mut bar, vec![Record { id: 2, icon: Some(pic()), image: None, flags: None }], &mut next);
        let b = &bar.buttons;
        assert!(b[1].disabled());
        assert_eq!(b[1].generation, 3);
    }

    #[test]
    fn an_update_for_buttons_added_before_the_dock_ran_brings_them_and_seven_is_the_most() {
        let mut bar = Bar::default();
        apply(&mut bar, (0..9).map(|id| Record { id, icon: Some(pic()), image: None, flags: None }).collect(), || 1);
        assert_eq!(bar.buttons.iter().map(|b| b.id).collect::<Vec<_>>(), (0..7).collect::<Vec<_>>());
    }

    #[test]
    fn a_button_takes_its_picture_from_the_image_list_whichever_comes_first() {
        assert_eq!(parse(&block(&[(9, 4, 0, 0)])).unwrap()[0].image, Some(0));
        let other = IconBitmap::new(1, 1, vec![9, 9, 9, 255]).unwrap();
        let record = |image| vec![Record { id: 4, icon: None, image: Some(image), flags: None }];
        let blue = |bar: &Bar| bar.buttons[0].picture.as_ref().map(|p| p.bgra[0]);
        let mut n = 0;
        let mut next = || {
            n += 1;
            n
        };
        // the button first: nothing to show until the list comes
        let mut bar = Bar::default();
        apply(&mut bar, record(1), &mut next);
        assert!(!bar.buttons[0].shows());
        apply_images(&mut bar, vec![Some(pic()), Some(other.clone())], &mut next);
        assert_eq!((blue(&bar), bar.buttons[0].generation), (Some(9), 2));
        // play becomes pause: another number; the same number again is not a new picture
        apply(&mut bar, record(0), &mut next);
        assert_eq!((blue(&bar), bar.buttons[0].generation), (Some(0), 3));
        apply(&mut bar, record(0), &mut next);
        assert_eq!(bar.buttons[0].generation, 3);
        // a number the list does not have shows nothing
        apply(&mut bar, record(7), &mut next);
        assert!(!bar.buttons[0].shows());
    }

    #[test]
    fn a_press_is_the_documented_command() {
        assert_eq!(click_wparam(0x2222), 0x1800_2222);
    }
}
