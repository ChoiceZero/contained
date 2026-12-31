use std::cmp::{Ordering, Reverse};
use std::collections::HashSet;
use std::fs::{self, File};
use std::io::{Read, Write};
use std::path::{Path, PathBuf};

use flate2::read::MultiGzDecoder;
use reqwest::blocking::Client;
use reqwest::redirect::Policy;
use serde::Deserialize;
use sha2::{Digest, Sha256};

use crate::error::{Error, Result};
use crate::model::{
    AppManifest, AssetChoice, ReleaseNotes, ReleasePreview, UpdateCheck, UpdateProgress,
    UpdateSource, UpdateStage,
};
use crate::storage::{friendly_name, list_executables};
use crate::util::{
    copy_path, list_files, make_executable, normalize_rel_path, now_rfc3339, read_json,
    remove_path, sanitize_file_name, short_id, stays_inside, write_json,
};

const USER_AGENT: &str = "Contained";
const APP_REPO: &str = "ChoiceZero/contained";
pub(crate) const STAGING: &str = ".contained-staging";
const BACKUP: &str = ".contained-backup-";
const SHIPPED: &str = ".contained/files.json";
const NO_ASSET: &str =
    "The latest release has no download for this system. Pick a file or set a file filter.";
const CHECKSUM_ASSET_NAMES: &[&str] = &[
    "sha256sums.txt",
    "sha256sums",
    "sha256sum.txt",
    "sha256.txt",
    "checksums.txt",
    "checksum.txt",
];

#[derive(Debug, Clone, Deserialize)]
struct GithubRelease {
    #[serde(default)]
    tag_name: String,
    #[serde(default)]
    body: Option<String>,
    #[serde(default)]
    html_url: Option<String>,
    #[serde(default)]
    published_at: Option<String>,
    #[serde(default)]
    prerelease: bool,
    #[serde(default)]
    draft: bool,
    #[serde(default)]
    assets: Vec<GithubAsset>,
}

#[derive(Debug, Clone, Deserialize)]
struct GithubAsset {
    name: String,
    browser_download_url: String,
    #[serde(default)]
    size: u64,
    #[serde(default)]
    digest: Option<String>,
}

#[derive(Debug, Clone, Deserialize)]
struct ManifestRelease {
    version: String,
    url: String,
    #[serde(default)]
    sha256: Option<String>,
    #[serde(default)]
    notes: Option<String>,
    #[serde(default)]
    published_at: Option<String>,
    #[serde(default)]
    asset_name: Option<String>,
    #[serde(default)]
    release_url: Option<String>,
}

#[derive(Debug, Clone)]
pub struct ReleaseAsset {
    pub name: String,
    pub url: String,
    pub size: Option<u64>,
    pub sha256: Option<String>,
    pub checksum_url: Option<String>,
}

#[derive(Debug, Clone)]
pub struct ResolvedRelease {
    pub latest_version: String,
    pub prerelease: bool,
    pub published_at: Option<String>,
    pub notes: Option<String>,
    pub release_url: Option<String>,
    pub asset: Option<ReleaseAsset>,
    pub choices: Vec<AssetChoice>,
}

/// Extracts the numeric core (ignoring trailing zeroes) and an optional prerelease tag.
fn version_parts(raw: &str) -> (Vec<u64>, Option<String>) {
    let trimmed = raw.trim().trim_start_matches(['v', 'V']);
    let start = trimmed
        .find(|c: char| c.is_ascii_digit())
        .unwrap_or(trimmed.len());
    let rest = &trimmed[start..];
    let core_len = rest
        .find(|c: char| !(c.is_ascii_digit() || c == '.'))
        .unwrap_or(rest.len());
    let (core, tail) = rest.split_at(core_len);
    let mut nums: Vec<u64> = core
        .split('.')
        .filter(|part| !part.is_empty())
        .map(|part| part.parse::<u64>().unwrap_or(0))
        .collect();
    while nums.len() > 1 && nums.last() == Some(&0) {
        nums.pop();
    }
    if nums.is_empty() {
        nums.push(0);
    }
    let tail = tail
        .split('+')
        .next()
        .unwrap_or("")
        .trim_matches(['-', '_', '.', ' ']);
    let pre = if tail.is_empty() {
        None
    } else {
        Some(tail.to_lowercase())
    };
    (nums, pre)
}

/// `nightly.10` is newer than `nightly.9`, and `rc10` than `rc9`.
fn compare_prereleases(a: &str, b: &str) -> Ordering {
    let parts = |raw: &str| -> Vec<(Option<u64>, String)> {
        let chars: Vec<char> = raw.chars().collect();
        chars
            .chunk_by(|a, b| a.is_ascii_digit() == b.is_ascii_digit())
            .map(|run| run.iter().filter(|c| !"._-".contains(**c)).collect())
            .filter(|run: &String| !run.is_empty())
            .map(|run| (run.parse().ok(), run))
            .collect()
    };
    parts(a).cmp(&parts(b))
}

pub fn compare_versions(a: &str, b: &str) -> Ordering {
    let (nums_a, pre_a) = version_parts(a);
    let (nums_b, pre_b) = version_parts(b);
    match nums_a.cmp(&nums_b) {
        Ordering::Equal => match (pre_a, pre_b) {
            (None, None) => Ordering::Equal,
            (None, Some(_)) => Ordering::Greater,
            (Some(_), None) => Ordering::Less,
            (Some(x), Some(y)) => compare_prereleases(&x, &y),
        },
        other => other,
    }
}

pub fn is_newer(latest: &str, current: &str) -> bool {
    compare_versions(latest, current) == Ordering::Greater
}

pub fn clean_version(raw: &str) -> String {
    let trimmed = raw.trim();
    let stripped = trimmed.strip_prefix(['v', 'V']).unwrap_or(trimmed);
    if stripped.chars().next().is_some_and(|c| c.is_ascii_digit()) {
        stripped.to_string()
    } else {
        trimmed.to_string()
    }
}

/// Accepts `owner/repo`, full GitHub URLs and URLs with extra path segments.
pub fn parse_github_repo(input: &str) -> Option<String> {
    let mut text = input.trim();
    for prefix in [
        "https://github.com/",
        "http://github.com/",
        "https://www.github.com/",
        "http://www.github.com/",
        "github.com/",
    ] {
        if text.to_lowercase().starts_with(prefix) {
            text = &text[prefix.len()..];
            break;
        }
    }
    let text = text.trim_matches('/');
    let mut parts = text.split('/').filter(|p| !p.is_empty());
    let owner = parts.next()?;
    let repo = parts.next()?.trim_end_matches(".git");
    let valid = |s: &str| {
        !s.is_empty()
            && s.chars()
                .all(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '.'))
    };
    if valid(owner) && valid(repo) {
        Some(format!("{owner}/{repo}"))
    } else {
        None
    }
}

