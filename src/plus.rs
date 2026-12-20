//! This fork's own update channel.
//!
//! Spotifast+ builds are published as pre-releases of
//! `Claravallac/spotifast`, tagged `build-<N>` by the build workflow, which
//! also hands `N` to the compiler as `SPOTIFAST_BUILD`. A copy built without
//! it (a local `cargo build`) is not a numbered Spotifast+ build, so it
//! neither looks for newer builds nor warns about the official updater.
//!
//! The channel only tells the person a newer build exists and where to get
//! it. It installs nothing: the builds are not signed with a key the app
//! trusts.

use anyhow::{Context, Result};
use serde::Deserialize;

/// Where this fork's releases are.
pub const REPO: &str = "Claravallac/spotifast";

/// The number of this build, when it is a numbered Spotifast+ build.
pub fn build() -> Option<u32> {
    option_env!("SPOTIFAST_BUILD").and_then(|number| number.trim().parse().ok())
}

/// This copy is a numbered Spotifast+ build, which the official updater
/// would replace.
pub fn is_mod() -> bool {
    build().is_some()
}

/// A Spotifast+ build newer than this one.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Release {
    pub build: u32,
    pub name: String,
    /// The release's changelog, in the plain words of its markdown.
    pub notes: String,
    pub url: String,
}

#[derive(Deserialize)]
struct Raw {
    tag_name: String,
    name: Option<String>,
    body: Option<String>,
    html_url: String,
    #[serde(default)]
    draft: bool,
}

/// The newest `build-<N>` release with `N` above `current`.
fn newest(releases: Vec<Raw>, current: u32) -> Option<Release> {
    releases
        .into_iter()
        .filter(|raw| !raw.draft)
        .filter_map(|raw| {
            let build: u32 = raw.tag_name.strip_prefix("build-")?.parse().ok()?;
            (build > current).then(|| Release {
                build,
                name: raw
                    .name
                    .unwrap_or_else(|| format!("Spotifast+ build {build}")),
                notes: plain(raw.body.as_deref().unwrap_or_default()),
                url: raw.html_url,
            })
        })
        .max_by_key(|release| release.build)
}

/// A changelog without its markdown marks: headings dropped, emphasis
/// removed, one line per entry.
fn plain(markdown: &str) -> String {
    markdown
        .lines()
        .filter(|line| !line.trim_start().starts_with('#'))
        .map(|line| line.replace("**", ""))
        .collect::<Vec<_>>()
        .join("\n")
        .trim()
        .to_owned()
}

/// The newest build after `current`, if there is one.
pub async fn latest(http: &reqwest::Client, current: u32) -> Result<Option<Release>> {
    let releases: Vec<Raw> = http
        .get(format!("https://api.github.com/repos/{REPO}/releases"))
        .query(&[("per_page", "20")])
        .header("Accept", "application/vnd.github+json")
        .timeout(std::time::Duration::from_secs(15))
        .send()
        .await
        .map_err(reqwest::Error::without_url)
        .context("could not reach GitHub")?
        .error_for_status()
        .map_err(reqwest::Error::without_url)
        .context("GitHub refused the request")?
        .json()
        .await
        .map_err(reqwest::Error::without_url)
        .context("GitHub's answer was not understood")?;
    Ok(newest(releases, current))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn raw(tag: &str, draft: bool) -> Raw {
        Raw {
            tag_name: tag.to_owned(),
            name: None,
            body: Some("## What changed\n\n- **One thing**\n  details".to_owned()),
            html_url: format!("https://example.test/{tag}"),
            draft,
        }
    }

    #[test]
    fn the_newest_numbered_build_above_the_current_one_is_offered() {
        let found = newest(
            vec![
                raw("build-9", false),
                raw("build-12", false),
                raw("build-30", true),
                raw("v1.0.0", false),
                raw("build-11", false),
            ],
            10,
        )
        .expect("a newer build");
        assert_eq!(found.build, 12);
        assert_eq!(found.notes, "- One thing\n  details");
    }

    #[test]
    fn nothing_is_offered_when_this_build_is_the_newest() {
        assert!(newest(vec![raw("build-9", false), raw("build-10", false)], 10).is_none());
    }
}
