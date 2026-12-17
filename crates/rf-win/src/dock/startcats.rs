//! The Start panel's "All apps" by category, as Windows 11's Start shows them in its category view (issue 2581: "there is no option to
//! show/group All Apps by category (like the standard Windows 11 Start menu category view)"). Pure: names and ids in, groups out (the
//! view in `rf-app/src/dock/start_home.rs` draws them).
//!
//! WHERE THE CATEGORY COMES FROM. Windows takes it from the Microsoft Store's catalogue and a list Microsoft keeps by program name, on
//! its own servers (learn.microsoft.com, "Customize the Windows 11 Start layout": developers are asked to email Microsoft to be moved).
//! Nothing on the PC holds the result in a form that can be read (the Start menu's caches were looked through on 2026-12-16), and the
//! dock must not ask the network to draw a menu. So the category is worked out here from what the AppsFolder gives for every app: its
//! name and its id (a Store app's AppUserModelID, a program's path under a known folder, a game's `steam://` address). A list of words
//! that name kinds of programs and well-known programs decides; what none of them names is "Other", as in Windows. A system program
//! nobody named (in System32 or the Windows folder, a localized name) is a utility.
//!
//! THE GROUPS follow Windows' view: its nine categories, an app in exactly one of them, and a category with fewer than [`MIN_APPS`]
//! apps folded into "Other" (a card of one or two icons is noise). Inside a category the apps the user starts most come first (Windows
//! says it "highlights frequently used ones"), the rest in the list's alphabetical order. The categories' own order is the view's: it
//! sorts them by their names in the user's language, as Windows does.
//!
//! A CARD shows the first four apps as icons two by two; with more than four the fourth place is a small square of the next four, which
//! opens the whole category ([`face`]).

use super::startkeys::{self, FieldAt};
use super::startlist::Move;
use super::startpage::{self, Spot};
use crate::apps::App;

/// Windows 11's categories of "All apps".
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum Category {
	Accessibility,
	Creativity,
	DeveloperTools,
	Entertainment,
	Games,
	Other,
	Productivity,
	Social,
	Utilities,
}

impl Category {
	pub const ALL: [Category; 9] = [
		Category::Accessibility,
		Category::Creativity,
		Category::DeveloperTools,
		Category::Entertainment,
		Category::Games,
		Category::Other,
		Category::Productivity,
		Category::Social,
		Category::Utilities,
	];

	/// The category's name in Start's pin file, where the user's choices are kept (`startpins::PinFile::categories`).
	pub fn key(self) -> &'static str {
		match self {
			Category::Accessibility => "accessibility",
			Category::Creativity => "creativity",
			Category::DeveloperTools => "developer_tools",
			Category::Entertainment => "entertainment",
			Category::Games => "games",
			Category::Other => "other",
			Category::Productivity => "productivity",
			Category::Social => "social",
			Category::Utilities => "utilities",
		}
	}

	/// The category of a key from the file; `None` for one this version does not know.
	pub fn from_key(key: &str) -> Option<Category> {
		Category::ALL.into_iter().find(|c| c.key() == key)
	}
}

/// A category with fewer apps than this goes into "Other", as in Windows' view.
pub const MIN_APPS: usize = 3;

/// Cards across the panel.
pub const COLS: usize = 4;

