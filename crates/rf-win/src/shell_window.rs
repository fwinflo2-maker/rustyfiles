//! "Open the folder and select this file" from other apps while rustyfiles is the default file
//! manager: `SHOpenFolderAndSelectItems`, what Telegram's and the browsers' "Show in folder" call.
//!
//! Windows opens the folder through the folder verb we took over, so the file to select never
//! reaches our command line. It then looks for an Explorer window showing that folder (the
//! shell's window list, `IShellWindows`) and asks that window to select the item. We answer as
//! one: an invisible window registered with the shell for the folder, whose
//! `IShellView::SelectItem` hands us the item.
//!
//! The shell's side, as Explorer++ and Files found it (neither documented by Microsoft): it
//! finds the window with `FindWindowSW` (type `SWC_BROWSER` only), asks the registered object
//! for `IWebBrowserApp`, takes `get_Document`, asks that for `IServiceProvider`, queries the
//! view (`IShellView`) and calls `SelectItem` with the item's relative ID list. A pending
//! registration on the same thread must come first, the third `RegisterPending` argument is an
//! empty VARIANT, and the location is the folder's ID list as a byte-array VARIANT.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, OnceLock};
use std::time::Duration;

use windows::Win32::Foundation::{E_FAIL, E_NOINTERFACE, E_NOTIMPL, E_POINTER, HWND, LPARAM, POINT, RECT, S_FALSE, S_OK, SHANDLE_PTR, VARIANT_BOOL, VARIANT_FALSE, VARIANT_TRUE, WPARAM};
use windows::Win32::System::Com::{
    CLSCTX_ALL, COINIT_APARTMENTTHREADED, CoCreateInstance, CoInitializeEx, CoTaskMemAlloc, CoTaskMemFree, CoUninitialize, DISPATCH_FLAGS, DISPPARAMS, EXCEPINFO, IDispatch, IDispatch_Impl,
    IServiceProvider, IServiceProvider_Impl, ITypeInfo,
};
use windows::Win32::System::Ole::IOleWindow_Impl;
use windows::Win32::System::Threading::GetCurrentThreadId;
use windows::Win32::System::Variant::{InitVariantFromBuffer, VARIANT};
use windows::Win32::UI::Controls::LPFNSVADDPROPSHEETPAGE;
use windows::Win32::UI::Shell::Common::ITEMIDLIST;
use windows::Win32::UI::Shell::{
    FOLDERSETTINGS, FVM_DETAILS, IEnumIDList, IEnumIDList_Impl, IFolderView, IFolderView_Impl, ILCombine, ILFree, ILGetSize, IShellBrowser, IShellBrowser_Impl, IShellFolder, IShellItem,
    IShellItemArray, IShellView, IShellView_Impl, IShellWindows, IWebBrowser_Impl, IWebBrowserApp, IWebBrowserApp_Impl, SHBindToObject, SHCONTF_FOLDERS, SHCONTF_INCLUDEHIDDEN,
    SHCONTF_NONFOLDERS, SHCreateItemFromIDList, SHCreateShellItemArray, SHGetNameFromIDList, SHParseDisplayName, SIGDN_FILESYSPATH, SVGIO_ALLVIEW, SVGIO_SELECTION, SVGIO_TYPE_MASK, SVSI_EDIT,
    SVSI_ENSUREVISIBLE, SVSI_FOCUSED, SVSI_SELECT, SWC_3RDPARTY, SWC_BROWSER, ShellWindows, _SVGIO,
};
use windows::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DestroyWindow, DispatchMessageW, GetMessageW, HMENU, KillTimer, MSG, PostMessageW, PostThreadMessageW, SetTimer, TranslateMessage, WINDOW_STYLE, WM_APP, WM_QUIT, WM_TIMER,
    WS_EX_NOACTIVATE, WS_EX_TOOLWINDOW,
};
use windows::core::{BOOL, BSTR, GUID, HRESULT, HSTRING, IUnknown, IUnknownImpl, Interface, OutRef, PCWSTR, Ref, Result, implement, w};

type SelectHandler = Arc<dyn Fn(PathBuf) + Send + Sync>;

/// Displayed order and focus for a registered folder window's `IFolderView` (issue #5660).
#[derive(Default)]
struct ViewState {
    names: Vec<String>,
    /// Relative child PIDL bytes aligned with `names`, resolved lazily on the COM thread.
    pidls: Option<Vec<Option<Vec<u8>>>>,
    focused: Option<usize>,
}

impl ViewState {
    fn set(&mut self, names: Vec<String>, focused: Option<usize>) {
        if self.names != names {
            self.names = names;
            self.pidls = None;
        }
        self.focused = focused.filter(|&i| i < self.names.len());
    }
}

#[implement(IWebBrowserApp, IServiceProvider, IShellView, IFolderView, IShellBrowser)]
struct ShellWindow {
    hwnd: HWND,
    /// The folder's absolute ID list (its bytes: the object may outlive the caller's copy).
    folder: Vec<u8>,
    folder_path: PathBuf,
    name: String,
    /// Set by SelectItem, which COM may call on another thread than the waiting one.
    picked: Arc<Mutex<Option<PathBuf>>>,
    /// Optional handler for SelectItem on the persistent active-folder window.
    on_select: Option<SelectHandler>,
    /// Displayed item order and focus for `IFolderView` (issue #5660).
    view: Arc<Mutex<ViewState>>,
}

#[implement(IEnumIDList)]
struct PidlEnum {
    items: Arc<Vec<Vec<u8>>>,
    pos: Mutex<usize>,
}

impl IEnumIDList_Impl for PidlEnum_Impl {
    fn Next(&self, celt: u32, rgelt: *mut *mut ITEMIDLIST, pceltfetched: *mut u32) -> HRESULT {
        if rgelt.is_null() {
            return E_POINTER;
        }
        let mut pos = self.pos.lock().unwrap_or_else(|e| e.into_inner());
        let mut fetched = 0u32;
        while fetched < celt && *pos < self.items.len() {
            let Some(pidl) = alloc_pidl(&self.items[*pos]) else { break };
            unsafe { *rgelt.add(fetched as usize) = pidl };
            *pos += 1;
            fetched += 1;
        }
        if !pceltfetched.is_null() {
            unsafe { *pceltfetched = fetched };
        }
        if fetched == celt { S_OK } else { S_FALSE }
    }

    fn Skip(&self, celt: u32) -> HRESULT {
        let mut pos = self.pos.lock().unwrap_or_else(|e| e.into_inner());
        let next = pos.saturating_add(celt as usize);
        if next <= self.items.len() {
            *pos = next;
            S_OK
        } else {
            *pos = self.items.len();
            S_FALSE
        }
    }

    fn Reset(&self) -> HRESULT {
        *self.pos.lock().unwrap_or_else(|e| e.into_inner()) = 0;
        S_OK
    }

    fn Clone(&self, ppenum: OutRef<'_, IEnumIDList>) -> HRESULT {
        let pos = *self.pos.lock().unwrap_or_else(|e| e.into_inner());
        let en: IEnumIDList = PidlEnum { items: self.items.clone(), pos: Mutex::new(pos) }.into();
        if ppenum.write(Some(en)).is_ok() { S_OK } else { E_POINTER }
    }
}

