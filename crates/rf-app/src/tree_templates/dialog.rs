//! The folder-tree template dialogs: filling in a template's `[variables]` and creating its
//! tree in the current folder, or saving the current folder as a new template.

use std::cell::RefCell;
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::sync::{Arc, Mutex};

use gpui::*;
use rf_ui::input::{InputEvent, InputState};
use rf_ui::v_flex;
use rf_core::tree_templates::{self as core_tpl, ConflictPolicy, TemplateNode};

use crate::prompt::{Body, Button, Kind, text_box};
use crate::t;
use crate::theme::Palette;

/// One input per variable, drawn under the dialog's message.
struct VarsForm {
    fields: Vec<(String, Entity<InputState>)>,
    focus: FocusHandle,
    _subs: Vec<Subscription>,
}

impl Render for VarsForm {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let p = Palette::for_window(window);
        let mut list = v_flex().w_full().gap_2().track_focus(&self.focus);
        for (name, input) in &self.fields {
            let focused = input.read(cx).focus_handle(cx).is_focused(window);
            let border = if focused { p.accent } else { p.border };
            list = list.child(
                v_flex()
                    .w_full()
                    .gap_1()
                    .child(div().text_xs().text_color(p.text_secondary).child(format!("[{name}]")))
                    .child(div().w_full().child(text_box(input, false, None, border, &p))),
            );
        }
        list
    }
}

fn vars_body(vars: Vec<String>, made: Rc<RefCell<Vec<(String, Entity<InputState>)>>>) -> crate::prompt::MakeBody {
    Box::new(move |submit, window, cx| {
        let fields: Vec<(String, Entity<InputState>)> = vars
            .iter()
            .map(|v| (v.clone(), cx.new(|cx| InputState::new(window, cx).placeholder(t!("Value")))))
            .collect();
        if let Some((_, first)) = fields.first() {
            let handle = first.read(cx).focus_handle(cx);
            window.focus(&handle, cx);
        }
        *made.borrow_mut() = fields.clone();
        let view = cx.new(|cx| {
            let subs = fields
                .iter()
                .map(|(_, i)| {
                    let submit = submit.clone();
                    cx.subscribe_in(i, window, move |_: &mut VarsForm, _, ev: &InputEvent, window, cx| {
                        // Enter in a box is the dialog's main button
                        if let InputEvent::PressEnter { .. } = ev {
                            submit(window, cx);
                        }
                    })
                })
                .collect();
            VarsForm { fields, focus: cx.focus_handle(), _subs: subs }
        });
        let (keys, enter) = (view.clone(), view.clone());
        Body {
            view: view.into(),
            has_keys: Rc::new(move |window: &Window, cx: &App| keys.read(cx).fields.iter().any(|(_, i)| i.read(cx).focus_handle(cx).is_focused(window))),
            enter: Rc::new(move |_first: bool, window: &mut Window, cx: &mut App| {
                let form = enter.read(cx);
                let handle = match form.fields.first() {
                    Some((_, i)) => i.read(cx).focus_handle(cx),
                    None => form.focus.clone(),
                };
                window.focus(&handle, cx);
            }),
        }
    })
}

/// Builds the template's tree in `dir` as a Status Center job. Existing names are kept: a
/// clash gets a `_1`, `_2`, ... suffix, so nothing the person already has is replaced. When
/// the run is done the folder is read again and one Ctrl+Z takes the generated root away.
fn run(structure: &TemplateNode, dir: &Path, vars: HashMap<String, String>, done: Rc<dyn Fn(&mut App)>, cx: &mut App) {
    let structure = structure.clone();
    let dir = dir.to_path_buf();
    let title = format!("{} : {}", t!("Create from template"), dir.display());
    let roots: Arc<Mutex<Vec<PathBuf>>> = Arc::default();
    let (work_roots, end_roots) = (roots.clone(), roots);
    crate::status_center::start_with(
        cx,
        title,
        move |_| {
            let report = core_tpl::generate(&structure, &dir, &vars, ConflictPolicy::Rename, false).map_err(|e| anyhow::anyhow!(e.to_string()))?;
            // the root carries everything made under it, so undo only has to take it away
            if let Some(root) = report.root_path {
                work_roots.lock().unwrap().push(root);
            }
            Ok(true)
        },
        Some(Box::new(move |ok, cx| {
            let roots = std::mem::take(&mut *end_roots.lock().unwrap());
            if ok && !roots.is_empty() {
                crate::undo::push(crate::undo::UndoOp::CreatedAll { paths: roots });
            }
            done(cx);
        })),
    );
}

