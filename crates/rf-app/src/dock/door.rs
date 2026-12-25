//! The dock's panels for another program of the user: an add-on (a notch at the top of the screen) that shows the side islands' own
//! row can ask for what a click on one of its symbols does, and read what the row holds now.
//!
//! * ASKING: the dock's pipe takes `open <what>` ([`Door`]): the very click of the island's own symbol, with the user's settings about
//!   it, so nothing can be asked for that a click could not do.
//! * READING: `dock.json` in the settings folder: the pipe's name, the dock's process, the buttons of the right island in the user's order, and the number
//!   on the bell. A count, never a notification's text. Written (off the interface thread) only when it changed.

use std::cell::RefCell;
use std::sync::{LazyLock, Mutex};

use gpui::App;
use rf_win::dock::panel::PanelId;
use rf_win::dock::status_order::Status;

/// What `open <what>` opens.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Door {
    Start,
    Search,
    /// The hidden tray icons (the chevron).
    Tray,
    Status(Status),
    Calendar,
    Notifications,
}

impl Door {
    pub fn parse(what: &str) -> Option<Door> {
        Some(match what.trim() {
            "start" => Door::Start,
            "search" => Door::Search,
            "tray" => Door::Tray,
            "calendar" => Door::Calendar,
            "notifications" => Door::Notifications,
            // (the input language is chosen for the window in front, from the island's own menu)
            other => Door::Status(Status::from_key(other).filter(|s| *s != Status::Language)?),
        })
    }
}

impl Door {
    /// The dock's own panel behind it, where it is always the same one.
    fn panel(self) -> Option<PanelId> {
        match self {
            Door::Start | Door::Search => Some(PanelId::START),
            Door::Tray => Some(super::panel::OVERFLOW),
            Door::Calendar => Some(super::panel::CALENDAR),
            Door::Notifications => Some(super::panel::NOTIFICATIONS),
            Door::Status(Status::Eject) => Some(super::panel::EJECT),
            Door::Status(Status::Network | Status::Volume | Status::Battery) => Some(PanelId::CONTROL_CENTRE),
            Door::Status(_) => None,
        }
    }
}

/// Opens it, or closes it when it is the open one.
pub fn open(door: Door, cx: &mut App) {
    if door.panel().is_some_and(|id| super::sides::just_closed(id, cx)) {
        return;
    }
    match door {
        Door::Start => {
            super::panel::toggle_start_reported(cx);
        }
        Door::Search => {
            super::open_search(cx);
        }
        Door::Tray => super::panel::toggle_overflow(cx),
        Door::Status(which) => super::right::run_status(which, cx),
        Door::Calendar => super::right::open_calendar(super::host::MonId::HOME, cx),
        Door::Notifications => super::right::open_notifications(super::host::MonId::HOME, cx),
    }
}

#[derive(Clone, Debug, Default, PartialEq, serde::Serialize)]
struct Row {
    pipe: String,
    /// The dock's process: another one has heard nothing yet of what the add-on asked for (`sides`).
    pid: u32,
    /// What else this dock can do for the add-on (`sides::start_away`, `door_tray`): an older dock says nothing here.
    knows: &'static [&'static str],
    buttons: Vec<&'static str>,
    notifications: usize,
}

thread_local! {
    static ROW: RefCell<Row> = RefCell::default();
}

/// The right island's buttons as it draws them.
pub fn tell_buttons(shown: &[Status]) {
    let buttons = shown.iter().filter(|s| !matches!(s, Status::Language | Status::ImeMode)).map(|s| s.key()).collect();
    change(|row| row.buttons = buttons);
}

/// The number on the bell; 0 without one.
pub fn tell_count(count: usize) {
    change(|row| row.notifications = count);
}

fn change(f: impl FnOnce(&mut Row)) {
    let changed = ROW.with(|r| {
        let mut row = r.borrow_mut();
        let before = row.clone();
        f(&mut row);
        if row.pipe.is_empty() {
            row.pipe = rf_win::single_instance::pipe_name(super::control::APP);
            row.pid = std::process::id();
            row.knows = &["start", "tray"];
        }
        (*row != before).then(|| row.clone())
    });
    if let Some(row) = changed {
        write(row);
    }
}

/// The writer's own thread, so that two changes in a row land in their order.
fn write(row: Row) {
    static WRITER: LazyLock<Mutex<std::sync::mpsc::Sender<Row>>> = LazyLock::new(|| {
        let (tx, rx) = std::sync::mpsc::channel::<Row>();
        let _ = std::thread::Builder::new().name("dock-row".into()).spawn(move || {
            while let Ok(mut row) = rx.recv() {
                // (only the last of a burst)
                while let Ok(newer) = rx.try_recv() {
                    row = newer;
                }
                if let Err(e) = store(&row) {
                    log::warn!("dock: cannot write dock.json: {e}");
                }
            }
        });
        Mutex::new(tx)
    });
    let _ = WRITER.lock().unwrap_or_else(|p| p.into_inner()).send(row);
}

fn store(row: &Row) -> std::io::Result<()> {
    let Some(dir) = rf_settings::app_dir() else { return Ok(()) };
    // written beside and moved over it: a reader never sees half a file
    let (new, file) = (dir.join("dock.json.new"), dir.join("dock.json"));
    std::fs::write(&new, serde_json::to_vec(row)?)?;
    std::fs::rename(new, file)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_what_the_islands_have_can_be_asked_for() {
        assert_eq!(Door::parse("start"), Some(Door::Start));
        assert_eq!(Door::parse(" battery\r"), Some(Door::Status(Status::Battery)));
        for unknown in ["", "language", "ime-mode", "C:\\Windows", "start now"] {
            assert_eq!(Door::parse(unknown), None, "{unknown}");
        }
    }

    #[test]
    fn the_row_is_told_without_any_text() {
        let row = Row { pipe: "p".into(), pid: 7, knows: &["tray"], buttons: vec!["network", "volume"], notifications: 3 };
        assert_eq!(serde_json::to_string(&row).unwrap(), r#"{"pipe":"p","pid":7,"knows":["tray"],"buttons":["network","volume"],"notifications":3}"#);
    }
}