/// Allocates a COM-owned copy of raw PIDL bytes for callers that free it with `CoTaskMemFree`.
fn alloc_pidl(bytes: &[u8]) -> Option<*mut ITEMIDLIST> {
    if bytes.is_empty() {
        return None;
    }
    unsafe {
        let ptr = CoTaskMemAlloc(bytes.len()) as *mut u8;
        if ptr.is_null() {
            return None;
        }
        std::ptr::copy_nonoverlapping(bytes.as_ptr(), ptr, bytes.len());
        Some(ptr.cast())
    }
}

/// Converts a local path to a `file:///` URL for `IWebBrowser::LocationURL`.
fn file_url(path: &Path) -> String {
    let raw = path.to_string_lossy().replace('\\', "/");
    let raw = raw.strip_prefix("//?/UNC/").map(|s| format!("//{s}")).or_else(|| raw.strip_prefix("//?/").map(str::to_owned)).unwrap_or(raw);
    let mut out = String::with_capacity(raw.len() + 16);
    if raw.starts_with("//") {
        out.push_str("file:");
    } else {
        out.push_str("file:///");
    }
    for b in raw.bytes() {
        if b.is_ascii_alphanumeric() || matches!(b, b'-' | b'.' | b'_' | b'~' | b':' | b'/' | b'@' | b'!' | b'$' | b'&' | b'\'' | b'(' | b')' | b'*' | b'+' | b',' | b';' | b'=') {
            out.push(b as char);
        } else {
            use std::fmt::Write;
            let _ = write!(out, "%{b:02X}");
        }
    }
    out
}

/// Resolves relative child PIDLs for `names` inside `folder_pidl` in one enumeration pass, falling
/// back to `ParseDisplayName` for anything the enumeration did not return.
unsafe fn resolve_child_pidls(folder_pidl: &[u8], names: &[String]) -> Vec<Option<Vec<u8>>> {
    if names.is_empty() {
        return Vec::new();
    }
    unsafe {
        let Ok(sf) = SHBindToObject::<_, _, IShellFolder>(None, folder_pidl.as_ptr().cast(), None) else {
            return vec![None; names.len()];
        };
        let mut by_name: HashMap<String, Vec<u8>> = HashMap::new();
        let flags = (SHCONTF_FOLDERS.0 | SHCONTF_NONFOLDERS.0 | SHCONTF_INCLUDEHIDDEN.0) as u32;
        let mut en: Option<IEnumIDList> = None;
        if sf.EnumObjects(HWND::default(), flags, &mut en).is_ok()
            && let Some(en) = en
        {
            let mut buf = [std::ptr::null_mut::<ITEMIDLIST>(); 64];
            loop {
                let mut fetched = 0u32;
                let hr = en.Next(&mut buf, Some(&mut fetched));
                if hr.is_err() || fetched == 0 {
                    break;
                }
                for child in &mut buf[..fetched as usize] {
                    if !child.is_null() {
                        let size = ILGetSize(Some(*child)) as usize;
                        let child_bytes = std::slice::from_raw_parts(*child as *const u8, size).to_vec();
                        let full = ILCombine(Some(folder_pidl.as_ptr().cast()), Some(*child));
                        if !full.is_null() {
                            if let Ok(pw) = SHGetNameFromIDList(full, SIGDN_FILESYSPATH) {
                                if let Ok(s) = pw.to_string()
                                    && let Some(fname) = Path::new(&s).file_name()
                                {
                                    by_name.entry(fname.to_string_lossy().to_lowercase()).or_insert(child_bytes);
                                }
                                CoTaskMemFree(Some(pw.0 as *const _));
                            }
                            ILFree(Some(full));
                        }
                        CoTaskMemFree(Some(*child as *const _));
                        *child = std::ptr::null_mut();
                    }
                }
                if hr == S_FALSE {
                    break;
                }
            }
        }
        names
            .iter()
            .map(|name| {
                if let Some(b) = by_name.get(&name.to_lowercase()) {
                    return Some(b.clone());
                }
                let mut pidl: *mut ITEMIDLIST = std::ptr::null_mut();
                let mut attrs = 0u32;
                let wide = HSTRING::from(name.as_str());
                if sf.ParseDisplayName(HWND::default(), None, &wide, None, &mut pidl, &mut attrs).is_ok() && !pidl.is_null() {
                    let bytes = std::slice::from_raw_parts(pidl as *const u8, ILGetSize(Some(pidl)) as usize).to_vec();
                    CoTaskMemFree(Some(pidl as *const _));
                    Some(bytes)
                } else {
                    None
                }
            })
            .collect()
    }
}

impl ShellWindow_Impl {
    fn ensure_pidls(&self) -> (Vec<Option<Vec<u8>>>, Option<usize>) {
        // Never hold the mutex across shell enumeration: the UI thread updates `view` in place.
        let names = {
            let st = self.view.lock().unwrap_or_else(|e| e.into_inner());
            if let Some(pidls) = &st.pidls {
                return (pidls.clone(), st.focused);
            }
            st.names.clone()
        };
        let resolved = unsafe { resolve_child_pidls(&self.folder, &names) };
        let mut st = self.view.lock().unwrap_or_else(|e| e.into_inner());
        if st.names == names {
            st.pidls = Some(resolved.clone());
        }
        (resolved, st.focused)
    }
}

fn not_impl<T>() -> Result<T> {
    Err(E_NOTIMPL.into())
}

impl IDispatch_Impl for ShellWindow_Impl {
    // the shell asks for IDispatch but never calls it
    fn GetTypeInfoCount(&self) -> Result<u32> {
        Ok(0)
    }
    fn GetTypeInfo(&self, _: u32, _: u32) -> Result<ITypeInfo> {
        not_impl()
    }
    fn GetIDsOfNames(&self, _: *const GUID, _: *const PCWSTR, _: u32, _: u32, _: *mut i32) -> Result<()> {
        not_impl()
    }
    fn Invoke(&self, _: i32, _: *const GUID, _: u32, _: DISPATCH_FLAGS, _: *const DISPPARAMS, _: *mut VARIANT, _: *mut EXCEPINFO, _: *mut u32) -> Result<()> {
        not_impl()
    }
}

