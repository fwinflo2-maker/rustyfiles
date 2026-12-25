//! Explorer exposes taskbar pinning on its own automation object, even when
//! the in-process AppsFolder menu only offers Start and Create shortcut.
//! Query and invoke on a shell STA. Never carry COM objects to the UI thread.

use std::path::Path;
use std::time::{Duration, Instant};
use windows::Win32::Foundation::{HWND, LPARAM, VARIANT_FALSE, WPARAM};
use windows::Win32::System::Com::{CLSCTX_ALL, CLSCTX_INPROC_SERVER, CLSCTX_LOCAL_SERVER, CoCreateInstance, IDispatch, IServiceProvider};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::System::Variant::VARIANT;
use windows::Win32::UI::Shell::{
    CSIDL_DESKTOP, Folder2, IShellBrowser, IShellDispatch, IShellFolderViewDual, IShellWindows, IWebBrowser, IWebBrowser2,
    SID_STopLevelBrowser, SVSI_DESELECTOTHERS, SVSI_ENSUREVISIBLE, SVSI_FOCUSED, SVSI_SELECT, SWC_DESKTOP, SWFO_NEEDDISPATCH, ShellBrowserWindow, ShellWindows,
};
use windows::Win32::UI::Accessibility::{
    CUIAutomation, IUIAutomation, IUIAutomationInvokePattern, TreeScope_Descendants, UIA_AutomationIdPropertyId, UIA_InvokePatternId,
};
use windows::Win32::UI::WindowsAndMessaging::{
    FindWindowExW, GA_ROOT, GUITHREADINFO, GetAncestor, GetGUIThreadInfo, GetWindowThreadProcessId, IsWindowVisible, LoadStringW,
    GetMenuItemCount, GetMenuState, GetMenuStringW, HMENU, MF_BYPOSITION, MF_DISABLED, MF_GRAYED, MN_GETHMENU, PostMessageW,
    SMTO_ABORTIFHUNG, SWP_ASYNCWINDOWPOS, SWP_NOACTIVATE, SWP_NOSIZE, SWP_NOZORDER, SendMessageTimeoutW, SetWindowPos,
    WM_CANCELMODE, WM_CHAR, WM_CONTEXTMENU,
};
use windows::core::{BSTR, Interface, PCWSTR, PWSTR, w};

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Action {
    pub label: String,
    pub unpin: bool,
}

fn item_parts(path: &Path) -> Option<(&str, &str)> {
    // A desktop application's AppsFolder id can itself contain backslashes.
    if let Some(id) = path.to_str()?.strip_prefix("shell:AppsFolder\\") {
        return (!id.is_empty()).then_some((super::APPS_FOLDER, id));
    }
    Some((path.parent()?.to_str()?, path.file_name()?.to_str()?))
}

fn label(id: u32) -> Option<String> {
    let mut buf = [0u16; 256];
    let n = unsafe {
        let module = GetModuleHandleW(w!("shell32.dll")).ok()?;
        LoadStringW(Some(module.into()), id, PWSTR(buf.as_mut_ptr()), buf.len() as i32)
    };
    (n > 0).then(|| String::from_utf16_lossy(&buf[..n as usize]).replace('&', ""))
}

pub fn action(path: &Path) -> Option<Action> {
    let (folder, name) = item_parts(path)?;
    unsafe {
        let windows: IShellWindows = CoCreateInstance(&ShellWindows, None, CLSCTX_ALL).ok()?;
        let mut hwnd = 0;
        let loc = VARIANT::from(CSIDL_DESKTOP as i32);
        let desktop = windows.FindWindowSW(&loc, &VARIANT::default(), SWC_DESKTOP, &mut hwnd, SWFO_NEEDDISPATCH).ok()?;
        let view: IShellFolderViewDual = desktop.cast::<IWebBrowser>().ok()?.Document().ok()?.cast().ok()?;
        let explorer: IShellDispatch = view.Application().ok()?.cast().ok()?;
        let folder = explorer.NameSpace(&VARIANT::from(BSTR::from(folder))).ok()?;
        let verbs = folder.ParseName(&BSTR::from(name)).ok()?.Verbs().ok()?;
        // Automation only gives display names. Match the shell's own strings
        // in the user's language, never a position or a partial match on "pin".
        let pin = label(5386)?;
        let unpin = label(5387)?;
        for i in 0..verbs.Count().ok()? {
            let Ok(verb) = verbs.Item(&VARIANT::from(i)) else { continue };
            let Ok(text) = verb.Name() else { continue };
            let label = text.to_string().replace('&', "");
            if label == pin || label == unpin {
                return Some(Action { unpin: label == unpin, label });
            }
        }
    }
    None
}

