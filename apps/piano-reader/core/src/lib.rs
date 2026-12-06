mod adapter;
mod cache;
pub mod dto;
mod provenance;
mod timeline;

use serde::Serialize;
use sha2::{Digest, Sha256};
use std::path::Path;

pub const COPYIST_REVISION: &str = "6ba6e585f749c9b2d16d112c6d9dc3d82ed1b7b0+pdfsources.1";
pub const ADAPTER_VERSION: &str = "1";
pub const SCHEMA_VERSION: u32 = 1;
const OPTIONS: &str = "written-order;copyist-review;grace-inspection";
pub const MAX_PDF_BYTES: u64 = 128 * 1024 * 1024;

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ImportError {
    pub code: &'static str,
    pub message: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub page_index: Option<usize>,
}

impl ImportError {
    pub fn new(code: &'static str, message: impl Into<String>) -> Self {
        Self {
            code,
            message: message.into(),
            page_index: None,
        }
    }
}

impl std::fmt::Display for ImportError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.message)
    }
}

impl std::error::Error for ImportError {}

pub fn import_pdf(
    bytes: &[u8],
    source_file_name: &str,
    cache_dir: Option<&Path>,
) -> Result<(dto::ScoreDocument, bool), ImportError> {
    if bytes.len() as u64 > MAX_PDF_BYTES {
        return Err(ImportError::new(
            "file-too-large",
            "The PDF exceeds the 128 MiB import limit.",
        ));
    }
    let sha = format!("{:x}", Sha256::digest(bytes));
    let key = cache_key(
        &sha,
        COPYIST_REVISION,
        ADAPTER_VERSION,
        SCHEMA_VERSION,
        OPTIONS,
    );
    if let Some(mut document) = cache_dir.and_then(|dir| cache::load(dir, &key, &sha)) {
        document.source_file_name = source_file_name.to_owned();
        return Ok((document, true));
    }
    let review = match fm_vector::read_pdf_review(bytes) {
        Ok(review) => review,
        Err(refusal) => {
            let error = ImportError {
                code: "pdf-refused",
                message: refusal.to_string(),
                page_index: refusal.system.and_then(|(_, page)| page.checked_sub(1)),
            };
            return preview_pdf(bytes, &key, &sha, source_file_name, error)
                .map(|document| (document, false));
        }
    };
    let document = adapter::normalize(review, &key, &sha, source_file_name)?;
    if !cache::valid(&document, &key, &sha) {
        return Err(ImportError::new(
            "invalid-extraction",
            "Copyist returned inconsistent score data.",
        ));
    }
    if let Some(dir) = cache_dir {
        cache::save(dir, &key, &document);
    }
    Ok((document, false))
}

// Retain the original PDF if its structure parses but its notation was refused,
// including images and rotated pages. Refused readings never enter the score cache.
fn preview_pdf(
    bytes: &[u8],
    key: &str,
    sha: &str,
    file: &str,
    error: ImportError,
) -> Result<dto::ScoreDocument, ImportError> {
    let Ok(pdf) = hayro_syntax::Pdf::new(bytes.to_vec()) else {
        return Err(error);
    };
    let pages = pdf
        .pages()
        .iter()
        .enumerate()
        .map(|(index, page)| {
            let (w, h) = page.render_dimensions();
            dto::PageInfo {
                index,
                width_pt: w.into(),
                height_pt: h.into(),
            }
        })
        .collect();
    let mut preview = adapter::musical(&fm_score::model::Score::new(), key, sha, file, pages);
    preview.issue(
        dto::IssueCode::ReaderNotice,
        error.message,
        error.page_index,
        None,
        None,
        vec![],
    );
    if cache::valid(&preview.document, key, sha) {
        Ok(preview.document)
    } else {
        Err(ImportError::new(
            "pdf-layout",
            "The PDF has no usable page geometry.",
        ))
    }
}

fn cache_key(sha: &str, revision: &str, adapter: &str, version: u32, options: &str) -> String {
    format!(
        "{:x}",
        Sha256::digest(format!(
            "{sha}\n{revision}\n{adapter}\n{version}\n{options}"
        ))
    )
}

#[cfg(test)]
mod tests;
