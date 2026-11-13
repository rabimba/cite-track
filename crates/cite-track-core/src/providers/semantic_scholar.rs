use crate::error::{CiteTrackError, Result};
use crate::models::{CitingWork, Paper, PaperTopic, ProviderEndpoints};
use crate::providers::{
    deterministic_citing_work_id, match_fuzzy_title, openalex::is_author_overlap,
};
use chrono::Utc;
use reqwest::Client;
use serde::Deserialize;

#[derive(Debug, Clone)]
pub struct S2Enrichment {
    pub s2_paper_id: String,
    pub influential_citation_count: i64,
    pub topics: Vec<PaperTopic>,
    pub citing_works: Vec<CitingWork>,
}

fn deserialize_null_default<'de, D, T>(deserializer: D) -> std::result::Result<T, D::Error>
where
    T: Default + serde::Deserialize<'de>,
    D: serde::Deserializer<'de>,
{
    let opt = Option::<T>::deserialize(deserializer)?;
    Ok(opt.unwrap_or_default())
}

#[derive(Debug, Deserialize)]
struct S2SearchResp {
    #[serde(default, deserialize_with = "deserialize_null_default")]
    data: Vec<S2PaperHit>,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct S2PaperHit {
    paper_id: String,
    title: Option<String>,
    #[serde(default, deserialize_with = "deserialize_null_default")]
    influential_citation_count: i64,
    #[serde(default, deserialize_with = "deserialize_null_default")]
    s2_fields_of_study: Vec<S2Field>,
}

#[derive(Debug, Deserialize)]
struct S2Field {
    category: String,
}

#[derive(Debug, Deserialize)]
struct S2CitationsResp {
    #[serde(default, deserialize_with = "deserialize_null_default")]
    data: Vec<S2CitationEdge>,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct S2CitationEdge {
    #[serde(default, deserialize_with = "deserialize_null_default")]
    intents: Vec<String>,
    #[serde(default, deserialize_with = "deserialize_null_default")]
    is_influential: bool,
    citing_paper: Option<S2CitingPaper>,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct S2CitingPaper {
    paper_id: Option<String>,
    title: Option<String>,
    venue: Option<String>,
    year: Option<i32>,
    #[serde(default, deserialize_with = "deserialize_null_default")]
    authors: Vec<S2Author>,
    external_ids: Option<serde_json::Value>,
}

#[derive(Debug, Deserialize)]
struct S2Author {
    name: Option<String>,
}

pub async fn enrich_paper_via_s2(
    client: &Client,
    endpoints: &ProviderEndpoints,
    paper: &Paper,
    profile_author_name: &str,
) -> Result<Option<S2Enrichment>> {
    let base = endpoints.s2_base_url.trim_end_matches('/');
    let encoded_query =
        url::form_urlencoded::byte_serialize(paper.title.as_bytes()).collect::<String>();
    let search_url = format!(
        "{base}/paper/search?query={encoded_query}&limit=3&fields=paperId,title,influentialCitationCount,s2FieldsOfStudy"
    );

    let resp = client.get(&search_url).send().await?;
    let status = resp.status();
    if status.as_u16() == 429 || status.as_u16() == 503 {
        // Surface rate-limiting as an error so the enrichment loop can
        // short-circuit remaining papers instead of hammering the endpoint.
        return Err(CiteTrackError::Parse(format!(
            "Semantic Scholar rate-limited (HTTP {})",
            status.as_u16()
        )));
    }
    if !status.is_success() {
        return Ok(None);
    }

    let parsed: S2SearchResp = resp.json().await?;
    let matched = match_fuzzy_title(
        parsed
            .data
            .into_iter()
            .filter_map(|mut hit| hit.title.take().map(|t| (t, hit))),
        &paper.normalized_title,
    );
    let Some((_matched_title, hit)) = matched else {
        return Ok(None);
    };

    let mut topics = Vec::new();
    for f in hit.s2_fields_of_study {
        if !topics.iter().any(|t: &PaperTopic| t.name == f.category) {
            topics.push(PaperTopic {
                name: f.category,
                score: 0.72,
            });
        }
    }

    let citations_url = format!(
        "{base}/paper/{}/citations?limit=30&fields=intents,isInfluential,citingPaper.paperId,citingPaper.title,citingPaper.venue,citingPaper.year,citingPaper.authors,citingPaper.externalIds",
        hit.paper_id
    );

    let mut citing_works = Vec::new();
    if let Ok(cresp) = client.get(&citations_url).send().await {
        if cresp.status().is_success() {
            if let Ok(cparsed) = cresp.json::<S2CitationsResp>().await {
                let now = Utc::now().to_rfc3339();
                for edge in cparsed.data {
                    let Some(cp) = edge.citing_paper else {
                        continue;
                    };
                    let Some(cp_title) = cp.title.filter(|t| !t.trim().is_empty()) else {
                        continue;
                    };

                    let authors: Vec<String> =
                        cp.authors.into_iter().filter_map(|a| a.name).collect();
                    let is_self =
                        is_author_overlap(&authors, &paper.authors_text, profile_author_name);

                    let doi_or_url = cp
                        .external_ids
                        .as_ref()
                        .and_then(|ext| ext.get("DOI"))
                        .and_then(|d| d.as_str())
                        .and_then(crate::providers::normalize_doi_or_http_url)
                        .or_else(|| {
                            cp.paper_id
                                .as_ref()
                                .and_then(|id| {
                                    crate::providers::normalize_doi_or_http_url(&format!(
                                        "https://www.semanticscholar.org/paper/{id}"
                                    ))
                                })
                        });

                    let normalized_intents: Vec<String> = edge
                        .intents
                        .into_iter()
                        .map(|i| match i.to_ascii_lowercase().as_str() {
                            "methodology" | "methods" | "uses" => "methodology".to_string(),
                            "result" | "results" | "extends" => "extends".to_string(),
                            "background" => "background".to_string(),
                            other => other.to_string(),
                        })
                        .collect();

                    citing_works.push(CitingWork {
                        id: deterministic_citing_work_id(&paper.id, &cp_title),
                        cited_paper_id: paper.id.clone(),
                        cited_paper_title: Some(paper.title.clone()),
                        title: cp_title,
                        authors,
                        venue: cp.venue.unwrap_or_default(),
                        pub_year: cp.year,
                        doi_or_url,
                        intents: normalized_intents,
                        is_influential: edge.is_influential,
                        is_self_citation: is_self,
                        institutions: Vec::new(),
                        discovered_at: now.clone(),
                    });
                }
            }
        }
    }

    Ok(Some(S2Enrichment {
        s2_paper_id: hit.paper_id,
        influential_citation_count: hit.influential_citation_count,
        topics,
        citing_works,
    }))
}