/// Downloads end up being executed, so plain HTTP is only accepted from this machine.
fn require_secure(url: &str) -> Result<()> {
    let secure = reqwest::Url::parse(url).is_ok_and(|url| match url.scheme() {
        "https" => true,
        "http" => matches!(url.host_str(), Some("127.0.0.1" | "localhost")),
        _ => false,
    });
    if secure {
        Ok(())
    } else {
        Err(Error::msg("The URL must start with https://"))
    }
}

pub fn normalize_update_source(source: UpdateSource) -> Result<UpdateSource> {
    match source {
        UpdateSource::Github {
            repo,
            asset,
            prerelease,
        } => {
            let repo = parse_github_repo(&repo).ok_or_else(|| {
                Error::msg("Update source must be a GitHub repo like 'owner/repo' or a GitHub URL")
            })?;
            let asset = asset.and_then(|a| {
                let trimmed = a.trim().to_string();
                if trimmed.is_empty() {
                    None
                } else {
                    Some(trimmed)
                }
            });
            Ok(UpdateSource::Github {
                repo,
                asset,
                prerelease,
            })
        }
        UpdateSource::Manifest { url } => {
            let url = url.trim().to_string();
            require_secure(&url)?;
            Ok(UpdateSource::Manifest { url })
        }
    }
}

fn is_checksum_asset(name: &str) -> bool {
    let lower = name.to_lowercase();
    CHECKSUM_ASSET_NAMES.iter().any(|c| {
        lower == *c || lower.ends_with(&format!("-{c}")) || lower.ends_with(&format!("_{c}"))
    })
}

/// The checksum file for one asset: `<asset>.sha256`, or a list for the whole release.
fn checksum_asset<'a>(assets: &'a [GithubAsset], selected: &str) -> Option<&'a GithubAsset> {
    let sidecar = |asset: &&GithubAsset| {
        [".sha256", ".sha256sum"]
            .iter()
            .any(|end| asset.name.eq_ignore_ascii_case(&format!("{selected}{end}")))
    };
    assets
        .iter()
        .find(sidecar)
        .or_else(|| assets.iter().find(|asset| is_checksum_asset(&asset.name)))
}

fn is_disqualified_asset(name: &str) -> bool {
    let lower = name.to_lowercase();
    [
        "sha256",
        "sha512",
        "checksum",
        "md5",
        ".sig",
        ".asc",
        ".sbom",
        "sbom",
        "source code",
        "symbols",
        ".pdb",
        ".debug",
        ".dSYM",
        ".vsix",
        "blockmap",
    ]
    .iter()
    .any(|token| lower.contains(&token.to_lowercase()))
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum AssetKind {
    Zip,
    TarGz,
    TarXz,
    Tar,
    RawAppImage,
    RawExe,
    Other,
}

fn asset_kind(name: &str) -> AssetKind {
    let lower = name.to_lowercase();
    if lower.ends_with(".zip") {
        AssetKind::Zip
    } else if lower.ends_with(".tar.gz") || lower.ends_with(".tgz") {
        AssetKind::TarGz
    } else if lower.ends_with(".tar.xz") || lower.ends_with(".txz") {
        AssetKind::TarXz
    } else if lower.ends_with(".tar") {
        AssetKind::Tar
    } else if lower.ends_with(".appimage") {
        AssetKind::RawAppImage
    } else if lower.ends_with(".exe") || lower.ends_with(".bin") || lower.ends_with(".run") {
        AssetKind::RawExe
    } else {
        AssetKind::Other
    }
}

fn has_any(haystack: &str, tokens: &[&str]) -> bool {
    tokens.iter().any(|token| haystack.contains(token))
}

fn os_family(os: &str) -> &'static str {
    let lower = os.to_lowercase();
    if lower.contains("win") {
        "windows"
    } else if lower.contains("mac") || lower.contains("darwin") {
        "macos"
    } else {
        "linux"
    }
}

fn arch_family(arch: &str) -> &'static str {
    let lower = arch.to_lowercase();
    if lower.contains("aarch64") || lower.contains("arm64") {
        "arm64"
    } else if lower.contains("x86_64") || lower.contains("amd64") || lower == "x64" {
        "x86_64"
    } else {
        "other"
    }
}

fn asset_score(name: &str, os: &str, arch: &str) -> i32 {
    if is_checksum_asset(name) || is_disqualified_asset(name) {
        return -1000;
    }
    let lower = name.to_lowercase();
    let target_os = os_family(os);
    let target_arch = arch_family(arch);
    let kind = asset_kind(name);

    let mut score = match kind {
        AssetKind::Zip => 50,
        AssetKind::TarGz => 48,
        AssetKind::TarXz => 47,
        AssetKind::Tar => 34,
        AssetKind::RawAppImage => {
            if target_os == "linux" {
                46
            } else {
                -80
            }
        }
        AssetKind::RawExe => {
            if target_os == "windows" {
                44
            } else {
                4
            }
        }
        AssetKind::Other => return -1000,
    };

    // Whole words, because `charm` contains `arm` and `darwin` contains `win`.
    let words: Vec<&str> = lower.split(|c: char| !c.is_ascii_alphanumeric()).collect();
    let word = |tokens: &[&str]| words.iter().any(|word| tokens.contains(word));
    let other_tokens = [
        "freebsd",
        "openbsd",
        "netbsd",
        "dragonfly",
        "solaris",
        "illumos",
        "android",
    ];
    let other_processors = ["riscv", "ppc64", "powerpc", "s390x", "mips", "loong"];
    if has_any(&lower, &other_tokens) || has_any(&lower, &other_processors) {
        return -1000;
    }
    let mentions_linux = has_any(&lower, &["linux", "ubuntu", "appimage"]);
    let mentions_windows =
        has_any(&lower, &["windows", "win64", "win32", ".exe"]) || word(&["win"]);
    let mentions_mac =
        has_any(&lower, &["macos", "osx", "darwin", ".dmg", ".pkg"]) || word(&["mac"]);
    let (own, foreign) = match target_os {
        "linux" => (mentions_linux, mentions_windows || mentions_mac),
        "windows" => (mentions_windows, mentions_linux || mentions_mac),
        _ => (mentions_mac, mentions_linux || mentions_windows),
    };
    if own {
        score += 25;
    }
    if foreign {
        score -= 90;
    }

    let mentions_x64 = has_any(
        &lower,
        &["x86_64", "x86-64", "amd64", "x64", "linux64", "win64"],
    );
    let mentions_arm64 = has_any(&lower, &["arm64", "aarch64", "armv8"]);
    let mentions_arm32 = word(&[
        "arm", "arm5", "arm6", "arm7", "armv5", "armv6", "armv6l", "armv7", "armv7l", "armhf",
        "armel",
    ]);
    let mentions_x86 = has_any(&lower, &["i386", "i686", "ia32", "32bit", "linux32"])
        || word(&["386"])
        || (lower.contains("x86") && !lower.contains("x86_64") && !lower.contains("x86-64"));
    let (own, foreign) = match target_arch {
        "x86_64" => (
            mentions_x64,
            mentions_arm64 || mentions_arm32 || mentions_x86,
        ),
        "arm64" => (
            mentions_arm64,
            mentions_arm32 || mentions_x64 || mentions_x86,
        ),
        _ => (false, false),
    };
    if own {
        score += 14;
    }
    if foreign {
        score -= 90;
    }

    if lower.contains("portable") {
        score += 6;
    }
    if lower.contains("installer") || lower.contains("setup") {
        score -= 4;
    }
    score
}