/// The words that put an app in a category, tried in the order of [`RULES`]: the first category with a word that the app's name or id
/// has wins. A word matches where a word of the name begins ("magnif" is in "Magnifier"); one written `=word` only as a whole word
/// ("=ea" is the EA app, not "easy"). Punctuation counts as a space ("node js", "on screen keyboard", "7 zip").
///
/// The order matters where a name has words of two categories: accessibility first (Voice access is not "access"), games before the
/// tools (OMEN Gaming Hub), the developer's tools before productivity (Visual Studio Installer is not an installer), creativity before
/// the utilities (DaVinci Control Panels).
const RULES: &[(Category, &[&str])] = &[
	(Category::Accessibility, &[
		"narrator", "magnif", "on screen keyboard", "=osk", "live captions", "livecaptions", "voice access", "voiceaccess",
		"speech recognition", "color filter", "screen reader", "=nvda", "=jaws", "zoomtext", "accessibility",
	]),
	(Category::Games, &[
		"rungameid", "=steam", "epic games", "epicgames", "gog galaxy", "galaxyclient", "xbox", "game bar", "gamingapp", "gaming",
		"games", "=game", "=ea", "electronicarts", "electronic arts", "rockstar", "ubisoft", "uplay", "battle net", "blizzard",
		"riot client", "league of legends", "valorant", "minecraft", "roblox", "solitaire", "mahjong", "minesweeper", "geforce",
		"playnite", "itch io",
	]),
	(Category::DeveloperTools, &[
		"visual studio", "vs code", "vscode", "=git", "github", "gitlab", "python", "pydoc", "node js", "nodejs", "=npm", "powershell",
		"terminal", "command prompt", "=cmd", "docker", "postman", "insomnia", "=wsl", "ubuntu", "debian", "kali linux", "=sql",
		"sql server", "ssms", "database", "unity", "unreal", "godot", "android studio", "intellij", "pycharm", "webstorm", "=rider",
		"clion", "goland", "datagrip", "phpstorm", "rustrover", "jetbrains", "sublime", "notepad++", "=vim", "emacs", "=cursor",
		"windsurf", "=zed", "antigravity", "blend for", "hyper v", "sandbox", "=sdk", "debug", "develop", "native tools", "cross tools",
		"app cert", "application verifier", "=iis", "azure", "cloud sdk", "=aws", "fiddler", "wireshark", "putty", "winscp",
		"filezilla", "mobaxterm", "ruststudio", "=rust", "=java", "=jdk", "eclipse", "netbeans", "xampp", "web server", "codex",
		"windowsterminal",
	]),
	(Category::Creativity, &[
		"paint", "photoshop", "illustrator", "premiere", "after effects", "lightroom", "indesign", "adobe", "blender", "davinci",
		"fairlight", "blackmagic", "inkscape", "inkview", "gimp", "krita", "affinity", "canva", "figma", "clipchamp", "capcut", "=obs",
		"audacity", "fl studio", "ableton", "reaper", "cubase", "kling", "artcraft", "=photos", "photo", "=camera", "windowscamera",
		"sound recorder", "soundrecorder", "windowssoundrecorder", "handbrake", "shotcut", "kdenlive", "screensketch", "snipping",
	]),
	(Category::Entertainment, &[
		"apple tv", "appletv", "itunes", "apple music", "spotify", "netflix", "prime video", "disney", "hulu", "youtube", "twitch", "=vlc",
		"media player", "mediaplayer", "zunemusic", "zunevideo", "mpc hc", "potplayer", "kodi", "=plex", "=music", "movies", "=tidal",
		"deezer", "audible", "=dts", "dolby", "sound unbound",
	]),
	(Category::Social, &[
		"whatsapp", "telegram", "discord", "linkedin", "pinterest", "facebook", "messenger", "instagram", "twitter", "tiktok", "=signal",
		"reddit", "snapchat", "threads", "mastodon", "wechat", "viber", "skype", "bluesky",
	]),
	(Category::Productivity, &[
		"=word", "winword", "excel", "powerpoint", "powerpnt", "outlook", "onenote", "=access", "msaccess", "teams", "to do", "todos",
		"notion", "obsidian", "evernote", "sticky notes", "stickynotes", "whiteboard", "calendar", "=mail", "notepad", "pdf", "acrobat",
		"=zoom", "slack", "chrome", "=edge", "msedge", "firefox", "=brave", "=opera", "vivaldi", "browser", "copilot", "chatgpt", "claude",
		"gemini", "perplexity", "onedrive", "dropbox", "google drive", "icloud", "power automate", "office", "libreoffice", "otter",
		"publisher", "visio", "planner", "trello", "asana", "clickup", "todoist", "=wps", "foxit", "grammarly", "deepl", "translat",
		"ai studio", "phone link", "yourphone", "email", "microsoftstickynotes", "windowsnotepad", "microsoftofficehub",
	]),
	(Category::Utilities, &[
		"calculator", "calc", "=clock", "alarms", "settings", "control panel", "controlpanel", "task manager", "file explorer",
		"explorer", "defender", "security", "firewall", "disk", "drive", "clean", "backup", "back up", "recovery", "restore", "driver",
		"winrar", "7 zip", "=zip", "rufus", "speedtest", "pc manager", "powertoys", "command palette", "system", "services",
		"event viewer", "performance", "resource monitor", "computer management", "odbc", "iscsi", "print", "scanner", "nvidia", "=amd",
		"radeon", "adrenalin", "=hp", "=omen", "logi", "acronis", "remote desktop", "quick assist", "=run", "character map", "charmap",
		"=xps", "memory diagnostic", "steps recorder", "windows tools", "administrative tools", "active directory", "adsi", "policy",
		"component services", "server manager", "task scheduler", "monitor", "calibration", "frameview", "update", "installer",
		"download", "ccleaner", "cpu z", "hwinfo", "afterburner", "rainmeter", "everything", "rustyfiles", "files", "file manager",
		"total commander", "feedback hub", "get help", "get started", "=family", "click to do", "light studio", "energy star",
		"diagnostic", "privacy", "=lg", "keyboard", "mouse", "=vpn", "wi fi", "bluetooth", "=hdr", "store", "regedit", "registry",
		"windows backup",
		// the ids of Windows' own Store apps, for their names in other languages ("Hesap Makinesi" is Microsoft.WindowsCalculator)
		"windowscalculator", "windowsalarms", "windowsstore", "windowsfeedbackhub", "gethelp", "sechealthui", "immersivecontrolpanel",
		"remotedesktop", "rundialog", "administrativetools", "quickassist", "microsoftpcmanager", "windowshdrcalibration",
	]),
];