impl IWebBrowser_Impl for ShellWindow_Impl {
    fn GoBack(&self) -> Result<()> {
        not_impl()
    }
    fn GoForward(&self) -> Result<()> {
        not_impl()
    }
    fn GoHome(&self) -> Result<()> {
        not_impl()
    }
    fn GoSearch(&self) -> Result<()> {
        not_impl()
    }
    fn Navigate(&self, _: &BSTR, _: *const VARIANT, _: *const VARIANT, _: *const VARIANT, _: *const VARIANT) -> Result<()> {
        not_impl()
    }
    fn Refresh(&self) -> Result<()> {
        Ok(())
    }
    fn Refresh2(&self, _: *const VARIANT) -> Result<()> {
        Ok(())
    }
    fn Stop(&self) -> Result<()> {
        Ok(())
    }
    fn Application(&self) -> Result<IDispatch> {
        self.to_interface::<IWebBrowserApp>().cast()
    }
    fn Parent(&self) -> Result<IDispatch> {
        self.to_interface::<IWebBrowserApp>().cast()
    }
    fn Container(&self) -> Result<IDispatch> {
        not_impl()
    }
    /// The "document": this same object, which answers IServiceProvider.
    fn Document(&self) -> Result<IDispatch> {
        crate::handover::trace("shell window: the shell asked for its document");
        self.to_interface::<IWebBrowserApp>().cast()
    }
    fn TopLevelContainer(&self) -> Result<VARIANT_BOOL> {
        Ok(VARIANT_TRUE)
    }
    fn Type(&self) -> Result<BSTR> {
        Ok(BSTR::from("File Folder"))
    }
    fn Left(&self) -> Result<i32> {
        Ok(0)
    }
    fn SetLeft(&self, _: i32) -> Result<()> {
        Ok(())
    }
    fn Top(&self) -> Result<i32> {
        Ok(0)
    }
    fn SetTop(&self, _: i32) -> Result<()> {
        Ok(())
    }
    fn Width(&self) -> Result<i32> {
        Ok(0)
    }
    fn SetWidth(&self, _: i32) -> Result<()> {
        Ok(())
    }
    fn Height(&self) -> Result<i32> {
        Ok(0)
    }
    fn SetHeight(&self, _: i32) -> Result<()> {
        Ok(())
    }
    fn LocationName(&self) -> Result<BSTR> {
        Ok(BSTR::from(self.name.as_str()))
    }
    fn LocationURL(&self) -> Result<BSTR> {
        Ok(BSTR::from(file_url(&self.folder_path)))
    }
    fn Busy(&self) -> Result<VARIANT_BOOL> {
        Ok(VARIANT_FALSE)
    }
}

impl IWebBrowserApp_Impl for ShellWindow_Impl {
    fn Quit(&self) -> Result<()> {
        Ok(())
    }
    fn ClientToWindow(&self, _: *mut i32, _: *mut i32) -> Result<()> {
        not_impl()
    }
    fn PutProperty(&self, _: &BSTR, _: &VARIANT) -> Result<()> {
        not_impl()
    }
    fn GetProperty(&self, _: &BSTR) -> Result<VARIANT> {
        not_impl()
    }
    fn Name(&self) -> Result<BSTR> {
        Ok(BSTR::from("rustyfiles"))
    }
    fn HWND(&self) -> Result<SHANDLE_PTR> {
        Ok(SHANDLE_PTR(self.hwnd.0 as isize))
    }
    fn FullName(&self) -> Result<BSTR> {
        not_impl()
    }
    fn Path(&self) -> Result<BSTR> {
        not_impl()
    }
    fn Visible(&self) -> Result<VARIANT_BOOL> {
        Ok(VARIANT_TRUE)
    }
    fn SetVisible(&self, _: VARIANT_BOOL) -> Result<()> {
        Ok(())
    }
    fn StatusBar(&self) -> Result<VARIANT_BOOL> {
        Ok(VARIANT_FALSE)
    }
    fn SetStatusBar(&self, _: VARIANT_BOOL) -> Result<()> {
        Ok(())
    }
    fn StatusText(&self) -> Result<BSTR> {
        Ok(BSTR::new())
    }
    fn SetStatusText(&self, _: &BSTR) -> Result<()> {
        Ok(())
    }
    fn ToolBar(&self) -> Result<i32> {
        Ok(0)
    }
    fn SetToolBar(&self, _: i32) -> Result<()> {
        Ok(())
    }
    fn MenuBar(&self) -> Result<VARIANT_BOOL> {
        Ok(VARIANT_FALSE)
    }
    fn SetMenuBar(&self, _: VARIANT_BOOL) -> Result<()> {
        Ok(())
    }
    fn FullScreen(&self) -> Result<VARIANT_BOOL> {
        Ok(VARIANT_FALSE)
    }
    fn SetFullScreen(&self, _: VARIANT_BOOL) -> Result<()> {
        Ok(())
    }
}

impl IServiceProvider_Impl for ShellWindow_Impl {
    /// Answers `IShellBrowser` (via `SID_STopLevelBrowser`), `IShellView`, and `IFolderView` with
    /// this view so both `SHOpenFolderAndSelectItems` and photo viewers (issue #5660) work.
    fn QueryService(&self, service: *const GUID, riid: *const GUID, ppv: *mut *mut core::ffi::c_void) -> Result<()> {
        if riid.is_null() || ppv.is_null() {
            return Err(E_POINTER.into());
        }
        let r = unsafe {
            *ppv = std::ptr::null_mut();
            if *riid == IShellBrowser::IID {
                self.to_interface::<IShellBrowser>().query(riid, ppv).ok()
            } else if *riid == IFolderView::IID {
                self.to_interface::<IFolderView>().query(riid, ppv).ok()
            } else {
                let unk: IUnknown = self.to_interface::<IShellView>().cast()?;
                unk.query(riid, ppv).ok()
            }
        };
        if crate::handover::tracing() {
            let g = |p: *const GUID| if p.is_null() { "-".to_string() } else { format!("{:?}", unsafe { *p }) };
            crate::handover::trace(&format!("shell window: the shell asked for service {} as {}: {}", g(service), g(riid), if r.is_ok() { "given" } else { "not given" }));
        }
        r
    }
}

impl IShellBrowser_Impl for ShellWindow_Impl {
    fn InsertMenusSB(&self, _: HMENU, _: *mut windows::Win32::System::Ole::OLEMENUGROUPWIDTHS) -> Result<()> { not_impl() }
    fn SetMenuSB(&self, _: HMENU, _: isize, _: HWND) -> Result<()> { not_impl() }
    fn RemoveMenusSB(&self, _: HMENU) -> Result<()> { not_impl() }
    fn SetStatusTextSB(&self, _: &PCWSTR) -> Result<()> { Ok(()) }
    fn EnableModelessSB(&self, _: BOOL) -> Result<()> { Ok(()) }
    fn TranslateAcceleratorSB(&self, _: *const MSG, _: u16) -> Result<()> { Err(S_FALSE.into()) }
    fn BrowseObject(&self, _: *const ITEMIDLIST, _: u32) -> Result<()> { not_impl() }
    fn GetViewStateStream(&self, _: u32) -> Result<windows::Win32::System::Com::IStream> { not_impl() }
    fn GetControlWindow(&self, _: u32) -> Result<HWND> { not_impl() }
    fn SendControlMsg(&self, _: u32, _: u32, _: WPARAM, _: LPARAM, _: *mut windows::Win32::Foundation::LRESULT) -> Result<()> { not_impl() }
    fn QueryActiveShellView(&self) -> Result<IShellView> {
        Ok(self.to_interface::<IShellView>())
    }
    fn OnViewWindowActive(&self, _: Ref<IShellView>) -> Result<()> { Ok(()) }
    fn SetToolbarItems(&self, _: *const windows::Win32::UI::Controls::TBBUTTON, _: u32, _: u32) -> Result<()> { not_impl() }
}

