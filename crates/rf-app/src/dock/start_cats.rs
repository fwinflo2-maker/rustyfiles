//! "Tüm uygulamalar" by category (issue 2581: "there is no option to show/group All Apps by category (like the standard Windows 11
//! Start menu category view)"). A child module of `start.rs`: it draws that view's own state and shares its private parts. Which app
//! is in which category, how the groups are made and how the keys walk the cards are `rf_win::dock::startcats`.
//!
//! WHAT IS SEEN, as in Windows 11: cards four across, each a square of its first four apps' icons with the category's name under it. A
//! click on an icon starts the app (its name shows when the pointer rests on it); the right button opens the app menu. A card with more
//! than four apps shows three, and in the fourth place a small square of the next ones: a click there (or on the card's name) opens the
//! whole category over the page, as a pinned folder opens. The "Görünüm" button over the list switches between the cards and the
//! alphabetical list and keeps the choice in the setting `dock_start_categories` (so does its switch in Settings).
//!
//! THE HOME PAGE. With the cards on, the home page is Windows 11's Start: one page that scrolls, the pinned grid at the top, the
//! recommended entries under it and the cards under them (`start_home.rs`, `startpage::scroll_layout`). The arrows run from the pins
//! and the entries on into the cards and back up.
//!
//! KEYBOARD. The arrows walk the cards, Enter opens the card under the cursor; in an open category the arrows walk its apps, Enter
//! starts one (Ctrl+Enter shows it in its folder) and Escape closes it. With the field below the content (the grown panel) Up from the
//! field enters at the cards' last row and Down from it leaves, as the list does.
//!
//! WHAT IT COSTS. The groups are made with the list on the worker thread that sorts it (a few hundred names against a word list, well
//! under a millisecond in a release build), with the use counts read there too; the cards build only the icons they show.

use rf_win::dock::startcats::{self, Category, Group};

use super::*;

/// Space between the cards.
const GAP: f32 = 12.0;
/// A card: four icon places two by two, each `CELL` square.
const CELL: f32 = 50.0;
const ICON: f32 = 32.0;
const CARD_PAD: f32 = 10.0;
const CARD_H: f32 = 2.0 * CELL + 2.0 * CARD_PAD + 4.0;
/// The category's name under its card.
const LABEL_H: f32 = 30.0;
/// The open category's card: tiles across, its padding and its heading.
const OPEN_COLS: usize = 4;
const OPEN_PAD: f32 = 16.0;
const OPEN_HEAD: f32 = 44.0;

/// A category's name in the user's language, as Windows 11 names it.
pub(super) fn label(c: Category) -> &'static str {
	match c {
		Category::Accessibility => t!("Erişilebilirlik"),
		Category::Creativity => t!("Yaratıcılık"),
		Category::DeveloperTools => t!("Geliştirici araçları"),
		Category::Entertainment => t!("Eğlence"),
		Category::Games => t!("Oyunlar"),
		Category::Other => t!("Diğerleri"),
		Category::Productivity => t!("Verimlilik"),
		Category::Social => t!("Sosyal"),
		Category::Utilities => t!("Yardımcı programlar ve araçlar"),
	}
}

/// The groups in the order they are drawn: by their names in the user's language (Windows' order, "Other" among them by its name).
pub(super) fn ordered(mut groups: Vec<Group>, turkish: bool) -> Vec<Group> {
	groups.sort_by(|a, b| startlist::compare(label(a.category), label(b.category), turkish));
	groups
}

impl StartView {
	/// Whether the all-apps part shows the cards now (the setting, and a list to group).
	pub(super) fn cards_shown(&self) -> bool {
		self.categories && !self.cats.is_empty()
	}

	/// Whether the home page is Windows 11's one scrolling page: the pinned grid, "Önerilenler" and the cards under them.
	pub(super) fn cards_home(&self) -> bool {
		self.page == Page::Home && self.cards_shown()
	}