fn same_folder(expected: &str, actual: &str) -> bool {
    if expected == super::APPS_FOLDER {
        actual.eq_ignore_ascii_case("::{4234D49B-0245-4DF3-B780-3893943456E1}")
    } else {
        expected.eq_ignore_ascii_case(actual)
    }
}

/// This is a private, short-lived shell view. Never navigate, select in, or
/// close a window from the user's list of Explorer windows.
struct AppView(IWebBrowser2);

impl Drop for AppView {
    fn drop(&mut self) {
        unsafe { let _ = self.0.Quit(); }
    }
}

impl AppView {
    fn open(folder: &str) -> anyhow::Result<Self> {
        unsafe {
            let web = Self(CoCreateInstance(&ShellBrowserWindow, None, CLSCTX_LOCAL_SERVER)?);
            web.0.SetVisible(VARIANT_FALSE)?;
            let url = VARIANT::from(BSTR::from(folder));
            // Explorer is out of process. The COM proxy requires actual
            // VARIANT pointers even for the four optional arguments.
            let empty = VARIANT::default();
            web.0.Navigate2(&url, Some(&empty), Some(&empty), Some(&empty), Some(&empty))?;
            Ok(web)
        }
    }

    fn select(&self, folder: &str, name: &str) -> Option<HWND> {
        unsafe {
            let view: IShellFolderViewDual = self.0.Document().ok()?.cast().ok()?;
            let dir: Folder2 = view.Folder().ok()?.cast().ok()?;
            if !same_folder(folder, &dir.Self_().ok()?.Path().ok()?.to_string()) {
                return None;
            }
            let item = dir.ParseName(&BSTR::from(name)).ok()?;
            let flags = SVSI_SELECT.0 | SVSI_DESELECTOTHERS.0 | SVSI_ENSUREVISIBLE.0 | SVSI_FOCUSED.0;
            view.SelectItem(&VARIANT::from(item.cast::<IDispatch>().ok()?), flags).ok()?;
            let selected = view.SelectedItems().ok()?;
            if selected.Count().ok()? != 1 || selected.Item(&VARIANT::from(0i32)).ok()?.Path().ok()? != item.Path().ok()? {
                return None;
            }
            let browser: IShellBrowser = self.0.cast::<IServiceProvider>().ok()?.QueryService(&SID_STopLevelBrowser).ok()?;
            let pane = browser.QueryActiveShellView().ok()?.GetWindow().ok()?;
            let root = GetAncestor(pane, GA_ROOT);
            (root.0 as isize == self.0.HWND().ok()?.0 && !IsWindowVisible(root).as_bool()).then_some(pane)
        }
    }
}

fn popup(thread: u32, class: PCWSTR) -> Option<HWND> {
    let mut after = None;
    unsafe {
        while let Ok(hwnd) = FindWindowExW(None, after, class, PCWSTR::null()) {
            if hwnd.0.is_null() || after == Some(hwnd) {
                break;
            }
            if GetWindowThreadProcessId(hwnd, None) == thread {
                return Some(hwnd);
            }
            after = Some(hwnd);
        }
    }
    None
}

fn owns_menu(thread: u32, pane: HWND) -> bool {
    let mut info = GUITHREADINFO { cbSize: std::mem::size_of::<GUITHREADINFO>() as u32, ..Default::default() };
    unsafe { GetGUIThreadInfo(thread, &mut info).is_ok() && info.hwndMenuOwner == pane }
}

