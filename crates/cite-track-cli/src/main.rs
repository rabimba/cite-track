mod mock_server;
mod studio_server;

use anyhow::Result;
use cite_track_core::{models::ShareCardTheme, CiteTrackService};
use clap::{CommandFactory, Parser, Subcommand, ValueEnum};
use serde_json::json;
use std::path::PathBuf;

#[derive(Parser)]
#[command(name = "citetrack", version, about = "CiteTrack CLI, Waybar bridge & E2E harness")]
struct Cli {
    /// Hidden no-op/background flag.
    ///
    /// Older versions of the app could register the CLI binary for launch-at-login
    /// with a `--background` argument this CLI never defined, making the login item
    /// crash at startup. When passed with no subcommand, the CLI boots the local
    /// Studio server (the closest thing to "running in the background" it can do);
    /// it is accepted silently after any subcommand too, for compatibility.
    #[arg(long, hide = true, default_value_t = false)]
    background: bool,

    #[command(subcommand)]
    command: Option<Commands>,
}

#[derive(Clone, Copy, ValueEnum)]
enum StatusFormat {
    Plain,
    Json,
    Waybar,
}

#[derive(Clone, Copy, ValueEnum)]
enum CliCardTheme {
    Record,
    Night,
    Gazette,
    Certificate,
    Glass,
}

impl From<CliCardTheme> for ShareCardTheme {
    fn from(v: CliCardTheme) -> Self {
        match v {
            CliCardTheme::Record => ShareCardTheme::Record,
            CliCardTheme::Night => ShareCardTheme::Night,
            CliCardTheme::Gazette => ShareCardTheme::Gazette,
            CliCardTheme::Certificate => ShareCardTheme::Certificate,
            CliCardTheme::Glass => ShareCardTheme::Glass,
        }
    }
}

#[derive(Subcommand)]
enum Commands {
    /// Add one or more Google Scholar profile URLs or IDs
    Add {
        /// Scholar URLs or User IDs
        inputs: Vec<String>,
        /// Immediately sync after adding
        #[arg(long, default_value_t = true, action = clap::ArgAction::Set)]
        sync: bool,
    },
    /// Create or update a Lab / Collaborator profile group
    Group {
        #[arg(long)]
        name: String,
        #[arg(long, value_delimiter = ',')]
        members: Vec<String>,
        #[arg(long, default_value_t = true, action = clap::ArgAction::Set)]
        dedup: bool,
    },
    /// Sync tracked profiles politely
    Sync {
        #[arg(long)]
        profile: Option<String>,
        #[arg(long)]
        date: Option<String>,
    },
    /// Print glanceable status for terminals, tmux, Waybar, or Polybar
    Status {
        #[arg(long, value_enum, default_value_t = StatusFormat::Plain)]
        format: StatusFormat,
    },
    /// Display rich citation analytics, topic momentum & Road to h+1
    Analytics {
        #[arg(long)]
        profile: Option<String>,
    },
    /// Render a high-DPI PNG or SVG Milestone Share Card
    ShareCard {
        #[arg(long)]
        profile: String,
        #[arg(long, value_enum, default_value_t = CliCardTheme::Night)]
        theme: CliCardTheme,
        #[arg(long)]
        out: PathBuf,
    },
    /// Export full local history to portable JSON
    ExportJson {
        #[arg(long)]
        out: PathBuf,
    },
    /// Non-destructively merge-import portable JSON history
    ImportJson {
        #[arg(long = "in")]
        input: PathBuf,
    },
    /// Generate LaTeX CV macros (.tex) and/or Tenure Impact Markdown (.md)
    ExportCv {
        #[arg(long)]
        profile: String,
        #[arg(long)]
        latex: Option<PathBuf>,
        #[arg(long)]
        markdown: Option<PathBuf>,
    },
    /// Start deterministic mock Scholar + OpenAlex + Semantic Scholar server for E2E tests
    ServeMock {
        #[arg(long, default_value_t = 18940)]
        port: u16,
    },
    /// Start local Studio API & static UI server
    ServeStudio {
        #[arg(long, default_value_t = 18941)]
        port: u16,
        #[arg(long)]
        ui_dir: Option<PathBuf>,
    },
}