/// The AppsFolder's ids of programs in System32, SysWOW64 and the Windows folder begin with these known-folder ids
/// (FOLDERID_System, FOLDERID_SystemX86, FOLDERID_Windows): Windows' own tools, whatever their names are in the user's language.
const SYSTEM_FOLDERS: &[&str] = &["{1ac14e77-02e7-4e5d-b744-2eb1ae5198b7}", "{d65231b0-b2f1-4857-a4ce-a8e7c6ea7d27}", "{f38bf404-1d43-42f2-9305-67de0b28fc23}"];

/// Lower case, every run of characters that are not letters or digits (or the `+` and `#` of names like Notepad++ and C#) one space,
/// with a space before and after, so that " word" finds the start of a word and " word " a whole one.
fn words(s: &str) -> String {
	let mut out = String::with_capacity(s.len() + 2);
	out.push(' ');
	for c in s.chars().flat_map(char::to_lowercase) {
		if c.is_alphanumeric() || c == '+' || c == '#' {
			out.push(c);
		} else if !out.ends_with(' ') {
			out.push(' ');
		}
	}
	if !out.ends_with(' ') {
		out.push(' ');
	}
	out
}

/// Whether the prepared text (`words`) has the rule word `w` (see [`RULES`]). (No allocation: it runs for every app and every word.)
fn has(text: &str, w: &str) -> bool {
	let (w, whole) = match w.strip_prefix('=') {
		Some(rest) => (rest, true),
		None => (w, false),
	};
	text.match_indices(w).any(|(i, _)| text[..i].ends_with(' ') && (!whole || text[i + w.len()..].starts_with(' ')))
}

/// The category of an app from its name and its AppsFolder id.
pub fn classify(name: &str, id: &str) -> Category {
	let (name_w, id_w) = (words(name), words(id));
	for (cat, list) in RULES {
		if list.iter().any(|w| has(&name_w, w) || has(&id_w, w)) {
			return *cat;
		}
	}
	let id_l = id.to_ascii_lowercase();
	if SYSTEM_FOLDERS.iter().any(|f| id_l.starts_with(f)) || id_l.contains("\\administrative tools\\") {
		return Category::Utilities;
	}
	Category::Other
}

/// One category's card: its apps, as indexes into the list the groups were made from.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Group {
	pub category: Category,
	pub apps: Vec<usize>,
}

/// The apps grouped by category. `apps` is the alphabetical list; `uses` says how much the user starts an app (0: never, or not
/// known); `chosen` is the category the user moved an app to ("Kategoriye taşı"), if any, which wins over [`classify`]. A category
/// with fewer than [`MIN_APPS`] apps joins "Other", unless the user put an app in it: a card the user asked for does not vanish. Inside
/// a group the apps used most come first and equals keep the list's order. The groups come in [`Category::ALL`]'s order (the view sorts
/// them by their names in the user's language), empty ones left out.
pub fn groups(apps: &[App], uses: impl Fn(&App) -> u32, chosen: impl Fn(&App) -> Option<Category>) -> Vec<Group> {
	let mut by: Vec<Vec<usize>> = vec![Vec::new(); Category::ALL.len()];
	let mut asked = [false; Category::ALL.len()];
	let slot = |c: Category| Category::ALL.iter().position(|x| *x == c).unwrap_or(0);
	for (i, a) in apps.iter().enumerate() {
		let s = match chosen(a) {
			Some(c) => {
				asked[slot(c)] = true;
				slot(c)
			}
			None => slot(classify(&a.name, &a.id)),
		};
		by[s].push(i);
	}
	let other = slot(Category::Other);
	for s in 0..by.len() {
		if s != other && !asked[s] && !by[s].is_empty() && by[s].len() < MIN_APPS {
			let moved = std::mem::take(&mut by[s]);
			by[other].extend(moved);
		}
	}
	// (the apps folded into "Other" were appended after its own: back into the list's order before the use is weighed)
	by[other].sort_unstable();
	Category::ALL
		.iter()
		.zip(by)
		.filter(|(_, v)| !v.is_empty())
		.map(|(c, mut v)| {
			// a stable sort: apps used the same keep the alphabetical order
			v.sort_by_key(|&i| std::cmp::Reverse(uses(&apps[i])));
			Group { category: *c, apps: v }
		})
		.collect()
}

/// What a card shows of its apps: the large icons, and the apps of the small square in the fourth place (empty when the card has
/// four apps or fewer: then all of them are large icons). The small square opens the whole category.
pub fn face(apps: &[usize]) -> (&[usize], &[usize]) {
	if apps.len() <= 4 {
		(apps, &[])
	} else {
		(&apps[..3], &apps[3..apps.len().min(7)])
	}
}

/// Where the keyboard is on the home page of the cards (Windows 11's scrolling Start: the pinned grid, the recommended entries, then
/// the category cards).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum HomeAt {
    /// In the search field.
    Field,
    /// On a pinned tile or a recommended entry (the home page's own cursor).
    Spot(Spot),
    /// On a category card.
    Card(usize),
}

