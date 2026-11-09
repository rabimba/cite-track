use crate::db::{compute_h_index_from_counts, normalize_paper_title};
use crate::error::{CiteTrackError, Result};
use crate::models::{Paper, PaperTopic, Profile, ProviderEndpoints, Snapshot};
use reqwest::Client;
use scraper::{Html, Selector};
use sha2::{Digest, Sha256};
use std::collections::BTreeMap;
use url::Url;

pub fn extract_scholar_user_id(input: &str) -> Result<String> {
    let trimmed = input.trim();
    if trimmed.is_empty() {
        return Err(CiteTrackError::InvalidProfileInput(
            "Empty Scholar profile input".to_string(),
        ));
    }

    if trimmed.starts_with("http://") || trimmed.starts_with("https://") {
        let parsed = Url::parse(trimmed)
            .map_err(|e| CiteTrackError::InvalidProfileInput(format!("Invalid URL: {e}")))?;
        for (k, v) in parsed.query_pairs() {
            if k == "user" && !v.trim().is_empty() {
                return Ok(v.trim().to_string());
            }
        }
        return Err(CiteTrackError::InvalidProfileInput(format!(
            "URL missing ?user= parameter: {trimmed}"
        )));
    }

    if trimmed
        .chars()
        .all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '-')
        && trimmed.len() >= 4
    {
        return Ok(trimmed.to_string());
    }

    Err(CiteTrackError::InvalidProfileInput(trimmed.to_string()))
}

pub fn extract_multiple_scholar_ids(multiline: &str) -> Result<Vec<String>> {
    let mut ids = Vec::new();
    for line in multiline.lines() {
        let t = line.trim();
        if t.is_empty() || t.starts_with('#') {
            continue;
        }
        let id = extract_scholar_user_id(t)?;
        if !ids.contains(&id) {
            ids.push(id);
        }
    }
    if ids.is_empty() {
        return Err(CiteTrackError::InvalidProfileInput(
            "No valid Google Scholar profile links or IDs found".to_string(),
        ));
    }
    Ok(ids)
}

