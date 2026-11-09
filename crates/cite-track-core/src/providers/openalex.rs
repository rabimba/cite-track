use crate::error::Result;
use crate::models::{CitingInstitution, CitingWork, Paper, PaperTopic, ProviderEndpoints};
use crate::providers::{match_fuzzy_title, normalize_doi_or_http_url};
use chrono::Utc;
use reqwest::Client;
use serde::Deserialize;

#[derive(Debug, Clone)]
pub struct OpenAlexEnrichment {
    pub openalex_work_id: String,
    pub doi: Option<String>,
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
struct WorksResponse {
    #[serde(default, deserialize_with = "deserialize_null_default")]
    results: Vec<OaWork>,
}

#[derive(Debug, Deserialize)]
struct OaWork {
    id: String,
    title: Option<String>,
    doi: Option<String>,
    publication_year: Option<i32>,
    #[serde(default, deserialize_with = "deserialize_null_default")]
    topics: Vec<OaTopic>,
    #[serde(default, deserialize_with = "deserialize_null_default")]
    concepts: Vec<OaConcept>,
    #[serde(default, deserialize_with = "deserialize_null_default")]
    authorships: Vec<OaAuthorship>,
    primary_location: Option<OaLocation>,
}

#[derive(Debug, Deserialize)]
struct OaTopic {
    display_name: String,
    score: Option<f64>,
}

#[derive(Debug, Deserialize)]
struct OaConcept {
    display_name: String,
    level: Option<i32>,
    score: Option<f64>,
}

#[derive(Debug, Deserialize)]
struct OaAuthorship {
    author: Option<OaAuthor>,
    #[serde(default, deserialize_with = "deserialize_null_default")]
    institutions: Vec<OaInst>,
}

#[derive(Debug, Deserialize)]
struct OaAuthor {
    display_name: Option<String>,
}

#[derive(Debug, Deserialize)]
struct OaInst {
    display_name: Option<String>,
    country_code: Option<String>,
}

#[derive(Debug, Deserialize)]
struct OaLocation {
    source: Option<OaSource>,
}

#[derive(Debug, Deserialize)]
struct OaSource {
    display_name: Option<String>,
}

pub async fn enrich_paper_via_openalex(
    client: &Client,
    endpoints: &ProviderEndpoints,
    paper: &Paper,
    profile_author_name: &str,
) -> Result<Option<OpenAlexEnrichment>> {
    let base = endpoints.openalex_base_url.trim_end_matches('/');
    let encoded_title =
        url::form_urlencoded::byte_serialize(paper.title.as_bytes()).collect::<String>();
    let mut search_url = format!("{base}/works?search={encoded_title}&per-page=3");
    if let Some(email) = &endpoints.polite_pool_email {
        let encoded_email =
            url::form_urlencoded::byte_serialize(email.as_bytes()).collect::<String>();
        search_url.push_str(&format!("&mailto={encoded_email}"));
    }

    let resp = client.get(&search_url).send().await?;
    if !resp.status().is_success() {
        return Ok(None);
    }

    let parsed: WorksResponse = resp.json().await?;
    let matched = match_fuzzy_title(
        parsed
            .results
            .into_iter()
            .filter_map(|mut w| w.title.take().map(|t| (t, w))),
        &paper.normalized_title,
    );
    let Some((_matched_title, work)) = matched else {
        return Ok(None);
    };

    let mut topics: Vec<PaperTopic> = work
        .topics
        .into_iter()
        .take(3)
        .map(|t| PaperTopic {
            name: t.display_name,
            score: t.score.unwrap_or(0.85),
        })
        .collect();

    if topics.is_empty() {
        topics = work
            .concepts
            .into_iter()
            .filter(|c| c.level.unwrap_or(1) >= 1)
            .take(3)
            .map(|c| PaperTopic {
                name: c.display_name,
                score: c.score.unwrap_or(0.75),
            })
            .collect();
    }

    let short_id = work.id.rsplit('/').next().unwrap_or(&work.id).to_string();
    let mut cites_url =
        format!("{base}/works?filter=cites:{short_id}&per-page=25&sort=publication_year:desc");
    if let Some(email) = &endpoints.polite_pool_email {
        let encoded_email =
            url::form_urlencoded::byte_serialize(email.as_bytes()).collect::<String>();
        cites_url.push_str(&format!("&mailto={encoded_email}"));
    }

    let mut citing_works = Vec::new();
    if let Ok(cresp) = client.get(&cites_url).send().await {
        if cresp.status().is_success() {
            if let Ok(cparsed) = cresp.json::<WorksResponse>().await {
                let now = Utc::now().to_rfc3339();
                for cw in cparsed.results {
                    let Some(cw_title) = cw.title else {
                        continue;
                    };
                    let authors: Vec<String> = cw
                        .authorships
                        .iter()
                        .filter_map(|a| a.author.as_ref()?.display_name.clone())
                        .collect();

                    let is_self =
                        is_author_overlap(&authors, &paper.authors_text, profile_author_name);

                    let mut institutions: Vec<CitingInstitution> = Vec::new();
                    for auth in &cw.authorships {
                        for inst in &auth.institutions {
                            if let Some(name) = &inst.display_name {
                                if !institutions.iter().any(|i| &i.name == name) {
                                    institutions.push(CitingInstitution {
                                        name: name.clone(),
                                        country: inst.country_code.clone(),
                                    });
                                }
                            }
                        }
                    }

                    let venue = cw
                        .primary_location
                        .and_then(|l| l.source)
                        .and_then(|s| s.display_name)
                        .unwrap_or_default();

                    let det_id =
                        crate::providers::deterministic_citing_work_id(&paper.id, &cw_title);

                    let doi_or_url = cw
                        .doi
                        .as_deref()
                        .and_then(normalize_doi_or_http_url)
                        .or_else(|| normalize_doi_or_http_url(&cw.id));

                    citing_works.push(CitingWork {
                        id: det_id,
                        cited_paper_id: paper.id.clone(),
                        cited_paper_title: Some(paper.title.clone()),
                        title: cw_title,
                        authors,
                        venue,
                        pub_year: cw.publication_year,
                        doi_or_url,
                        intents: Vec::new(),
                        is_influential: false,
                        is_self_citation: is_self,
                        institutions,
                        discovered_at: now.clone(),
                    });
                }
            }
        }
    }

    Ok(Some(OpenAlexEnrichment {
        openalex_work_id: work.id,
        doi: work.doi.as_deref().and_then(normalize_doi_or_http_url),
        topics,
        citing_works,
    }))
}

pub fn is_author_overlap(
    citing_authors: &[String],
    cited_authors_csv: &str,
    profile_author_name: &str,
) -> bool {
    let profile_last = profile_author_name
        .split_whitespace()
        .last()
        .unwrap_or("")
        .to_ascii_lowercase();

    let mut cited_surnames: Vec<String> = cited_authors_csv
        .split(',')
        .filter_map(|part| {
            part.split_whitespace()
                .last()
                .map(|s| s.trim_matches('.').to_ascii_lowercase())
        })
        .filter(|s| s.len() >= 3)
        .collect();

    if profile_last.len() >= 3 && !cited_surnames.contains(&profile_last) {
        cited_surnames.push(profile_last);
    }

    for ca in citing_authors {
        if let Some(last) = ca.split_whitespace().last() {
            let norm = last.trim_matches('.').to_ascii_lowercase();
            if cited_surnames.contains(&norm) {
                return true;
            }
        }
    }
    false
}
