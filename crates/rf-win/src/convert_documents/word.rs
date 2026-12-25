//! Use the installed desktop Word to render the original file, including its page setup,
//! sections and headers. A separate automation instance leaves open documents alone.

use std::path::Path;

use anyhow::{Context, Result, ensure};
use windows::Win32::System::Com::{
    CLSCTX_LOCAL_SERVER, CoCreateInstance, DISPATCH_FLAGS, DISPATCH_METHOD, DISPATCH_PROPERTYGET,
    DISPATCH_PROPERTYPUT, DISPPARAMS, IDispatch,
};
use windows::Win32::System::Ole::DISPID_PROPERTYPUT;
use windows::Win32::System::Variant::VARIANT;
use windows::core::{BSTR, GUID, HSTRING, PCWSTR};

const WORD_APPLICATION: GUID = GUID::from_u128(0x000209ff_0000_0000_c000_000000000046);
const WD_EXPORT_FORMAT_PDF: i32 = 17;
const MSO_AUTOMATION_SECURITY_FORCE_DISABLE: i32 = 3;

mod contents;
mod fonts;
mod repair;

// Late binding avoids depending on a particular version of the Office type library.
fn invoke(obj: &IDispatch, name: &str, flags: DISPATCH_FLAGS, args: &mut [VARIANT]) -> Result<VARIANT> {
    let member = HSTRING::from(name);
    let mut id = 0;
    let mut put = DISPID_PROPERTYPUT;
    let mut result = VARIANT::default();
    // Automation takes positional arguments last to first, and a named value for property puts.
    args.reverse();
    let mut params = DISPPARAMS { rgvarg: args.as_mut_ptr(), cArgs: args.len() as u32, ..Default::default() };
    if flags == DISPATCH_PROPERTYPUT {
        params.rgdispidNamedArgs = &mut put;
        params.cNamedArgs = 1;
    }
    // The name, arguments and result all live through these synchronous calls.
    unsafe {
        obj.GetIDsOfNames(&GUID::zeroed(), &PCWSTR(member.as_ptr()), 1, 0, &mut id)?;
        obj.Invoke(id, &GUID::zeroed(), 0, flags, &params, Some(&mut result), None, None)
            .with_context(|| format!("Microsoft Word could not complete {name}"))?;
    }
    Ok(result)
}

struct Word(IDispatch);

fn get(obj: &IDispatch, name: &str) -> Result<VARIANT> {
    invoke(obj, name, DISPATCH_PROPERTYGET, &mut [])
}

fn object(obj: &IDispatch, name: &str) -> Result<IDispatch> {
    Ok(IDispatch::try_from(&get(obj, name)?)?)
}

impl Drop for Word {
    fn drop(&mut self) {
        // wdDoNotSaveChanges also closes the read-only document on an export error.
        let _ = invoke(&self.0, "Quit", DISPATCH_METHOD, &mut [0i32.into()]);
    }
}

// Only a missing installation should select the built-in writer. A failed
// Word export must not silently replace the requested layout with reflow.
fn start(class: &GUID) -> Result<Option<Word>> {
    use windows::Win32::Foundation::{CO_E_APPNOTFOUND, REGDB_E_CLASSNOTREG};
    crate::shell::ensure_com();
    match unsafe { CoCreateInstance(class, None, CLSCTX_LOCAL_SERVER) } {
        Ok(app) => Ok(Some(Word(app))),
        Err(e) if matches!(e.code(), REGDB_E_CLASSNOTREG | CO_E_APPNOTFOUND) => Ok(None),
        Err(e) => Err(e).context("Microsoft Word could not start"),
    }
}

fn render(word: Word, source: &Path, output: &Path, check_fonts: bool, notes: &mut Vec<String>) -> Result<()> {
    let app = &word.0;
    invoke(app, "Visible", DISPATCH_PROPERTYPUT, &mut [false.into()])?;
    invoke(app, "DisplayAlerts", DISPATCH_PROPERTYPUT, &mut [0i32.into()])?;
    invoke(app, "AutomationSecurity", DISPATCH_PROPERTYPUT, &mut [MSO_AUTOMATION_SECURITY_FORCE_DISABLE.into()])?;
    let documents = object(app, "Documents")?;
    let options = object(app, "Options")?;
    let links = get(&options, "UpdateLinksAtOpen")?;
    invoke(&options, "UpdateLinksAtOpen", DISPATCH_PROPERTYPUT, &mut [false.into()])?;
    // FileName, ConfirmConversions, ReadOnly, AddToRecentFiles.
    let open = |repair: bool| {
        let mut args: Vec<VARIANT> = vec![source.to_string_lossy().as_ref().into(), false.into(), true.into(), false.into()];
        if repair {
            // OpenAndRepair is the fourteenth argument of Documents.Open.
            args.resize_with(13, VARIANT::default);
            args.push(true.into());
        }
        invoke(&documents, "Open", DISPATCH_METHOD, &mut args)
    };
    let opened = open(false).or_else(|first| {
        let repaired = open(true).with_context(|| format!("Normal open failed ({first:#}) and Word could not repair the copy"))?;
        notes.push("Word used Open and Repair on a temporary copy. Check the PDF for missing content.".into());
        Ok::<_, anyhow::Error>(repaired)
    });
    invoke(&options, "UpdateLinksAtOpen", DISPATCH_PROPERTYPUT, &mut [links])?;
    let doc = IDispatch::try_from(&opened.context("Check that Word can open the document without prompting")?)?;
    contents::preserve_titles(&doc).context("Could not preserve the Word table of contents")?;
    if check_fonts {
        invoke(&doc, "Repaginate", DISPATCH_METHOD, &mut [])?;
    }
    invoke(&doc, "ExportAsFixedFormat", DISPATCH_METHOD, &mut [
        output.to_string_lossy().as_ref().into(), WD_EXPORT_FORMAT_PDF.into(), false.into(),
    ])?;
    Ok(())
}

