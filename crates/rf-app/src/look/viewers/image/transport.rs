use super::*;
use gpui_kit::{assets::IconName as L, component::Icon};
use crate::sequence::Sequence;

#[derive(Clone, Copy, PartialEq)]
enum Mode { Loop, Bounce, Once }

fn advance(i: usize, last: usize, reverse: &mut bool, mode: Mode) -> Option<usize> {
    if mode == Mode::Bounce {
        if i == 0 { *reverse = false; }
        if i == last { *reverse = true; }
        return Some(if *reverse { i - 1 } else { i + 1 });
    }
    if i < last { Some(i + 1) } else if mode == Mode::Loop { Some(0) } else { None }
}

pub(super) struct Transport {
    seq: Sequence,
    // During a slow decode the thumb follows the drag, but the readout belongs to the visible frame.
    displayed: usize,
    mode: Mode,
    reverse: bool,
    playing: bool,
    fps: u32,
    loading: bool,
    tick: Option<Task<()>>,
}

struct Scrub;
impl Render for Scrub {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement { Empty }
}

impl ImageView {
    pub(super) fn find_frames(&mut self, cx: &mut Context<Self>) {
        if !crate::sequence::candidate(&self.path) { return; }
        let path = self.path.clone();
        let scan = cx.background_spawn(async move { crate::sequence::scan(&path) });
        self._tasks.push(cx.spawn(async move |this, cx| {
            if let Some(seq) = scan.await {
                let _ = this.update(cx, |v, cx| {
                    crate::look::trace::mark("sequence transport");
                    v.transport = Some(Transport { displayed: seq.index, seq, mode: Mode::Loop, reverse: false,
                        playing: false, fps: 24, loading: false, tick: None });
                    cx.notify();
                });
            }
        }));
    }

    fn schedule(&mut self, elapsed: Duration, cx: &mut Context<Self>) {
        let Some(t) = &mut self.transport else { return };
        if !t.playing || t.loading { return; }
        let wait = Duration::from_secs_f64(1.0 / t.fps as f64).saturating_sub(elapsed);
        t.tick = Some(cx.spawn(async move |this, cx| {
            cx.background_executor().timer(wait).await;
            let _ = this.update(cx, |v, cx| {
                let Some(t) = &mut v.transport else { return };
                if !t.playing { return; }
                if let Some(i) = advance(t.seq.index, t.seq.frames.len()-1, &mut t.reverse, t.mode) {
                    v.seek_frame(i, cx);
                } else {
                    t.playing = false;
                    cx.notify();
                }
            });
        }));
    }

    fn seek_frame(&mut self, i: usize, cx: &mut Context<Self>) {
        let Some(t) = &mut self.transport else { return };
        t.seq.index = i;
        cx.notify();
        // A fast drag queues only the latest position behind one outstanding decode.
        if t.loading { return; }
        t.loading = true;
        let path = t.seq.frames[i].1.clone();
        let started = Instant::now();
        let side = if self.embedded { PANE_SIDE } else { MAX_SIDE };
        let work = cx.background_spawn(async move {
            let mut decoded = rf_win::look::decode::decode_picture(&path, side)?;
            decoded.frames.truncate(1);
            Ok(ready(decoded))
        });
        self.frame_task = Some(cx.spawn(async move |this, cx| {
            let result = work.await;
            let _ = this.update(cx, |v, cx| {
                let Some(t) = &mut v.transport else { return };
                t.loading = false;
                let wanted = t.seq.index;
                if wanted != i {
                    v.seek_frame(wanted, cx);
                    return;
                }
                if result.is_err() {
                    t.playing = false;
                    for img in v.frames.drain(..) { cx.drop_image(img, None); }
                }
                t.displayed = i;
                v.path = t.seq.frames[i].1.clone();
                v.frame = 0;
                v.loaded(result, None, cx);
                v.schedule(started.elapsed(), cx);
            });
        }));
    }

    fn scrub(&mut self, x: Pixels, b: Bounds<Pixels>, cx: &mut Context<Self>) {
        let Some(t) = &mut self.transport else { return };
        t.playing = false;
        t.tick = None;
        let f = (f32::from(x - b.origin.x) / f32::from(b.size.width).max(1.)).clamp(0., 1.);
        let i = (f * (t.seq.frames.len()-1) as f32).round() as usize;
        if i != t.seq.index { self.seek_frame(i, cx); }
        cx.notify();
    }

