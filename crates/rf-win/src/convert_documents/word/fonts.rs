//! Word can use a fallback face on the first export of a document with
//! embedded fonts. Only check faces explicitly used in text runs. The font
//! table alone also lists unused fonts, which no PDF should need to include.
use std::collections::BTreeSet;
use roxmltree::Document;

fn key(name: &str) -> String {
    name.chars().filter(|c| c.is_alphanumeric()).flat_map(char::to_lowercase).collect()
}

pub(super) fn requested(doc: &Document<'_>, table: &Document<'_>, ns: &str) -> Vec<String> {
    let embedded: BTreeSet<_> = table.descendants().filter(|n| n.has_tag_name((ns, "font")))
        .filter(|font| font.children().any(|n| n.tag_name().namespace() == Some(ns)
            && matches!(n.tag_name().name(), "embedRegular" | "embedBold" | "embedItalic" | "embedBoldItalic")))
        .filter_map(|n| n.attribute((ns, "name"))).collect();
    let mut used = BTreeSet::new();
    if !embedded.is_empty() {
        for fonts in doc.descendants().filter(|n| n.has_tag_name((ns, "rFonts"))) {
            let Some(run) = fonts.parent_element().and_then(|p| p.parent_element()) else { continue };
            if !run.has_tag_name((ns, "r")) || !run.children().any(|n| n.has_tag_name((ns, "t")) && n.text().is_some_and(|s| !s.trim().is_empty())) {
                continue;
            }
            for attr in ["ascii", "hAnsi", "eastAsia", "cs"] {
                if let Some(name) = fonts.attribute((ns, attr)) && embedded.contains(name) && !name.is_empty() {
                    used.insert(name.to_owned());
                }
            }
        }
    }
    used.into_iter().collect()
}

// This is a retry signal for Word's PDF writer, not a general PDF parser.
// Word emits /BaseFont/ABCDEF+Source#20Code#20Pro, sometimes with style suffixes.
pub(super) fn missing(pdf: &[u8], requested: &[String]) -> Vec<String> {
    if requested.is_empty() {
        return Vec::new();
    }
    let mut fonts = BTreeSet::new();
    let mut tokens = pdf.split(|b| *b == b'/');
    while let Some(part) = tokens.next() {
        if part.trim_ascii() != b"BaseFont" {
            continue;
        }
        let Some(token) = tokens.next() else { break };
        let face = if token.len() >= 7 && token[6] == b'+' && token[..6].iter().all(u8::is_ascii_uppercase) {
            &token[7..]
        } else {
            token
        };
        let end = face.iter().take(256).position(|b| b.is_ascii_whitespace() || b"<>[]()".contains(b)).unwrap_or(face.len().min(256));
        fonts.insert(key(&String::from_utf8_lossy(&face[..end]).replace("#20", " ")));
    }
    requested.iter().filter(|name| {
        let family = key(name);
        !fonts.iter().any(|f| f.starts_with(&family))
    }).cloned().collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn first_export_substitution_is_detected() {
        let names = vec!["Source Code Pro".into()];
        assert_eq!(missing(b"/BaseFont/BCDJEE+Calibri/Encoding/WinAnsiEncoding", &names), names);
        assert!(missing(b"/BaseFont/BCDJEE+Source#20Code#20Pro/Encoding/WinAnsiEncoding", &names).is_empty());
        assert!(missing(b"/BaseFont /ABCDEF+SourceCodePro-BoldMT >>", &names).is_empty());
        assert!(missing(b"/BaseFont/BCDJEE+Calibri", &[]).is_empty());
    }

    #[test]
    fn only_embedded_faces_actually_used_in_runs_are_checked() {
        let doc = Document::parse(r#"<w:r xmlns:w="w"><w:rPr><w:rFonts w:ascii="Code" w:hAnsi="Code" w:cs="Local"/></w:rPr><w:t>Hi</w:t></w:r>"#).unwrap();
        let xml = r#"<w:fonts xmlns:w="w"><w:font w:name="Code"><w:embedRegular/></w:font><w:font w:name="Unused"><w:embedBold/></w:font></w:fonts>"#;
        assert_eq!(requested(&doc, &Document::parse(xml).unwrap(), "w"), ["Code"]);
    }
}