/// "Create from template" for the template `id` into `dir`: asks for the variables, then
/// creates the tree on a worker and reads the folder again.
pub(crate) fn generate(id: u32, dir: PathBuf, done: Rc<dyn Fn(&mut App)>, window: &mut Window, cx: &mut App) {
    let Some(tpl) = crate::tree_templates::state(cx).file.get(id).cloned() else { return };
    let vars = core_tpl::variables_in(&tpl.structure);
    let title = format!("{} : {}", t!("Create from template"), tpl.name);
    let shown_dir = rf_core::history::display_name(&dir);
    if vars.is_empty() {
        let structure = tpl.structure.clone();
        let ok = Button::new(t!("Create"), Kind::Primary, move |_, _, cx| {
            run(&structure, &dir, HashMap::new(), done.clone(), cx);
            Ok(())
        });
        let message = t!("This template's folders and files will be created here: {dir}").replace("{dir}", &shown_dir);
        crate::prompt::show(title, Some(message), None, vec![ok, Button::cancel()], window, cx);
        return;
    }
    let made: Rc<RefCell<Vec<(String, Entity<InputState>)>>> = Rc::default();
    let body = vars_body(vars, made.clone());
    let structure = tpl.structure.clone();
    let ok = Button::new(t!("Create"), Kind::Primary, move |_, _, cx| {
        let fields = made.borrow().clone();
        let mut values = HashMap::new();
        for (name, input) in &fields {
            let value = input.read(cx).value().trim().to_string();
            if value.is_empty() {
                return Err(format!("{} [{name}]", t!("A value is needed for every variable:")));
            }
            values.insert(name.clone(), value);
        }
        run(&structure, &dir, values, done.clone(), cx);
        Ok(())
    });
    let message = t!("The values replace the [variables] in the template's names and contents. Existing items are kept; a clash gets a number after its name.").to_string();
    crate::prompt::show_form(title, Some(message), body, vec![ok, Button::cancel()], window, cx);
}

/// "Save folder as template": asks for a name, then reads the folder's arborescence on a worker
/// and stores it as a new template (folders and file names only; file contents are not read).
pub(crate) fn capture(dir: PathBuf, window: &mut Window, cx: &mut App) {
    let default_name = rf_core::history::display_name(&dir).trim().to_string();
    let message = t!("The folders and file names inside are saved as a model, ready to be created in another folder. File contents are not copied.").to_string();
    crate::prompt::show(
        t!("Save folder as template"),
        Some(message),
        Some((t!("Template name").to_string(), default_name)),
        vec![
            Button::new(t!("Save"), Kind::Primary, move |typed, _, cx| {
                let name = typed.unwrap_or_default().trim().to_string();
                if name.is_empty() {
                    return Err(t!("A template name is needed.").to_string());
                }
                crate::tree_templates::ensure(cx);
                if crate::tree_templates::state(cx).file.name_taken(&name, None) {
                    return Err(t!("A template with this name already exists.").to_string());
                }
                let (dir, name) = (dir.clone(), name);
                let slot: Arc<Mutex<Option<TemplateNode>>> = Arc::default();
                let (work_slot, end_slot) = (slot.clone(), slot);
                let title = format!("{} : {}", t!("Save folder as template"), name);
                crate::status_center::start_with(
                    cx,
                    title,
                    move |_| {
                        let node = core_tpl::capture_tree(&dir).map_err(|e| anyhow::anyhow!(e.to_string()))?;
                        *work_slot.lock().unwrap() = Some(node);
                        Ok(true)
                    },
                    Some(Box::new(move |ok, cx| {
                        if !ok {
                            return;
                        }
                        let node = end_slot.lock().unwrap().take();
                        if let Some(node) = node
                            && let Err(e) = crate::tree_templates::update(cx, |f| f.put(None, &name, None, node))
                        {
                            log::warn!("templates.json: {e}");
                        }
                    })),
                );
                Ok(())
            }),
            Button::cancel(),
        ],
        window,
        cx,
    );
}
