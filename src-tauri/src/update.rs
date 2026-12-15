//! A newer release, shown in Settings. The app reads the public GitHub list
//! and can open that release's page. It does not download or run an installer.

use serde::Deserialize;
use serde::Serialize;

const FEED: &str = "https://api.github.com/repos/thecodaksh/nanomind/releases?per_page=8";
const RELEASE_PREFIX: &str = "https://github.com/thecodaksh/nanomind/releases/";

#[derive(Serialize, Clone, Debug, PartialEq)]
pub struct Notice {
    /// Release tag, such as `v0.1.1`.
    pub version: String,
    /// The release page. `open_release` refuses anything else.
    pub url: String,
    /// First line of the release notes, shortened. Empty when the release has none.
    pub notes: String,
}

#[derive(Deserialize)]
struct Release {
    tag_name: String,
    html_url: String,
    draft: bool,
    #[serde(default)]
    body: String,
}

/// `Some` when a published release is a higher `major.minor.patch` than `current`.
/// A prerelease suffix does not count, so `v0.1.0-beta` is not newer than `0.1.0`.
fn notice_for(releases: &[Release], current: &str) -> Option<Notice> {
    let current = numeric(current)?;
    for release in releases {
        if release.draft {
            continue;
        }
        let Some(version) = numeric(&release.tag_name) else {
            continue;
        };
        if version > current && release_url_ok(&release.html_url) {
            return Some(Notice {
                version: release.tag_name.clone(),
                url: release.html_url.clone(),
                notes: first_line(&release.body),
            });
        }
    }
    None
}

pub fn release_url_ok(url: &str) -> bool {
    let Some(rest) = url.strip_prefix(RELEASE_PREFIX) else {
        return false;
    };
    !rest.is_empty()
        && rest
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '_' | '-' | '/'))
}

fn numeric(tag: &str) -> Option<(u32, u32, u32)> {
    let core = tag
        .trim()
        .trim_start_matches('v')
        .split(['-', '+'])
        .next()?;
    let mut parts = core.split('.');
    let major = parts.next()?.parse().ok()?;
    let minor = parts.next()?.parse().ok()?;
    let patch = parts.next()?.parse().ok()?;
    if parts.next().is_some() {
        return None;
    }
    Some((major, minor, patch))
}

fn first_line(body: &str) -> String {
    let line = body
        .lines()
        .find(|line| !line.trim().is_empty())
        .unwrap_or("");
    let line = line.trim();
    if line.chars().count() <= 160 {
        line.to_string()
    } else {
        let end = line
            .char_indices()
            .nth(157)
            .map(|(i, _)| i)
            .unwrap_or(line.len());
        format!("{}…", &line[..end])
    }
}

/// One read of the public release list. A network failure is "no notice",
/// not an error the user has to dismiss. Nothing about the machine is sent.
pub async fn available() -> Option<Notice> {
    let client = reqwest::Client::builder()
        .user_agent(concat!("NanoMind/", env!("CARGO_PKG_VERSION")))
        .connect_timeout(std::time::Duration::from_secs(5))
        .timeout(std::time::Duration::from_secs(8))
        .build()
        .ok()?;
    let releases = client
        .get(FEED)
        .header("accept", "application/vnd.github+json")
        .send()
        .await
        .ok()?
        .error_for_status()
        .ok()?
        .json::<Vec<Release>>()
        .await
        .ok()?;
    notice_for(&releases, env!("CARGO_PKG_VERSION"))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn release(tag: &str, draft: bool) -> Release {
        Release {
            tag_name: tag.to_string(),
            html_url: format!("https://github.com/thecodaksh/nanomind/releases/tag/{tag}"),
            draft,
            body: "Fixes the heat notice.\n\nMore detail.".to_string(),
        }
    }

    #[test]
    fn a_higher_patch_is_an_update() {
        let found = notice_for(&[release("v0.1.1", false)], "0.1.0").unwrap();
        assert_eq!(found.version, "v0.1.1");
        assert_eq!(found.notes, "Fixes the heat notice.");
    }

    #[test]
    fn the_same_number_and_a_beta_suffix_are_not_updates() {
        assert!(notice_for(&[release("v0.1.0", false)], "0.1.0").is_none());
        assert!(notice_for(&[release("v0.1.0-beta", false)], "0.1.0").is_none());
    }

    #[test]
    fn drafts_are_skipped() {
        let found = notice_for(
            &[release("v0.2.0", true), release("v0.1.2", false)],
            "0.1.0",
        )
        .unwrap();
        assert_eq!(found.version, "v0.1.2");
    }

    #[test]
    fn only_a_nanomind_release_page_can_be_opened() {
        assert!(release_url_ok(
            "https://github.com/thecodaksh/nanomind/releases/tag/v0.1.1"
        ));
        assert!(!release_url_ok(
            "https://github.com/thecodaksh/nanomind/releases/"
        ));
        assert!(!release_url_ok("https://example.com/nanomind"));
        assert!(!release_url_ok(
            "https://github.com/thecodaksh/nanomind/releases/tag/v0.1.1&calc"
        ));
    }
}
