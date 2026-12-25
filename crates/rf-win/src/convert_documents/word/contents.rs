//! Some DOCX producers put the entry title and tab inside the cached PAGEREF
//! result. Word replaces that whole result with a page number when printing.
//! In the private Word session, move only the misplaced formatted runs out of
//! the field. Rebuilding the TOC would discard manually added entries.

use super::*;

const WD_FIELD_PAGE_REF: i32 = 37;
const WD_FIELD_HYPERLINK: i32 = 88;

fn number(obj: &IDispatch, name: &str) -> Result<i32> {
    Ok(i32::try_from(&get(obj, name)?)?)
}

fn text(range: &IDispatch) -> Result<String> {
    Ok(BSTR::try_from(&get(range, "Text")?)?.to_string())
}

fn item(collection: &IDispatch, key: VARIANT) -> Result<IDispatch> {
    Ok(IDispatch::try_from(&invoke(collection, "Item", DISPATCH_METHOD | DISPATCH_PROPERTYGET, &mut [key])?)?)
}

fn entry(value: &str) -> Option<(&str, &str)> {
    let (title, page) = value.rsplit_once('\t')?;
    if title.trim().is_empty() || title.contains(['\r', '\n', '\u{7}', '\u{13}', '\u{14}', '\u{15}']) {
        return None;
    }
    let label = page.trim();
    let numeric = label.chars().any(char::is_numeric);
    let roman = label.chars().all(|c| "IVXLCDMivxlcdm".contains(c));
    (!label.is_empty() && (numeric || roman)).then_some((title, page))
}

fn target(code: &str) -> Option<&str> {
    let mut parts = code.split_whitespace();
    if !parts.next()?.eq_ignore_ascii_case("PAGEREF") {
        return None;
    }
    let key = parts.next()?.trim_matches('"');
    (!key.is_empty() && !key.starts_with('\\')).then_some(key)
}

fn links_to(code: &str, key: &str) -> bool {
    let mut words = code.split_whitespace();
    words.any(|w| w.eq_ignore_ascii_case("\\l")) && words.next().is_some_and(|w| w.trim_matches('"') == key)
}

// A point bookmark on a section break sometimes belongs to the next heading.
// Only redirect this entry when the title agrees exactly. Keep other references
// to the old bookmark intact, including ones outside the table of contents.
fn heading_target(doc: &IDispatch, key: &str, title: &str) -> Result<Option<String>> {
    let marks = object(doc, "Bookmarks")?;
    if !bool::try_from(&invoke(&marks, "Exists", DISPATCH_METHOD, &mut [key.into()])?)? {
        return Ok(None);
    }
    let mark = object(&item(&marks, key.into())?, "Range")?;
    if number(&mark, "Start")? != number(&mark, "End")? {
        return Ok(None);
    }
    let para = item(&object(&mark, "Paragraphs")?, 1i32.into())?;
    if text(&object(&para, "Range")?)? != "\u{c}" {
        return Ok(None);
    }
    let next = invoke(&para, "Next", DISPATCH_METHOD, &mut [])?;
    let Ok(next) = IDispatch::try_from(&next) else { return Ok(None) };
    let range = object(&next, "Range")?;
    if number(&next, "OutlineLevel")? >= 10 || text(&range)?.trim() != title.trim() {
        return Ok(None);
    }
    let name = format!("RF{:032X}", GUID::new()?.to_u128());
    invoke(&range, "Collapse", DISPATCH_METHOD, &mut [1i32.into()])?;
    invoke(&marks, "Add", DISPATCH_METHOD, &mut [name.as_str().into(), range.into()])?;
    Ok(Some(name))
}