	/// "Görünüm": the cards or the alphabetical list. The choice is the setting `dock_start_categories`, written by this process as
	/// the dock's own menu writes its settings, and handed to the main app so that its open Settings page shows it (issue 2717).
	pub(super) fn set_categories(&mut self, on: bool, window: &mut Window, cx: &mut Context<Self>) {
		if !self.live() || self.categories == on {
			return;
		}
		self.categories = on;
		self.cat_spot = None;
		self.cat_open = None;
		self.cat_app = None;
		self.cursor = None;
		self.spot = None;
		self.list_scroll.scroll_to_item(0, ScrollStrategy::Top);
		self.home_scroll.scroll_to_item(0);
		crate::settings::update(cx, move |s| s.dock_start_categories = on);
		// (the home page of the cards has "Önerilenler" even where the overview of the list leaves it out)
		self.load_recs(cx);
		crate::dock::control::tell_main_app(cx.global::<Settings>());
		self.focus_field(window, cx);
		cx.notify();
	}

	/// The "Görünüm: Kategori" / "Görünüm: Liste" button beside the heading of the all-apps part.
	pub(super) fn view_button(&self, pal: Palette, cx: &mut Context<Self>) -> Stateful<Div> {
		let (hover, pressed) = (pal.hover_fill().hsla(), pal.pressed_fill().hsla());
		let on = self.categories;
		h_flex()
			.id("start-view")
			.h(px(28.))
			.px(px(8.))
			.gap(px(4.))
			.items_center()
			.rounded(px(6.))
			.cursor_pointer()
			.hover(move |s| s.bg(hover))
			.active(move |s| s.bg(pressed))
			.child(div().text_size(px(12.)).child(if on { t!("Görünüm: Kategori") } else { t!("Görünüm: Liste") }))
			.child(Icon::new(if on { L::LayoutDashboard } else { L::List }).size(px(12.)).text_color(pal.text_secondary().hsla()))
			.on_click(cx.listener(move |this, _, window, cx| this.set_categories(!on, window, cx)))
	}

	/// The cards, four across, in a column that scrolls (on the all-apps page, and in the overview of the list).
	pub(super) fn render_cards(&mut self, pal: Palette, theme: ThemePalette, cx: &mut Context<Self>) -> AnyElement {
		let col = v_flex().id("start-cats").w_full().flex_1().min_h_0().overflow_y_scroll().track_scroll(&self.cats_scroll);
		col.children(self.card_rows(pal, theme, cx)).into_any_element()
	}

	/// The rows of cards, four in each, for a column of the caller's (the home page scrolls them with everything above them).
	pub(super) fn card_rows(&mut self, pal: Palette, theme: ThemePalette, cx: &mut Context<Self>) -> Vec<Div> {
		let groups = self.cats.clone();
		let card_w = (page::PANEL_W - 2.0 * PAD - (startcats::COLS - 1) as f32 * GAP) / startcats::COLS as f32;
		let mut rows = Vec::new();
		for (r, line) in groups.chunks(startcats::COLS).enumerate() {
			let mut row = h_flex().flex_shrink_0().gap(px(GAP)).pb(px(GAP));
			for (c, g) in line.iter().enumerate() {
				row = row.child(self.card(r * startcats::COLS + c, g, card_w, pal, theme, cx));
			}
			rows.push(row);
		}
		rows
	}

