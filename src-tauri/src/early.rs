//! Early releases: versions like 0.9.3-dev.1 that come out for testing, for
//! those who turned them on in Settings.
//!
//! On GitHub they're pre-releases, which `releases/latest` never leads to, so
//! nobody else gets one. Whatever goes wrong here, like GitHub not answering,
//! only means there's no early one: the way to the normal releases stays the
//! same for everyone.

use semver::Version;

const RELEASES: &str = "https://github.com/Parsa3323/Leonida/releases";

/// The version in a tag or a file, like `0.9.3` or `0.9.3-dev.1`.
pub fn version(text: &str) -> Option<Version> {
    Version::parse(text.trim().trim_start_matches('v')).ok()
}

/// What's running now.
pub fn current() -> Version {
    version(env!("CARGO_PKG_VERSION")).unwrap_or(Version::new(0, 0, 0))
}

/// Where a version's files are.
pub fn files(v: &Version) -> String {
    format!("{RELEASES}/download/v{v}")
}

/// The newest early release, if there's one that's ahead of every normal one
/// and of this Leonida. It reads the page for feed readers, as GitHub's API
/// limits requests per address and so fails for people who share a server.
pub async fn newest(client: reqwest::Client) -> Option<Version> {
    let feed = client
        .get(format!("{RELEASES}.atom"))
        .send()
        .await
        .and_then(reqwest::Response::error_for_status);
    let page = match feed {
        Ok(feed) => feed.text().await,
        Err(e) => Err(e),
    };
    match page {
        Ok(page) => ahead(&page, &current()),
        Err(e) => {
            eprintln!("Early releases: {e}");
            None
        }
    }
}

fn ahead(feed: &str, current: &Version) -> Option<Version> {
    let newest = feed
        .split("/Parsa3323/Leonida/releases/tag/")
        .skip(1)
        .filter_map(|rest| version(rest.split(['"', '<', '&']).next()?))
        .max()?;
    (!newest.pre.is_empty() && newest > *current).then_some(newest)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn feed(tags: &[&str]) -> String {
        let link = |t: &&str| {
            format!(
                r#"<entry><link rel="alternate" type="text/html" href="https://github.com/Parsa3323/Leonida/releases/tag/{t}"/></entry>"#
            )
        };
        tags.iter().map(link).collect()
    }

    fn found(tags: &[&str], current: &str) -> Option<String> {
        ahead(&feed(tags), &version(current).unwrap()).map(|v| v.to_string())
    }

    #[test]
    fn an_early_one_comes_before_its_final_version() {
        let all = ["v0.9.3-dev.10", "v0.9.3-dev.9", "v0.9.2"];
        assert_eq!(found(&all, "0.9.2").as_deref(), Some("0.9.3-dev.10"));
        assert_eq!(found(&all, "0.9.3-dev.9").as_deref(), Some("0.9.3-dev.10"));
        assert_eq!(found(&all, "0.9.3-dev.10"), None);
        // The final one is out: everyone goes there the normal way.
        assert_eq!(found(&["v0.9.3", "v0.9.3-dev.10"], "0.9.3-dev.10"), None);
        assert!(version("0.9.3") > version("0.9.3-dev.10"));
        assert_eq!(found(&["v0.9.2", "something-else"], "0.9.1"), None);
        assert_eq!(found(&[], "0.9.1"), None);
    }
}