impl IFolderView_Impl for ShellWindow_Impl {
    fn GetCurrentViewMode(&self) -> Result<u32> {
        Ok(FVM_DETAILS.0 as u32)
    }
    fn SetCurrentViewMode(&self, _: u32) -> Result<()> {
        not_impl()
    }
    fn GetFolder(&self, riid: *const GUID, ppv: *mut *mut core::ffi::c_void) -> Result<()> {
        if riid.is_null() || ppv.is_null() {
            return Err(E_POINTER.into());
        }
        unsafe {
            *ppv = std::ptr::null_mut();
            if *riid == IShellItem::IID {
                let item: IShellItem = SHCreateItemFromIDList(self.folder.as_ptr().cast())?;
                return item.query(riid, ppv).ok();
            }
            let sf: IShellFolder = SHBindToObject(None, self.folder.as_ptr().cast(), None)?;
            sf.query(riid, ppv).ok()
        }
    }
    fn Item(&self, iitemindex: i32) -> Result<*mut ITEMIDLIST> {
        if iitemindex < 0 {
            return Err(E_FAIL.into());
        }
        let (pidls, _) = self.ensure_pidls();
        let bytes = pidls.get(iitemindex as usize).and_then(|o| o.as_deref()).ok_or_else(|| windows::core::Error::from(E_FAIL))?;
        alloc_pidl(bytes).ok_or_else(|| windows::core::Error::from(E_FAIL))
    }
    fn ItemCount(&self, uflags: &_SVGIO) -> Result<i32> {
        let st = self.view.lock().unwrap_or_else(|e| e.into_inner());
        let kind = uflags.0 & SVGIO_TYPE_MASK.0;
        if kind == SVGIO_ALLVIEW.0 {
            Ok(st.names.len() as i32)
        } else if kind == SVGIO_SELECTION.0 {
            Ok(i32::from(st.focused.is_some()))
        } else {
            Ok(0)
        }
    }
    fn Items(&self, uflags: &_SVGIO, riid: *const GUID, ppv: *mut *mut core::ffi::c_void) -> Result<()> {
        if riid.is_null() || ppv.is_null() {
            return Err(E_POINTER.into());
        }
        unsafe { *ppv = std::ptr::null_mut() };
        let kind = uflags.0 & SVGIO_TYPE_MASK.0;
        let (pidls, focused) = self.ensure_pidls();
        let picked: Vec<Vec<u8>> = if kind == SVGIO_ALLVIEW.0 {
            pidls.into_iter().flatten().collect()
        } else if kind == SVGIO_SELECTION.0 {
            focused.and_then(|i| pidls.get(i).cloned().flatten()).into_iter().collect()
        } else {
            Vec::new()
        };
        unsafe {
            if *riid == IEnumIDList::IID {
                let en: IEnumIDList = PidlEnum { items: Arc::new(picked), pos: Mutex::new(0) }.into();
                return en.query(riid, ppv).ok();
            }
            if *riid == IShellItemArray::IID {
                let ptrs: Vec<*const ITEMIDLIST> = picked.iter().map(|b| b.as_ptr().cast()).collect();
                let arr: IShellItemArray = SHCreateShellItemArray(Some(self.folder.as_ptr().cast()), None, Some(&ptrs))?;
                return arr.query(riid, ppv).ok();
            }
        }
        Err(E_NOINTERFACE.into())
    }
    fn GetSelectionMarkedItem(&self) -> Result<i32> {
        self.GetFocusedItem()
    }
    fn GetFocusedItem(&self) -> Result<i32> {
        let st = self.view.lock().unwrap_or_else(|e| e.into_inner());
        st.focused.map(|i| i as i32).ok_or_else(|| windows::core::Error::from(E_FAIL))
    }
    fn GetItemPosition(&self, _: *const ITEMIDLIST) -> Result<POINT> { not_impl() }
    fn GetSpacing(&self, _: *mut POINT) -> Result<()> { not_impl() }
    fn GetDefaultSpacing(&self) -> Result<POINT> { not_impl() }
    fn GetAutoArrange(&self) -> Result<()> { not_impl() }
    fn SelectItem(&self, _: i32, _: u32) -> Result<()> { not_impl() }
    fn SelectAndPositionItems(&self, _: u32, _: *const *const ITEMIDLIST, _: *const POINT, _: u32) -> Result<()> { not_impl() }
}

impl IOleWindow_Impl for ShellWindow_Impl {
    fn GetWindow(&self) -> Result<HWND> {
        Ok(self.hwnd)
    }
    fn ContextSensitiveHelp(&self, _: BOOL) -> Result<()> {
        not_impl()
    }
}

impl IShellView_Impl for ShellWindow_Impl {
    fn TranslateAccelerator(&self, _: *const MSG) -> HRESULT {
        S_FALSE
    }
    fn EnableModeless(&self, _: BOOL) -> Result<()> {
        Ok(())
    }
    fn UIActivate(&self, _: u32) -> Result<()> {
        Ok(())
    }
    fn Refresh(&self) -> Result<()> {
        Ok(())
    }
    fn CreateViewWindow(&self, _: Ref<IShellView>, _: *const FOLDERSETTINGS, _: Ref<IShellBrowser>, _: *const RECT) -> Result<HWND> {
        not_impl()
    }
    fn DestroyViewWindow(&self) -> Result<()> {
        Ok(())
    }
    fn GetCurrentInfo(&self) -> Result<FOLDERSETTINGS> {
        Ok(FOLDERSETTINGS::default())
    }
    fn AddPropertySheetPages(&self, _: u32, _: LPFNSVADDPROPSHEETPAGE, _: LPARAM) -> Result<()> {
        not_impl()
    }
    fn SaveViewState(&self) -> Result<()> {
        Ok(())
    }
    /// The item to show selected: its full path goes to the waiting caller.
    fn SelectItem(&self, item: *const ITEMIDLIST, flags: u32) -> Result<()> {
        let wanted = (SVSI_SELECT.0 | SVSI_FOCUSED.0 | SVSI_ENSUREVISIBLE.0 | SVSI_EDIT.0) as u32;
        crate::handover::trace(&format!("shell window: SelectItem, flags {flags:#x}, item {}", if item.is_null() { "none" } else { "given" }));
        if item.is_null() || flags & wanted == 0 {
            return Ok(());
        }
        unsafe {
            let full = ILCombine(Some(self.folder.as_ptr().cast()), Some(item));
            if full.is_null() {
                return Ok(());
            }
            let name = SHGetNameFromIDList(full, SIGDN_FILESYSPATH);
            ILFree(Some(full));
            if let Ok(name) = name {
                let path = name.to_string().ok().map(PathBuf::from);
                CoTaskMemFree(Some(name.0 as *const _));
                if let Some(path) = path {
                    if let Some(cb) = &self.on_select {
                        cb(path.clone());
                    }
                    *self.picked.lock().unwrap_or_else(|e| e.into_inner()) = Some(path);
                    // ends the wait below, from whichever thread COM called us on
                    let _ = PostMessageW(Some(self.hwnd), WM_PICKED, WPARAM(0), LPARAM(0));
                }
            }
        }
        Ok(())
    }
    fn GetItemObject(&self, _: &_SVGIO, _: *const GUID, ppv: *mut *mut core::ffi::c_void) -> Result<()> {
        if !ppv.is_null() {
            unsafe { *ppv = std::ptr::null_mut() };
        }
        Err(E_NOINTERFACE.into())
    }
}

/// Registers a shell window for `folder` on this thread and waits up to `wait` for the shell to
/// ask for an item to be selected there: that item's path. Blocking (a message loop); call it
/// on a thread of its own, right when rustyfiles is started on a folder.
pub fn wait_for_select(folder: &Path, wait: Duration) -> Option<PathBuf> {
    unsafe {
        let init = CoInitializeEx(None, COINIT_APARTMENTTHREADED).is_ok();
        let r = register_and_wait(folder, wait);
        if init {
            CoUninitialize();
        }
        r
    }
}