fn restore_entry(doc: &IDispatch, fields: &IDispatch, index: i32, field: &IDispatch) -> Result<()> {
    let result = object(field, "Result")?;
    let cached = text(&result)?;
    let Some((title, page)) = entry(&cached) else { return Ok(()) };
    let code = object(field, "Code")?;
    let instruction = text(&code)?;
    let Some(key) = target(&instruction) else { return Ok(()) };
    let replacement = heading_target(doc, key, title)?;
    if let Some(new) = &replacement {
        invoke(&code, "Text", DISPATCH_PROPERTYPUT, &mut [instruction.replacen(key, new, 1).as_str().into()])?;
    }

    // The preceding number and tab can each have an internal hyperlink. Put
    // the title inside the adjacent tab link so it remains clickable as well.
    let mut position = number(&code, "Start")? - 1;
    for i in ((index - 2).max(1)..index).rev() {
        let link = item(fields, i.into())?;
        if number(&link, "Type")? != WD_FIELD_HYPERLINK {
            break;
        }
        let link_code = object(&link, "Code")?;
        let instruction = text(&link_code)?;
        if !links_to(&instruction, key) {
            break;
        }
        if let Some(new) = &replacement {
            invoke(&link_code, "Text", DISPATCH_PROPERTYPUT, &mut [instruction.replacen(key, new, 1).as_str().into()])?;
            position = number(&code, "Start")? - 1;
        }
    }
    if index > 1 {
        let previous = item(fields, (index - 1).into())?;
        if number(&previous, "Type")? == WD_FIELD_HYPERLINK {
            let tab = object(&previous, "Result")?;
            if number(&tab, "End")? == position - 1 && text(&tab)? == "\t"
                && links_to(&text(&object(&previous, "Code")?)?, replacement.as_deref().unwrap_or(key)) {
                position -= 1;
            }
        }
    }
    // Word ranges count UTF-16 code units. Count from the end to leave all
    // original title runs (including superscripts and RTL text) to Word.
    let end = number(&result, "End")? - i32::try_from(page.encode_utf16().count())?;
    invoke(&result, "End", DISPATCH_PROPERTYPUT, &mut [end.into()])?;
    ensure!(text(&result)? == format!("{title}\t"), "unexpected page reference range");
    let dest = IDispatch::try_from(&invoke(doc, "Range", DISPATCH_METHOD, &mut [position.into(), position.into()])?)?;
    invoke(&dest, "FormattedText", DISPATCH_PROPERTYPUT, &mut [get(&result, "FormattedText")?])?;
    invoke(&result, "Delete", DISPATCH_METHOD, &mut [])?;
    Ok(())
}

pub(super) fn preserve_titles(doc: &IDispatch) -> Result<()> {
    let tables = object(doc, "TablesOfContents")?;
    for t in (1..=number(&tables, "Count")?).rev() {
        let range = object(&item(&tables, t.into())?, "Range")?;
        let fields = object(&range, "Fields")?;
        // Walk backwards so inserting text cannot invalidate later positions.
        for i in (1..=number(&fields, "Count")?).rev() {
            let field = item(&fields, i.into())?;
            if number(&field, "Type")? == WD_FIELD_PAGE_REF && !bool::try_from(&get(&field, "Locked")?)? {
                restore_entry(doc, &fields, i, &field)?;
            }
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn preserves_multilingual_titles_and_page_labels() {
        for (title, page) in [("A\u{301} ∑ 🛰️", "12"), ("مقدمة", "٣"), ("מבוא", "vii"), ("目次", "３"), ("標題", "2-4")] {
            assert_eq!(entry(&format!("{title}\t{page}")), Some((title, page)));
        }
    }

    #[test]
    fn regular_fields_and_incomplete_entries_are_untouched() {
        for value in ["12", "xii", "\t12", "Heading\t", "Heading\tError!", "A\rB\t2", "A\u{13}B\t1"] {
            assert_eq!(entry(value), None);
        }
        assert_eq!(target(" REF _Toc4 "), None);
        assert_eq!(target(" PAGEREF \\h "), None);
        assert_eq!(target(" PAGEREF \"_Toc4\" \\h "), Some("_Toc4"));
        assert!(links_to("HYPERLINK \\l \"_Toc4\" \\h", "_Toc4"));
        assert!(!links_to("HYPERLINK \\l \"_Toc40\" \\h", "_Toc4"));
    }
}