	/// One category's card: the icons in a soft square, the name under it.
	fn card(&mut self, gi: usize, g: &Group, w: f32, pal: Palette, theme: ThemePalette, cx: &mut Context<Self>) -> Div {
		let (big, small) = startcats::face(&g.apps);
		let (big, small) = (big.to_vec(), small.to_vec());
		let selected = self.cat_spot == Some(gi);
		let hover = pal.hover_fill().hsla();
		let mut cells: Vec<AnyElement> = big.iter().map(|&a| self.card_icon(a, pal, cx)).collect();
		if !small.is_empty() {
			cells.push(self.card_cluster(gi, &small, pal, cx));
		}
		let mut square = v_flex().gap(px(4.));
		let mut it = cells.into_iter();
		for _ in 0..2 {
			let mut line = h_flex().gap(px(4.)).justify_center();
			for _ in 0..2 {
				line = line.child(it.next().unwrap_or_else(|| div().size(px(CELL)).into_any_element()));
			}
			square = square.child(line);
		}
		let name = label(g.category);
		v_flex()
			.w(px(w))
			.flex_shrink_0()
			.items_center()
			.child(
				div()
					.w_full()
					.h(px(CARD_H))
					.flex()
					.items_center()
					.justify_center()
					.rounded(px(8.))
					.bg(pal.field_fill().hsla())
					// (room for the keyboard ring, which is the border's colour)
					.border_2()
					.border_color(if selected { theme.accent } else { transparent_black() })
					.child(square),
			)
			.child(
				div()
					.id(("start-cat-name", gi))
					.h(px(LABEL_H))
					.max_w_full()
					.px(px(6.))
					.flex()
					.items_center()
					.rounded(px(6.))
					.text_size(px(12.))
					.truncate()
					.cursor_pointer()
					.hover(move |s| s.bg(hover))
					.child(name)
					.on_click(cx.listener(move |this, _, _, cx| this.open_category(gi, cx))),
			)
	}

	/// An app's place on a card: its icon, its name as a tooltip; a click starts it, the right button opens its menu.
	fn card_icon(&mut self, a: usize, pal: Palette, cx: &mut Context<Self>) -> AnyElement {
		let Some(app) = self.apps.get(a).cloned() else { return div().size(px(CELL)).into_any_element() };
		let hover = pal.hover_fill().hsla();
		let icon = self.app_picture(&app, ICON, pal, cx);
		let tip: SharedString = app.name.clone().into();
		let (a1, a2) = (app.clone(), app);
		div()
			.id(("start-cat-app", a))
			.size(px(CELL))
			.flex()
			.items_center()
			.justify_center()
			.rounded(px(6.))
			.cursor_pointer()
			.hover(move |s| s.bg(hover))
			.child(icon)
			.tooltip(move |w, cx| gpui_kit::component::tooltip::Tooltip::new(tip.clone()).build(w, cx))
			.on_click(cx.listener(move |this, _, _, cx| {
				if this.click_allowed() {
					this.launch_app(a1.clone(), cx)
				}
			}))
			.on_mouse_down(MouseButton::Right, cx.listener(move |this, ev: &MouseDownEvent, _, cx| {
				cx.stop_propagation();
				this.open_menu(a2.clone(), ev.position, cx)
			}))
			.into_any_element()
	}

	/// The fourth place of a card with more than four apps: the next apps' icons small, two by two. A click opens the category.
	fn card_cluster(&mut self, gi: usize, apps: &[usize], pal: Palette, cx: &mut Context<Self>) -> AnyElement {
		let hover = pal.hover_fill().hsla();
		let mini = (CELL - 2.0 * 6.0 - 3.0) / 2.0;
		let mut pics: Vec<AnyElement> = Vec::new();
		for &a in apps.iter().take(4) {
			if let Some(app) = self.apps.get(a).cloned() {
				pics.push(self.app_picture(&app, mini, pal, cx));
			}
		}
		let mut grid = v_flex().gap(px(3.));
		let mut it = pics.into_iter();
		for _ in 0..2 {
			let mut line = h_flex().gap(px(3.));
			for _ in 0..2 {
				line = line.child(it.next().unwrap_or_else(|| div().size(px(mini)).into_any_element()));
			}
			grid = grid.child(line);
		}
		div()
			.id(("start-cat-more", gi))
			.size(px(CELL))
			.flex()
			.items_center()
			.justify_center()
			.rounded(px(6.))
			.cursor_pointer()
			.hover(move |s| s.bg(hover))
			.child(grid)
			.on_click(cx.listener(move |this, _, _, cx| this.open_category(gi, cx)))
			.into_any_element()
	}