fn resolve_default_ui_dir(explicit: Option<PathBuf>) -> Option<PathBuf> {
    if let Some(dir) = explicit {
        return Some(dir);
    }
    if let Ok(exe) = std::env::current_exe() {
        if let Some(exe_dir) = exe.parent() {
            for rel in ["ui", "../share/citetrack/ui", "../../ui/dist", "../../../ui/dist"] {
                let cand = exe_dir.join(rel);
                if cand.join("index.html").is_file() {
                    return Some(cand);
                }
            }
        }
    }
    let cwd_dist = PathBuf::from("ui/dist");
    if cwd_dist.join("index.html").is_file() {
        return Some(cwd_dist);
    }
    None
}

#[tokio::main]
async fn main() -> Result<()> {
    fn serve_studio_default_port() -> u16 {
        std::env::var("CITETRACK_STUDIO_PORT")
            .ok()
            .and_then(|p| p.parse().ok())
            .unwrap_or(18941)
    }

    tracing_subscriber::fmt()
        .with_env_filter(
            tracing_subscriber::EnvFilter::try_from_default_env()
                .unwrap_or_else(|_| "warn".into()),
        )
        .init();

    let cli = Cli::parse();

    match cli.command {
        None => {
            if cli.background {
                println!(
                    "CiteTrack CLI started in background mode; starting local Studio server."
                );
                let svc = CiteTrackService::open_default()?;
                let addr = format!("127.0.0.1:{}", serve_studio_default_port());
                let listener = tokio::net::TcpListener::bind(&addr).await?;
                println!("CiteTrack Studio server listening on http://{addr}");
                axum::serve(
                    listener,
                    studio_server::build_studio_api_router(svc, resolve_default_ui_dir(None)),
                )
                .await?;
            } else {
                let mut cmd = Cli::command();
                cmd.print_help()?;
            }
        }
        Some(Commands::ServeMock { port }) => {
            let addr = format!("127.0.0.1:{port}");
            let listener = tokio::net::TcpListener::bind(&addr).await?;
            println!("Mock Scholar/OpenAlex/S2 server listening on http://{addr}");
            axum::serve(listener, mock_server::build_mock_router()).await?;
        }
        Some(Commands::ServeStudio { port, ui_dir }) => {
            let svc = CiteTrackService::open_default()?;
            let addr = format!("127.0.0.1:{port}");
            let listener = tokio::net::TcpListener::bind(&addr).await?;
            println!("CiteTrack Studio server listening on http://{addr}");
            axum::serve(
                listener,
                studio_server::build_studio_api_router(svc, resolve_default_ui_dir(ui_dir)),
            )
            .await?;
        }
        Some(Commands::Add { inputs, sync }) => {
            let svc = CiteTrackService::open_default()?;
            let joined = inputs.join("\n");
            let profiles = svc.add_profiles_input(&joined)?;
            for p in &profiles {
                println!("Added profile: {} ({})", p.id, p.scholar_url);
            }
            if sync {
                let rep = svc.sync_all(None).await?;
                if let Ok(ws) = svc.get_widget_snapshot(None) {
                    let _ = cite_track_os::sync_all_os_widget_bridges(&ws);
                }
                println!(
                    "Synced {} profile(s), {:+} new citations.",
                    rep.synced_profiles, rep.total_new_citations
                );
                for w in &rep.warnings {
                    eprintln!("warning: {w}");
                }
            }
        }
        Some(Commands::Group {
            name,
            members,
            dedup,
        }) => {
            let svc = CiteTrackService::open_default()?;
            let grp = svc.create_or_update_group(None, &name, members, dedup)?;
            println!("Saved group '{}' ({}) with {} members", grp.name, grp.id, grp.member_profile_ids.len());
        }
        Some(Commands::Sync { profile, date }) => {
            let svc = CiteTrackService::open_default()?;
            let rep = if let Some(pid) = profile {
                svc.sync_profile(&pid, date.as_deref()).await?
            } else {
                svc.sync_all(date.as_deref()).await?
            };
            if let Ok(ws) = svc.get_widget_snapshot(None) {
                let _ = cite_track_os::sync_all_os_widget_bridges(&ws);
            }
            println!(
                "Synced {} profile(s) | New citations: {:+} | Events: {}",
                rep.synced_profiles,
                rep.total_new_citations,
                rep.new_notable_events.len()
            );
            for w in &rep.warnings {
                eprintln!("warning: {w}");
            }
        }
        Some(Commands::Status { format }) => {
            let svc = CiteTrackService::open_default()?;
            let ws = svc.get_widget_snapshot(None)?;
            match format {
                StatusFormat::Plain => {
                    println!(
                        "{} | {} ({}) | h-index {} | i10 {} | {}",
                        ws.display_name,
                        ws.formatted_total,
                        ws.formatted_delta,
                        ws.h_index,
                        ws.i10_index,
                        ws.h_index_road_line
                    );
                }
                StatusFormat::Json => {
                    println!("{}", serde_json::to_string_pretty(&ws)?);
                }
                StatusFormat::Waybar => {
                    let class = if ws.delta_30d > 0 { "has-delta" } else { "steady" };
                    let tooltip = format!(
                        "{}\nTotal: {} ({} 30d)\nh-index: {} · i10: {}\nIndependent: {:.1}%\n{}",
                        ws.display_name,
                        ws.formatted_total,
                        ws.formatted_delta,
                        ws.h_index,
                        ws.i10_index,
                        ws.independent_ratio_pct,
                        ws.notable_headline
                    );
                    println!(
                        "{}",
                        serde_json::to_string(&json!({
                            "text": ws.menu_bar_text,
                            "tooltip": tooltip,
                            "class": class,
                        }))?
                    );
                }
            }
        }
        Some(Commands::Analytics { profile }) => {
            let svc = CiteTrackService::open_default()?;
            let dash = svc.get_dashboard_state(profile.as_deref(), None)?;
            println!("{}", serde_json::to_string_pretty(&dash.analytics)?);
        }
        Some(Commands::ShareCard {
            profile,
            theme,
            out,
        }) => {
            let svc = CiteTrackService::open_default()?;
            if out.extension().and_then(|s| s.to_str()) == Some("svg") {
                let svg = svc.render_share_card_svg(&profile, theme.into())?;
                std::fs::write(&out, svg)?;
            } else {
                let png = svc.render_share_card_png_bytes(&profile, theme.into())?;
                std::fs::write(&out, png)?;
            }
            println!("Wrote milestone share card to {}", out.display());
        }
        Some(Commands::ExportJson { out }) => {
            let svc = CiteTrackService::open_default()?;
            std::fs::write(&out, svc.export_json()?)?;
            println!("Exported JSON history to {}", out.display());
        }
        Some(Commands::ImportJson { input }) => {
            let svc = CiteTrackService::open_default()?;
            let raw = std::fs::read_to_string(&input)?;
            let summary = svc.import_json(&raw)?;
            println!(
                "Merged {} profiles, {} snapshots, {} papers, {} groups.",
                summary.profiles_merged,
                summary.snapshots_merged,
                summary.papers_merged,
                summary.groups_merged
            );
        }
        Some(Commands::ExportCv {
            profile,
            latex,
            markdown,
        }) => {
            let svc = CiteTrackService::open_default()?;
            if let Some(tex_out) = latex {
                std::fs::write(&tex_out, svc.export_latex_macros(&profile)?)?;
                println!("Wrote LaTeX CV macros to {}", tex_out.display());
            }
            if let Some(md_out) = markdown {
                std::fs::write(&md_out, svc.export_tenure_markdown(&profile)?)?;
                println!("Wrote Tenure Impact Markdown to {}", md_out.display());
            }
        }
    }

    Ok(())
}
