//! Host-side loading of nested `<s3dx:svg3dx>` recipe XML for core NestCtx.
//! Mirrors svg3dx-viewer `collectNestedDocuments` (package assets + filesystem).

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};

use indexmap::IndexMap;

const MAX_NEST_DOCS: usize = 64;

fn join_doc_relative(base_doc_path: &str, rel: &str) -> String {
    let clean = rel.replace('\\', "/");
    let clean = clean.trim_start_matches("./");
    if base_doc_path.is_empty() {
        return clean.to_string();
    }
    match base_doc_path.rsplit_once('/') {
        Some((parent, _)) if !parent.is_empty() => format!("{parent}/{clean}"),
        _ => clean.to_string(),
    }
}

/// Scan `<s3dx:svg3dx … href="…">` / `<svg3dx href="…">` (draft 0.2).
fn scan_svg3dx_hrefs(xml: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut seen = HashSet::new();
    let lower = xml.to_ascii_lowercase();
    let mut search_from = 0usize;
    while let Some(rel) = lower[search_from..].find("svg3dx") {
        let start = search_from + rel;
        // Require a tag open before the name: `<` … `svg3dx`
        let tag_open = xml[..start].rfind('<');
        let Some(tag_open) = tag_open else {
            search_from = start + 6;
            continue;
        };
        let between = xml[tag_open + 1..start].trim();
        // Allow optional prefix `s3dx:` / `foo:`
        let ok_prefix = between.is_empty()
            || (between.ends_with(':')
                && between[..between.len() - 1]
                    .chars()
                    .all(|c| c.is_ascii_alphanumeric() || c == '.' || c == '-' || c == '_'));
        if !ok_prefix {
            search_from = start + 6;
            continue;
        }
        let after_name = start + 6;
        if after_name < xml.len() {
            let c = xml.as_bytes()[after_name];
            if c.is_ascii_alphanumeric() || c == b':' || c == b'-' || c == b'_' {
                search_from = after_name;
                continue;
            }
        }
        let rest = &xml[after_name..];
        let end = rest
            .find('>')
            .map(|i| after_name + i)
            .unwrap_or(xml.len());
        let attrs = &xml[after_name..end];
        if let Some(href) = extract_href_attr(attrs) {
            let href = href.trim();
            if !href.is_empty() && seen.insert(href.to_string()) {
                out.push(href.to_string());
            }
        }
        search_from = end.max(after_name + 1);
    }
    out
}

fn extract_href_attr(attrs: &str) -> Option<String> {
    let lower = attrs.to_ascii_lowercase();
    let mut from = 0usize;
    while let Some(rel) = lower[from..].find("href") {
        let at = from + rel;
        // word boundary
        if at > 0 {
            let prev = attrs.as_bytes()[at - 1];
            if prev.is_ascii_alphanumeric() || prev == b':' || prev == b'-' || prev == b'_' {
                from = at + 4;
                continue;
            }
        }
        let after = at + 4;
        let mut i = after;
        let bytes = attrs.as_bytes();
        while i < bytes.len() && bytes[i].is_ascii_whitespace() {
            i += 1;
        }
        if i >= bytes.len() || bytes[i] != b'=' {
            from = after;
            continue;
        }
        i += 1;
        while i < bytes.len() && bytes[i].is_ascii_whitespace() {
            i += 1;
        }
        if i >= bytes.len() {
            return None;
        }
        let quote = bytes[i];
        if quote != b'"' && quote != b'\'' {
            from = after;
            continue;
        }
        i += 1;
        let value_start = i;
        while i < bytes.len() && bytes[i] != quote {
            i += 1;
        }
        return Some(attrs[value_start..i].to_string());
    }
    None
}

fn is_forbidden_href(href: &str) -> bool {
    let lower = href.to_ascii_lowercase();
    if href.is_empty() {
        return true;
    }
    if href.starts_with('#') && !href.contains('/') {
        return true;
    }
    if lower.starts_with("data:") {
        return true;
    }
    if lower.ends_with(".svg3dxz") {
        return true;
    }
    if lower.starts_with("http:")
        || lower.starts_with("https:")
        || lower.starts_with("blob:")
        || lower.starts_with("file:")
        || href.starts_with("//")
    {
        return true;
    }
    href.split('/').any(|p| p == "..")
}

fn load_recipe_text(
    path: &str,
    assets: &IndexMap<String, Vec<u8>>,
    document_dir: Option<&Path>,
) -> Option<String> {
    if let Some(bytes) = assets.get(path) {
        return String::from_utf8(bytes.clone()).ok();
    }
    for (k, bytes) in assets {
        if k.replace('\\', "/") == path {
            return String::from_utf8(bytes.clone()).ok();
        }
    }
    let dir = document_dir?;
    let file = dir.join(path.replace('/', std::path::MAIN_SEPARATOR_STR));
    std::fs::read_to_string(file).ok()
}

/// Recursively collect nested recipe XML for every `<s3dx:svg3dx href>` reachable
/// from `root_xml`. Keys are root-relative paths (same as core NestCtx).
pub fn collect_nested_documents(
    root_xml: &str,
    assets: &IndexMap<String, Vec<u8>>,
    document_dir: Option<&Path>,
) -> (HashMap<String, String>, Vec<String>) {
    let mut docs = HashMap::new();
    let mut warnings = Vec::new();
    let mut queue: Vec<(String, String)> = vec![("".into(), root_xml.to_string())];
    let mut queued = HashSet::new();

    while let Some((doc_path, xml)) = queue.pop() {
        if docs.len() >= MAX_NEST_DOCS {
            break;
        }
        for href in scan_svg3dx_hrefs(&xml) {
            if is_forbidden_href(&href) {
                continue;
            }
            let child_path = join_doc_relative(&doc_path, &href);
            if docs.contains_key(&child_path) || !queued.insert(child_path.clone()) {
                continue;
            }
            match load_recipe_text(&child_path, assets, document_dir) {
                Some(text) => {
                    if docs.len() >= MAX_NEST_DOCS {
                        break;
                    }
                    docs.insert(child_path.clone(), text.clone());
                    queue.push((child_path, text));
                }
                None => {
                    warnings.push(format!("s3dx:svg3dx failed to load '{child_path}'"));
                }
            }
        }
    }

    (docs, warnings)
}

/// Parent directory of a document path hint (file on disk), if usable.
pub fn document_dir_from_hint(hint: Option<&str>) -> Option<PathBuf> {
    let hint = hint?;
    let path = Path::new(hint);
    if path.is_file() || path.extension().is_some() {
        return path.parent().map(|p| p.to_path_buf());
    }
    if path.is_dir() {
        return Some(path.to_path_buf());
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn scans_prefixed_and_bare_svg3dx_href() {
        let xml = r#"
          <s3dx:svg3dx href="parts/a.svg3dx" model="m"/>
          <svg3dx href='parts/b.svg3dx'/>
          <s3dx:box href="not-a-recipe"/>
        "#;
        let hrefs = scan_svg3dx_hrefs(xml);
        assert_eq!(hrefs, vec!["parts/a.svg3dx", "parts/b.svg3dx"]);
    }

    #[test]
    fn rejects_parent_traversal() {
        assert!(is_forbidden_href("../x.svg3dx"));
        assert!(!is_forbidden_href("parts/x.svg3dx"));
    }
}