	/// Opens category `gi` over the page (a click on its small square or its name, or Enter on its card).
	pub(super) fn open_category(&mut self, gi: usize, cx: &mut Context<Self>) {
		if !self.live() || gi >= self.cats.len() {
			return;
		}
		self.app_menu = None;
		self.cat_spot = Some(gi);
		self.cat_open = Some(gi);
		self.cat_app = None;
		self.cat_open_scroll.scroll_to_item(0);
		cx.notify();
	}

	pub(super) fn close_category(&mut self, cx: &mut Context<Self>) {
		if self.cat_open.take().is_some() {
			self.cat_app = None;
			self.app_menu = None;
			cx.notify();
		}
	}

	/// The app the keyboard is on in the open category.
	pub(super) fn open_category_app(&self) -> Option<AppEntry> {
		let g = self.cats.get(self.cat_open?)?;
		g.apps.get(self.cat_app?).and_then(|&a| self.apps.get(a)).cloned()
	}

	/// An arrow or page key on the cards (`None`: the keyboard went back to the field). In the overview, Up from the cards' first row
	/// goes to the pinned grid's bottom row, as it does from the list's first app.
	pub(super) fn move_card_cursor(&mut self, mv: Move, field: FieldAt) {
		// Up from the cards' first row climbs to what stands over them on the home page: the recommended entries' last row (the
		// scrolling page of the cards), else the pinned grid's bottom row
		if self.page == Page::Home && mv == Move::Up && self.cat_spot.is_some_and(|i| i < startcats::COLS) {
			let recs = if self.cards_home() { self.rec_shown() } else { 0 };
			let above = if recs > 0 {
				Some(Spot::Rec((recs - 1) / page::REC_COLS * page::REC_COLS))
			} else {
				let end = page::page_range(self.grid_page, self.layout.per_page, self.pin_cells.len()).end;
				end.checked_sub(1).map(|j| Spot::Pin(j / page::COLS * page::COLS))
			};
			if above.is_some() {
				self.spot = above;
				self.cat_spot = None;
				self.scroll_home_to(above);
				return;
			}
		}
		self.cat_spot = startcats::step_grid(field == FieldAt::Bottom, self.cat_spot, mv, self.cats.len(), startcats::COLS);
		if let Some(i) = self.cat_spot {
			if self.cards_home() {
				self.home_scroll.scroll_to_item(self.home_cards_at + i / startcats::COLS);
			} else {
				self.cats_scroll.scroll_to_item(i / startcats::COLS);
			}
		}
	}

	/// The scrolling home page brings the section of `spot` into view (the pinned grid, or the recommended entries).
	pub(super) fn scroll_home_to(&self, spot: Option<Spot>) {
		if !self.cards_home() {
			return;
		}
		match spot {
			Some(Spot::Pin(_)) => self.home_scroll.scroll_to_item(0),
			Some(Spot::Rec(_)) => self.home_scroll.scroll_to_item(2),
			None => {}
		}
	}

	/// An arrow or page key on the scrolling home page of the cards: the pinned grid and the recommended entries as on the home page,
	/// and on from their bottom row into the cards (Up from the cards' first row comes back, `move_card_cursor`). With the field below
	/// the content, Up from the field lands on the cards' last row, the nearest to it.
	pub(super) fn move_home_with_cards(&mut self, mv: Move, field: FieldAt) {
		if self.cat_spot.is_some() {
			self.move_card_cursor(mv, field);
			return;
		}
		if field == FieldAt::Bottom && self.spot.is_none() && matches!(mv, Move::Up | Move::PageUp) {
			self.move_card_cursor(mv, field);
			return;
		}
		let (per, shown, pins) = (self.layout.per_page, self.rec_shown(), self.pin_cells.len());
		// (the bottom of the pins and the recommended entries: where Down has nowhere further to go in them)
		let at_bottom = self.spot.is_some() && page::step_home(self.spot, Move::Down, self.grid_page, per, pins, shown) == self.spot;
		if matches!(mv, Move::Down | Move::PageDown) && (at_bottom || (pins == 0 && shown == 0)) {
			self.spot = None;
			self.move_card_cursor(Move::Down, FieldAt::Top);
			return;
		}
		self.spot = startkeys::home_step(field, self.spot, mv, self.grid_page, per, pins, shown);
		if let Some(Spot::Pin(i)) = self.spot {
			self.grid_page = page::page_of(i, per);
		}
		self.scroll_home_to(self.spot);
	}

