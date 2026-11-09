use axum::{
    extract::{Path, Query, State},
    http::StatusCode,
    response::{Html, IntoResponse},
    routing::{get, post},
    Json, Router,
};
use serde::Deserialize;
use serde_json::json;
use std::collections::HashMap;
use std::sync::{
    atomic::{AtomicU32, Ordering},
    Arc,
};

#[derive(Clone)]
pub struct MockState {
    pub day: Arc<AtomicU32>,
}

#[derive(Deserialize)]
pub struct CitationsQuery {
    pub user: Option<String>,
}

#[derive(Deserialize)]
pub struct DayQuery {
    pub day: u32,
}

pub fn build_mock_router() -> Router {
    let state = MockState {
        day: Arc::new(AtomicU32::new(1)),
    };

    Router::new()
        .route("/health", get(|| async { "ok" }))
        .route("/admin/set-day", post(set_day))
        .route("/citations", get(scholar_citations))
        .route("/works", get(openalex_works))
        .route("/paper/search", get(s2_search))
        .route("/paper/:id/citations", get(s2_citations))
        .with_state(state)
}

async fn set_day(State(st): State<MockState>, Query(q): Query<DayQuery>) -> impl IntoResponse {
    st.day.store(q.day, Ordering::SeqCst);
    Json(json!({ "day": q.day }))
}

async fn scholar_citations(
    State(st): State<MockState>,
    Query(q): Query<CitationsQuery>,
) -> impl IntoResponse {
    let day = st.day.load(Ordering::SeqCst);
    let user = q.user.unwrap_or_else(|| "ADA01".to_string());

    if day == 99 {
        return (
            StatusCode::TOO_MANY_REQUESTS,
            Html("<html><body>Our systems have detected unusual traffic from your computer network.</body></html>".to_string()),
        );
    }

    let html = match (user.as_str(), day) {
        ("GRACE02", 1) => grace_html(310, 9, 8, 95, 62),
        ("GRACE02", _) => grace_html(318, 9, 8, 99, 66),
        (_, 1) => ada_html(1428, 18, 26, 312, 184, 19, 18, 9),
        _ => ada_html(1436, 19, 27, 317, 185, 19, 19, 11),
    };

    (StatusCode::OK, Html(html))
}

#[allow(clippy::too_many_arguments)]
fn ada_html(
    total: i64,
    h_idx: i64,
    i10: i64,
    p1: i64,
    p2: i64,
    p3: i64,
    p4_h_boundary: i64,
    p5_i10_boundary: i64,
) -> String {
    let y2026 = 340 + (total - 1428);
    format!(
        r#"<html><body>
        <div id="gsc_prf_in">Dr. Ada Lovelace</div>
        <div class="gsc_prf_il">Chair of Autonomous Systems, Analytical Computing Institute</div>
        <table id="gsc_rsb_st">
          <tr><td class="gsc_rsb_std">{total}</td><td class="gsc_rsb_std">{total5y}</td></tr>
          <tr><td class="gsc_rsb_std">{h_idx}</td><td class="gsc_rsb_std">{h_idx}</td></tr>
          <tr><td class="gsc_rsb_std">{i10}</td><td class="gsc_rsb_std">{i10}</td></tr>
        </table>
        <div class="gsc_md_hist_b">
          <span class="gsc_g_t">2021</span><span class="gsc_g_t">2022</span>
          <span class="gsc_g_t">2023</span><span class="gsc_g_t">2024</span>
          <span class="gsc_g_t">2025</span><span class="gsc_g_t">2026</span>
          <a class="gsc_g_a"><span class="gsc_g_al">95</span></a>
          <a class="gsc_g_a"><span class="gsc_g_al">164</span></a>
          <a class="gsc_g_a"><span class="gsc_g_al">235</span></a>
          <a class="gsc_g_a"><span class="gsc_g_al">290</span></a>
          <a class="gsc_g_a"><span class="gsc_g_al">304</span></a>
          <a class="gsc_g_a"><span class="gsc_g_al">{y2026}</span></a>
        </div>
        <table id="gsc_a_b">
          <tr class="gsc_a_tr">
            <td class="gsc_a_t">
              <a class="gsc_a_at" href="/citations?citation_for_view=ADA01:P1">Agentic Security in Large Language Models</a>
              <div class="gs_gray">A Lovelace, G Hopper</div>
              <div class="gs_gray">IEEE Symposium on Security and Privacy</div>
            </td>
            <td class="gsc_a_c"><a class="gsc_a_ac">{p1}</a></td>
            <td class="gsc_a_y"><span class="gsc_a_h">2024</span></td>
          </tr>
          <tr class="gsc_a_tr">
            <td class="gsc_a_t">
              <a class="gsc_a_at" href="/citations?citation_for_view=ADA01:P2">Formal Verification of Neural Compilers</a>
              <div class="gs_gray">A Lovelace</div>
              <div class="gs_gray">ACM POPL</div>
            </td>
            <td class="gsc_a_c"><a class="gsc_a_ac">{p2}</a></td>
            <td class="gsc_a_y"><span class="gsc_a_h">2023</span></td>
          </tr>
          <tr class="gsc_a_tr">
            <td class="gsc_a_t">
              <a class="gsc_a_at" href="/citations?citation_for_view=ADA01:P3">Multimodal Graph Reasoning at the Edge</a>
              <div class="gs_gray">A Lovelace, C Babbage</div>
              <div class="gs_gray">NeurIPS</div>
            </td>
            <td class="gsc_a_c"><a class="gsc_a_ac">{p3}</a></td>
            <td class="gsc_a_y"><span class="gsc_a_h">2024</span></td>
          </tr>
          <tr class="gsc_a_tr">
            <td class="gsc_a_t">
              <a class="gsc_a_at" href="/citations?citation_for_view=ADA01:P4">Zero-Trust Sandboxing for Tool-Using Agents</a>
              <div class="gs_gray">A Lovelace</div>
              <div class="gs_gray">USENIX Security</div>
            </td>
            <td class="gsc_a_c"><a class="gsc_a_ac">{p4_h_boundary}</a></td>
            <td class="gsc_a_y"><span class="gsc_a_h">2025</span></td>
          </tr>
          <tr class="gsc_a_tr">
            <td class="gsc_a_t">
              <a class="gsc_a_at" href="/citations?citation_for_view=ADA01:P5">Differential Privacy for Federated Telemetry</a>
              <div class="gs_gray">A Lovelace, A Turing</div>
              <div class="gs_gray">ACM CCS</div>
            </td>
            <td class="gsc_a_c"><a class="gsc_a_ac">{p5_i10_boundary}</a></td>
            <td class="gsc_a_y"><span class="gsc_a_h">2025</span></td>
          </tr>
        </table>
        </body></html>"#,
        total5y = total - 90
    )
}