/// The ID lists a folder is known by. Issue 97: the shell finds a window only by the very ID list it was given, and the two ways
/// of naming a folder give two different lists (`SHParseDisplayName`: 60 bytes for Downloads here; `ILCreateFromPathW`, which
/// Chromium's "Show in folder" uses: 379 bytes, a plain folder 468 against 611). A window registered under one was not found by the
/// other (`probe_lookup_by_ilcreatefrompath`), and on the reporter's Windows the shell then waited 20 s and gave up. So the window
/// is registered under each of them.
unsafe fn id_lists(folder: &Path) -> Vec<Vec<u8>> {
    unsafe {
        let name = HSTRING::from(folder.as_os_str());
        let mut out: Vec<Vec<u8>> = Vec::new();
        let mut take = |pidl: *mut ITEMIDLIST| {
            if !pidl.is_null() {
                let bytes = std::slice::from_raw_parts(pidl as *const u8, ILGetSize(Some(pidl)) as usize).to_vec();
                CoTaskMemFree(Some(pidl as *const _));
                if !out.contains(&bytes) {
                    out.push(bytes);
                }
            }
        };
        let mut parsed: *mut ITEMIDLIST = std::ptr::null_mut();
        if SHParseDisplayName(&name, None, &mut parsed, 0, None).is_ok() {
            take(parsed);
        }
        take(windows::Win32::UI::Shell::ILCreateFromPathW(&name));
        out
    }
}

unsafe fn register_and_wait(folder: &Path, wait: Duration) -> Option<PathBuf> {
    unsafe {
        let lists = id_lists(folder);
        if lists.is_empty() {
            return None;
        }
        let picked = Arc::new(Mutex::new(None));
        let name = folder.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_else(|| folder.to_string_lossy().into_owned());
        let windows: IShellWindows = match CoCreateInstance(&ShellWindows, None, CLSCTX_ALL) {
            Ok(w) => w,
            Err(e) => {
                crate::handover::trace(&format!("shell window: no window list: {e}"));
                return None;
            }
        };
        // one invisible window (never shown, never activated, as Files' launcher) and one registration for each ID list
        let mut held: Vec<(HWND, IWebBrowserApp, Option<i32>)> = Vec::new();
        for bytes in &lists {
            let Ok(location) = InitVariantFromBuffer(bytes.as_ptr().cast(), bytes.len() as u32) else { continue };
            let Ok(hwnd) = CreateWindowExW(WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE, w!("STATIC"), w!("rustyfiles shell window"), WINDOW_STYLE(0), 0, 0, 0, 0, None, None, None, None) else { continue };
            let app: IWebBrowserApp = ShellWindow {
                hwnd,
                folder: bytes.clone(),
                folder_path: folder.to_path_buf(),
                name: name.clone(),
                picked: picked.clone(),
                on_select: None,
                view: Arc::new(Mutex::new(ViewState::default())),
            }
            .into();
            let registered = (|| -> Result<i32> {
                let empty = VARIANT::default();
                windows.RegisterPending(GetCurrentThreadId() as i32, &location, &empty, SWC_BROWSER)?;
                let dispatch: IDispatch = app.cast()?;
                let cookie = windows.Register(&dispatch, hwnd.0 as isize as i32, SWC_BROWSER)?;
                windows.OnNavigate(cookie, &location)?;
                Ok(cookie)
            })();
            match &registered {
                Ok(_) => {
                    crate::handover::trace(&format!("shell window: registered for {} (ID list of {} bytes)", folder.display(), bytes.len()));
                    if crate::handover::tracing() {
                        let mut found = 0i32;
                        let empty = VARIANT::default();
                        let seen = windows.FindWindowSW(&location, &empty, SWC_BROWSER, &mut found, windows::Win32::UI::Shell::SWFO_NEEDDISPATCH);
                        crate::handover::trace(&format!("shell window: found again by that ID list: {}", if seen.is_ok() { "yes" } else { "no" }));
                    }
                }
                Err(e) => {
                    log::warn!("shell window for {}: {e}", folder.display());
                    crate::handover::trace(&format!("shell window: registration for {} ({} bytes) failed: {e}", folder.display(), bytes.len()));
                }
            }
            held.push((hwnd, app, registered.ok()));
        }
        if let Some(&(main, _, _)) = held.iter().find(|h| h.2.is_some()) {
            SetTimer(Some(main), 1, wait.as_millis().min(u32::MAX as u128) as u32, None);
            let mut msg = MSG::default();
            while GetMessageW(&mut msg, None, 0, 0).0 > 0 {
                let ours = held.iter().any(|h| h.0 == msg.hwnd);
                if ours && (msg.message == WM_PICKED || (msg.hwnd == main && msg.message == WM_TIMER)) {
                    break;
                }
                let _ = TranslateMessage(&msg);
                DispatchMessageW(&msg);
            }
            let _ = KillTimer(Some(main), 1);
        }
        for (hwnd, app, cookie) in held {
            if let Some(c) = cookie {
                let _ = windows.Revoke(c);
            }
            let _ = DestroyWindow(hwnd);
            drop(app);
        }
        let got = picked.lock().unwrap_or_else(|e| e.into_inner()).take();
        crate::handover::trace(if got.is_some() { "shell window: an item to select came" } else { "shell window: no item came before the wait ended" });
        got
    }
}

/// Posted to the window when an item was picked.
const WM_PICKED: u32 = WM_APP + 1;
/// Posted to the active-folder STA thread when a new command is queued.
const WM_HOST_SYNC: u32 = WM_APP + 2;

static SELECT_HANDLER: OnceLock<SelectHandler> = OnceLock::new();

/// Sets the callback invoked when `SHOpenFolderAndSelectItems` sends `SelectItem` to the
/// persistent active-folder shell window.
pub fn set_select_handler(handler: impl Fn(PathBuf) + Send + Sync + 'static) {
    let _ = SELECT_HANDLER.set(Arc::new(handler));
}

struct ActiveDesired {
    owner: isize,
    folder: PathBuf,
    names: Vec<String>,
    focused: Option<usize>,
    as_browser: bool,
}

struct ActiveHost {
    thread_id: u32,
    desired: Arc<Mutex<Option<ActiveDesired>>>,
    /// Shared view state of the currently registered folder, updated in place when only order/focus changes.
    current_view: Arc<Mutex<Option<(PathBuf, bool, Arc<Mutex<ViewState>>)>>>,
}

static ACTIVE_HOST: Mutex<Option<ActiveHost>> = Mutex::new(None);

/// Keeps a shell window registered for the active tab's folder with `IFolderView` exposing the
/// displayed item order and focus (issue #5660). Non-blocking: updates run on a background STA
/// thread and order/focus changes update in place without re-registering.
pub fn set_active_folder(owner: isize, folder: &Path, names: Vec<String>, focused: Option<usize>) {
    let as_browser = crate::default_fm::is_enabled(crate::default_fm::CLASSES);
    set_active_folder_with_mode(owner, folder, names, focused, as_browser);
}