struct Scratch(std::path::PathBuf);

impl Drop for Scratch {
    fn drop(&mut self) {
        // Only the unique directory we created, including Word's lock files.
        if let Err(e) = std::fs::remove_dir_all(&self.0) {
            log::warn!("Word export cleanup: {e}");
        }
    }
}

fn private_copy(source: &Path, dir: &Path) -> Result<std::path::PathBuf> {
    let input = dir.join(source.file_name().context("missing DOCX name")?);
    ensure!(std::fs::metadata(source)?.len() <= rf_convert::doc::MAX_DOC_BYTES, "the document is too large");
    // CopyFile on Windows preserves alternate streams such as Zone.Identifier.
    // Word never opens the source, even on the repair and font retry paths.
    let size = std::fs::copy(source, &input)?;
    ensure!(size <= rf_convert::doc::MAX_DOC_BYTES, "the document is too large");
    let mut permissions = std::fs::metadata(&input)?.permissions();
    if permissions.readonly() {
        permissions.set_readonly(false);
        std::fs::set_permissions(&input, permissions)?;
    }
    Ok(input)
}

fn export_bytes(word: Word, input: &Path, output: &Path, check_fonts: bool, notes: &mut Vec<String>) -> Result<Vec<u8>> {
    render(word, input, output, check_fonts, notes)?;
    let bytes = std::fs::read(output)?;
    ensure!(bytes.starts_with(b"%PDF-"), "Word did not produce a PDF");
    Ok(bytes)
}

pub(super) fn export(source: &Path) -> Result<rf_convert::Converted> {
    export_with(source, &WORD_APPLICATION)
}

fn export_with(source: &Path, class: &GUID) -> Result<rf_convert::Converted> {
    let path = std::env::temp_dir().join(format!("rf-word-{:?}", GUID::new()?));
    std::fs::create_dir(&path)?;
    let dir = Scratch(path);
    let input = private_copy(source, &dir.0)?;
    let mut notes = Vec::new();
    let expected = repair::prepare(&input, &mut notes)?;
    let Some(word) = start(class)? else {
        return rf_convert::convert_document_file(source, rf_convert::DocFormat::Pdf);
    };
    let mut bytes = export_bytes(word, &input, &dir.0.join("export.pdf"), !expected.is_empty(), &mut notes)?;
    let mut missing = fonts::missing(&bytes, &expected);
    if !missing.is_empty() {
        // A fresh Word session reopens the embedded fonts. Keep the first
        // PDF if the retry fails or loses a font that worked the first time.
        let retry = start(class).and_then(|word| {
            export_bytes(word.context("Word is unavailable")?, &input, &dir.0.join("retry.pdf"), true, &mut Vec::new())
        });
        if let Ok(other) = retry {
            let remaining = fonts::missing(&other, &expected);
            if remaining.len() < missing.len() && remaining.iter().all(|name| missing.contains(name)) {
                bytes = other;
                missing = remaining;
            }
        }
    }
    if !missing.is_empty() {
        notes.push(format!("Could not verify these embedded fonts in the PDF: {}", missing.join(", ")));
    }
    let parent = source.parent().context("the document has no folder")?;
    let path = rf_convert::write_new(parent, &rf_convert::target_name(source, "pdf"), &bytes)?;
    Ok(rf_convert::Converted { files: vec![path], notes })
}

#[test]
fn missing_word_uses_the_builtin_writer_with_its_layout_note() {
    use rf_convert::DocFormat;
    let dir = std::env::temp_dir().join(format!("rf-test-{:?}", GUID::new().unwrap()));
    std::fs::create_dir(&dir).unwrap();
    let dir = Scratch(dir);
    let md = dir.0.join("sample.md");
    std::fs::write(&md, "# Sample").unwrap();
    let source = rf_convert::convert_document_file(&md, DocFormat::Docx).unwrap().files.remove(0);
    let original = std::fs::read(&source).unwrap();
    let expected = rf_convert::convert_document_file(&source, DocFormat::Pdf).unwrap();
    // An unregistered class exercises the missing-Word path even on Office PCs.
    let made = export_with(&source, &GUID::new().unwrap()).unwrap();
    assert!(!made.notes.is_empty());
    assert_eq!(made.notes, expected.notes);
    assert_ne!(made.files, expected.files);
    assert!(std::fs::read(&made.files[0]).unwrap().starts_with(b"%PDF-"));
    assert_eq!(std::fs::read(source).unwrap(), original);
}