/// What the home page of the cards holds, for [`home_step`]: the pinned grid's page and its size, how many pins, how many recommended
/// entries are drawn, how many cards.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct HomeShape {
    pub page: usize,
    pub per_page: usize,
    pub pins: usize,
    pub recs: usize,
    pub cards: usize,
}

/// Where an arrow or page key leads on the home page of the cards, for a field at `field`. The pinned grid and the recommended entries
/// move as on the ordinary home page (`startkeys::home_step`); Down from their bottom row goes on into the cards, and Up from the cards'
/// first row comes back to the row above them (the recommended entries' last row, else the grid's bottom row). In the cards the moves
/// are [`step_grid`]'s. With the field below the content, Up from the field lands on the cards' last row (what is nearest to it) and
/// Down from that row goes back to the field.
pub fn home_step(field: FieldAt, at: HomeAt, mv: Move, s: HomeShape) -> HomeAt {
    let below = field == FieldAt::Bottom;
    let card = |c: Option<usize>| c.map_or(HomeAt::Field, HomeAt::Card);
    let spot = |sp: Option<Spot>| sp.map_or(HomeAt::Field, HomeAt::Spot);
    match at {
        HomeAt::Card(i) => {
            if mv == Move::Up && i < COLS {
                let above = if s.recs > 0 {
                    Some(Spot::Rec((s.recs - 1) / startpage::REC_COLS * startpage::REC_COLS))
                } else {
                    let end = startpage::page_range(s.page, s.per_page, s.pins).end;
                    end.checked_sub(1).map(|j| Spot::Pin(j / startpage::COLS * startpage::COLS))
                };
                if let Some(a) = above {
                    return HomeAt::Spot(a);
                }
            }
            card(step_grid(below, Some(i), mv, s.cards, COLS))
        }
        HomeAt::Field => {
            if s.cards > 0 && ((below && matches!(mv, Move::Up | Move::PageUp)) || (s.pins == 0 && s.recs == 0 && matches!(mv, Move::Down | Move::Right | Move::PageDown))) {
                return card(step_grid(below, None, mv, s.cards, COLS));
            }
            spot(startkeys::home_step(field, None, mv, s.page, s.per_page, s.pins, s.recs))
        }
        HomeAt::Spot(sp) => {
            let at_bottom = startpage::step_home(Some(sp), Move::Down, s.page, s.per_page, s.pins, s.recs) == Some(sp);
            if s.cards > 0 && at_bottom && matches!(mv, Move::Down | Move::PageDown) {
                return HomeAt::Card(0);
            }
            spot(startkeys::home_step(field, Some(sp), mv, s.page, s.per_page, s.pins, s.recs))
        }
    }
}

/// The keyboard cursor after an arrow or page key in a grid of `n` cells, `cols` across (the category cards, or the apps of an open
/// category). `field_below`: the search field stands under the content (the panel grown out of its island, `startkeys`). `None` is
/// "the keyboard is in the field".
///
/// From the field Down, Right and Page Down land on the first cell; with the field below, Up and Page Up land on the first cell of the
/// last row (the one nearest to the field). Inside the grid the arrows move by cells and rows and stop at the edges, except that Down
/// on the last row goes back to a field below. Page keys move by four rows.
pub fn step_grid(field_below: bool, cur: Option<usize>, mv: Move, n: usize, cols: usize) -> Option<usize> {
	if n == 0 {
		return None;
	}
	let cols = cols.max(1);
	let last_row_start = (n - 1) / cols * cols;
	let Some(i) = cur else {
		return match mv {
			Move::Down | Move::Right | Move::PageDown => Some(0),
			Move::Up | Move::PageUp if field_below => Some(last_row_start),
			_ => None,
		};
	};
	let i = i.min(n - 1);
	let page = 4 * cols;
	Some(match mv {
		Move::Left => i.saturating_sub(1),
		Move::Right => (i + 1).min(n - 1),
		Move::Up => i.checked_sub(cols).unwrap_or(i),
		Move::PageUp => i.checked_sub(page).unwrap_or(i % cols),
		Move::Down if i >= last_row_start => return if field_below { None } else { Some(i) },
		// (a partial last row: the cell above its end moves to its last cell)
		Move::Down => (i + cols).min(n - 1),
		Move::PageDown => {
			let to = i + page;
			if to < n { to } else { (last_row_start + i % cols).min(n - 1) }
		}
	})
}

#[cfg(test)]
mod tests {
	use super::*;

	fn app(name: &str, id: &str) -> App {
		App { name: name.into(), id: id.into() }
	}