/// `*` stands for anything, so `Tool-*-x64.zip` keeps matching across versions.
fn matches_filter(name: &str, filter: &str) -> bool {
    let name = name.to_lowercase();
    let mut rest = name.as_str();
    filter
        .to_lowercase()
        .split('*')
        .all(|part| match rest.find(part) {
            Some(at) => {
                rest = &rest[at + part.len()..];
                true
            }
            None => false,
        })
}

/// Replaces version-like runs (`1.2.3`) with `*`.
fn filter_for(name: &str) -> String {
    star_versions(name, |_| true)
}

fn star_versions(name: &str, mut replace: impl FnMut(&str) -> bool) -> String {
    let mut out = String::new();
    let mut rest = name;
    while let Some(start) = rest.find(|c: char| c.is_ascii_digit()) {
        let end = rest[start..]
            .find(|c: char| !(c.is_ascii_digit() || c == '.'))
            .map_or(rest.len(), |len| start + len);
        let run = rest[start..end].trim_end_matches('.');
        out.push_str(&rest[..start]);
        let star = run.contains('.') && replace(run);
        out.push_str(if star { "*" } else { run });
        rest = &rest[start + run.len()..];
    }
    out + rest
}

/// Replaces the version itself, but not digits of a longer number. A plain number can also be
/// part of a word: in `Tool-32-win32` only the first one is the version, in `Tool32` it is.
fn star_tag(name: &str, version: &str) -> String {
    let digit = |c: char| c.is_ascii_digit();
    let mut found: Vec<(usize, bool)> = name
        .match_indices(version)
        .filter(|_| !version.is_empty())
        .filter_map(|(at, _)| {
            let (before, after) = (&name[..at], &name[at + version.len()..]);
            let in_number = before.trim_end_matches('.').ends_with(digit)
                || after.trim_start_matches('.').starts_with(digit);
            let in_word = before
                .trim_end_matches(['v', 'V'])
                .ends_with(char::is_alphabetic)
                || after.starts_with(char::is_alphabetic);
            (!in_number).then_some((at, in_word))
        })
        .collect();
    if !version.contains('.') {
        if found.iter().any(|(_, in_word)| !in_word) {
            found.retain(|(_, in_word)| !in_word);
        } else {
            found.truncate(1);
        }
    }
    let mut out = name.to_string();
    for (at, _) in found.into_iter().rev() {
        out.replace_range(at..at + version.len(), "*");
    }
    out
}

/// Files that differ only in another number, like `glibc2.17` and `glibc2.28`, keep that number.
fn unique_filter(name: &str, version: &str, assets: &[GithubAsset]) -> String {
    let filter = filter_for(name);
    // The tag can say 1.0.0 where the file says 1.0, so numbers that all files share count too.
    let shared: Vec<Vec<String>> = assets
        .iter()
        .filter(|asset| filter_for(&asset.name) == filter)
        .map(|asset| {
            let mut runs = Vec::new();
            star_versions(&star_tag(&asset.name, version), |run| {
                runs.push(run.to_string());
                true
            });
            runs
        })
        .collect();
    let mut index = 0;
    star_versions(&star_tag(name, version), |run| {
        index += 1;
        shared
            .iter()
            .all(|runs| runs.get(index - 1).is_some_and(|other| other == run))
    })
}

fn installable(name: &str) -> bool {
    asset_kind(name) != AssetKind::Other && !is_checksum_asset(name) && !is_disqualified_asset(name)
}

fn select_asset<'a>(
    assets: &'a [GithubAsset],
    version: &str,
    filter: Option<&str>,
    os: &str,
    arch: &str,
) -> Option<&'a GithubAsset> {
    let filter = filter.map(str::trim).filter(|f| !f.is_empty());
    assets
        .iter()
        .filter(|asset| installable(&asset.name))
        .map(|asset| (asset_score(&asset.name, os, arch), asset))
        // An explicit filter overrides the platform guess.
        .filter(|(score, asset)| match filter {
            Some(filter) => matches_filter(&asset.name, filter),
            None => *score > 0,
        })
        // `Tool-*.zip` also fits `Tool-1.0-portable.zip`, but it was made for `Tool-1.0.zip`.
        .max_by_key(|(score, asset)| {
            let own = filter.is_some_and(|f| {
                filter_for(&asset.name).eq_ignore_ascii_case(f)
                    || unique_filter(&asset.name, version, assets).eq_ignore_ascii_case(f)
            });
            (own, *score, Reverse(&asset.name))
        })
        .map(|(_, asset)| asset)
}

fn truncate_chars(text: &str, max: usize) -> String {
    if text.chars().count() <= max {
        text.to_string()
    } else {
        let mut out: String = text.chars().take(max).collect();
        out.push('…');
        out
    }
}

fn release_notes(body: &str) -> Option<String> {
    let cleaned = body.replace('\r', "");
    let trimmed = cleaned.trim();
    if trimmed.is_empty() {
        None
    } else {
        Some(truncate_chars(trimmed, 6000))
    }
}

pub(crate) fn update_client() -> Client {
    Client::builder()
        .user_agent(USER_AGENT)
        .connect_timeout(std::time::Duration::from_secs(15))
        // For each read, not for the whole download, so this only ends a dead connection.
        .timeout(std::time::Duration::from_secs(60))
        .redirect(Policy::custom(|attempt| {
            if attempt.previous().len() >= 10 {
                attempt.error("too many redirects")
            } else if let Err(err) = require_secure(attempt.url().as_str()) {
                attempt.error(err)
            } else {
                attempt.follow()
            }
        }))
        .build()
        // The default client would follow redirects to plain HTTP.
        .expect("the HTTP client needs a working TLS setup")
}

fn github_releases(client: &Client, repo: &str) -> Result<Vec<GithubRelease>> {
    let url = format!("https://api.github.com/repos/{repo}/releases?per_page=100");
    let mut request = client
        .get(&url)
        .header("Accept", "application/vnd.github+json")
        .header("X-GitHub-Api-Version", "2022-11-28");
    // Anonymous requests are limited to 60 per hour.
    if let Some(token) = std::env::var("GITHUB_TOKEN").ok().filter(|t| !t.is_empty()) {
        request = request.bearer_auth(token);
    }
    let response = request.send()?;
    match response.status().as_u16() {
        200 => Ok(response.json()?),
        404 => Err(Error::msg(format!("No public repository found at {repo}"))),
        403 | 429 => Err(Error::msg(
            "GitHub's hourly request limit is reached. Try again later.",
        )),
        status => Err(Error::msg(format!("GitHub returned an error ({status})"))),
    }
}

