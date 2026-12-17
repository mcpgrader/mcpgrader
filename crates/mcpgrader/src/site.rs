//! `mcpgrader site`: turn the results of `mcpgrader batch` into a static leaderboard site.

use std::collections::BTreeSet;
use std::io::Read as _;
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

use anyhow::Context;
use mcpgrader_report::{
    PAGE_MAX_BYTES, PageSource, SiteOptions, SiteSettings, build_site, data_index, load_batch,
    valid_page_slug, valid_site_name, write_og,
};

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

    /// New-issue page of the repository that holds the issue forms (regrade.yml, false-positive.yml, maintainer.yml, snapshot.yml). The issue links are left out when it is not set.
    #[arg(long, value_name = "URL")]
    issues_url: Option<String>,

    /// Absolute URL the site is served at. Used for canonical links and the `og:image` URL (<URL>/og/<id>.png). Both are left out when it is not set.
    #[arg(long, value_name = "URL")]
    site_url: Option<String>,

    /// Page with the maintainer policy, linked from the footer and the methodology page. The link is left out when it is not set.
    #[arg(long, value_name = "URL")]
    policy_url: Option<String>,

    /// Extra page from a Markdown file, written to <SLUG>.html and linked from every footer. The first `# ` heading is the title. Repeatable; raw HTML is shown as text, and only http(s), relative and #anchor links are kept.
    #[arg(long = "page", value_name = "SLUG=FILE")]
    pages: Vec<String>,

    /// Short plain-text banner (at most 300 characters) shown at the top of every page.
    #[arg(long, value_name = "TEXT")]
    notice: Option<String>,

    /// Leave the grade distribution (servers per grade) off the index page.
    #[arg(long)]
    hide_distribution: bool,

    /// Date to show as the generation date (YYYY-MM-DD, UTC). Defaults to today.
    #[arg(long, value_name = "DATE")]
    date: Option<String>,
}

/// Now, in seconds since the Unix epoch.
fn now_secs() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_secs())
}

/// The UTC date of a count of seconds since the epoch, as year, month and day.
fn civil_date(secs: u64) -> (i64, i64, i64) {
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
    (year, month, day)
}

/// Today's date in UTC as `YYYY-MM-DD`.
pub fn today_utc() -> String {
    let (year, month, day) = civil_date(now_secs());
    format!("{year:04}-{month:02}-{day:02}")
}

/// A moment in UTC as `YYYYMMDD-HHMMSS`, for file names.
pub fn stamp_utc_at(secs: u64) -> String {
    let (year, month, day) = civil_date(secs);
    let of_day = secs % 86_400;
    format!(
        "{year:04}{month:02}{day:02}-{:02}{:02}{:02}",
        of_day / 3_600,
        of_day % 3_600 / 60,
        of_day % 60
    )
}