	/// Names and ids as the AppsFolder gives them on a real Windows 11 PC (2026-12-16), with the category Windows' own view or a person
	/// would give them.
	#[test]
	fn real_apps_land_where_windows_puts_them() {
		let cases: &[(&str, &str, Category)] = &[
			("Narrator", "{1AC14E77-02E7-4E5D-B744-2EB1AE5198B7}\\narrator.exe", Category::Accessibility),
			("Magnifier", "{1AC14E77-02E7-4E5D-B744-2EB1AE5198B7}\\magnify.exe", Category::Accessibility),
			("On-Screen Keyboard", "{1AC14E77-02E7-4E5D-B744-2EB1AE5198B7}\\osk.exe", Category::Accessibility),
			("Voice access", "{1AC14E77-02E7-4E5D-B744-2EB1AE5198B7}\\voiceaccess.exe", Category::Accessibility),
			("Live captions", "{1AC14E77-02E7-4E5D-B744-2EB1AE5198B7}\\LiveCaptions.exe", Category::Accessibility),
			("DaVinci Resolve", "{6D809377-6AF0-444B-8957-A3773F02200E}\\Blackmagic Design\\DaVinci Resolve\\Resolve.exe", Category::Creativity),
			("Blender 5.3", "{6D809377-6AF0-444B-8957-A3773F02200E}\\Blender Foundation\\Blender 5.3\\blender-launcher.exe", Category::Creativity),
			("Microsoft Clipchamp", "Clipchamp.Clipchamp_yxz26nhyzhsrt!App", Category::Creativity),
			("Paint", "Microsoft.Paint_8wekyb3d8bbwe!App", Category::Creativity),
			("OBS Studio", "{6D809377-6AF0-444B-8957-A3773F02200E}\\obs-studio\\bin\\64bit\\obs64.exe", Category::Creativity),
			("Blend for Visual Studio", "Blend.52c51627", Category::DeveloperTools),
			("ChatGPT", "OpenAI.Codex_2p2nqsd0c76g0!App", Category::DeveloperTools),
			("Docker Desktop", "Docker.DockerForWindows.Settings", Category::DeveloperTools),
			("GitHub Desktop", "com.squirrel.GitHubDesktop.GitHubDesktop", Category::DeveloperTools),
			("Git Bash", "Microsoft.AutoGenerated.{0FDD9C6B-656B-0F1F-AB08-B1CDBB7067B3}", Category::DeveloperTools),
			("Visual Studio Installer", "Microsoft.VisualStudio.Installer", Category::DeveloperTools),
			("Node.js", "{6D809377-6AF0-444B-8957-A3773F02200E}\\nodejs\\node.exe", Category::DeveloperTools),
			("Terminal", "Microsoft.WindowsTerminal_8wekyb3d8bbwe!App", Category::DeveloperTools),
			("Command Prompt", "{1AC14E77-02E7-4E5D-B744-2EB1AE5198B7}\\cmd.exe", Category::DeveloperTools),
			("Windows Sandbox", "Microsoft.Windows.Containers.Sandbox", Category::DeveloperTools),
			("Notepad++", "{6D809377-6AF0-444B-8957-A3773F02200E}\\Notepad++\\notepad++.exe", Category::DeveloperTools),
			("Apple TV", "AppleInc.AppleTVWin_nzyj5cx40ttqa!App", Category::Entertainment),
			("DTS Sound Unbound", "DTSInc.DTSSoundUnbound_t5j2fzbtdg37r!App", Category::Entertainment),
			("Media Player", "Microsoft.ZuneMusic_8wekyb3d8bbwe!Microsoft.ZuneMusic", Category::Entertainment),
			("VLC media player", "{6D809377-6AF0-444B-8957-A3773F02200E}\\VideoLAN\\VLC\\vlc.exe", Category::Entertainment),
			("EA", "ElectronicArts.EADesktop", Category::Games),
			("Rockstar Games Launcher", "{6D809377-6AF0-444B-8957-A3773F02200E}\\Rockstar Games\\Launcher\\Launcher.exe", Category::Games),
			("Epic Games Launcher", "D:\\Program Files (x86)\\Epic Games\\Launcher\\Portal\\Binaries\\Win32\\EpicGamesLauncher.exe", Category::Games),
			("Injustice™ 2", "steam://rungameid/627270", Category::Games),
			("XBOX", "Microsoft.GamingApp_8wekyb3d8bbwe!Microsoft.Xbox.App", Category::Games),
			("OMEN Gaming Hub", "AD2F1837.OMENCommandCenter_v10z8vjag6ke6!AD2F1837.OMENCommandCenter", Category::Games),
			("Access", "Microsoft.Office.MSACCESS.EXE.15", Category::Productivity),
			("Brave", "Brave.PB6XE45UM42WNNKML5CZKJVJLY", Category::Productivity),
			("Word", "Microsoft.Office.WINWORD.EXE.15", Category::Productivity),
			("Obsidian", "md.obsidian", Category::Productivity),
			("Microsoft Edge", "MSEdge", Category::Productivity),
			("LinkedIn", "7EE7776C.LinkedInforWindows_w1wdnht996qgy!App", Category::Social),
			("Pinterest", "1424566A.147190DF3DE79_5byw4zywtsh80!App", Category::Social),
			("WhatsApp", "5319275A.WhatsAppDesktop_cv1g1gvanyjgm!App", Category::Social),
			("Calculator", "Microsoft.WindowsCalculator_8wekyb3d8bbwe!App", Category::Utilities),
			("Clock", "Microsoft.WindowsAlarms_8wekyb3d8bbwe!App", Category::Utilities),
			("AMD Software꞉ Adrenalin Edition", "CNEventWindowClass", Category::Utilities),
			("WinRAR", "{6D809377-6AF0-444B-8957-A3773F02200E}\\WinRAR\\WinRAR.exe", Category::Utilities),
			("Microsoft Defender", "Microsoft.6365217CE6EB4_8wekyb3d8bbwe!App", Category::Utilities),
			("rustyfiles", "velopack.rustyfiles", Category::Utilities),
			("Booking.com", "Microsoft.AutoGenerated.{AFB722CE-AAC1-7080-3978-89D6731F3738}", Category::Other),
			("Chronoportals", "chronoportals.com-50B13FF9_jpy0t04q2jzn4!App", Category::Other),
		];
		let wrong: Vec<String> = cases
			.iter()
			.filter(|(n, id, want)| classify(n, id) != *want)
			.map(|(n, id, want)| format!("{n}: {:?}, wanted {want:?}", classify(n, id)))
			.collect();
		assert!(wrong.is_empty(), "{wrong:#?}");
	}