fn resolve_github(
    client: &Client,
    repo: &str,
    prerelease: bool,
    hint: Option<&str>,
) -> Result<ResolvedRelease> {
    let releases = github_releases(client, repo)?;
    let mut eligible: Vec<GithubRelease> = releases
        .into_iter()
        .filter(|release| !release.draft && !release.tag_name.trim().is_empty())
        .filter(|release| prerelease || !release.prerelease)
        .collect();
    if eligible.is_empty() {
        return Err(Error::msg(if prerelease {
            format!("No published releases found for {repo}")
        } else {
            format!("No published releases found for {repo} (prereleases are ignored)")
        }));
    }
    eligible
        .sort_by(|a, b| compare_versions(&clean_version(&b.tag_name), &clean_version(&a.tag_name)));
    let release = eligible.remove(0);
    let latest_version = clean_version(&release.tag_name);
    let asset = select_asset(
        &release.assets,
        &latest_version,
        hint,
        std::env::consts::OS,
        std::env::consts::ARCH,
    )
    .map(|selected| ReleaseAsset {
        name: selected.name.clone(),
        url: selected.browser_download_url.clone(),
        size: Some(selected.size).filter(|size| *size > 0),
        sha256: selected
            .digest
            .as_deref()
            .and_then(|digest| digest.strip_prefix("sha256:"))
            .map(str::to_lowercase),
        checksum_url: checksum_asset(&release.assets, &selected.name)
            .map(|asset| asset.browser_download_url.clone()),
    });
    let choices = release
        .assets
        .iter()
        .filter(|asset| installable(&asset.name))
        .map(|asset| AssetChoice {
            name: asset.name.clone(),
            size: Some(asset.size).filter(|size| *size > 0),
            filter: unique_filter(&asset.name, &latest_version, &release.assets),
        })
        .collect();

    Ok(ResolvedRelease {
        latest_version,
        prerelease: release.prerelease,
        published_at: release.published_at,
        notes: release.body.as_deref().and_then(release_notes),
        release_url: release.html_url,
        asset,
        choices,
    })
}

fn is_sha256(hash: &str) -> bool {
    hash.len() == 64 && hash.chars().all(|c| c.is_ascii_hexdigit())
}

fn resolve_manifest(client: &Client, url: &str) -> Result<ResolvedRelease> {
    let response = client.get(url).send()?;
    if !response.status().is_success() {
        return Err(Error::msg(format!(
            "Manifest request returned {}",
            response.status()
        )));
    }
    let manifest: ManifestRelease = response.json()?;
    let version = clean_version(&manifest.version);
    if version.trim().is_empty() {
        return Err(Error::msg("Manifest is missing a version"));
    }
    require_secure(&manifest.url)?;
    let asset_name = manifest
        .asset_name
        .filter(|name| !name.trim().is_empty())
        .unwrap_or_else(|| {
            manifest
                .url
                .split(['?', '#'])
                .next()
                .unwrap_or(&manifest.url)
                .rsplit('/')
                .next()
                .unwrap_or("download.bin")
                .to_string()
        });
    let sha256 = manifest.sha256.map(|raw| raw.trim().to_lowercase());
    if sha256.as_ref().is_some_and(|hash| !is_sha256(hash)) {
        return Err(Error::msg("Manifest sha256 is not a valid SHA-256 hash"));
    }
    Ok(ResolvedRelease {
        latest_version: version,
        prerelease: false,
        published_at: manifest.published_at,
        notes: manifest.notes.as_deref().and_then(release_notes),
        release_url: manifest.release_url,
        choices: vec![AssetChoice {
            name: asset_name.clone(),
            size: None,
            filter: String::new(),
        }],
        asset: Some(ReleaseAsset {
            name: asset_name,
            url: manifest.url,
            size: None,
            sha256,
            checksum_url: None,
        }),
    })
}

fn resolve_latest(client: &Client, source: &UpdateSource) -> Result<ResolvedRelease> {
    match &normalize_update_source(source.clone())? {
        UpdateSource::Github {
            repo,
            asset,
            prerelease,
        } => resolve_github(client, repo, *prerelease, asset.as_deref()),
        UpdateSource::Manifest { url } => resolve_manifest(client, url),
    }
}

fn check_from_release(
    app_id: &str,
    current_version: &str,
    release: &ResolvedRelease,
    now: &str,
) -> UpdateCheck {
    let asset = release.asset.as_ref();
    UpdateCheck {
        app_id: app_id.to_string(),
        current_version: current_version.to_string(),
        latest_version: Some(release.latest_version.clone()),
        available: is_newer(&release.latest_version, current_version),
        prerelease: release.prerelease,
        published_at: release.published_at.clone(),
        notes: release.notes.clone(),
        asset_name: asset.map(|a| a.name.clone()),
        asset_url: asset.map(|a| a.url.clone()),
        asset_size: asset.and_then(|a| a.size),
        sha256: asset.and_then(|a| a.sha256.clone()),
        release_url: release.release_url.clone(),
        checked_at: now.to_string(),
        error: asset.is_none().then(|| NO_ASSET.to_string()),
    }
}

fn check_app(
    client: &Client,
    manifest: &AppManifest,
    source: &UpdateSource,
    now: &str,
) -> UpdateCheck {
    match resolve_latest(client, source) {
        Ok(release) => check_from_release(&manifest.id, &manifest.version, &release, now),
        Err(err) => UpdateCheck {
            app_id: manifest.id.clone(),
            current_version: manifest.version.clone(),
            latest_version: None,
            available: false,
            prerelease: false,
            published_at: None,
            notes: None,
            asset_name: None,
            asset_url: None,
            asset_size: None,
            sha256: None,
            release_url: None,
            checked_at: now.to_string(),
            error: Some(err.to_string()),
        },
    }
}

fn sha256_file(path: &Path) -> Result<String> {
    let mut file = File::open(path)?;
    let mut hasher = Sha256::new();
    let mut buf = [0u8; 64 * 1024];
    loop {
        let read = file.read(&mut buf)?;
        if read == 0 {
            break;
        }
        hasher.update(&buf[..read]);
    }
    Ok(hasher
        .finalize()
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect())
}

fn parse_checksum(text: &str, asset_name: &str) -> Option<String> {
    for line in text.lines() {
        let mut parts = line.split_whitespace();
        let Some(hash) = parts.next() else { continue };
        let hash = hash.trim_start_matches('\\').to_lowercase();
        if !is_sha256(&hash) {
            continue;
        }
        match parts.next() {
            None => return Some(hash),
            Some(file) => {
                let file = file.trim_start_matches('*').trim_start_matches("./");
                if file == asset_name || file.ends_with(&format!("/{asset_name}")) {
                    return Some(hash);
                }
            }
        }
    }
    None
}

