pub mod openalex;
pub mod scholar;
pub mod semantic_scholar;
pub mod sync;

use crate::db::normalize_paper_title;
use sha2::{Digest, Sha256};

pub fn deterministic_citing_work_id(cited_paper_id: &str, citing_title: &str) -> String {
    let norm = normalize_paper_title(citing_title);
    let mut hasher = Sha256::new();
    hasher.update(format!("{cited_paper_id}:{norm}").as_bytes());
    format!("cw:{}", &hex::encode(hasher.finalize())[..20])
}

/// Normalizes a DOI or external citation URL into a safe `http`/`https` URL,
/// rejecting untrusted schemes (`javascript:`, `file:`, `data:`, etc.) or
/// control/whitespace characters.
pub fn normalize_doi_or_http_url(raw: &str) -> Option<String> {
    let trimmed = raw.trim();
    if trimmed.is_empty()
        || trimmed
            .chars()
            .any(|c| c.is_control() || c.is_whitespace())
    {
        return None;
    }
    let stripped = trimmed
        .strip_prefix("doi:")
        .or_else(|| trimmed.strip_prefix("DOI:"))
        .map(str::trim)
        .unwrap_or(trimmed);
    if stripped.starts_with("10.") {
        return Some(format!("https://doi.org/{stripped}"));
    }
    let parsed = url::Url::parse(trimmed).ok()?;
    match parsed.scheme() {
        "http" | "https" => Some(trimmed.to_string()),
        _ => None,
    }
}

/// Shared fuzzy title matcher for provider enrichment.
///
/// Safety rails:
/// - bails out when either normalized title is empty (an empty needle would
///   substring-match *anything*, causing wildly wrong enrichments);
/// - substring matching is only allowed for reasonably long (>= 10 chars)
///   normalized titles; short titles require exact equality.
pub fn match_fuzzy_title<I, T>(candidates: I, target_norm: &str) -> Option<(String, T)>
where
    I: IntoIterator<Item = (String, T)>,
{
    if target_norm.is_empty() {
        return None;
    }
    candidates
        .into_iter()
        .find(|(title, _)| {
            let n = normalize_paper_title(title);
            if n.is_empty() {
                return false;
            }
            if n == *target_norm {
                return true;
            }
            if n.chars().count() >= 10 && target_norm.chars().count() >= 10 {
                n.contains(target_norm) || target_norm.contains(&n)
            } else {
                false
            }
        })
        .map(|(title, item)| (normalize_paper_title(&title), item))
}