	/// The keys while a category is open. True when the key was the category's.
	pub(super) fn category_key(&mut self, key: &str, ctrl: bool, cx: &mut Context<Self>) -> bool {
		let Some(gi) = self.cat_open else { return false };
		let n = self.cats.get(gi).map_or(0, |g| g.apps.len());
		let mv = match key {
			"escape" => {
				self.close_category(cx);
				return true;
			}
			"enter" => {
				if let Some(app) = self.open_category_app() {
					self.activate_app(app, if ctrl { How::ShowInFolder } else { How::Open }, cx);
				}
				return true;
			}
			"left" => Move::Left,
			"right" => Move::Right,
			"up" => Move::Up,
			"down" => Move::Down,
			"pageup" => Move::PageUp,
			"pagedown" => Move::PageDown,
			_ => return false,
		};
		// (inside the open category the arrows never leave it: Escape does)
		self.cat_app = startcats::step_grid(false, self.cat_app, mv, n, OPEN_COLS);
		if let Some(i) = self.cat_app {
			self.cat_open_scroll.scroll_to_item(i / OPEN_COLS);
		}
		cx.notify();
		true
	}

	/// The open category over the page, with a backdrop that closes it on a press outside (as a pinned folder opens over the grid).
	pub(super) fn render_category(&mut self, pal: Palette, view_w: f32, view_h: f32, cx: &mut Context<Self>) -> Vec<AnyElement> {
		let Some(gi) = self.cat_open else { return Vec::new() };
		// (a search typed meanwhile shows its results: the category gives way)
		if !self.query.trim().is_empty() || !self.cards_shown() {
			return Vec::new();
		}
		let Some(group) = self.cats.get(gi).cloned() else { return Vec::new() };
		let (hover, border) = (pal.hover_fill().hsla(), pal.separator().hsla());
		let sel_fill = theme_of(pal).selection;
		let plain = self.popup.as_ref().is_none_or(|g| g.fallback());
		let fill = glass_watch::dock_panel_fill(pal.mix < 0.5, plain);
		let rows = group.apps.len().div_ceil(OPEN_COLS).max(1);
		let w = OPEN_COLS as f32 * CELL_W + 2.0 * OPEN_PAD;
		let room = (view_h - 2.0 * PAD - OPEN_HEAD - 2.0 * OPEN_PAD).max(page::TILE_H);
		let grid_h = (rows as f32 * page::TILE_H).min(room);
		let h = OPEN_HEAD + grid_h + 2.0 * OPEN_PAD;
		let (x, y) = (((view_w - w) / 2.0).max(8.0), ((view_h - h) / 2.5).max(8.0));
		let mut grid = v_flex().id("start-cat-open-apps").w_full().h(px(grid_h)).overflow_y_scroll().track_scroll(&self.cat_open_scroll);
		for (r, line) in group.apps.chunks(OPEN_COLS).enumerate() {
			let mut row = h_flex().h(px(page::TILE_H)).flex_shrink_0();
			for (c, &a) in line.iter().enumerate() {
				let Some(app) = self.apps.get(a).cloned() else { continue };
				let selected = self.cat_app == Some(r * OPEN_COLS + c);
				let icon = self.app_picture(&app, page::TILE_ICON, pal, cx);
				let (a1, a2) = (app.clone(), app.clone());
				row = row.child(
					v_flex()
						.id(("cat-open-app", a))
						.w(px(CELL_W))
						.h(px(page::TILE_H))
						.flex_shrink_0()
						.items_center()
						.pt(px(12.))
						.gap(px(6.))
						.rounded(px(8.))
						.cursor_pointer()
						.when(selected, |d| d.bg(sel_fill))
						.when(!selected, |d| d.hover(move |s| s.bg(hover)))
						.child(icon)
						.child(div().w_full().h(px(30.)).px(px(6.)).text_size(px(12.)).line_height(px(15.)).text_center().line_clamp(2).child(app.name.clone()))
						.on_click(cx.listener(move |this, _, _, cx| {
							if this.click_allowed() {
								this.launch_app(a1.clone(), cx)
							}
						}))
						.on_mouse_down(MouseButton::Right, cx.listener(move |this, ev: &MouseDownEvent, _, cx| {
							cx.stop_propagation();
							this.open_menu(a2.clone(), ev.position, cx)
						})),
				);
			}
			grid = grid.child(row);
		}
		let close = cx.listener(|this: &mut Self, _: &MouseDownEvent, _, cx| {
			cx.stop_propagation();
			this.close_category(cx);
		});
		let close_r = cx.listener(|this: &mut Self, _: &MouseDownEvent, _, cx| {
			cx.stop_propagation();
			this.close_category(cx);
		});
		let backdrop = div().id("start-cat-backdrop").absolute().inset_0().on_mouse_down(MouseButton::Left, close).on_mouse_down(MouseButton::Right, close_r);
		let card = v_flex()
			.id("start-cat-open")
			.absolute()
			.left(px(x))
			.top(px(y))
			.w(px(w))
			.p(px(OPEN_PAD))
			.rounded(theme::RADIUS)
			.bg(fill)
			.border_1()
			.border_color(border)
			.shadow_lg()
			.occlude()
			.on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
			.child(h_flex().h(px(OPEN_HEAD)).flex_shrink_0().items_center().px(px(12.)).text_size(px(15.)).font_weight(FontWeight::SEMIBOLD).child(label(group.category)))
			.child(grid);
		vec![backdrop.into_any_element(), card.into_any_element()]
	}
}

