//! Releases on GitHub, as extensions ask for them.

use ide_extension_wire::{Release, ReleaseAsset};
use serde_json::Value;

use crate::error::Reason;
use crate::fetch::Fetch;

/// The newest release of `repository`, `owner/name`, among the last ones.
pub(crate) fn latest(
    fetch: &Fetch,
    repository: &str,
    require_assets: bool,
    pre_release: bool,
) -> Result<Release, Reason> {
    let url = format!(
        "https://api.github.com/repos/{}/releases?per_page=30",
        checked(repository)?
    );
    let releases = fetch.json(&url)?;
    newest(&releases, require_assets, pre_release)
        .ok_or_else(|| Reason(format!("{repository} has no release that fits")))
}

pub(crate) fn by_tag(fetch: &Fetch, repository: &str, tag: &str) -> Result<Release, Reason> {
    if tag.is_empty() || !tag.chars().all(|c| c.is_ascii_alphanumeric() || "-._+@".contains(c)) {
        return Err(Reason(format!("{tag:?} is no tag of a release")));
    }
    let tag = tag.replace('+', "%2B");
    let url = format!(
        "https://api.github.com/repos/{}/releases/tags/{tag}",
        checked(repository)?
    );
    release(&fetch.json(&url)?).ok_or_else(|| Reason(format!("{repository} has no release {tag}")))
}

fn newest(releases: &Value, require_assets: bool, pre_release: bool) -> Option<Release> {
    let is = |value: &Value, key: &str| value.get(key).and_then(Value::as_bool).unwrap_or(false);
    releases
        .as_array()?
        .iter()
        .filter(|value| !is(value, "draft") && (pre_release || !is(value, "prerelease")))
        .filter_map(release)
        .find(|release| !require_assets || !release.assets.is_empty())
}

fn release(value: &Value) -> Option<Release> {
    let word = |value: &Value, key: &str| value.get(key).and_then(Value::as_str).map(str::to_string);
    let asset = |value: &Value| {
        Some(ReleaseAsset {
            name: word(value, "name")?,
            url: word(value, "browser_download_url")?,
        })
    };
    Some(Release {
        version: word(value, "tag_name")?,
        assets: value.get("assets")?.as_array()?.iter().filter_map(asset).collect(),
    })
}

/// `repository` if it is an owner and a name, and no other part of an address.
fn checked(repository: &str) -> Result<&str, Reason> {
    let fits = |part: &str| {
        !part.is_empty()
            && !part.starts_with('.')
            && part.chars().all(|c| c.is_ascii_alphanumeric() || "-._".contains(c))
    };
    let mut parts = repository.split('/');
    match (parts.next(), parts.next(), parts.next()) {
        (Some(owner), Some(name), None) if fits(owner) && fits(name) => Ok(repository),
        _ => Err(Reason(format!("{repository:?} is no repository on GitHub"))),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn the_newest_release_that_fits_is_found() {
        let asset = json!([{"name": "a.zip", "browser_download_url": "https://github.com/a.zip"}]);
        let releases = json!([
            {"tag_name": "v4", "draft": true, "assets": asset},
            {"tag_name": "v3", "prerelease": true, "assets": asset},
            {"tag_name": "v2", "assets": []},
            {"tag_name": "v1", "assets": asset},
        ]);
        let version = |assets, pre| newest(&releases, assets, pre).map(|release| release.version);
        assert_eq!(version(true, false).as_deref(), Some("v1"));
        assert_eq!(version(false, false).as_deref(), Some("v2"));
        assert_eq!(version(true, true).as_deref(), Some("v3"));
        assert_eq!(newest(&json!({"message": "rate limit"}), false, false), None);
    }

    #[test]
    fn a_repository_is_an_owner_and_a_name() {
        assert!(checked("fwcd/kotlin-language-server").is_ok());
        for bad in ["a", "a/b/c", "../b", "a/b?x", "a/..", "a b/c", ""] {
            assert!(checked(bad).is_err(), "{bad}");
        }
    }
}
