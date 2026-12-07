use piano_reader_core::import_pdf;
use wasm_bindgen::prelude::*;

#[wasm_bindgen]
pub fn read_score(bytes: &[u8], name: &str) -> Result<String, JsValue> {
    let (document, _) = import_pdf(bytes, name, None)
        .map_err(|error| JsValue::from_str(&error.to_string()))?;
    serde_json::to_string(&document).map_err(|error| JsValue::from_str(&error.to_string()))
}