#[cfg(test)]
mod tests {
	use super::{Category, label};

	fn tr_en(s: &'static str) -> &'static str {
		crate::i18n_en::EN.iter().find(|(k, _)| *k == s).map(|(_, v)| *v).unwrap_or_else(|| panic!("no English pair for {s:?}"))
	}

	#[test]
	fn every_category_has_its_own_name_in_both_languages() {
		let names: Vec<&str> = Category::ALL.iter().map(|&c| label(c)).collect();
		let mut unique = names.clone();
		unique.sort_unstable();
		unique.dedup();
		assert_eq!(unique.len(), names.len(), "{names:?}");
		let english: Vec<&str> = names.iter().map(|n| tr_en(n)).collect();
		assert_eq!(english, ["Accessibility", "Creativity", "Developer tools", "Entertainment", "Games", "Other", "Productivity", "Social", "Utilities & tools"]);
	}

	#[test]
	fn the_cards_come_in_the_order_of_their_names() {
		use rf_win::dock::startcats::Group;
		let g = |category| Group { category, apps: vec![0] };
		let got: Vec<Category> = super::ordered(vec![g(Category::Utilities), g(Category::Games), g(Category::Other), g(Category::Accessibility)], false).iter().map(|g| g.category).collect();
		// (in the Turkish source names: Diğerleri, Erişilebilirlik, Oyunlar, Yardımcı programlar ve araçlar)
		assert_eq!(got, [Category::Other, Category::Accessibility, Category::Games, Category::Utilities]);
	}
}
