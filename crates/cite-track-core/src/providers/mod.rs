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