fn set_active_folder_with_mode(owner: isize, folder: &Path, names: Vec<String>, focused: Option<usize>, as_browser: bool) {
    let mut guard = ACTIVE_HOST.lock().unwrap_or_else(|e| e.into_inner());
    let host = ensure_active_host(&mut guard);
    // Fast path: same folder and registration mode — update displayed order and focus in place.
    {
        let cur = host.current_view.lock().unwrap_or_else(|e| e.into_inner());
        if let Some((cur_folder, cur_browser, view)) = cur.as_ref()
            && cur_folder == folder
            && *cur_browser == as_browser
        {
            view.lock().unwrap_or_else(|e| e.into_inner()).set(names.clone(), focused);
            *host.desired.lock().unwrap_or_else(|e| e.into_inner()) = Some(ActiveDesired { owner, folder: folder.to_path_buf(), names, focused, as_browser });
            return;
        }
    }
    *host.desired.lock().unwrap_or_else(|e| e.into_inner()) = Some(ActiveDesired { owner, folder: folder.to_path_buf(), names, focused, as_browser });
    unsafe { let _ = PostThreadMessageW(host.thread_id, WM_HOST_SYNC, WPARAM(0), LPARAM(0)); }
}

/// Revokes the active-folder shell window if `owner` is the window that published it.
pub fn clear_active_folder(owner: isize) {
    let guard = ACTIVE_HOST.lock().unwrap_or_else(|e| e.into_inner());
    let Some(host) = guard.as_ref() else { return };
    let mut desired = host.desired.lock().unwrap_or_else(|e| e.into_inner());
    if desired.as_ref().is_some_and(|d| d.owner == owner) {
        *desired = None;
        unsafe { let _ = PostThreadMessageW(host.thread_id, WM_HOST_SYNC, WPARAM(0), LPARAM(0)); }
    }
}

fn ensure_active_host(slot: &mut Option<ActiveHost>) -> &ActiveHost {
    if slot.is_none() {
        let desired: Arc<Mutex<Option<ActiveDesired>>> = Arc::new(Mutex::new(None));
        let current_view: Arc<Mutex<Option<(PathBuf, bool, Arc<Mutex<ViewState>>)>>> = Arc::new(Mutex::new(None));
        let (tid_tx, tid_rx) = std::sync::mpsc::channel();
        let d2 = desired.clone();
        let v2 = current_view.clone();
        let _ = std::thread::Builder::new().name("rf-shell-view".into()).spawn(move || unsafe {
            let init = CoInitializeEx(None, COINIT_APARTMENTTHREADED).is_ok();
            // Force message queue creation before sending the thread id.
            let mut msg = MSG::default();
            let _ = windows::Win32::UI::WindowsAndMessaging::PeekMessageW(&mut msg, None, 0, 0, windows::Win32::UI::WindowsAndMessaging::PM_NOREMOVE);
            let _ = tid_tx.send(GetCurrentThreadId());
            run_active_host(d2, v2);
            if init {
                CoUninitialize();
            }
        });
        let thread_id = tid_rx.recv().unwrap_or(0);
        *slot = Some(ActiveHost { thread_id, desired, current_view });
    }
    slot.as_ref().expect("active host initialized")
}

struct RegisteredSet {
    folder: PathBuf,
    as_browser: bool,
    held: Vec<(HWND, IWebBrowserApp, Option<i32>)>,
}

unsafe fn revoke_set(windows: &IShellWindows, set: RegisteredSet) {
    unsafe {
        for (hwnd, app, cookie) in set.held {
            if let Some(c) = cookie {
                let _ = windows.Revoke(c);
            }
            let _ = DestroyWindow(hwnd);
            drop(app);
        }
    }
}

unsafe fn register_folder_set(windows: &IShellWindows, folder: &Path, view: Arc<Mutex<ViewState>>, as_browser: bool) -> Option<RegisteredSet> {
    unsafe {
        let lists = id_lists(folder);
        if lists.is_empty() {
            return None;
        }
        let name = folder.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_else(|| folder.to_string_lossy().into_owned());
        let sw_class = if as_browser { SWC_BROWSER } else { SWC_3RDPARTY };
        let on_select = SELECT_HANDLER.get().cloned();
        let mut held = Vec::new();
        for bytes in &lists {
            let Ok(location) = InitVariantFromBuffer(bytes.as_ptr().cast(), bytes.len() as u32) else { continue };
            let Ok(hwnd) = CreateWindowExW(WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE, w!("STATIC"), w!("rustyfiles folder view"), WINDOW_STYLE(0), 0, 0, 0, 0, None, None, None, None) else { continue };
            let app: IWebBrowserApp = ShellWindow {
                hwnd,
                folder: bytes.clone(),
                folder_path: folder.to_path_buf(),
                name: name.clone(),
                picked: Arc::new(Mutex::new(None)),
                on_select: on_select.clone(),
                view: view.clone(),
            }
            .into();
            let registered = (|| -> Result<i32> {
                let empty = VARIANT::default();
                if as_browser {
                    let _ = windows.RegisterPending(GetCurrentThreadId() as i32, &location, &empty, sw_class);
                }
                let dispatch: IDispatch = app.cast()?;
                let cookie = windows.Register(&dispatch, hwnd.0 as isize as i32, sw_class)?;
                windows.OnNavigate(cookie, &location)?;
                Ok(cookie)
            })();
            if let Err(e) = &registered {
                log::warn!("shell view for {}: {e}", folder.display());
            }
            held.push((hwnd, app, registered.ok()));
        }
        if held.iter().any(|h| h.2.is_some()) {
            Some(RegisteredSet { folder: folder.to_path_buf(), as_browser, held })
        } else {
            for (hwnd, app, _) in held {
                let _ = DestroyWindow(hwnd);
                drop(app);
            }
            None
        }
    }
}

