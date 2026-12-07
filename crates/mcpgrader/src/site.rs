//! `mcpgrader site`: turn the results of `mcpgrader batch` into a static leaderboard site.

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

use anyhow::Context;
use mcpgrader_core::clean;
use mcpgrader_report::{SiteOptions, build_site, valid_site_name};
use serde_json::Value;

use crate::EXIT_USAGE;

#[derive(Debug, clap::Args)]
pub struct SiteArgs {
    /// Directory written by `mcpgrader batch`: index.json and one subdirectory per server.
    #[arg(value_name = "BATCH_DIR")]
    batch_dir: PathBuf,

    /// Directory to write the site to.
    #[arg(long, value_name = "DIR")]
    out: PathBuf,

    /// Title of the site.
    #[arg(long, value_name = "TEXT", default_value = "MCP server leaderboard")]
    title: String,

    /// Path the site is served from, for example /mcpgrader/. Links are relative when it is not set.
    #[arg(long, value_name = "PATH")]
    base_url: Option<String>,

    /// Issues page for the "Disagree with a finding?" link. The link is left out when it is not set.
    #[arg(long, value_name = "URL")]
    issues_url: Option<String>,

    /// Date to show as the generation date (YYYY-MM-DD, UTC). Defaults to today.
    #[arg(long, value_name = "DATE")]
    date: Option<String>,
}

/// Today's date in UTC as `YYYY-MM-DD`.
fn today_utc() -> String {
    let secs = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_secs());
    // Days since 1970-01-01 to a civil date (Howard Hinnant's algorithm).
    let z = (secs / 86_400) as i64 + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z.rem_euclid(146_097);
    let yoe = (doe - doe / 1_460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let day = doy - (153 * mp + 2) / 5 + 1;
    let month = if mp < 10 { mp + 3 } else { mp - 9 };
    let year = yoe + era * 400 + i64::from(month <= 2);
    format!("{year:04}-{month:02}-{day:02}")
}

fn usage(message: &str) -> anyhow::Result<u8> {
    eprintln!("error: {message}");
    Ok(EXIT_USAGE)
}

fn write_file(path: &Path, content: &[u8]) -> anyhow::Result<()> {
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent)
            .with_context(|| format!("creating {}", parent.display()))?;
    }
    std::fs::write(path, content).with_context(|| format!("writing {}", path.display()))
}

pub fn run(args: SiteArgs) -> anyhow::Result<u8> {
    let date = args.date.clone().unwrap_or_else(today_utc);
    let options = match SiteOptions::new(
        &args.title,
        args.base_url.as_deref(),
        args.issues_url.as_deref(),
        &date,
    ) {
        Ok(options) => options,
        Err(message) => return usage(&message),
    };

    let index_path = args.batch_dir.join("index.json");
    let index_bytes = match std::fs::read(&index_path) {
        Ok(bytes) => bytes,
        Err(error) => return usage(&format!("cannot read {}: {error}", index_path.display())),
    };
    let index: Vec<Value> = match serde_json::from_slice(&index_bytes) {
        Ok(index) => index,
        Err(error) => {
            return usage(&format!(
                "{} is not a batch index: {error}",
                index_path.display()
            ));
        }
    };

    let mut reports = BTreeMap::new();
    for entry in &index {
        let Some(name) = entry["name"].as_str() else {
            continue;
        };
        if !valid_site_name(name) || entry["grade"].is_null() {
            continue;
        }
        let path = args.batch_dir.join(name).join("report.json");
        match std::fs::read_to_string(&path)
            .map_err(|e| e.to_string())
            .and_then(|text| serde_json::from_str::<Value>(&text).map_err(|e| e.to_string()))
        {
            Ok(report) => {
                reports.insert(name.to_string(), report);
            }
            Err(error) => eprintln!("warning: no page for {name}: {}", clean(&error)),
        }
    }

    let files = build_site(&options, &index, &reports);

    // Only a directory that already holds a site (it has data/index.json) is
    // cleaned; anything else in it is left alone.
    let was_site = args.out.join("data/index.json").is_file();
    for file in &files {
        write_file(&args.out.join(&file.path), file.content.as_bytes())?;
    }
    write_file(&args.out.join("data/index.json"), &index_bytes)?;

    // Pages of servers that left the batch must not stay in the site.
    let servers = args.out.join("servers");
    if was_site && servers.is_dir() {
        let written: BTreeSet<PathBuf> = files.iter().map(|f| args.out.join(&f.path)).collect();
        for item in
            std::fs::read_dir(&servers).with_context(|| format!("reading {}", servers.display()))?
        {
            let path = item?.path();
            if path.extension().is_some_and(|e| e == "html")
                && path.is_file()
                && !written.contains(&path)
            {
                std::fs::remove_file(&path)
                    .with_context(|| format!("removing {}", path.display()))?;
            }
        }
    }
    eprintln!("wrote {} files to {}", files.len() + 1, args.out.display());
    Ok(crate::EXIT_OK)
}