fn grace_html(total: i64, h_idx: i64, i10: i64, shared_p1: i64, compiler_p2: i64) -> String {
    format!(
        r#"<html><body>
        <div id="gsc_prf_in">Dr. Grace Hopper</div>
        <div class="gsc_prf_il">Systems & Compiler Engineering Lab</div>
        <table id="gsc_rsb_st">
          <tr><td class="gsc_rsb_std">{total}</td><td class="gsc_rsb_std">{total}</td></tr>
          <tr><td class="gsc_rsb_std">{h_idx}</td><td class="gsc_rsb_std">{h_idx}</td></tr>
          <tr><td class="gsc_rsb_std">{i10}</td><td class="gsc_rsb_std">{i10}</td></tr>
        </table>
        <div class="gsc_md_hist_b">
          <span class="gsc_g_t">2024</span><span class="gsc_g_t">2025</span><span class="gsc_g_t">2026</span>
          <a class="gsc_g_a"><span class="gsc_g_al">80</span></a>
          <a class="gsc_g_a"><span class="gsc_g_al">110</span></a>
          <a class="gsc_g_a"><span class="gsc_g_al">120</span></a>
        </div>
        <table id="gsc_a_b">
          <tr class="gsc_a_tr">
            <td class="gsc_a_t">
              <a class="gsc_a_at" href="/citations?citation_for_view=GRACE02:P1">Agentic Security in Large Language Models</a>
              <div class="gs_gray">A Lovelace, G Hopper</div>
              <div class="gs_gray">IEEE Symposium on Security and Privacy</div>
            </td>
            <td class="gsc_a_c"><a class="gsc_a_ac">{shared_p1}</a></td>
            <td class="gsc_a_y"><span class="gsc_a_h">2024</span></td>
          </tr>
          <tr class="gsc_a_tr">
            <td class="gsc_a_t">
              <a class="gsc_a_at" href="/citations?citation_for_view=GRACE02:P2">Linker Optimizations for Distributed Runtimes</a>
              <div class="gs_gray">G Hopper</div>
              <div class="gs_gray">OSDI</div>
            </td>
            <td class="gsc_a_c"><a class="gsc_a_ac">{compiler_p2}</a></td>
            <td class="gsc_a_y"><span class="gsc_a_h">2025</span></td>
          </tr>
        </table>
        </body></html>"#
    )
}