unsafe fn run_active_host(desired: Arc<Mutex<Option<ActiveDesired>>>, current_view: Arc<Mutex<Option<(PathBuf, bool, Arc<Mutex<ViewState>>)>>>) {
    unsafe {
        let windows: Option<IShellWindows> = CoCreateInstance(&ShellWindows, None, CLSCTX_ALL).ok();
        let mut active: Option<RegisteredSet> = None;
        let sync = |active: &mut Option<RegisteredSet>| {
            let Some(windows) = windows.as_ref() else { return };
            let next = desired.lock().unwrap_or_else(|e| e.into_inner()).as_ref().map(|d| (d.folder.clone(), d.names.clone(), d.focused, d.as_browser));
            let Some((folder, names, focused, as_browser)) = next else {
                if let Some(old) = active.take() {
                    revoke_set(windows, old);
                }
                *current_view.lock().unwrap_or_else(|e| e.into_inner()) = None;
                return;
            };
            if let Some(cur) = active.as_ref()
                && cur.folder == folder
                && cur.as_browser == as_browser
            {
                if let Some((_, _, view)) = current_view.lock().unwrap_or_else(|e| e.into_inner()).as_ref() {
                    view.lock().unwrap_or_else(|e| e.into_inner()).set(names, focused);
                }
                return;
            }
            if let Some(old) = active.take() {
                revoke_set(windows, old);
            }
            let view = Arc::new(Mutex::new(ViewState { names, pidls: None, focused }));
            if let Some(set) = register_folder_set(windows, &folder, view.clone(), as_browser) {
                *current_view.lock().unwrap_or_else(|e| e.into_inner()) = Some((folder, as_browser, view));
                *active = Some(set);
            } else {
                *current_view.lock().unwrap_or_else(|e| e.into_inner()) = None;
            }
        };
        sync(&mut active);
        let mut msg = MSG::default();
        while GetMessageW(&mut msg, None, 0, 0).0 > 0 {
            if msg.message == WM_HOST_SYNC {
                sync(&mut active);
                continue;
            }
            if msg.message == WM_QUIT {
                break;
            }
            let _ = TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }
        if let (Some(windows), Some(old)) = (windows.as_ref(), active.take()) {
            revoke_set(windows, old);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use windows::Win32::System::Com::IServiceProvider;
    use windows::Win32::UI::Shell::{IFolderView, SWFO_NEEDDISPATCH};

    /// Manual: how the shell names the Desktop folder and the parent of a file on it (issue 97).
    /// `RF_DESKTOP_FILE=<a file on the desktop> cargo test -p rf-win --lib shell_window::tests::desktop_pidls -- --ignored --nocapture`
    #[test]
    #[ignore]
    fn desktop_pidls() {
        use windows::Win32::UI::Shell::{ILClone, ILIsEqual, ILRemoveLastID};
        let file = PathBuf::from(std::env::var("RF_DESKTOP_FILE").unwrap());
        let dir = file.parent().unwrap().to_path_buf();
        unsafe {
            let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
            let parse = |p: &Path| {
                let mut pidl: *mut ITEMIDLIST = std::ptr::null_mut();
                SHParseDisplayName(&HSTRING::from(p.as_os_str()), None, &mut pidl, 0, None).unwrap();
                pidl
            };
            let (f, d) = (parse(&file), parse(&dir));
            let parent = ILClone(f);
            let _ = ILRemoveLastID(Some(parent));
            println!("file pidl {} bytes, its parent {} bytes, the folder {} bytes, parent == folder: {}", ILGetSize(Some(f)), ILGetSize(Some(parent)), ILGetSize(Some(d)), ILIsEqual(parent, d).as_bool());
        }
    }

    /// Plays the shell's part of "open and select": finds our registered window for a folder the
    /// way SHOpenFolderAndSelectItems does and asks it to select a file; the waiting side gets
    /// the file's path.
    #[test]
    fn the_shell_finds_the_window_and_selection_arrives() {
        shell_select_round(false);
    }

    /// The same, the folder named as Chromium's "Show in folder" names it (issue 97).
    #[test]
    fn the_shell_finds_the_window_by_chromiums_id_list_too() {
        shell_select_round(true);
    }

    fn shell_select_round(chromium: bool) {
        // IShellWindows is served by the shell: without a shell window the registration waits for ever (seen without Explorer)
        if crate::engine_guard::not_run_without_shell("shell_window::tests::shell_select_round") {
            return;
        }
        let dir = std::env::temp_dir().join(format!("rf-shellwin-{}-{chromium}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        // the shell answers with long names: where TEMP is given in its short form
        // (C:\Users\RUNNER~1\... on GitHub's runners) the folder is taken by its long name too
        let dir = std::fs::canonicalize(&dir).map(|p| std::path::PathBuf::from(p.to_string_lossy().trim_start_matches(r"\\?\"))).unwrap_or(dir);
        let file = dir.join("rapor ü.txt");
        std::fs::write(&file, b"x").unwrap();
        let d = dir.clone();
        let t0 = std::time::Instant::now();
        let waiter = std::thread::spawn(move || (wait_for_select(&d, Duration::from_secs(10)), t0.elapsed()));
        // the shell's side, on another thread (its own apartment)
        let shell = std::thread::spawn({
            let dir = dir.clone();
            move || unsafe {
                let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
                let windows: IShellWindows = CoCreateInstance(&ShellWindows, None, CLSCTX_ALL).unwrap();
                let pidl = if chromium {
                    windows::Win32::UI::Shell::ILCreateFromPathW(&HSTRING::from(dir.as_os_str()))
                } else {
                    let mut pidl: *mut ITEMIDLIST = std::ptr::null_mut();
                    SHParseDisplayName(&HSTRING::from(dir.as_os_str()), None, &mut pidl, 0, None).unwrap();
                    pidl
                };
                let loc = InitVariantFromBuffer(pidl as *const _, ILGetSize(Some(pidl))).unwrap();
                let empty = VARIANT::default();
                let mut found = None;
                for _ in 0..100 {
                    let mut hwnd = 0i32;
                    if let Ok(disp) = windows.FindWindowSW(&loc, &empty, SWC_BROWSER, &mut hwnd, SWFO_NEEDDISPATCH) {
                        found = Some(disp);
                        break;
                    }
                    std::thread::sleep(Duration::from_millis(50));
                }
                let disp = found.expect("registered window found");
                let app: IWebBrowserApp = disp.cast().unwrap();
                let doc = app.Document().unwrap();
                let sp: IServiceProvider = doc.cast().unwrap();
                let view: IShellView = sp.QueryService::<IShellView>(&IFolderView::IID).unwrap();
                // the file's ID list relative to the folder: its last item
                let mut fpidl: *mut ITEMIDLIST = std::ptr::null_mut();
                if chromium {
                    fpidl = windows::Win32::UI::Shell::ILCreateFromPathW(&HSTRING::from(dir.join("rapor ü.txt").as_os_str()));
                } else {
                    SHParseDisplayName(&HSTRING::from(dir.join("rapor ü.txt").as_os_str()), None, &mut fpidl, 0, None).unwrap();
                }
                let child = windows::Win32::UI::Shell::ILFindLastID(fpidl);
                view.SelectItem(child, (SVSI_SELECT.0 | SVSI_ENSUREVISIBLE.0 | SVSI_FOCUSED.0) as u32).unwrap();
                CoTaskMemFree(Some(pidl as *const _));
                CoTaskMemFree(Some(fpidl as *const _));
                CoUninitialize();
            }
        });
        shell.join().unwrap();
        let (got, took) = waiter.join().unwrap();
        eprintln!("selection after {took:?}");
        // the wait ends with the selection, not at its limit
        assert!(took < Duration::from_secs(5), "{took:?}");
        let _ = std::fs::remove_dir_all(&dir);
        assert_eq!(got.as_deref().map(|p| p.to_string_lossy().to_lowercase()), Some(file.to_string_lossy().to_lowercase()));
    }

    /// Manual (issue 97): is our window for a folder found when the shell is given the folder the way Chromium names it
    /// (`ILCreateFromPathW`) rather than the way we register it (`SHParseDisplayName`)? Downloads and a plain folder.
    /// `cargo test -p rf-win --lib shell_window::tests::probe_lookup_by_ilcreatefrompath -- --ignored --nocapture`
    #[test]
    #[ignore]
    fn probe_lookup_by_ilcreatefrompath() {
        let plain = std::env::temp_dir().join(format!("rf-shellwin-probe-{}", std::process::id()));
        std::fs::create_dir_all(&plain).unwrap();
        for dir in [PathBuf::from(std::env::var("USERPROFILE").unwrap()).join("Downloads"), plain.clone()] {
            let d = dir.clone();
            let waiter = std::thread::spawn(move || wait_for_select(&d, Duration::from_secs(3)));
            let found = unsafe {
                let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
                let windows: IShellWindows = CoCreateInstance(&ShellWindows, None, CLSCTX_ALL).unwrap();
                let lookups = [("ILCreateFromPathW", windows::Win32::UI::Shell::ILCreateFromPathW(&HSTRING::from(dir.as_os_str()))), ("SHParseDisplayName", {
                    let mut p: *mut ITEMIDLIST = std::ptr::null_mut();
                    SHParseDisplayName(&HSTRING::from(dir.as_os_str()), None, &mut p, 0, None).unwrap();
                    p
                })];
                let mut out = Vec::new();
                std::thread::sleep(Duration::from_millis(300));
                for (how, pidl) in lookups {
                    let loc = InitVariantFromBuffer(pidl as *const _, ILGetSize(Some(pidl))).unwrap();
                    let empty = VARIANT::default();
                    let mut hwnd = 0i32;
                    let ok = windows.FindWindowSW(&loc, &empty, SWC_BROWSER, &mut hwnd, SWFO_NEEDDISPATCH).is_ok();
                    out.push(format!("{how} ({} bytes): {}", ILGetSize(Some(pidl)), if ok { "found" } else { "NOT found" }));
                    CoTaskMemFree(Some(pidl as *const _));
                }
                out
            };
            let _ = waiter.join();
            println!("{}: {}", dir.display(), found.join(", "));
        }
        let _ = std::fs::remove_dir_all(&plain);
    }

    #[test]
    fn file_url_encodes_windows_paths() {
        assert_eq!(file_url(Path::new(r"C:\Users\Test\My Photos\café.jpg")), "file:///C:/Users/Test/My%20Photos/caf%C3%A9.jpg");
        assert_eq!(file_url(Path::new(r"\\?\C:\plain\dir")), "file:///C:/plain/dir");
        assert_eq!(file_url(Path::new(r"\\server\share\a b")), "file://server/share/a%20b");
    }

    #[test]
    fn active_folder_exposes_ifolderview_in_display_order() {
        use windows::Win32::UI::Shell::{IPersistFolder2, IShellBrowser, IShellItemArray, SID_STopLevelBrowser, SIGDN_PARENTRELATIVEPARSING, SVGIO_ALLVIEW};
        if crate::engine_guard::not_run_without_shell("shell_window::tests::active_folder_exposes_ifolderview_in_display_order") {
            return;
        }
        let dir = std::env::temp_dir().join(format!("rf-shellview-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let dir = std::fs::canonicalize(&dir).map(|p| PathBuf::from(p.to_string_lossy().trim_start_matches(r"\\?\"))).unwrap_or(dir);
        for name in ["01.webp", "02.webp", "03.webp"] {
            std::fs::write(dir.join(name), b"x").unwrap();
        }
        let owner = std::process::id() as isize;
        let first_order = vec!["03.webp".to_string(), "01.webp".to_string(), "02.webp".to_string()];
        set_active_folder_with_mode(owner, &dir, first_order.clone(), Some(1), true);

        let dir_check = dir.clone();
        let expected_url = file_url(&dir);
        let worker = std::thread::spawn(move || unsafe {
            let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
            let windows: IShellWindows = CoCreateInstance(&ShellWindows, None, CLSCTX_ALL).unwrap();
            let mut pidl: *mut ITEMIDLIST = std::ptr::null_mut();
            SHParseDisplayName(&HSTRING::from(dir_check.as_os_str()), None, &mut pidl, 0, None).unwrap();
            let loc = InitVariantFromBuffer(pidl as *const _, ILGetSize(Some(pidl))).unwrap();
            let empty = VARIANT::default();
            let mut disp = None;
            for _ in 0..100 {
                let mut hwnd = 0i32;
                if let Ok(d) = windows.FindWindowSW(&loc, &empty, SWC_BROWSER, &mut hwnd, SWFO_NEEDDISPATCH) {
                    disp = Some(d);
                    break;
                }
                std::thread::sleep(Duration::from_millis(50));
            }
            CoTaskMemFree(Some(pidl as *const _));
            let app: IWebBrowserApp = disp.expect("active folder window registered").cast().unwrap();
            assert_eq!(app.LocationURL().unwrap().to_string(), expected_url);

            // Walk the exact route viewers use: Document -> IServiceProvider -> SID_STopLevelBrowser -> IShellBrowser -> QueryActiveShellView -> IFolderView
            let sp: IServiceProvider = app.Document().unwrap().cast().unwrap();
            let browser: IShellBrowser = sp.QueryService(&SID_STopLevelBrowser).unwrap();
            let sv: IShellView = browser.QueryActiveShellView().unwrap();
            let fv: IFolderView = sv.cast().unwrap();

            // Also verify direct QueryService::<IFolderView>
            let _fv_direct: IFolderView = sp.QueryService(&IFolderView::IID).unwrap();

            let pf2: IPersistFolder2 = fv.GetFolder().unwrap();
            let folder_pidl = pf2.GetCurFolder().unwrap();
            let name_of = |child: *mut ITEMIDLIST| -> String {
                let full = ILCombine(Some(folder_pidl), Some(child));
                let pw = SHGetNameFromIDList(full, SIGDN_PARENTRELATIVEPARSING).unwrap();
                let s = pw.to_string().unwrap();
                CoTaskMemFree(Some(pw.0 as *const _));
                ILFree(Some(full));
                CoTaskMemFree(Some(child as *const _));
                s
            };
            let read_order = || -> (Vec<String>, i32) {
                let n = fv.ItemCount(SVGIO_ALLVIEW).unwrap();
                let items = (0..n).map(|i| name_of(fv.Item(i).unwrap())).collect();
                (items, fv.GetFocusedItem().unwrap())
            };

            let (names, focused) = read_order();
            assert_eq!(names, first_order);
            assert_eq!(focused, 1);

            // Verify IEnumIDList matches the exact same order.
            let en: windows::Win32::UI::Shell::IEnumIDList = fv.Items(SVGIO_ALLVIEW).unwrap();
            let mut enum_names = Vec::new();
            let mut buf = [std::ptr::null_mut::<ITEMIDLIST>(); 4];
            let mut fetched = 0u32;
            let _ = en.Next(&mut buf, Some(&mut fetched));
            for p in &buf[..fetched as usize] {
                enum_names.push(name_of(*p));
            }
            assert_eq!(enum_names, first_order);

            // Verify IShellItemArray matches the exact same order.
            let arr: IShellItemArray = fv.Items(SVGIO_ALLVIEW).unwrap();
            let arr_count = arr.GetCount().unwrap();
            let arr_names: Vec<String> = (0..arr_count)
                .map(|i| {
                    let it = arr.GetItemAt(i).unwrap();
                    let pw = it.GetDisplayName(SIGDN_PARENTRELATIVEPARSING).unwrap();
                    let s = pw.to_string().unwrap();
                    CoTaskMemFree(Some(pw.0 as *const _));
                    s
                })
                .collect();
            assert_eq!(arr_names, first_order);

            // Re-sort in place and verify the same IFolderView reflects the new order and focus.
            let second_order = vec!["02.webp".to_string(), "03.webp".to_string(), "01.webp".to_string()];
            set_active_folder_with_mode(owner, &dir_check, second_order.clone(), Some(0), true);
            let (names2, focused2) = read_order();
            assert_eq!(names2, second_order);
            assert_eq!(focused2, 0);

            CoTaskMemFree(Some(folder_pidl as *const _));
            CoUninitialize();
        });
        worker.join().unwrap();
        clear_active_folder(owner);
        std::thread::sleep(Duration::from_millis(100));
        let _ = std::fs::remove_dir_all(&dir);
    }
}