	#[test]
	fn a_word_matches_where_a_word_begins_and_a_short_one_only_whole() {
		// "obs" is OBS Studio, not Obsidian; "ea" is the EA app, not a word that begins with it
		assert_eq!(classify("OBS", ""), Category::Creativity);
		assert_eq!(classify("Easy Notes Keeper", "x.y"), Category::Other);
		assert_eq!(classify("EA", "x.y"), Category::Games);
		// "access" alone is the database, "Voice access" an aid
		assert_eq!(classify("Voice access", ""), Category::Accessibility);
		// inside a word nothing matches: "Bookpainter" is not Paint
		assert_eq!(classify("Bookpainter", "a.b"), Category::Other);
	}

	#[test]
	fn a_windows_tool_with_a_name_in_another_language_is_a_utility() {
		// the Turkish names of Disk Management's helpers and the like: no rule word, but they live in System32 or the Windows folder
		assert_eq!(classify("Bilgisayar Yönetimi", "{1AC14E77-02E7-4E5D-B744-2EB1AE5198B7}\\compmgmt.msc"), Category::Utilities);
		assert_eq!(classify("Kayıt Defteri Düzenleyicisi", "{F38BF404-1D43-42F2-9305-67DE0B28FC23}\\regedit.exe"), Category::Utilities);
		// and a localized aid is still found by its program
		assert_eq!(classify("Ekran Okuyucusu", "{1AC14E77-02E7-4E5D-B744-2EB1AE5198B7}\\narrator.exe"), Category::Accessibility);
		assert_eq!(classify("Hesap Makinesi", "Microsoft.WindowsCalculator_8wekyb3d8bbwe!App"), Category::Utilities);
		// a program of the user's own in Program Files is not
		assert_eq!(classify("Payroll Desk", "{6D809377-6AF0-444B-8957-A3773F02200E}\\Payroll\\payroll.exe"), Category::Other);
	}

	#[test]
	fn a_category_with_fewer_than_three_apps_joins_other() {
		let apps = vec![
			app("Calculator", "Microsoft.WindowsCalculator_8wekyb3d8bbwe!App"),
			app("Clock", "Microsoft.WindowsAlarms_8wekyb3d8bbwe!App"),
			app("LinkedIn", "7EE7776C.LinkedInforWindows_w1wdnht996qgy!App"),
			app("Pinterest", "1424566A.147190DF3DE79_5byw4zywtsh80!App"),
			app("WhatsApp", "5319275A.WhatsAppDesktop_cv1g1gvanyjgm!App"),
			app("WinRAR", "{6D809377-6AF0-444B-8957-A3773F02200E}\\WinRAR\\WinRAR.exe"),
			app("Xylophone Tutor", "a.b"),
			app("Spotify", "SpotifyAB.SpotifyMusic_zpdnekdrzrea0!Spotify"),
		];
		let g = groups(&apps, |_| 0, |_| None);
		let cats: Vec<Category> = g.iter().map(|g| g.category).collect();
		assert_eq!(cats, [Category::Other, Category::Social, Category::Utilities], "one entertainment app is no card of its own");
		let other = &g[0];
		assert_eq!(other.apps, [6, 7], "the unknown app and the lone player, in the list's order");
		assert_eq!(g[1].apps, [2, 3, 4]);
		assert_eq!(g[2].apps, [0, 1, 5]);
		// every app is in exactly one group
		let mut all: Vec<usize> = g.iter().flat_map(|g| g.apps.clone()).collect();
		all.sort_unstable();
		assert_eq!(all, (0..apps.len()).collect::<Vec<_>>());
	}