/// Now in UTC as `YYYYMMDD-HHMMSS`.
pub fn stamp_utc() -> String {
    stamp_utc_at(now_secs())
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

/// The text of a `--page` file. The error is a usage message.
fn read_page(slug: &str, path: &Path) -> Result<String, String> {
    let too_big = || {
        format!(
            "page `{slug}`: {} is larger than {} KiB",
            path.display(),
            PAGE_MAX_BYTES / 1024
        )
    };
    let unreadable =
        |e: &dyn std::fmt::Display| format!("page `{slug}`: cannot read {}: {e}", path.display());
    let file = std::fs::File::open(path).map_err(|e| unreadable(&e))?;
    let mut bytes = Vec::new();
    file.take(PAGE_MAX_BYTES as u64 + 1)
        .read_to_end(&mut bytes)
        .map_err(|e| unreadable(&e))?;
    if bytes.len() > PAGE_MAX_BYTES {
        return Err(too_big());
    }
    String::from_utf8(bytes).map_err(|_| unreadable(&"not valid UTF-8"))
}

pub fn run(args: SiteArgs) -> anyhow::Result<u8> {
    let mut texts = Vec::new();
    for spec in &args.pages {
        let Some((slug, file)) = spec.split_once('=') else {
            return usage(&format!(
                "--page `{}` must look like SLUG=FILE",
                mcpgrader_core::clean(spec)
            ));
        };
        match read_page(slug, Path::new(file)) {
            Ok(text) => texts.push((slug, text)),
            Err(message) => return usage(&message),
        }
    }
    let sources: Vec<PageSource> = texts
        .iter()
        .map(|(slug, markdown)| PageSource { slug, markdown })
        .collect();
    let date = args.date.clone().unwrap_or_else(today_utc);
    let options = match SiteOptions::new(SiteSettings {
        title: &args.title,
        base_url: args.base_url.as_deref(),
        issues_url: args.issues_url.as_deref(),
        site_url: args.site_url.as_deref(),
        policy_url: args.policy_url.as_deref(),
        date: &date,
        notice: args.notice.as_deref(),
        pages: &sources,
        hide_distribution: args.hide_distribution,
    }) {
        Ok(options) => options,
        Err(message) => return usage(&message),
    };

    let input = match load_batch(&args.batch_dir, &mut |warning| {
        eprintln!("warning: {warning}");
    }) {
        Ok(input) => input,
        Err(message) => return usage(&message),
    };

    let site = build_site(&options, &input);
    let files = &site.files;

    // Only a directory that already holds a site (it has data/index.json) is
    // cleaned, and only of pages and cards of rows the previous index listed.
    let previous = std::fs::read(args.out.join("data/index.json"))
        .ok()
        .and_then(|bytes| serde_json::from_slice::<Vec<serde_json::Value>>(&bytes).ok());
    for file in files {
        write_file(&args.out.join(&file.path), &file.content)?;
    }
    write_file(&args.out.join("data/index.json"), &data_index(&input))?;

    // Pages of the previous build that this one no longer writes (an extra page that was
    // dropped, or `about.html` once a `methodology` page replaces it). The manifest is the
    // only record of them, so a hand-added file is never touched.
    let slugs: Vec<&str> = files
        .iter()
        .filter_map(|f| f.path.strip_suffix(".html"))
        .filter(|slug| valid_page_slug(slug))
        .collect();
    let manifest = args.out.join("data/pages.json");
    let old_pages: Vec<String> = std::fs::read(&manifest)
        .ok()
        .and_then(|bytes| serde_json::from_slice(&bytes).ok())
        .unwrap_or_default();
    for slug in old_pages {
        let path = args.out.join(format!("{slug}.html"));
        let is_file = std::fs::symlink_metadata(&path).is_ok_and(|m| m.is_file());
        if valid_page_slug(&slug) && !slugs.contains(&slug.as_str()) && is_file {
            std::fs::remove_file(&path).with_context(|| format!("removing {}", path.display()))?;
        }
    }
    // One-time fallback for a site built before the manifest listed `about`: a regular
    // `about.html` in a directory the tool built (it had data/index.json) goes too.
    let about = args.out.join("about.html");
    if previous.is_some()
        && !slugs.contains(&"about")
        && std::fs::symlink_metadata(&about).is_ok_and(|m| m.is_file())
    {
        std::fs::remove_file(&about).with_context(|| format!("removing {}", about.display()))?;
    }
    let listed: Vec<&str> = slugs.iter().copied().filter(|s| *s != "index").collect();
    write_file(&manifest, &serde_json::to_vec(&listed)?)?;
    for (id, card) in &site.og_cards {
        write_og(&args.out, id, card)
            .with_context(|| format!("writing the social card of {id}"))?;
    }

    if let Some(previous) = previous {
        let old: BTreeSet<&str> = previous
            .iter()
            .filter_map(|row| row["name"].as_str())
            .filter(|name| valid_site_name(name))
            .collect();
        let mut written: BTreeSet<PathBuf> = files.iter().map(|f| args.out.join(&f.path)).collect();
        written.extend(
            site.og_cards
                .iter()
                .map(|(id, _)| args.out.join("og").join(format!("{id}.png"))),
        );
        // A category page is removed once no graded row of the new build is in it.
        let old_categories: BTreeSet<&str> = previous
            .iter()
            .filter_map(|row| row["category"].as_str())
            .filter(|slug| valid_site_name(slug))
            .collect();
        for (dir, ext, old) in [
            ("servers", "html", &old),
            ("og", "png", &old),
            ("categories", "html", &old_categories),
        ] {
            let dir = args.out.join(dir);
            let is_real_dir = std::fs::symlink_metadata(&dir).is_ok_and(|m| m.is_dir());
            if !is_real_dir {
                continue;
            }
            for item in
                std::fs::read_dir(&dir).with_context(|| format!("reading {}", dir.display()))?
            {
                let path = item?.path();
                let listed = path.extension().is_some_and(|e| e == ext)
                    && path
                        .file_stem()
                        .and_then(|s| s.to_str())
                        .is_some_and(|stem| valid_site_name(stem) && old.contains(stem));
                let is_file = std::fs::symlink_metadata(&path).is_ok_and(|m| m.is_file());
                if listed && is_file && !written.contains(&path) {
                    std::fs::remove_file(&path)
                        .with_context(|| format!("removing {}", path.display()))?;
                }
            }
        }
    }
    eprintln!(
        "wrote {} files to {}",
        files.len() + 1 + site.og_cards.len(),
        args.out.display()
    );
    Ok(crate::EXIT_OK)
}