pub fn parse_scholar_profile_html(
    profile_id: &str,
    scholar_url: &str,
    html: &str,
    captured_date: &str,
    captured_at: &str,
) -> Result<(Profile, Snapshot, Vec<Paper>)> {
    let lower = html.to_ascii_lowercase();
    if lower.contains("gs_captcha_ccl")
        || lower.contains("unusual traffic from your computer network")
        || lower.contains("please show you&#39;re not a robot")
        || lower.contains("please show you're not a robot")
    {
        return Err(CiteTrackError::ScholarRateLimited(
            "CAPTCHA challenge detected".to_string(),
        ));
    }

    let doc = Html::parse_document(html);

    let name_sel = Selector::parse("#gsc_prf_in").unwrap();
    let aff_sel = Selector::parse(".gsc_prf_il").unwrap();
    let img_sel = Selector::parse("#gsc_prf_pup-img").unwrap();
    let std_sel = Selector::parse("#gsc_rsb_st td.gsc_rsb_std").unwrap();
    let year_sel = Selector::parse(".gsc_g_t").unwrap();
    let bar_sel = Selector::parse(".gsc_g_a").unwrap();
    let bar_val_sel = Selector::parse(".gsc_g_al").unwrap();
    let row_sel = Selector::parse("tr.gsc_a_tr").unwrap();
    let title_sel = Selector::parse("a.gsc_a_at").unwrap();
    let gray_sel = Selector::parse("div.gs_gray").unwrap();
    let cite_sel = Selector::parse("a.gsc_a_ac, span.gsc_a_ac").unwrap();
    let pub_year_sel = Selector::parse("span.gsc_a_h, td.gsc_a_y span").unwrap();

    let display_name = doc
        .select(&name_sel)
        .next()
        .map(|el| el.text().collect::<String>().trim().to_string())
        .filter(|s| !s.is_empty())
        .ok_or_else(|| {
            CiteTrackError::Parse("Missing #gsc_prf_in author name in Scholar HTML".to_string())
        })?;

    let affiliation = doc
        .select(&aff_sel)
        .next()
        .map(|el| el.text().collect::<String>().trim().to_string())
        .unwrap_or_default();

    let avatar_url = doc
        .select(&img_sel)
        .next()
        .and_then(|el| el.value().attr("src"))
        .map(|s| s.to_string());

    let mut papers = Vec::new();
    for row in doc.select(&row_sel) {
        let Some(title_el) = row.select(&title_sel).next() else {
            continue;
        };
        let title = title_el.text().collect::<String>().trim().to_string();
        if title.is_empty() {
            continue;
        }
        let norm_title = normalize_paper_title(&title);

        let paper_id = title_el
            .value()
            .attr("href")
            .and_then(|href| {
                href.split("citation_for_view=")
                    .nth(1)
                    .map(|tail| tail.split('&').next().unwrap_or(tail).to_string())
            })
            .unwrap_or_else(|| {
                let mut hasher = Sha256::new();
                hasher.update(format!("{profile_id}:{norm_title}").as_bytes());
                format!("{profile_id}:{}", &hex::encode(hasher.finalize())[..16])
            });

        let mut grays = row.select(&gray_sel);
        let authors_text = grays
            .next()
            .map(|e| e.text().collect::<String>().trim().to_string())
            .unwrap_or_default();
        let venue = grays
            .next()
            .map(|e| e.text().collect::<String>().trim().to_string())
            .unwrap_or_default();

        let citation_count = row
            .select(&cite_sel)
            .next()
            .map(|e| {
                e.text()
                    .collect::<String>()
                    .chars()
                    .filter(|c| c.is_ascii_digit())
                    .collect::<String>()
            })
            .and_then(|digits| digits.parse::<i64>().ok())
            .unwrap_or(0);

        let pub_year = row.select(&pub_year_sel).find_map(|e| {
            let txt = e.text().collect::<String>();
            let digits: String = txt.chars().filter(|c| c.is_ascii_digit()).collect();
            if digits.len() == 4 {
                digits.parse::<i32>().ok()
            } else {
                None
            }
        });

        let fallback_topics = extract_fallback_topics(&title, &venue);

        papers.push(Paper {
            id: paper_id,
            profile_id: profile_id.to_string(),
            title,
            normalized_title: norm_title,
            authors_text,
            venue,
            pub_year,
            citation_count,
            recent_delta: 0,
            is_starred: false,
            doi: None,
            openalex_work_id: None,
            s2_paper_id: None,
            topics: fallback_topics,
            // Raw counts: Scholar scrape has no self/independent split. Leaving
            // these at 0 keeps the DB upsert's `> 0` guard from clobbering
            // enriched values computed from discovered citing works; enrichment
            // then establishes independent + self == citation_count.
            independent_citations: 0,
            self_citations: 0,
            influential_citations: 0,
        });
    }

    let stats: Vec<i64> = doc
        .select(&std_sel)
        .map(|el| {
            let digits: String = el
                .text()
                .collect::<String>()
                .chars()
                .filter(|c| c.is_ascii_digit())
                .collect();
            digits.parse::<i64>().unwrap_or(0)
        })
        .collect();

    let counts_vec: Vec<i64> = papers.iter().map(|p| p.citation_count).collect();
    let computed_total: i64 = counts_vec.iter().sum();
    let computed_h = compute_h_index_from_counts(&counts_vec);
    let computed_i10 = counts_vec.iter().filter(|c| **c >= 10).count() as i64;

    let total_citations = stats.first().copied().unwrap_or(computed_total);
    let total_citations_5y = stats.get(1).copied().unwrap_or(total_citations);
    let h_index = stats.get(2).copied().unwrap_or(computed_h);
    let h_index_5y = stats.get(3).copied().unwrap_or(h_index);
    let i10_index = stats.get(4).copied().unwrap_or(computed_i10);
    let i10_index_5y = stats.get(5).copied().unwrap_or(i10_index);

    // Parse yearly citation histogram carefully matching Scholar's z-index/left or sequential layout
    let years: Vec<String> = doc
        .select(&year_sel)
        .map(|e| e.text().collect::<String>().trim().to_string())
        .filter(|s| s.len() == 4 && s.chars().all(|c| c.is_ascii_digit()))
        .collect();

    let bar_vals: Vec<i64> = doc
        .select(&bar_sel)
        .map(|bar| {
            bar.select(&bar_val_sel)
                .next()
                .and_then(|v| v.text().collect::<String>().trim().parse::<i64>().ok())
                .unwrap_or(0)
        })
        .collect();

    let mut yearly_counts = BTreeMap::new();
    for y in &years {
        yearly_counts.insert(y.clone(), 0);
    }

    if years.len() == bar_vals.len() && !years.is_empty() {
        for (y, v) in years.into_iter().zip(bar_vals.into_iter()) {
            yearly_counts.insert(y, v);
        }
    } else if !years.is_empty() {
        // Real Google Scholar omits bars for 0-citation years and sets `z-index:1` on the most recent year
        let mut matched_by_z = false;
        for bar in doc.select(&bar_sel) {
            let val = bar
                .select(&bar_val_sel)
                .next()
                .and_then(|v| v.text().collect::<String>().trim().parse::<i64>().ok())
                .unwrap_or(0);
            if let Some(style) = bar.value().attr("style") {
                if let Some(z_part) = style.split("z-index:").nth(1) {
                    let digits: String =
                        z_part.chars().take_while(|c| c.is_ascii_digit()).collect();
                    if let Ok(z) = digits.parse::<usize>() {
                        if z >= 1 && z <= years.len() {
                            let target_year = &years[years.len() - z];
                            yearly_counts.insert(target_year.clone(), val);
                            matched_by_z = true;
                        }
                    }
                }
            }
        }
        if !matched_by_z {
            let direct_vals: Vec<i64> = doc
                .select(&bar_val_sel)
                .filter_map(|v| v.text().collect::<String>().trim().parse::<i64>().ok())
                .collect();
            for (y, v) in years.into_iter().zip(direct_vals.into_iter()) {
                yearly_counts.insert(y, v);
            }
        }
    }

    let profile = Profile {
        id: profile_id.to_string(),
        display_name,
        affiliation,
        avatar_url,
        scholar_url: scholar_url.to_string(),
        openalex_author_id: None,
        s2_author_id: None,
        orcid: None,
        is_primary: false,
        created_at: captured_at.to_string(),
        last_synced_at: Some(captured_at.to_string()),
    };

    let snapshot = Snapshot {
        id: 0,
        profile_id: profile_id.to_string(),
        captured_date: captured_date.to_string(),
        captured_at: captured_at.to_string(),
        is_year_snapshot: false,
        total_citations,
        total_citations_5y,
        h_index,
        h_index_5y,
        i10_index,
        i10_index_5y,
        yearly_counts,
    };

    Ok((profile, snapshot, papers))
}

