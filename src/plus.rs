//! This fork's own update channel.
//!
//! Spotifast+ builds are published as pre-releases of
//! `Claravallac/spotifast`, tagged `build-<N>` by the build workflow, which
//! also hands `N` to the compiler as `SPOTIFAST_BUILD`. A copy built without
//! it (a local `cargo build`) is not a numbered Spotifast+ build, so it
//! neither looks for newer builds nor warns about the official updater.
//!
//! The channel tells the person a newer build exists. On Windows it can also
//! fetch the build and swap it in for the running copy, over HTTPS from this
//! repository's own release downloads only, checked against the size and
//! SHA-256 GitHub reports for the file. The builds are not signed with a key
//! the app trusts, so that is the whole of the check.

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
    /// The Windows program the release carries, when it carries one.
    pub asset: Option<Asset>,
}

/// The file a release offers to install.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Asset {
    pub url: String,
    pub size: u64,
    /// `sha256:<hex>`, as GitHub reports it.
    pub digest: Option<String>,
}

/// How much of the program has arrived, and how much there will be, for the
/// bar the update notice draws. Only one install runs at a time.
static DOWNLOADED: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
static EXPECTED: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);

/// How far the download has come, from 0 to 1, when its size is known.
pub fn progress() -> Option<f32> {
    use std::sync::atomic::Ordering::Relaxed;
    let expected = EXPECTED.load(Relaxed);
    (expected > 0).then(|| (DOWNLOADED.load(Relaxed) as f32 / expected as f32).clamp(0.0, 1.0))
}

/// Set to stop the download in progress.
static CANCEL: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// What a download stopped by [`cancel`] reports as its error.
pub const CANCELLED: &str = "cancelled";

/// Stops the download in progress, if any. Once the program is down and
/// being put in place there is no stopping it.
pub fn cancel() {
    CANCEL.store(true, std::sync::atomic::Ordering::Relaxed);
}

/// The name the build workflow gives the Windows program.
const ASSET_NAME: &str = "spotifast.exe";

#[derive(Deserialize)]
struct Raw {
    tag_name: String,
    name: Option<String>,
    body: Option<String>,
    html_url: String,
    #[serde(default)]
    draft: bool,
    #[serde(default)]
    assets: Vec<RawAsset>,
}

#[derive(Deserialize)]
struct RawAsset {
    name: String,
    browser_download_url: String,
    #[serde(default)]
    size: u64,
    #[serde(default)]
    digest: Option<String>,
}