fn emit(
    progress: &mut dyn FnMut(UpdateProgress),
    app_id: &str,
    stage: UpdateStage,
    downloaded: Option<u64>,
    total: Option<u64>,
    message: impl Into<String>,
) {
    progress(UpdateProgress {
        app_id: app_id.to_string(),
        stage,
        downloaded,
        total,
        message: message.into(),
    });
}

fn extract_archive(archive: &Path, asset_name: &str, extract_dir: &Path) -> Result<()> {
    fs::create_dir_all(extract_dir)?;
    let file = File::open(archive)?;
    match asset_kind(asset_name) {
        AssetKind::Zip => zip::ZipArchive::new(file)?.extract(extract_dir)?,
        AssetKind::TarGz => tar::Archive::new(MultiGzDecoder::new(file)).unpack(extract_dir)?,
        AssetKind::TarXz => {
            tar::Archive::new(liblzma::read::XzDecoder::new_multi_decoder(file)).unpack(extract_dir)?
        }
        AssetKind::Tar => tar::Archive::new(file).unpack(extract_dir)?,
        AssetKind::RawAppImage | AssetKind::RawExe => {
            let target = extract_dir.join(asset_name);
            fs::rename(archive, &target)?;
            make_executable(&target)?;
        }
        AssetKind::Other => {
            return Err(Error::msg(format!(
                "Unsupported release file '{asset_name}'. Use .zip, .tar.gz, .tar.xz, .tar, .AppImage or .exe."
            )))
        }
    }
    Ok(())
}

/// Archives usually wrap everything in one versioned folder. A link does not count as one,
/// because it could lead to an installed app.
fn release_root(extracted: &Path) -> Result<PathBuf> {
    let children: Vec<PathBuf> = fs::read_dir(extracted)?
        .filter_map(|entry| entry.ok().map(|e| e.path()))
        .collect();
    match children.as_slice() {
        [only] if fs::symlink_metadata(only)?.is_dir() => Ok(only.clone()),
        _ => Ok(extracted.to_path_buf()),
    }
}

/// A verified, extracted release waiting to be moved into the library.
#[derive(Debug)]
pub struct Staged {
    dir: PathBuf,
    pub(crate) content: PathBuf,
    pub(crate) release: ResolvedRelease,
}

#[cfg(test)]
impl Staged {
    pub(crate) fn for_test(dir: PathBuf, version: &str) -> Self {
        Self {
            content: dir.join("content"),
            dir,
            release: ResolvedRelease {
                latest_version: version.into(),
                prerelease: false,
                published_at: None,
                notes: None,
                release_url: None,
                asset: None,
                choices: Vec::new(),
            },
        }
    }
}

impl Drop for Staged {
    fn drop(&mut self) {
        let _ = remove_path(&self.dir);
    }
}

/// The network half of the engine. Works without the library lock, so launching
/// other apps stays possible during a long download.
#[derive(Clone)]
pub struct Fetcher {
    pub(crate) client: Client,
    pub(crate) library: PathBuf,
}

impl Fetcher {
    pub fn preview(&self, source: UpdateSource) -> Result<ReleasePreview> {
        let source = normalize_update_source(source)?;
        let release = resolve_latest(&self.client, &source)?;
        let name = match &source {
            UpdateSource::Github { repo, .. } => {
                repo.split('/').next_back().unwrap_or(repo).to_string()
            }
            UpdateSource::Manifest { .. } => release
                .asset
                .as_ref()
                .map(|asset| {
                    let stem = Path::new(&asset.name).file_stem().unwrap_or_default();
                    friendly_name(&stem.to_string_lossy())
                })
                .unwrap_or_default(),
        };
        Ok(ReleasePreview {
            name,
            version: release.latest_version,
            prerelease: release.prerelease,
            published_at: release.published_at,
            notes: release.notes,
            release_url: release.release_url,
            selected: release.asset.map(|asset| asset.name),
            assets: release.choices,
        })
    }

    pub fn check(&self, apps: &[AppManifest]) -> Vec<UpdateCheck> {
        let now = now_rfc3339();
        let mut checks = Vec::new();
        for batch in apps.chunks(8) {
            std::thread::scope(|scope| {
                let jobs: Vec<_> = batch
                    .iter()
                    .filter_map(|app| Some((app, app.update_source.as_ref()?)))
                    .map(|(app, source)| scope.spawn(|| check_app(&self.client, app, source, &now)))
                    .collect();
                checks.extend(jobs.into_iter().filter_map(|job| job.join().ok()));
            });
        }
        checks
    }

    /// Looks for a newer Contained. Prerelease builds also hear about prereleases.
    pub fn check_self(&self, current: &str) -> Result<UpdateCheck> {
        let release = resolve_github(&self.client, APP_REPO, current.contains('-'), None)?;
        let mut check = check_from_release("contained", current, &release, &now_rfc3339());
        check.error = None;
        Ok(check)
    }

    /// Contained's own releases, newest first.
    pub fn changelog(&self) -> Result<Vec<ReleaseNotes>> {
        Ok(github_releases(&self.client, APP_REPO)?
            .into_iter()
            .filter(|release| !release.draft)
            .map(|release| ReleaseNotes {
                version: clean_version(&release.tag_name),
                published_at: release.published_at,
                notes: release.body.as_deref().and_then(release_notes),
                url: release.html_url,
            })
            .collect())
    }

    /// Downloads, verifies and extracts the latest release. `key` labels progress events.
    /// With `newer_than`, stops before downloading unless the release is an upgrade.
    pub fn fetch(
        &self,
        key: &str,
        newer_than: Option<&str>,
        source: &UpdateSource,
        progress: &mut dyn FnMut(UpdateProgress),
    ) -> Result<Staged> {
        emit(
            progress,
            key,
            UpdateStage::Checking,
            None,
            None,
            "Checking release source",
        );
        let release = resolve_latest(&self.client, source)?;
        if let Some(current) = newer_than.filter(|v| !is_newer(&release.latest_version, v)) {
            return Err(Error::msg(format!(
                "Already on the latest version (v{current})"
            )));
        }
        let asset = release.asset.clone().ok_or_else(|| Error::msg(NO_ASSET))?;
        let name = sanitize_file_name(&asset.name);
        let dir = self.library.join(STAGING).join(short_id());
        fs::create_dir_all(&dir)?;
        let mut staged = Staged {
            content: dir.join("extract"),
            dir,
            release,
        };

        let archive = staged.dir.join(&name);
        let size = self.download(key, &asset, &archive, progress)?;
        emit(
            progress,
            key,
            UpdateStage::Verifying,
            Some(size),
            Some(size),
            "Verifying checksum",
        );
        if let Some(expected) = self.expected_checksum(&asset)? {
            let actual = sha256_file(&archive)?;
            if actual != expected {
                return Err(Error::msg(format!(
                    "Checksum mismatch for {name}: expected {expected}, got {actual}"
                )));
            }
        }

        emit(
            progress,
            key,
            UpdateStage::Extracting,
            Some(size),
            Some(size),
            "Extracting release",
        );
        extract_archive(&archive, &name, &staged.content)?;
        staged.content = release_root(&staged.content)?;
        emit(
            progress,
            key,
            UpdateStage::Installing,
            Some(size),
            Some(size),
            "Installing",
        );
        Ok(staged)
    }