/// An ampersand marks the shortcut in the shell's localized menu text.
/// A doubled ampersand prints a literal one.
fn mnemonic(text: &str) -> Option<char> {
    let mut chars = text.chars();
    while let Some(ch) = chars.next() {
        if ch == '&' {
            let key = chars.next()?;
            if key != '&' {
                return key.to_lowercase().next().filter(|k| k.len_utf16() == 1);
            }
        }
    }
    None
}

fn matching_command(labels: &[String], expected: &str) -> Option<(usize, char)> {
    let mut matches = labels.iter().enumerate().filter(|(_, s)| s.replace('&', "") == expected);
    let (ix, label) = matches.next()?;
    let key = mnemonic(label)?;
    let unique = labels.iter().filter(|s| mnemonic(s) == Some(key)).count() == 1;
    (unique && matches.next().is_none()).then_some((ix, key))
}

fn invoke_row(menu: HWND, expected: &Action, thread: u32, pane: HWND) -> anyhow::Result<()> {
    unsafe {
        // Explorer needs its menu to remain active. Keep it out of the
        // work area and address only that menu, without global input.
        SetWindowPos(menu, None, -32000, -32000, 0, 0, SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE | SWP_ASYNCWINDOWPOS)?;
        let mut raw = 0usize;
        let ok = SendMessageTimeoutW(menu, MN_GETHMENU, WPARAM(0), LPARAM(0), SMTO_ABORTIFHUNG, 300, Some(&mut raw));
        anyhow::ensure!(ok.0 != 0 && raw != 0, "menu unavailable");
        let handle = HMENU(raw as *mut _);
        let count = GetMenuItemCount(Some(handle));
        anyhow::ensure!((1..=512).contains(&count), "invalid menu");
        let mut labels = Vec::new();
        for i in 0..count {
            let mut text = [0u16; 512];
            let n = GetMenuStringW(handle, i as u32, Some(&mut text), MF_BYPOSITION);
            labels.push(String::from_utf16_lossy(&text[..n as usize]));
        }
        let Some((ix, key)) = matching_command(&labels, &expected.label) else { anyhow::bail!("taskbar command missing or ambiguous") };
        let state = GetMenuState(handle, ix as u32, MF_BYPOSITION);
        anyhow::ensure!(state & (MF_DISABLED.0 | MF_GRAYED.0) == 0 && owns_menu(thread, pane)
            && GetWindowThreadProcessId(menu, None) == thread, "taskbar selection changed");
        PostMessageW(Some(menu), WM_CHAR, WPARAM(key as usize), LPARAM(1))?;
    }
    Ok(())
}

