//! wasm-bindgen exports for svg3dx-preview.

use std::collections::HashMap;

use svg3dx_preview::{preview_document_bytes, PreviewOptions, PreviewQuality};
use wasm_bindgen::prelude::*;

/// Generate a PNG preview from document bytes.
///
/// `quality`: `"fast"` | `"near"`
/// `params_json`: optional JSON object of string params (empty string ok)
/// `model`: optional active model id
/// `hint`: optional filename hint (e.g. `"model.svg3dxz"`)
///
/// Throws a JS string on failure (invalid params JSON, parse/eval/render errors).
#[wasm_bindgen]
pub fn preview_bytes(
    data: &[u8],
    width: u32,
    height: u32,
    quality: &str,
    params_json: &str,
    model: Option<String>,
    hint: Option<String>,
) -> Result<Vec<u8>, JsValue> {
    let quality = if quality.trim().is_empty() {
        PreviewQuality::Fast
    } else {
        PreviewQuality::parse(quality).ok_or_else(|| {
            JsValue::from_str(&format!("unknown quality {quality:?} (use fast|near)"))
        })?
    };
    let params = parse_params_json(params_json)?;
    let opts = PreviewOptions {
        quality,
        width: width.max(1),
        height: height.max(1),
        background: PreviewOptions::default().background,
        params,
        model,
    };
    let out = preview_document_bytes(data, hint.as_deref(), &opts)
        .map_err(|e| JsValue::from_str(&e.to_string()))?;
    Ok(out.png)
}

fn parse_params_json(params_json: &str) -> Result<HashMap<String, String>, JsValue> {
    let mut map = HashMap::new();
    if params_json.trim().is_empty() {
        return Ok(map);
    }
    let value: serde_json::Value = serde_json::from_str(params_json)
        .map_err(|e| JsValue::from_str(&format!("params_json: {e}")))?;
    let serde_json::Value::Object(obj) = value else {
        return Err(JsValue::from_str("params_json must be a JSON object"));
    };
    for (k, v) in obj {
        let s = match v {
            serde_json::Value::String(s) => s,
            other => other.to_string(),
        };
        map.insert(k, s);
    }
    Ok(map)
}
