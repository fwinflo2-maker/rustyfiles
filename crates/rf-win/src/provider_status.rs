//! The status flyout that Explorer shows for a registered cloud files provider.
//!
//! The installed application's windows.cloudFiles extension names its status UI source factory.
//! Ask that factory for the root's status and commands, not for the files themselves. Providers
//! without this extension (and Windows versions that cannot activate it) simply have no flyout.

use std::path::{Component, Path, PathBuf};
use windows::core::{GUID, HSTRING, Result};
use windows::Storage::Provider::{IStorageProviderStatusUISourceFactory, IStorageProviderUICommand, StorageProviderStatusUI, StorageProviderUICommandState};
use windows::Win32::System::Com::{CLSCTX_LOCAL_SERVER, COINIT_MULTITHREADED, CoCreateInstance, CoInitializeEx, CoUninitialize};

#[derive(Clone, Debug)]
pub struct StatusRoot {
    pub name: String,
    path: PathBuf,
    id: String,
    factory: GUID,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Slot {
    MoreInfo,
    Primary,
    Secondary(u32),
}

#[derive(Clone, Debug)]
pub struct Command {
    slot: Slot,
    pub label: String,
    pub enabled: bool,
}

#[derive(Clone, Debug, Default)]
pub struct Status {
    pub state: String,
    pub quota: String,
    pub message: String,
    pub commands: Vec<Command>,
}

fn manifest_factory(xml: &str, app_id: &str) -> Option<GUID> {
    let doc = roxmltree::Document::parse(xml).ok()?;
    let app = doc.descendants().find(|n| n.has_tag_name("Application") && n.attribute("Id") == Some(app_id))?;
    let extension = app.descendants().find(|n| n.has_tag_name("Extension") && n.attribute("Category") == Some("windows.cloudFiles"))?;
    let entry = extension.descendants().find(|n| n.has_tag_name(("http://schemas.microsoft.com/appx/manifest/cloudfiles/windows10/2", "StorageProviderStatusUISourceFactory")))?;
    GUID::try_from(entry.attribute("Clsid")?.trim_matches(|c| c == '{' || c == '}')).ok()
}

fn contains_path(root: &Path, path: &Path) -> bool {
    if path.components().any(|c| c == Component::ParentDir) {
        return false;
    }
    let folded = |p: &Path| {
        let s = p.to_string_lossy().replace('/', "\\");
        s.strip_prefix(r"\\?\").unwrap_or(&s).trim_end_matches('\\').to_lowercase()
    };
    let (root, path) = (folded(root), folded(path));
    !root.is_empty() && (path == root || path.strip_prefix(&root).is_some_and(|rest| rest.starts_with('\\')))
}

/// The innermost matching root, if providers have registered nested roots. No file or registry access.
pub fn for_path<'a>(roots: &'a [StatusRoot], path: &Path) -> Option<&'a StatusRoot> {
    roots.iter().filter(|r| contains_path(&r.path, path)).max_by_key(|r| r.path.as_os_str().len())
}

/// Discover declared factories for this user's registered roots, off the UI thread.
pub fn list() -> Vec<StatusRoot> {
    let Some(sid) = crate::dock::startuser::current_sid() else { return Vec::new() };
    let Ok(root) = windows_registry::LOCAL_MACHINE.open(crate::syncroots::KEY) else { return Vec::new() };
    let Ok(ids) = root.keys() else { return Vec::new() };
    let mut factories = std::collections::HashMap::new();
    let mut out = Vec::new();
    for id in ids {
        let Ok(key) = root.open(&id) else { continue };
        let Ok(path) = key.open("UserSyncRoots").and_then(|u| u.get_string(&sid)) else { continue };
        let Ok(aumid) = key.get_string("AUMID") else { continue };
        let factory = *factories.entry(aumid.clone()).or_insert_with(|| {
            let (family, app_id) = aumid.split_once('!')?;
            let dir = crate::dock::iconload::package_dir(family)?;
            let xml = std::fs::read_to_string(dir.join("AppxManifest.xml")).ok()?;
            manifest_factory(&xml, app_id)
        });
        let Some(factory) = factory else { continue };
        let display = key.get_string("DisplayNameResource").ok()
            .and_then(|d| if d.starts_with('@') { crate::syncroots::resolve_resource(&d) } else { Some(d) });
        let path = PathBuf::from(crate::localized::expand_env(&path));
        if path.is_absolute() {
            out.push(StatusRoot { name: crate::syncroots::shown_name(display.as_deref(), &id), path, id, factory });
        }
    }
    out
}

// Keep COM objects on the calling background thread, balancing COM initialization even on error.
struct Apartment(bool);
impl Apartment {
    fn new() -> Result<Self> {
        let hr = unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) };
        // A shared executor thread may already have a shell STA; COM can still make calls there.
        if hr == windows::Win32::Foundation::RPC_E_CHANGED_MODE {
            return Ok(Self(false));
        }
        hr.ok()?;
        Ok(Self(true))
    }
}
impl Drop for Apartment {
    fn drop(&mut self) {
        if self.0 { unsafe { CoUninitialize() }; }
    }
}