    pub(super) fn controls(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let t = self.transport.as_ref()?;
        if matches!(self.state, State::Loading) || self.frames.len() > 1 { return None; }
        let i = t.seq.index;
        let last = t.seq.frames.len()-1;
        let shown = t.displayed;
        let mut label = format!("{}  ·  {}  ·  {}/{}", t.seq.frames[shown].0, t.seq.runs, shown+1, last+1);
        if !t.seq.gaps.is_empty() { label.push_str(&format!("    {} {}", t!("Eksik kareler"), t.seq.gaps)); }
        let bounds = Rc::new(Cell::new(None));
        let bar = bounds.clone();
        let slider = div().id("seq-track").relative().w_full().h(px(20.)).flex().items_center().cursor_pointer()
            .child(canvas(move |b, _, _| bar.set(Some(b)), |_, _, _, _| {}).absolute().size_full())
            .child(div().w_full().h(px(5.)).rounded_full().bg(rgb(0x464b56))
                .child(div().h_full().rounded_full().bg(rgb(0x77caff)).w(relative(i as f32 / last as f32))))
            .child(div().absolute().left(relative(i as f32 / last as f32)).ml(px(-5.)).size(px(11.)).rounded_full().bg(white()))
            .on_mouse_down(MouseButton::Left, cx.listener(move |v, e: &MouseDownEvent, _, cx| {
                if let Some(b) = bounds.get() { v.scrub(e.position.x, b, cx); }
                cx.stop_propagation();
            }))
            .on_drag(Scrub, |_, _, _, cx| cx.new(|_| Scrub))
            .on_drag_move(cx.listener(|v, e: &DragMoveEvent<Scrub>, _, cx| v.scrub(e.event.position.x, e.bounds, cx)));
        let button = |id: &'static str, icon: L, text: String, action: fn(&mut ImageView, &mut Context<ImageView>)| {
            h_flex().id(id).gap_1().px(px(if self.embedded { 4. } else { 8. })).h(px(28.)).rounded_md().bg(rgb(0x323944)).hover(|s| s.bg(rgb(0x465362)))
                .cursor_pointer().child(Icon::new(icon).size(px(15.)).text_color(white()))
                .when(!text.is_empty(), |d| d.child(text)).on_click(cx.listener(move |v, _, _, cx| action(v, cx)))
        };
        let icon = match t.mode { Mode::Loop => L::Repeat, Mode::Bounce => L::ArrowLeftRight, Mode::Once => L::ArrowRightToLine };
        let mode = match t.mode { Mode::Loop => t!("Döngü"), Mode::Bounce => t!("İleri geri"), Mode::Once => t!("Bir kez") };
        let controls = h_flex().gap_1().justify_center()
            .child(button("seq-prev", L::StepBack, String::new(), |v, cx| v.step_frame(false, cx)))
            .child(button("seq-play", if t.playing { L::Pause } else { L::Play }, String::new(), |v, cx| {
                let Some(t) = &mut v.transport else { return };
                t.playing = !t.playing;
                t.tick = None;
                if t.playing && t.mode == Mode::Once && t.seq.index+1 == t.seq.frames.len() {
                    v.seek_frame(0, cx);
                } else { v.schedule(Duration::ZERO, cx); }
                cx.notify();
            }))
            .child(button("seq-next", L::StepForward, String::new(), |v, cx| v.step_frame(true, cx)))
            .child(button("seq-mode", icon, String::new(), |v, cx| {
                if let Some(t) = &mut v.transport {
                    t.mode = match t.mode { Mode::Loop => Mode::Bounce, Mode::Bounce => Mode::Once, Mode::Once => Mode::Loop };
                    t.reverse = false;
                    cx.notify();
                }
            }).aria_label(mode.to_string()))
            .child(button("seq-rate", L::Gauge, format!("{} fps", t.fps), |v, cx| {
                if let Some(t) = &mut v.transport {
                    t.fps = match t.fps { 24 => 25, 25 => 30, 30 => 60, 60 => 6, 6 => 12, _ => 24 };
                    cx.notify();
                }
            }));
        let inset = px(if self.embedded { 0. } else { 8. });
        Some(v_flex().absolute().bottom(inset).left(inset).right(inset).px_3().py_2().rounded_lg()
            .bg(rgba(0x171b22f5)).text_color(white()).text_xs()
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
            .child(div().whitespace_nowrap().text_ellipsis().overflow_hidden()
                .text_color(if t.seq.gaps.is_empty() { rgb(0xb1dfff) } else { rgb(0xffc575) }).child(label))
            .child(slider).child(controls).into_any_element())
    }

    fn step_frame(&mut self, forward: bool, cx: &mut Context<Self>) {
        let Some(t) = &mut self.transport else { return };
        t.playing = false;
        t.tick = None;
        let i = if forward { (t.seq.index+1).min(t.seq.frames.len()-1) } else { t.seq.index.saturating_sub(1) };
        self.seek_frame(i, cx);
    }
}

#[cfg(test)]
mod tests {
    use super::{advance, Mode};
    #[test]
    fn sequence_transport_endpoints() {
        let mut back = false;
        assert_eq!(advance(2,2,&mut back, Mode::Once), None);
        assert_eq!(advance(2,2,&mut back, Mode::Loop), Some(0));
        let mut i = 0;
        for expected in [1,2,1,0,1] {
            i = advance(i,2,&mut back,Mode::Bounce).unwrap();
            assert_eq!(i, expected);
        }
    }
}