pub async fn fetch_scholar_profile(
    client: &Client,
    endpoints: &ProviderEndpoints,
    profile_id: &str,
    captured_date: &str,
    captured_at: &str,
) -> Result<(Profile, Snapshot, Vec<Paper>)> {
    let base = endpoints.scholar_base_url.trim_end_matches('/');
    let scholar_url = format!("{base}/citations?user={profile_id}&hl=en&cstart=0&pagesize=100");

    let resp = client
        .get(&scholar_url)
        .header(reqwest::header::ACCEPT_LANGUAGE, "en-US,en;q=0.9")
        .send()
        .await?;

    let status = resp.status();
    if status.as_u16() == 429 || status.as_u16() == 503 || status.as_u16() == 403 {
        return Err(CiteTrackError::ScholarRateLimited(format!(
            "HTTP status {}",
            status.as_u16()
        )));
    }
    let body = resp.error_for_status()?.text().await?;
    parse_scholar_profile_html(profile_id, &scholar_url, &body, captured_date, captured_at)
}

/// Clean offline topic fallback when OpenAlex enrichment hasn't matched yet.
pub fn extract_fallback_topics(title: &str, venue: &str) -> Vec<PaperTopic> {
    const DOMAIN_PHRASES: &[(&str, &str)] = &[
        ("large language model", "Large Language Models"),
        ("llm", "Large Language Models"),
        ("agent", "Autonomous & Multi-Agent Systems"),
        ("security", "Systems & AI Security"),
        ("privacy", "Privacy & Differential Privacy"),
        ("federated", "Federated Learning"),
        ("blockchain", "Distributed Ledgers & Web3"),
        ("smart contract", "Distributed Ledgers & Web3"),
        ("transformer", "Deep Learning Architectures"),
        ("diffusion", "Generative Visual Models"),
        ("multimodal", "Multimodal Learning"),
        ("reinforcement", "Reinforcement Learning"),
        ("compiler", "Compilers & Program Analysis"),
        ("verification", "Formal Verification"),
        ("quantum", "Quantum Computing"),
        ("edge", "Edge & Cloud Systems"),
        ("serverless", "Edge & Cloud Systems"),
        ("graph", "Graph Learning & Networks"),
        ("benchmark", "Evaluation & Benchmarking"),
        ("cryptograph", "Applied Cryptography"),
    ];

    let combined = format!(
        "{} {}",
        title.to_ascii_lowercase(),
        venue.to_ascii_lowercase()
    );
    let mut matched = Vec::new();
    for (needle, label) in DOMAIN_PHRASES {
        if combined.contains(needle) && !matched.iter().any(|t: &PaperTopic| t.name == *label) {
            matched.push(PaperTopic {
                name: (*label).to_string(),
                score: 0.78,
            });
            if matched.len() >= 2 {
                break;
            }
        }
    }

    if matched.is_empty() {
        const STOPWORDS: &[&str] = &[
            "the",
            "and",
            "for",
            "with",
            "from",
            "towards",
            "using",
            "via",
            "into",
            "over",
            "under",
            "study",
            "analysis",
            "based",
            "approach",
            "framework",
            "system",
            "systems",
            "model",
            "models",
            "novel",
            "efficient",
            "scalable",
            "deep",
            "learning",
            "neural",
        ];
        let words: Vec<String> = title
            .split(|c: char| !c.is_ascii_alphanumeric())
            .map(|w| w.to_ascii_lowercase())
            .filter(|w| w.len() >= 5 && !STOPWORDS.contains(&w.as_str()))
            .take(2)
            .map(|w| {
                let mut chars = w.chars();
                match chars.next() {
                    Some(first) => first.to_uppercase().collect::<String>() + chars.as_str(),
                    None => w,
                }
            })
            .collect();
        if !words.is_empty() {
            matched.push(PaperTopic {
                name: words.join(" & "),
                score: 0.60,
            });
        } else {
            matched.push(PaperTopic {
                name: "Computer Science & Engineering".to_string(),
                score: 0.50,
            });
        }
    }
    matched
}