fn status_ui(root: &StatusRoot) -> Result<StorageProviderStatusUI> {
    let factory: IStorageProviderStatusUISourceFactory = unsafe { CoCreateInstance(&root.factory, None, CLSCTX_LOCAL_SERVER)? };
    factory.GetStatusUISource(&HSTRING::from(&root.id))?.GetStatusUI()
}

fn command(ui: &StorageProviderStatusUI, slot: Slot) -> Result<IStorageProviderUICommand> {
    match slot {
        Slot::MoreInfo => ui.MoreInfoUI()?.Command(),
        Slot::Primary => ui.ProviderPrimaryCommand(),
        Slot::Secondary(i) => ui.ProviderSecondaryCommands()?.GetAt(i),
    }
}

fn describe(ui: &StorageProviderStatusUI, slot: Slot) -> Option<Command> {
    let c = command(ui, slot).ok()?;
    let label = c.Label().ok()?.to_string();
    let state = c.State().ok()?;
    if label.trim().is_empty() || state == StorageProviderUICommandState::Hidden {
        return None;
    }
    Some(Command { slot, label, enabled: state == StorageProviderUICommandState::Enabled })
}

/// Read a current snapshot, including the provider's localized labels. No file contents are accessed.
pub fn read(root: &StatusRoot) -> Result<Status> {
    let _apartment = Apartment::new()?;
    let ui = status_ui(root)?;
    let mut result = Status {
        state: ui.ProviderStateLabel().unwrap_or_default().to_string(),
        quota: ui.QuotaUI().and_then(|q| q.QuotaUsedLabel()).unwrap_or_default().to_string(),
        message: ui.MoreInfoUI().and_then(|m| m.Message()).unwrap_or_default().to_string(),
        commands: Vec::new(),
    };
    let secondary = ui.ProviderSecondaryCommands().and_then(|v| v.Size()).unwrap_or(0).min(32);
    result.commands.extend([Slot::MoreInfo, Slot::Primary].into_iter().chain((0..secondary).map(Slot::Secondary)).filter_map(|s| describe(&ui, s)));
    Ok(result)
}

/// Reacquire the command at click time. A provider can change or hide its commands between readings;
/// do not execute a different or disabled command in place of the one the user clicked.
pub fn invoke(root: &StatusRoot, selected: &Command) -> Result<bool> {
    let _apartment = Apartment::new()?;
    let ui = status_ui(root)?;
    let c = command(&ui, selected.slot)?;
    if !selected.enabled || c.State()? != StorageProviderUICommandState::Enabled || c.Label()?.to_string() != selected.label {
        return Ok(false);
    }
    c.Invoke()?;
    Ok(true)
}

#[cfg(test)]
mod tests {
    use super::*;
    const CLSID: &str = "11111111-2222-3333-4444-555555555555";
    const MANIFEST: &str = r#"<Package xmlns="http://schemas.microsoft.com/appx/manifest/foundation/windows10"
        xmlns:d="http://schemas.microsoft.com/appx/manifest/desktop/windows10/3"
        xmlns:c="http://schemas.microsoft.com/appx/manifest/cloudfiles/windows10/2">
        <Applications><Application Id="Other"><Extensions><d:Extension Category="windows.cloudFiles"><d:CloudFiles>
          <c:StorageProviderStatusUISourceFactory Clsid="aaaaaaaa-bbbb-cccc-dddd-eeeeeeeeeeee"/>
        </d:CloudFiles></d:Extension></Extensions></Application>
        <Application Id="App"><Extensions><d:Extension Category="windows.cloudFiles"><d:CloudFiles>
          <c:StorageProviderStatusUISourceFactory Clsid="11111111-2222-3333-4444-555555555555"/>
        </d:CloudFiles></d:Extension></Extensions></Application></Applications></Package>"#;

    #[test]
    fn an_existing_sta_can_use_the_status_reader() {
        std::thread::spawn(|| {
            use windows::Win32::System::Com::COINIT_APARTMENTTHREADED;
            unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED).ok().unwrap() };
            let apartment = Apartment::new();
            assert!(apartment.is_ok());
            assert!(!apartment.unwrap().0);
            unsafe { CoUninitialize() };
        }).join().unwrap();
    }

    #[test]
    fn only_the_registered_application_supplies_the_factory() {
        assert_eq!(manifest_factory(MANIFEST, "App"), GUID::try_from(CLSID).ok());
        assert_eq!(manifest_factory(MANIFEST, "Missing"), None);
        assert_eq!(manifest_factory(&MANIFEST.replace("windows.cloudFiles", "windows.other"), "App"), None);
        assert_eq!(manifest_factory(&MANIFEST.replace(CLSID, "not-a-guid"), "App"), None);
    }

    #[test]
    fn only_the_root_and_its_descendants_match() {
        let root = Path::new(r"C:\Users\me\Cloud");
        assert!(contains_path(root, Path::new(r"c:\users\me\CLOUD")));
        assert!(contains_path(root, Path::new(r"\\?\C:\Users\me\Cloud\Photos")));
        assert!(!contains_path(root, Path::new(r"C:\Users\me\Cloudy")));
        assert!(!contains_path(root, Path::new(r"C:\Users\me\Cloud\..\other")));
    }
}