/// On recent Windows builds DoIt rejects the taskbar verb even though it
/// is listed. Invoke the exact localized command on the private shell view.
/// No global keyboard or pointer input, no changes to the taskbar registry.
pub fn apply(path: &Path, expected: &Action) -> anyhow::Result<()> {
    let Some((folder, name)) = item_parts(path) else { anyhow::bail!("invalid app path") };
    anyhow::ensure!(action(path).as_ref() == Some(expected), "taskbar action changed");
    let ui: IUIAutomation = unsafe { CoCreateInstance(&CUIAutomation, None, CLSCTX_INPROC_SERVER)? };
    let web = AppView::open(folder)?;
    let deadline = Instant::now() + Duration::from_secs(6);
    let pane = loop {
        if let Some(pane) = web.select(folder, name) {
            break pane;
        }
        anyhow::ensure!(Instant::now() < deadline, "Explorer did not select the app");
        std::thread::sleep(Duration::from_millis(60));
    };
    let thread = unsafe { GetWindowThreadProcessId(pane, None) };
    anyhow::ensure!(thread != 0 && popup(thread, w!("#32768")).is_none(), "unexpected shell menu");
    let modern = w!("Microsoft.UI.Content.PopupWindowSiteBridge");
    let mut expanded = popup(thread, modern).is_some();
    unsafe { PostMessageW(Some(pane), WM_CONTEXTMENU, WPARAM(pane.0 as usize), LPARAM(-1))? };
    let timeout = Instant::now() + Duration::from_secs(3);
    loop {
        if let Some(menu) = popup(thread, w!("#32768")) && owns_menu(thread, pane) {
            let result = invoke_row(menu, expected, thread, pane);
            if result.is_err() && owns_menu(thread, pane) {
                unsafe { let _ = PostMessageW(Some(pane), WM_CANCELMODE, WPARAM(0), LPARAM(0)); }
            }
            result?;
            break;
        }
        // File results can have the compact Windows 11 menu first. Only
        // expand the new flyout belonging to this view's thread.
        if !expanded && let Some(bridge) = popup(thread, modern) {
            unsafe {
                let id = VARIANT::from(BSTR::from("expandtoclassic"));
                let filter = ui.CreatePropertyCondition(UIA_AutomationIdPropertyId, &id)?;
                if let Ok(root) = ui.ElementFromHandle(bridge)
                    && let Ok(row) = root.FindFirst(TreeScope_Descendants, &filter)
                {
                    // The flyout can be rebuilt during its first layout.
                    // Only the expansion may be retried, never pin/unpin.
                    if row.CurrentIsEnabled().is_ok_and(|enabled| enabled.as_bool())
                        && let Ok(more) = row.GetCurrentPatternAs::<IUIAutomationInvokePattern>(UIA_InvokePatternId)
                        && more.Invoke().is_ok()
                    {
                        expanded = true;
                    }
                }
            }
        }
        anyhow::ensure!(Instant::now() < timeout, "taskbar menu unavailable");
        std::thread::sleep(Duration::from_millis(3));
    }
    // Invoke may return before the shell has applied it. Never retry a
    // toggle, even if checking the state times out.
    for _ in 0..20 {
        std::thread::sleep(Duration::from_millis(100));
        if action(path).is_some_and(|next| next.unpin != expected.unpin) {
            return Ok(());
        }
    }
    anyhow::bail!("Windows did not confirm the taskbar change")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_a_unique_exact_taskbar_action_is_safe() {
        let mut rows = vec!["Pin to Start".into(), "Pin to tas&kbar".into(), "Uninstall".into()];
        assert_eq!(matching_command(&rows, "Pin to taskbar"), Some((1, 'k')));
        assert_eq!(matching_command(&rows, "Unpin from taskbar"), None);
        assert_eq!(matching_command(&rows, "Pin"), None);
        rows.push("Pin to taskbar".into());
        assert_eq!(matching_command(&rows, "Pin to taskbar"), None);
        assert_eq!(matching_command(&["Görev çubuğuna &sabitle".into()], "Görev çubuğuna sabitle"), Some((0, 's')));
        assert_eq!(matching_command(&["Pin to tas&kbar".into(), "&Keep".into()], "Pin to taskbar"), None);
        assert_eq!(mnemonic("A && B"), None);
    }

    #[test]
    fn only_the_requested_folder_can_receive_the_selection() {
        assert!(same_folder("shell:AppsFolder", "::{4234D49B-0245-4DF3-B780-3893943456E1}"));
        assert!(!same_folder("shell:AppsFolder", r"C:\Apps"));
        assert!(same_folder(r"C:\Apps", r"c:\apps"));
        assert!(!same_folder(r"C:\Apps", r"C:\Apps2"));
    }

    #[test]
    fn app_ids_are_not_split_like_file_paths() {
        assert_eq!(item_parts(Path::new(r"shell:AppsFolder\Vendor\Program")), Some(("shell:AppsFolder", r"Vendor\Program")));
        assert_eq!(item_parts(Path::new(r"C:\Apps\My App.lnk")), Some((r"C:\Apps", "My App.lnk")));
        assert_eq!(item_parts(Path::new(r"shell:AppsFolder\")), None);
    }
}