	#[test]
	fn the_apps_used_most_come_first_and_equals_keep_the_alphabet() {
		let apps = vec![
			app("Calculator", "Microsoft.WindowsCalculator_8wekyb3d8bbwe!App"),
			app("Clock", "Microsoft.WindowsAlarms_8wekyb3d8bbwe!App"),
			app("Speedtest", "Ookla.SpeedtestbyOokla_43tkc6nmykmb6!App"),
			app("WinRAR", "{6D809377-6AF0-444B-8957-A3773F02200E}\\WinRAR\\WinRAR.exe"),
		];
		let g = groups(
			&apps,
			|a| match a.name.as_str() {
				"WinRAR" => 9,
				"Clock" => 2,
				_ => 0,
			},
			|_| None,
		);
		assert_eq!(g.len(), 1);
		assert_eq!(g[0].apps, [3, 1, 0, 2]);
	}

	#[test]
	fn nothing_to_group_gives_no_cards() {
		assert!(groups(&[], |_| 0, |_| None).is_empty());
	}

	#[test]
	fn the_users_choice_wins_and_keeps_its_card_even_when_small() {
		let apps = vec![
			app("Calculator", "Microsoft.WindowsCalculator_8wekyb3d8bbwe!App"),
			app("Clock", "Microsoft.WindowsAlarms_8wekyb3d8bbwe!App"),
			app("Speedtest", "Ookla.SpeedtestbyOokla_43tkc6nmykmb6!App"),
			app("WinRAR", "{6D809377-6AF0-444B-8957-A3773F02200E}\\WinRAR\\WinRAR.exe"),
			app("Payroll Desk", "a.b"),
		];
		// the user moved Payroll Desk to Productivity: a card of one app, kept because it was asked for
		let g = groups(&apps, |_| 0, |a| (a.name == "Payroll Desk").then_some(Category::Productivity));
		let cats: Vec<Category> = g.iter().map(|g| g.category).collect();
		assert_eq!(cats, [Category::Productivity, Category::Utilities]);
		assert_eq!(g[0].apps, [4]);
		// moving a utility out leaves three: still a card
		let g = groups(&apps, |_| 0, |a| (a.name == "WinRAR").then_some(Category::Other));
		assert_eq!(g.iter().map(|g| (g.category, g.apps.len())).collect::<Vec<_>>(), [(Category::Other, 2), (Category::Utilities, 3)]);
	}

	#[test]
	fn every_category_has_a_key_that_reads_back() {
		for c in Category::ALL {
			assert_eq!(Category::from_key(c.key()), Some(c));
		}
		assert_eq!(Category::from_key("knitting"), None);
	}

	// ---- the home page of the cards

	/// Two rows of pins (ten), two recommended entries in one row, nine cards.
	const SHAPE: HomeShape = HomeShape { page: 0, per_page: 18, pins: 10, recs: 2, cards: 9 };

	#[test]
	fn down_runs_from_the_pins_through_the_recommended_entries_into_the_cards() {
		let mut at = HomeAt::Field;
		let mut path = Vec::new();
		for _ in 0..5 {
			at = home_step(FieldAt::Top, at, Move::Down, SHAPE);
			path.push(at);
		}
		assert_eq!(path, [HomeAt::Spot(Spot::Pin(0)), HomeAt::Spot(Spot::Pin(6)), HomeAt::Spot(Spot::Rec(0)), HomeAt::Card(0), HomeAt::Card(4)]);
		// without recommended entries the pins lead straight into the cards
		let no_recs = HomeShape { recs: 0, ..SHAPE };
		assert_eq!(home_step(FieldAt::Top, HomeAt::Spot(Spot::Pin(7)), Move::Down, no_recs), HomeAt::Card(0));
		// with nothing above the cards, Down from the field lands on the first card
		let bare = HomeShape { pins: 0, recs: 0, ..SHAPE };
		assert_eq!(home_step(FieldAt::Top, HomeAt::Field, Move::Down, bare), HomeAt::Card(0));
		// and with no cards the home page is the ordinary one
		let none = HomeShape { cards: 0, ..SHAPE };
		assert_eq!(home_step(FieldAt::Top, HomeAt::Spot(Spot::Rec(0)), Move::Down, none), HomeAt::Spot(Spot::Rec(0)));
	}