/// The program among a release's files, if it is served from this repository.
fn program(assets: Vec<RawAsset>) -> Option<Asset> {
    let prefix = format!("https://github.com/{REPO}/releases/download/");
    assets
        .into_iter()
        .find(|asset| asset.name == ASSET_NAME && asset.browser_download_url.starts_with(&prefix))
        .map(|asset| Asset {
            url: asset.browser_download_url,
            size: asset.size,
            digest: asset.digest,
        })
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
                asset: program(raw.assets),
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

/// A piece of a changelog, in the order it was written.
#[derive(Debug, PartialEq)]
pub enum Part {
    Text(String),
    Image(String),
}

/// A changelog split into its text and its pictures: GitHub's
/// `<img src="...">` and markdown's `![alt](...)`. Only pictures GitHub
/// itself serves are drawn; any other stays as the text it was.
pub fn parts(notes: &str) -> Vec<Part> {
    let mut found = Vec::new();
    let mut text = String::new();
    let mut rest = notes;
    while let Some((start, end, url)) = next_image(rest) {
        if hosted_by_github(url) {
            text.push_str(&rest[..start]);
            if !text.trim().is_empty() {
                found.push(Part::Text(text.trim().to_owned()));
            }
            text.clear();
            found.push(Part::Image(url.to_owned()));
        } else {
            text.push_str(&rest[..end]);
        }
        rest = &rest[end..];
    }
    text.push_str(rest);
    if !text.trim().is_empty() {
        found.push(Part::Text(text.trim().to_owned()));
    }
    found
}

/// Where the next picture starts and ends in `text`, and its address.
fn next_image(text: &str) -> Option<(usize, usize, &str)> {
    let tag = text.find("<img ").and_then(|start| {
        let end = start + text[start..].find('>')? + 1;
        let inside = &text[start..end];
        let from = inside.find("src=\"")? + 5;
        let to = from + inside[from..].find('"')?;
        Some((start, end, &inside[from..to]))
    });
    let mark = text.find("![").and_then(|start| {
        let open = start + text[start..].find("](")? + 2;
        let close = open + text[open..].find(')')?;
        let url = text[open..close].split_whitespace().next()?;
        Some((start, close + 1, url))
    });
    match (tag, mark) {
        (Some(tag), Some(mark)) => Some(if tag.0 < mark.0 { tag } else { mark }),
        (tag, mark) => tag.or(mark),
    }
}

fn hosted_by_github(url: &str) -> bool {
    let Some(address) = url.strip_prefix("https://") else {
        return false;
    };
    let host = address.split('/').next().unwrap_or_default();
    host == "github.com" || host.ends_with(".githubusercontent.com")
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

/// The copy the last update replaced, which Windows would not let go of
/// while it ran. Called at start-up.
pub fn clean_up_after_update() {
    if let Ok(exe) = std::env::current_exe() {
        let _ = std::fs::remove_file(old_path(&exe));
        let _ = std::fs::remove_file(new_path(&exe));
    }
}

fn old_path(exe: &std::path::Path) -> std::path::PathBuf {
    let mut name = exe.as_os_str().to_owned();
    name.push(".old");
    name.into()
}

fn new_path(exe: &std::path::Path) -> std::path::PathBuf {
    let mut name = exe.as_os_str().to_owned();
    name.push(".new");
    name.into()
}

/// Downloads the release's program next to the running one, puts it in
/// place of this copy and starts it once this process has had time to quit.
/// The caller quits after an `Ok`.
pub async fn install(http: &reqwest::Client, release: &Release) -> Result<()> {
    anyhow::ensure!(cfg!(windows), "installing from here is for Windows");
    let asset = release
        .asset
        .as_ref()
        .context("this release has no program to install")?;
    let exe = std::env::current_exe().context("could not find this program")?;
    CANCEL.store(false, std::sync::atomic::Ordering::Relaxed);
    let new = new_path(&exe);
    if let Err(error) = download(http, asset, &new).await {
        let _ = std::fs::remove_file(&new);
        return Err(error);
    }
    if let Err(error) = swap(&exe, &new) {
        let _ = std::fs::remove_file(&new);
        return Err(error);
    }
    relaunch(&exe)
}

async fn download(http: &reqwest::Client, asset: &Asset, to: &std::path::Path) -> Result<()> {
    use sha2::{Digest, Sha256};
    use std::io::Write;
    // The client's own limit is thirty seconds for the whole request, which a
    // program of this size can take longer than.
    let mut response = http
        .get(&asset.url)
        .timeout(std::time::Duration::from_secs(900))
        .send()
        .await
        .map_err(reqwest::Error::without_url)
        .context("could not reach GitHub")?
        .error_for_status()
        .map_err(reqwest::Error::without_url)
        .context("GitHub refused the download")?;
    let mut file =
        std::fs::File::create(to).with_context(|| format!("could not write {}", to.display()))?;
    let mut hash = Sha256::new();
    let mut size = 0u64;
    DOWNLOADED.store(0, std::sync::atomic::Ordering::Relaxed);
    EXPECTED.store(asset.size, std::sync::atomic::Ordering::Relaxed);
    let mut first = [0u8; 2];
    while let Some(chunk) = response
        .chunk()
        .await
        .map_err(reqwest::Error::without_url)
        .context("the download was interrupted")?
    {
        anyhow::ensure!(
            !CANCEL.load(std::sync::atomic::Ordering::Relaxed),
            CANCELLED
        );
        if size == 0 && chunk.len() >= 2 {
            first.copy_from_slice(&chunk[..2]);
        }
        size += chunk.len() as u64;
        DOWNLOADED.store(size, std::sync::atomic::Ordering::Relaxed);
        hash.update(&chunk);
        file.write_all(&chunk)
            .context("could not write the download")?;
    }
    file.flush().context("could not write the download")?;
    drop(file);
    anyhow::ensure!(&first == b"MZ", "the download is not a Windows program");
    anyhow::ensure!(
        asset.size == 0 || size == asset.size,
        "the download is {size} bytes, not the {} GitHub lists",
        asset.size
    );
    if let Some(expected) = asset
        .digest
        .as_deref()
        .and_then(|d| d.strip_prefix("sha256:"))
    {
        let found: String = hash
            .finalize()
            .iter()
            .map(|byte| format!("{byte:02x}"))
            .collect();
        anyhow::ensure!(
            found.eq_ignore_ascii_case(expected),
            "the download does not match the checksum GitHub lists"
        );
    }
    Ok(())
}

/// Windows lets a running program be renamed but not replaced: the old copy
/// moves aside, the new one takes its name, and a failure puts it back.
fn swap(exe: &std::path::Path, new: &std::path::Path) -> Result<()> {
    let old = old_path(exe);
    let _ = std::fs::remove_file(&old);
    std::fs::rename(exe, &old)
        .context("could not move this copy aside; is its folder writable?")?;
    if let Err(error) = std::fs::rename(new, exe) {
        let _ = std::fs::rename(&old, exe);
        return Err(error).context("could not put the new copy in place");
    }
    Ok(())
}

#[cfg(windows)]
fn relaunch(exe: &std::path::Path) -> Result<()> {
    use std::os::windows::process::CommandExt;
    const CREATE_NO_WINDOW: u32 = 0x0800_0000;
    // A few seconds' wait lets this process quit first, so the new one is
    // not taken for a second copy and handed over to it.
    std::process::Command::new("cmd")
        .creation_flags(CREATE_NO_WINDOW)
        .raw_arg(format!(
            "/C ping -n 4 127.0.0.1 >nul & start \"\" \"{}\"",
            exe.display()
        ))
        .spawn()
        .context("could not start the new copy")?;
    Ok(())
}

#[cfg(not(windows))]
fn relaunch(_: &std::path::Path) -> Result<()> {
    anyhow::bail!("installing from here is for Windows")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_changelog_keeps_its_pictures_between_its_text() {
        let notes = "- New buttons\n<img width=\"1\" alt=\"a\" src=\"https://github.com/user-attachments/assets/1\" />\n- More\n![b](https://raw.githubusercontent.com/o/r/b.png)";
        assert_eq!(
            parts(notes),
            vec![
                Part::Text("- New buttons".into()),
                Part::Image("https://github.com/user-attachments/assets/1".into()),
                Part::Text("- More".into()),
                Part::Image("https://raw.githubusercontent.com/o/r/b.png".into()),
            ]
        );
    }

    #[test]
    fn a_picture_from_elsewhere_stays_text() {
        let notes = "![x](https://example.com/x.png)";
        assert_eq!(parts(notes), vec![Part::Text(notes.into())]);
    }

    fn raw(tag: &str, draft: bool) -> Raw {
        Raw {
            tag_name: tag.to_owned(),
            name: None,
            body: Some("## What changed\n\n- **One thing**\n  details".to_owned()),
            html_url: format!("https://example.test/{tag}"),
            draft,
            assets: Vec::new(),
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
