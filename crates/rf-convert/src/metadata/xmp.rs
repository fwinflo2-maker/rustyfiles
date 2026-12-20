//! XMP (Adobe's RDF/XML metadata, in JPEGs, PNGs, WebPs, PDFs, HEICs): read into "prefix:name = value" items. A packet can hold
//! hundreds of entries (Lightroom's develop settings, an edit history): those are summed up in one line each.

use super::{Item, clip, sensitive_name};

const RDF: &str = "http://www.w3.org/1999/02/22-rdf-syntax-ns#";
const MAX_ITEMS: usize = 150;

/// The usual prefix of a namespace, for packets that name theirs otherwise.
fn known_prefix(uri: &str) -> Option<&'static str> {
    Some(match uri {
        "http://purl.org/dc/elements/1.1/" => "dc",
        "http://ns.adobe.com/xap/1.0/" => "xmp",
        "http://ns.adobe.com/xap/1.0/mm/" => "xmpMM",
        "http://ns.adobe.com/xap/1.0/rights/" => "xmpRights",
        "http://ns.adobe.com/photoshop/1.0/" => "photoshop",
        "http://ns.adobe.com/exif/1.0/" => "exif",
        "http://cipa.jp/exif/1.0/" => "exifEX",
        "http://ns.adobe.com/tiff/1.0/" => "tiff",
        "http://ns.adobe.com/exif/1.0/aux/" => "aux",
        "http://ns.adobe.com/camera-raw-settings/1.0/" => "crs",
        "http://ns.adobe.com/pdf/1.3/" => "pdf",
        "http://ns.adobe.com/pdfx/1.3/" => "pdfx",
        "http://iptc.org/std/Iptc4xmpCore/1.0/xmlns/" => "Iptc4xmpCore",
        "http://iptc.org/std/Iptc4xmpExt/2008-02-29/" => "Iptc4xmpExt",
        "http://ns.google.com/photos/1.0/camera/" => "GCamera",
        "http://ns.google.com/photos/1.0/panorama/" => "GPano",
        "http://ns.adobe.com/hdr-gain-map/1.0/" => "hdrgm",
        "http://ns.adobe.com/lightroom/1.0/" => "lr",
        "http://www.metadataworkinggroup.com/schemas/regions/" => "mwg-rs",
        "http://ns.adobe.com/xap/1.0/g/img/" => "xmpGImg",
        "http://www.aiim.org/pdfa/ns/id/" => "pdfaid",
        "http://ns.microsoft.com/photo/1.0/" => "MicrosoftPhoto",
        _ => return None,
    })
}

/// The XML of a packet: from its `<x:xmpmeta` (or `<rdf:RDF`) to its end, without the `<?xpacket?>` wrapper and padding.
fn xml_part(data: &[u8]) -> Option<String> {
    let text = String::from_utf8_lossy(data);
    let text = text.trim_start_matches('\u{feff}');
    let (start, end_tag) = if let Some(s) = text.find("<x:xmpmeta") {
        (s, "</x:xmpmeta>")
    } else if let Some(s) = text.find("<x:xapmeta") {
        (s, "</x:xapmeta>")
    } else {
        (text.find("<rdf:RDF")?, "</rdf:RDF>")
    };
    let end = text[start..].rfind(end_tag).map(|e| start + e + end_tag.len())?;
    Some(text[start..end].to_string())
}

fn name_of(node: roxmltree::ExpandedName, doc_prefix: Option<&str>) -> String {
    let local = node.name();
    match node.namespace() {
        Some(ns) => match known_prefix(ns).or(doc_prefix) {
            Some(p) => format!("{p}:{local}"),
            None => local.to_string(),
        },
        None => local.to_string(),
    }
}