	#[test]
	fn up_from_the_cards_first_row_comes_back_to_the_row_above_them() {
		assert_eq!(home_step(FieldAt::Top, HomeAt::Card(2), Move::Up, SHAPE), HomeAt::Spot(Spot::Rec(0)));
		let no_recs = HomeShape { recs: 0, ..SHAPE };
		assert_eq!(home_step(FieldAt::Top, HomeAt::Card(2), Move::Up, no_recs), HomeAt::Spot(Spot::Pin(6)), "the grid's bottom row");
		// a second page of pins: its bottom row (pins 18..20 on a page of eighteen)
		let two_pages = HomeShape { page: 1, pins: 20, recs: 0, ..SHAPE };
		assert_eq!(home_step(FieldAt::Top, HomeAt::Card(0), Move::Up, two_pages), HomeAt::Spot(Spot::Pin(18)));
		// nothing above: the cards keep the cursor
		let bare = HomeShape { pins: 0, recs: 0, ..SHAPE };
		assert_eq!(home_step(FieldAt::Top, HomeAt::Card(1), Move::Up, bare), HomeAt::Card(1));
		// inside the cards the moves are the grid's
		assert_eq!(home_step(FieldAt::Top, HomeAt::Card(5), Move::Up, SHAPE), HomeAt::Card(1));
		assert_eq!(home_step(FieldAt::Top, HomeAt::Card(3), Move::Right, SHAPE), HomeAt::Card(4));
	}

	#[test]
	fn with_the_field_below_up_enters_at_the_cards_and_down_from_their_last_row_leaves() {
		assert_eq!(home_step(FieldAt::Bottom, HomeAt::Field, Move::Up, SHAPE), HomeAt::Card(8));
		assert_eq!(home_step(FieldAt::Bottom, HomeAt::Card(8), Move::Down, SHAPE), HomeAt::Field);
		// Down from the field still enters at the top, and Down at the bottom of the pins still goes on into the cards
		assert_eq!(home_step(FieldAt::Bottom, HomeAt::Field, Move::Down, SHAPE), HomeAt::Spot(Spot::Pin(0)));
		assert_eq!(home_step(FieldAt::Bottom, HomeAt::Spot(Spot::Rec(1)), Move::Down, SHAPE), HomeAt::Card(0));
	}

	#[test]
	fn a_card_of_four_shows_four_icons_and_a_bigger_one_three_and_a_small_square() {
		assert_eq!(face(&[1, 2]), (&[1, 2][..], &[][..]));
		assert_eq!(face(&[1, 2, 3, 4]), (&[1, 2, 3, 4][..], &[][..]));
		assert_eq!(face(&[1, 2, 3, 4, 5]), (&[1, 2, 3][..], &[4, 5][..]));
		assert_eq!(face(&[1, 2, 3, 4, 5, 6, 7, 8, 9]), (&[1, 2, 3][..], &[4, 5, 6, 7][..]), "the small square holds four");
	}

	#[test]
	fn the_cards_are_walked_by_cells_and_rows() {
		// nine cards, four across: rows 0..4, 4..8, 8
		assert_eq!(step_grid(false, None, Move::Down, 9, 4), Some(0));
		assert_eq!(step_grid(false, None, Move::Right, 9, 4), Some(0));
		assert_eq!(step_grid(false, None, Move::Up, 9, 4), None, "nothing above a field on top");
		assert_eq!(step_grid(false, Some(1), Move::Down, 9, 4), Some(5));
		assert_eq!(step_grid(false, Some(5), Move::Down, 9, 4), Some(8), "under a partial last row: its last card");
		assert_eq!(step_grid(false, Some(8), Move::Down, 9, 4), Some(8), "the bottom row stays with the field on top");
		assert_eq!(step_grid(false, Some(5), Move::Up, 9, 4), Some(1));
		assert_eq!(step_grid(false, Some(1), Move::Up, 9, 4), Some(1));
		assert_eq!(step_grid(false, Some(3), Move::Right, 9, 4), Some(4), "right runs on into the next row");
		assert_eq!(step_grid(false, Some(0), Move::Left, 9, 4), Some(0));
		assert_eq!(step_grid(false, Some(8), Move::Right, 9, 4), Some(8));
		// a cursor beyond a grid that shrank is pulled back
		assert_eq!(step_grid(false, Some(20), Move::Left, 9, 4), Some(7));
		assert_eq!(step_grid(false, Some(0), Move::Down, 0, 4), None);
	}

	#[test]
	fn with_the_field_below_up_enters_at_the_last_row_and_down_from_it_leaves() {
		assert_eq!(step_grid(true, None, Move::Up, 9, 4), Some(8));
		assert_eq!(step_grid(true, None, Move::PageUp, 6, 4), Some(4));
		assert_eq!(step_grid(true, None, Move::Down, 9, 4), Some(0), "a key that used to enter still does");
		assert_eq!(step_grid(true, Some(8), Move::Down, 9, 4), None);
		assert_eq!(step_grid(true, Some(6), Move::Down, 9, 4), Some(8));
	}

	#[test]
	fn page_keys_jump_four_rows_and_stop_in_the_same_column_at_the_ends() {
		// forty apps, four across: ten rows
		assert_eq!(step_grid(false, Some(1), Move::PageDown, 40, 4), Some(17));
		assert_eq!(step_grid(false, Some(33), Move::PageDown, 40, 4), Some(37));
		assert_eq!(step_grid(false, Some(37), Move::PageUp, 40, 4), Some(21));
		assert_eq!(step_grid(false, Some(6), Move::PageUp, 40, 4), Some(2));
	}
}