    fn download(
        &self,
        key: &str,
        asset: &ReleaseAsset,
        target: &Path,
        progress: &mut dyn FnMut(UpdateProgress),
    ) -> Result<u64> {
        let mut response = self.client.get(&asset.url).send()?.error_for_status()?;
        let total = response.content_length().or(asset.size);
        let message = format!("Downloading {}", asset.name);
        let mut file = File::create(target)?;
        let mut downloaded = 0u64;
        let mut last_reported = 0u64;
        let mut buf = [0u8; 64 * 1024];
        emit(
            progress,
            key,
            UpdateStage::Downloading,
            Some(0),
            total,
            message.as_str(),
        );
        loop {
            let read = response.read(&mut buf)?;
            if read == 0 {
                break;
            }
            file.write_all(&buf[..read])?;
            downloaded += read as u64;
            if downloaded - last_reported >= 256 * 1024 {
                emit(
                    progress,
                    key,
                    UpdateStage::Downloading,
                    Some(downloaded),
                    total,
                    message.as_str(),
                );
                last_reported = downloaded;
            }
        }
        file.flush()?;
        Ok(downloaded)
    }

    /// `None` means the publisher offers no checksum. A checksum that cannot be read is an error.
    fn expected_checksum(&self, asset: &ReleaseAsset) -> Result<Option<String>> {
        if asset.sha256.is_some() {
            return Ok(asset.sha256.clone());
        }
        let Some(url) = &asset.checksum_url else {
            return Ok(None);
        };
        let text = self.client.get(url).send()?.error_for_status()?.text()?;
        parse_checksum(&text, &asset.name).map(Some).ok_or_else(|| {
            Error::msg(format!(
                "Checksum file did not contain an entry for {}",
                asset.name
            ))
        })
    }
}

/// A link may point anywhere, and the chosen executable gets its permissions changed.
pub(crate) fn is_own_file(content: &Path, rel: &str) -> bool {
    content.join(rel).is_file() && stays_inside(content, &content.join(rel))
}

/// Picks the launchable file in new content, preferring the one used before.
pub(crate) fn pick_executable(
    content: &Path,
    app_name: &str,
    previous: Option<&str>,
) -> Result<String> {
    if let Some(previous) = previous.filter(|rel| is_own_file(content, rel)) {
        return Ok(previous.to_string());
    }
    let mut found = list_executables(content, app_name);
    found.retain(|exe| is_own_file(content, &exe.path));
    let old_name = previous.and_then(|rel| rel.rsplit('/').next());
    found
        .iter()
        .find(|exe| Some(exe.name.as_str()) == old_name)
        .or(found.first())
        .map(|exe| exe.path.clone())
        .ok_or_else(|| Error::msg("The release does not contain an executable. Pick another file."))
}

/// Remembers which files a release shipped, so the next update can tell them from user files.
pub(crate) fn record_shipped(content: &Path) -> Result<()> {
    // Releases have no say in this folder. It could even be a link to another app's.
    remove_path(&content.join(".contained"))?;
    write_json(&content.join(SHIPPED), &list_files(content)?)
}

/// Brings user files from the installed folder into the new release: every data path,
/// plus any file the old release did not ship. The user's copy wins over a new release file,
/// and leaves the list of shipped files so that later updates keep it too.
pub(crate) fn carry_over(manifest: &AppManifest, old: &Path, new: &Path) -> Result<()> {
    let mut release_files: HashSet<String> = read_json(&new.join(SHIPPED))?.unwrap_or_default();
    let mut bring = |rel: &str| {
        let target = new.join(rel);
        if !target
            .parent()
            .is_some_and(|parent| stays_inside(new, parent))
        {
            return Err(Error::msg(format!(
                "The release links '{rel}' to a place outside its own folder"
            )));
        }
        remove_path(&target)?;
        release_files.retain(|file| !Path::new(file).starts_with(rel));
        copy_path(&old.join(rel), &target)
    };
    for rel in &manifest.data_paths {
        let rel = normalize_rel_path(rel).map_err(Error::msg)?;
        if fs::symlink_metadata(old.join(&rel)).is_ok() {
            bring(&rel)?;
        }
    }
    let shipped: Option<HashSet<String>> = read_json(&old.join(SHIPPED))?;
    for rel in list_files(old)? {
        let release = fs::symlink_metadata(new.join(&rel));
        let keep = match &shipped {
            Some(shipped) if shipped.contains(&rel) => false,
            Some(_) if release.as_ref().is_ok_and(|meta| meta.is_dir()) => {
                return Err(Error::msg(format!(
                    "The release has a folder where you have the file '{rel}'. Move the file first."
                )))
            }
            Some(_) => true,
            // Apps added from a folder have no list yet, so program files look like user files.
            // Files with the same name come from the release, and the old executable goes.
            None => release.is_err() && rel != manifest.executable,
        };
        if keep {
            bring(&rel)?;
        }
    }
    write_json(&new.join(SHIPPED), &release_files)
}

/// Cleans up after a crash: drops partial downloads and restores an app caught mid-swap.
/// What cannot be removed, such as a file in use, waits for the next start.
pub(crate) fn recover(library: &Path) -> Result<()> {
    let _ = remove_path(&library.join(STAGING));
    for entry in fs::read_dir(library)?.filter_map(|e| e.ok()) {
        let name = entry.file_name().to_string_lossy().to_string();
        let Some((_, id)) = name
            .strip_prefix(BACKUP)
            .and_then(|rest| rest.split_once('-'))
        else {
            continue;
        };
        if library.join(id).exists() {
            let _ = remove_path(&entry.path());
        } else {
            fs::rename(entry.path(), library.join(id))?;
        }
    }
    Ok(())
}