/// The text of a property: plain text, the entries of an rdf:Seq / Bag / Alt joined, or a structure's parts.
fn value_of(node: roxmltree::Node) -> String {
    let lists: Vec<String> = node
        .descendants()
        .filter(|n| n.is_element() && n.tag_name().namespace() == Some(RDF) && n.tag_name().name() == "li")
        .map(|li| li.descendants().filter(|n| n.is_text()).filter_map(|n| n.text()).collect::<String>().trim().to_string())
        .filter(|s| !s.is_empty())
        .collect();
    if !lists.is_empty() {
        return lists.join("; ");
    }
    if let Some(r) = node.attribute((RDF, "resource")) {
        return r.to_string();
    }
    // a structure: its leaves "name=value"
    let leaves: Vec<String> = node
        .descendants()
        .skip(1)
        .filter(|n| n.is_element() && !n.children().any(|c| c.is_element()))
        .filter_map(|n| n.text().map(|t| format!("{}={}", n.tag_name().name(), t.trim())))
        .chain(node.descendants().skip(1).filter(|n| n.is_element()).flat_map(|n| {
            n.attributes().filter(|a| a.namespace() != Some(RDF) && a.namespace().is_some()).map(|a| format!("{}={}", a.name(), a.value())).collect::<Vec<_>>()
        }))
        .collect();
    if !leaves.is_empty() {
        return leaves.join(", ");
    }
    node.text().unwrap_or("").trim().to_string()
}

/// The items of an XMP packet (empty when it cannot be read).
pub(super) fn items(data: &[u8]) -> Vec<Item> {
    let Some(xml) = xml_part(data) else { return Vec::new() };
    let opts = roxmltree::ParsingOptions { allow_dtd: false, ..Default::default() };
    let Ok(doc) = roxmltree::Document::parse_with_options(&xml, opts) else { return Vec::new() };
    let mut out = Vec::new();
    let mut crs = 0usize;
    let mut push = |out: &mut Vec<Item>, name: String, value: String| {
        if name.starts_with("crs:") {
            crs += 1;
            return;
        }
        if value.is_empty() {
            return;
        }
        let value = if value.len() > 2000 { format!("({} characters)", value.len()) } else { clip(&value, 300) };
        out.push(Item::new(name.clone(), value, sensitive_name(&name)));
    };
    for desc in doc.descendants().filter(|n| n.is_element() && n.tag_name().namespace() == Some(RDF) && n.tag_name().name() == "Description") {
        for a in desc.attributes() {
            let Some(ns) = a.namespace() else { continue };
            if ns == RDF || ns == "http://www.w3.org/XML/1998/namespace" {
                continue;
            }
            let name = name_of(roxmltree::ExpandedName::from((ns, a.name())), desc.lookup_prefix(ns));
            push(&mut out, name, a.value().trim().to_string());
        }
        for child in desc.children().filter(|n| n.is_element()) {
            let tag = child.tag_name();
            let prefix = tag.namespace().and_then(|ns| child.lookup_prefix(ns));
            let name = name_of(tag, prefix);
            let value = match name.as_str() {
                // an edit history, thumbnails: counted, not listed
                "xmpMM:History" => format!("{} entries", child.descendants().filter(|n| n.is_element() && n.tag_name().name() == "li").count()),
                "xmp:Thumbnails" | "xmpGImg:image" => "(thumbnail)".to_string(),
                _ => value_of(child),
            };
            push(&mut out, name, value);
        }
        if out.len() >= MAX_ITEMS {
            break;
        }
    }
    out.truncate(MAX_ITEMS);
    if crs > 0 {
        out.push(Item::new("crs", format!("{crs} Camera Raw settings"), false));
    }
    out
}

/// An empty XMP packet: what a cleaned PDF's metadata stream holds when there is room for it.
pub(super) const EMPTY_PACKET: &str = concat!(
    "<?xpacket begin=\"\u{feff}\" id=\"W5M0MpCehiHzreSzNTczkc9d\"?>",
    "<x:xmpmeta xmlns:x=\"adobe:ns:meta/\"><rdf:RDF xmlns:rdf=\"http://www.w3.org/1999/02/22-rdf-syntax-ns#\"/></x:xmpmeta>",
    "<?xpacket end=\"w\"?>"
);