async fn openalex_works(Query(params): Query<HashMap<String, String>>) -> impl IntoResponse {
    if let Some(filter) = params.get("filter") {
        if filter.starts_with("cites:") {
            return Json(json!({
                "results": [
                    {
                        "id": "https://openalex.org/W9101",
                        "title": "Provable Guardrails for Autonomous Coding Agents",
                        "doi": "https://doi.org/10.1145/3650000.1",
                        "publication_year": 2026,
                        "authorships": [{
                            "author": {"display_name": "Shafi Goldwasser"},
                            "institutions": [{"display_name": "MIT CSAIL", "country_code": "US"}]
                        }],
                        "primary_location": {"source": {"display_name": "IEEE S&P"}}
                    },
                    {
                        "id": "https://openalex.org/W9102",
                        "title": "Runtime Verification of Multi-Modal Planners",
                        "doi": "https://doi.org/10.1145/3650000.2",
                        "publication_year": 2026,
                        "authorships": [{
                            "author": {"display_name": "Yoshua Bengio"},
                            "institutions": [{"display_name": "Mila & Université de Montréal", "country_code": "CA"}]
                        }],
                        "primary_location": {"source": {"display_name": "NeurIPS"}}
                    },
                    {
                        "id": "https://openalex.org/W9103",
                        "title": "Composable Capability Isolation in Kernel Sandboxes",
                        "doi": "https://doi.org/10.1145/3650000.3",
                        "publication_year": 2025,
                        "authorships": [{
                            "author": {"display_name": "Srdjan Capkun"},
                            "institutions": [{"display_name": "ETH Zürich", "country_code": "CH"}]
                        }],
                        "primary_location": {"source": {"display_name": "USENIX Security"}}
                    }
                ]
            }));
        }
    }

    let search = params.get("search").cloned().unwrap_or_default().to_ascii_lowercase();
    if search.contains("agentic") || search.contains("zero-trust") {
        Json(json!({
            "results": [{
                "id": "https://openalex.org/W2001",
                "title": params.get("search").cloned().unwrap_or_default(),
                "doi": "https://doi.org/10.1109/SP.2024.77",
                "publication_year": 2024,
                "topics": [
                    {"display_name": "Agentic AI Security", "score": 0.97},
                    {"display_name": "Large Language Models", "score": 0.91}
                ]
            }]
        }))
    } else if search.contains("compiler") || search.contains("verification") {
        Json(json!({
            "results": [{
                "id": "https://openalex.org/W2002",
                "title": params.get("search").cloned().unwrap_or_default(),
                "doi": "https://doi.org/10.1145/popl.2023.12",
                "publication_year": 2023,
                "topics": [
                    {"display_name": "Formal Verification & Compilers", "score": 0.95}
                ]
            }]
        }))
    } else if search.contains("privacy") || search.contains("federated") {
        Json(json!({
            "results": [{
                "id": "https://openalex.org/W2005",
                "title": params.get("search").cloned().unwrap_or_default(),
                "doi": "https://doi.org/10.1145/ccs.2025.44",
                "publication_year": 2025,
                "topics": [
                    {"display_name": "Differential Privacy & Federated Systems", "score": 0.94}
                ]
            }]
        }))
    } else {
        Json(json!({
            "results": [{
                "id": "https://openalex.org/W2003",
                "title": params.get("search").cloned().unwrap_or_default(),
                "publication_year": 2024,
                "topics": [
                    {"display_name": "Multimodal & Edge Intelligence", "score": 0.89}
                ]
            }]
        }))
    }
}

async fn s2_search(Query(params): Query<HashMap<String, String>>) -> impl IntoResponse {
    let q = params.get("query").cloned().unwrap_or_default();
    Json(json!({
        "data": [{
            "paperId": "S2_MOCK_1",
            "title": q,
            "influentialCitationCount": 14,
            "s2FieldsOfStudy": [{"category": "Computer Science"}]
        }]
    }))
}

async fn s2_citations(Path(_id): Path<String>) -> impl IntoResponse {
    Json(json!({
        "data": [
            {
                "intents": ["methodology", "extends"],
                "isInfluential": true,
                "citingPaper": {
                    "paperId": "S2_C1",
                    "title": "Provable Guardrails for Autonomous Coding Agents",
                    "venue": "IEEE S&P",
                    "year": 2026,
                    "authors": [{"name": "Shafi Goldwasser"}],
                    "externalIds": {"DOI": "10.1145/3650000.1"}
                }
            },
            {
                "intents": ["methodology"],
                "isInfluential": true,
                "citingPaper": {
                    "paperId": "S2_C2",
                    "title": "Runtime Verification of Multi-Modal Planners",
                    "venue": "NeurIPS",
                    "year": 2026,
                    "authors": [{"name": "Yoshua Bengio"}],
                    "externalIds": {"DOI": "10.1145/3650000.2"}
                }
            },
            {
                "intents": ["background"],
                "isInfluential": false,
                "citingPaper": {
                    "paperId": "S2_C3",
                    "title": "Composable Capability Isolation in Kernel Sandboxes",
                    "venue": "USENIX Security",
                    "year": 2025,
                    "authors": [{"name": "Srdjan Capkun"}],
                    "externalIds": {"DOI": "10.1145/3650000.3"}
                }
            }
        ]
    }))
}