/// Swaps the new folder in and puts the old one back if that fails.
pub(crate) fn swap_folders(folder: &Path, new: &Path, library: &Path) -> Result<()> {
    let id = folder.file_name().unwrap_or_default().to_string_lossy();
    let backup = library.join(format!("{BACKUP}{}-{id}", short_id()));
    fs::rename(folder, &backup)?;
    if let Err(err) = fs::rename(new, folder) {
        fs::rename(&backup, folder)?;
        return Err(Error::msg(format!(
            "Could not replace the app folder: {err}"
        )));
    }
    let _ = remove_path(&backup);
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn prefers_the_checksum_made_for_the_asset() {
        let asset = |name: &str| GithubAsset {
            name: name.into(),
            browser_download_url: String::new(),
            size: 0,
            digest: None,
        };
        let mut assets = vec![asset("T-linux.zip"), asset("T-win.zip.sha256")];
        assert!(checksum_asset(&assets, "T-linux.zip").is_none());
        assets.push(asset("SHA256SUMS"));
        assets.push(asset("T-linux.zip.sha256"));
        let found = |name| checksum_asset(&assets, name).unwrap().name.as_str();
        assert_eq!(found("T-linux.zip"), "T-linux.zip.sha256");
        assert_eq!(found("T-mac.zip"), "SHA256SUMS");
    }

    #[test]
    fn a_chosen_file_stays_chosen() {
        let release = |names: &[&str], version: &str| -> Vec<GithubAsset> {
            let asset = |name: &&str| GithubAsset {
                name: name.replace('@', version),
                browser_download_url: String::new(),
                size: 0,
                digest: None,
            };
            names.iter().map(asset).collect()
        };
        let names = [
            "Tool-@.zip",
            "Tool-@-portable.zip",
            "Lib-@-glibc2.17.zip",
            "Lib-@-glibc2.28.zip",
            "App-v@-win32.zip",
            "App-v@-win64.zip",
            "Kit@.zip",
            "Kit@-win32.zip",
            "Kit@-win64.zip",
        ];
        // Tag and version in the file name, now and in the next release.
        for (tag, file, next_tag, next_file) in [
            ("1.0", "1.0", "1.1", "1.1"),
            ("1.0.0", "1.0", "1.1.0", "1.1"),
            ("1.0", "1.0.3", "1.1", "1.1.4"),
            ("24", "24", "25", "25"),
            ("32", "32", "33", "33"),
            ("1.0-beta", "1.0-beta", "1.0-rc", "1.0-rc"),
        ] {
            let (now, next) = (release(&names, file), release(&names, next_file));
            for (index, asset) in now.iter().enumerate() {
                let filter = unique_filter(&asset.name, tag, &now);
                for (assets, tag) in [(&now, tag), (&next, next_tag)] {
                    let chosen =
                        select_asset(assets, tag, Some(&filter), "linux", "x86_64").unwrap();
                    assert_eq!(chosen.name, assets[index].name, "{filter}");
                }
            }
        }
    }

    #[cfg(unix)]
    #[test]
    fn a_link_is_not_the_release_folder() {
        let tmp = tempfile::TempDir::new().unwrap();
        let (installed, extracted) = (tmp.path().join("tool"), tmp.path().join("extract"));
        fs::create_dir_all(&installed).unwrap();
        fs::create_dir_all(&extracted).unwrap();
        std::os::unix::fs::symlink(&installed, extracted.join("bundle")).unwrap();
        assert_eq!(release_root(&extracted).unwrap(), extracted);
        remove_path(&extracted.join("bundle")).unwrap();
        fs::create_dir(extracted.join("bundle")).unwrap();
        assert_eq!(release_root(&extracted).unwrap(), extracted.join("bundle"));
    }

    #[test]
    fn plain_http_is_only_allowed_on_this_computer() {
        assert!(require_secure("https://example.test/a").is_ok());
        assert!(require_secure("http://127.0.0.1:80/a").is_ok());
        assert!(require_secure("http://example.test/a").is_err());
        assert!(require_secure("http://localhost:80@example.test/a").is_err());
        assert!(require_secure("http://127.0.0.1.example.test/a").is_err());

        let server = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let url = format!("http://{}/", server.local_addr().unwrap());
        let answer = std::thread::spawn(move || {
            let (mut stream, _) = server.accept().unwrap();
            let _ = stream.read(&mut [0u8; 1024]);
            stream
                .write_all(b"HTTP/1.1 302 Found\r\nLocation: http://example.test/\r\nContent-Length: 0\r\n\r\n")
                .unwrap();
        });
        assert!(update_client().get(url).send().unwrap_err().is_redirect());
        answer.join().unwrap();
    }

    #[test]
    fn compares_numeric_and_prerelease_versions() {
        assert!(is_newer("1.2.0", "1.1.9"));
        assert!(is_newer("v2.0", "1.9.9"));
        assert!(!is_newer("1.2.0", "1.2"));
        assert!(!is_newer("1.2.0", "1.2.0"));
        assert!(is_newer("1.2.1", "1.2.0-beta.1"));
        assert!(is_newer("1.2.0", "1.2.0-rc.1"));
        assert!(is_newer("1.2.0-rc.2", "1.2.0-rc.1"));
        assert!(!is_newer("1.2.0-beta", "1.2.0"));
        assert!(is_newer("0.0.2-nightly.10", "0.0.2-nightly.9"));
        assert!(is_newer("release-1.3.0", "1.2.9"));
        assert_eq!(clean_version("v1.8.2"), "1.8.2");
        assert_eq!(clean_version("nightly-2026"), "nightly-2026");
    }

    #[test]
    fn parses_github_repo_formats() {
        assert_eq!(
            parse_github_repo("owner/repo").as_deref(),
            Some("owner/repo")
        );
        assert_eq!(
            parse_github_repo("https://github.com/Owner/Repo.git").as_deref(),
            Some("Owner/Repo")
        );
        assert_eq!(
            parse_github_repo("github.com/owner/repo/releases/latest").as_deref(),
            Some("owner/repo")
        );
        assert!(parse_github_repo("not a repo").is_none());
        assert!(parse_github_repo("owner/").is_none());
    }

    #[test]
    fn selects_platform_portable_asset() {
        let assets = vec![
            GithubAsset {
                name: "App-1.0.0-windows-x64.zip".into(),
                browser_download_url: "https://example.test/win.zip".into(),
                size: 10,
                digest: None,
            },
            GithubAsset {
                name: "App-1.0.0-linux-x86_64.AppImage".into(),
                browser_download_url: "https://example.test/linux.AppImage".into(),
                size: 20,
                digest: None,
            },
            GithubAsset {
                name: "App-1.0.0-linux-arm64.tar.gz".into(),
                browser_download_url: "https://example.test/arm.tar.gz".into(),
                size: 30,
                digest: None,
            },
            GithubAsset {
                name: "SHA256SUMS.txt".into(),
                browser_download_url: "https://example.test/sums".into(),
                size: 1,
                digest: None,
            },
        ];
        let chosen = select_asset(&assets, "1.0", None, "linux", "x86_64").unwrap();
        assert_eq!(chosen.name, "App-1.0.0-linux-x86_64.AppImage");
        let hinted = select_asset(&assets, "1.0", Some("windows"), "linux", "x86_64").unwrap();
        assert_eq!(hinted.name, "App-1.0.0-windows-x64.zip");
        assert!(select_asset(&assets, "1.0", Some("macos"), "linux", "x86_64").is_none());
        // Never fall back to a build for another system.
        assert!(select_asset(&assets[..1], "1.0", None, "linux", "x86_64").is_none());
        assert!(select_asset(&assets[2..], "1.0", None, "linux", "x86_64").is_none());
    }

    #[test]
    fn skips_builds_for_other_unixes() {
        assert!(asset_score("tool-freebsd-amd64-v2.2.0.tar.gz", "linux", "x86_64") < 0);
        assert!(asset_score("tool-android-arm64.zip", "linux", "aarch64") < 0);
    }

    #[test]
    fn asset_filter_survives_version_bumps() {
        let filter = filter_for("KeePassXC-2.7.9-x86_64.AppImage");
        assert_eq!(filter, "KeePassXC-*-x86_64.AppImage");
        assert!(matches_filter("KeePassXC-2.8.0-x86_64.AppImage", &filter));
        assert!(!matches_filter("KeePassXC-2.8.0-aarch64.AppImage", &filter));
        assert_eq!(filter_for("rg.7z"), "rg.7z");
    }

    #[test]
    fn parses_checksum_lines() {
        let sums =
            "a".repeat(64) + "  App-1.0-linux.zip\n" + &"b".repeat(64) + " *App-1.0-win.zip\n";
        assert_eq!(
            parse_checksum(&sums, "App-1.0-linux.zip"),
            Some("a".repeat(64))
        );
        assert_eq!(
            parse_checksum(&sums, "App-1.0-win.zip"),
            Some("b".repeat(64))
        );
        assert_eq!(parse_checksum(&sums, "other.zip"), None);
    }

    fn chosen(names: &[&str], os: &str, arch: &str) -> Option<String> {
        let asset = |name: &&str| GithubAsset {
            name: name.to_string(),
            browser_download_url: String::new(),
            size: 0,
            digest: None,
        };
        let assets: Vec<GithubAsset> = names.iter().map(asset).collect();
        select_asset(&assets, "1.0", None, os, arch).map(|asset| asset.name.clone())
    }

    #[test]
    fn never_picks_another_processor_or_system() {
        for (expected, os, names) in [
            (
                "t-linux64.tar.gz",
                "linux",
                ["t-linux-riscv64.tar.gz", "t-linux64.tar.gz"],
            ),
            (
                "t-linux.tar.gz",
                "linux",
                ["t-linux-arm.tar.gz", "t-linux.tar.gz"],
            ),
            ("t_linux.zip", "linux", ["t_linux_armv6.zip", "t_linux.zip"]),
            ("t-win64.zip", "windows", ["t-win32.zip", "t-win64.zip"]),
            (
                "t-win-x64.zip",
                "windows",
                ["t-win-ia32.zip", "t-win-x64.zip"],
            ),
            (
                "t-win32-x64.zip",
                "windows",
                ["t-win32-arm64.zip", "t-win32-x64.zip"],
            ),
            // The app's own name is not a processor.
            (
                "charm-1.0-linux.zip",
                "linux",
                ["charm-1.0-linux.zip", "charm-1.0-win.zip"],
            ),
        ] {
            assert_eq!(chosen(&names, os, "x86_64").as_deref(), Some(expected));
        }
        assert_eq!(chosen(&["App-1.0-mac.zip"], "linux", "x86_64"), None);
        assert_eq!(chosen(&["App-1.0-mac.zip"], "windows", "x86_64"), None);
        assert_eq!(chosen(&["t-linux-mipsle.zip"], "linux", "x86_64"), None);
        let arm = chosen(
            &["t-linux-armv7.zip", "t-linux-arm64.zip"],
            "linux",
            "aarch64",
        );
        assert_eq!(arm.as_deref(), Some("t-linux-arm64.zip"));
    }

    #[test]
    fn prerelease_numbers_count_as_numbers() {
        assert!(is_newer("1.2.0-rc10", "1.2.0-rc9"));
        assert!(is_newer("1.2.0-beta2", "1.2.0-beta"));
        assert!(is_newer("1.2.0-rc1", "1.2.0-beta10"));
        assert!(is_newer("1.2.0-beta-10", "1.2.0-beta-9"));
        assert!(!is_newer("1.2.0-rc.1", "1.2.0-rc.1"));
    }

    #[test]
    fn reads_every_part_of_a_gzip_file() {
        let tmp = tempfile::TempDir::new().unwrap();
        let mut tar = tar::Builder::new(Vec::new());
        let mut ends = Vec::new();
        for name in ["one", "two"] {
            let mut header = tar::Header::new_gnu();
            header.set_size(1);
            header.set_mode(0o644);
            tar.append_data(&mut header, name, &b"x"[..]).unwrap();
            ends.push(tar.get_ref().len());
        }
        let bytes = tar.into_inner().unwrap();
        let archive = tmp.path().join("a.tar.gz");
        let mut file = File::create(&archive).unwrap();
        for part in [&bytes[..ends[0]], &bytes[ends[0]..]] {
            let mut gz = flate2::write::GzEncoder::new(&mut file, flate2::Compression::fast());
            gz.write_all(part).unwrap();
            gz.finish().unwrap();
        }
        let out = tmp.path().join("out");
        extract_archive(&archive, "a.tar.gz", &out).unwrap();
        assert!(out.join("one").is_file() && out.join("two").is_file());
    }

    /// The zip library used to create such links, change permissions through them, and trust the
    /// size a file claims to have.
    #[cfg(unix)]
    #[test]
    fn a_zip_cannot_reach_outside_through_links() {
        use std::os::unix::fs::PermissionsExt;
        let tmp = tempfile::TempDir::new().unwrap();
        let options = zip::write::SimpleFileOptions::default();
        let extract = |name: &str, links: &[(&str, &str)]| {
            let archive = tmp.path().join(name);
            let mut zip = zip::ZipWriter::new(File::create(&archive).unwrap());
            zip.start_file("lib/real.so", options).unwrap();
            zip.write_all(b"x").unwrap();
            for (link, target) in links {
                zip.add_symlink(*link, *target, options).unwrap();
            }
            zip.finish().unwrap();
            let out = tmp.path().join(format!("{name}-out"));
            (extract_archive(&archive, name, &out), out)
        };
        let (result, out) = extract("good.zip", &[("lib/link.so", "real.so")]);
        result.unwrap();
        assert_eq!(fs::read(out.join("lib/link.so")).unwrap(), b"x");

        let secret = tmp.path().join("secret");
        fs::write(&secret, "private").unwrap();
        fs::set_permissions(&secret, fs::Permissions::from_mode(0o600)).unwrap();
        let (result, out) = extract("bad.zip", &[("lib/link.so", "../../secret")]);
        assert!(result.is_err());
        assert!(fs::read(out.join("lib/link.so")).is_err());
        let mode = fs::metadata(&secret).unwrap().permissions().mode();
        assert_eq!(mode & 0o777, 0o600);
    }
}
