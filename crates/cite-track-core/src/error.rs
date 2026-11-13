use thiserror::Error;

#[derive(Debug, Error)]
pub enum CiteTrackError {
    #[error("Database error: {0}")]
    Database(#[from] rusqlite::Error),

    #[error("Network request failed: {0}")]
    Http(#[from] reqwest::Error),

    #[error("Google Scholar rate-limited or presented CAPTCHA ({0}); existing history preserved")]
    ScholarRateLimited(String),

    #[error("Semantic Scholar rate-limited ({0}); enrichment paused for this cycle")]
    S2RateLimited(String),

    #[error("Invalid Google Scholar profile URL or ID: {0}")]
    InvalidProfileInput(String),

    #[error("Profile not found: {0}")]
    ProfileNotFound(String),

    #[error("Parse error: {0}")]
    Parse(String),

    #[error("IO error: {0}")]
    Io(#[from] std::io::Error),

    #[error("Serialization error: {0}")]
    Serialization(#[from] serde_json::Error),

    #[error("Share card rendering error: {0}")]
    Render(String),
}

pub type Result<T> = std::result::Result<T, CiteTrackError>;
