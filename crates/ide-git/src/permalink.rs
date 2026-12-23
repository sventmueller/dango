//! Links to lines of a file or to a commit on the web page of a repository's remote (E364): GitHub and GitLab, also
//! self-hosted under the user's host rules, Bitbucket, Gitea and Forgejo with Codeberg, Azure DevOps and sourcehut.

use crate::forge::{HostRule, Kind, RemoteUrl};

/// The service a repository's pages are on.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Service {
    GitHub,
    GitLab,
    /// bitbucket.org; Bitbucket Server and Data Center lay out their pages otherwise.
    Bitbucket,
    /// Gitea and Forgejo, Codeberg among them.
    Gitea,
    AzureDevOps,
    Sourcehut,
}

/// A repository's web pages.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WebRepo {
    pub service: Service,
    /// The repository's page, such as `https://github.com/acme/widget`.
    pub page: String,
}

impl WebRepo {
    /// The pages of the repository at the remote `url`, with `rules` for hosts whose name does not tell; `None` for a
    /// service this does not know.
    pub fn of(url: &str, rules: &[HostRule]) -> Option<WebRepo> {
        let remote = RemoteUrl::parse(url)?;
        let name = remote.host.split(':').next().unwrap_or(&remote.host).to_string();
        if let Some(azure) = azure(&name, &remote.path) {
            return Some(azure);
        }
        let ruled = rules.iter().find_map(|rule| Some((rule.kind, rule.applied(&remote)?)));
        if let Some((kind, (place, project))) = ruled {
            let service = match kind {
                Kind::GitHub => Service::GitHub,
                Kind::GitLab => Service::GitLab,
                Kind::Forgejo | Kind::Gitea => Service::Gitea,
            };
            let page = format!("{}://{place}/{project}", remote.scheme);
            return Some(WebRepo { service, page });
        }
        Some(WebRepo {
            service: by_name(&name)?,
            page: format!("{}://{}/{}", remote.scheme, remote.host, remote.path),
        })
    }

    /// The link to lines `first` to `last`, counted from 1, of `path`, relative to the repository's root, at
    /// `commit`, a full hash.
    pub fn lines(&self, commit: &str, path: &str, first: usize, last: usize) -> String {
        let file = escape(path);
        let page = &self.page;
        let single = first == last;
        match self.service {
            Service::GitHub if single => format!("{page}/blob/{commit}/{file}#L{first}"),
            Service::GitHub => format!("{page}/blob/{commit}/{file}#L{first}-L{last}"),
            Service::GitLab if single => format!("{page}/-/blob/{commit}/{file}#L{first}"),
            Service::GitLab => format!("{page}/-/blob/{commit}/{file}#L{first}-{last}"),
            Service::Bitbucket if single => format!("{page}/src/{commit}/{file}#lines-{first}"),
            Service::Bitbucket => format!("{page}/src/{commit}/{file}#lines-{first}:{last}"),
            Service::Gitea if single => format!("{page}/src/commit/{commit}/{file}#L{first}"),
            Service::Gitea => format!("{page}/src/commit/{commit}/{file}#L{first}-L{last}"),
            Service::Sourcehut if single => format!("{page}/tree/{commit}/item/{file}#L{first}"),
            Service::Sourcehut => format!("{page}/tree/{commit}/item/{file}#L{first}-{last}"),
            Service::AzureDevOps => format!(
                "{page}?path=/{file}&version=GC{commit}&line={first}&lineEnd={}&lineStartColumn=1&lineEndColumn=1\
                 &lineStyle=plain&_a=contents",
                last + 1
            ),
        }
    }

    /// The link to `commit`, a full hash.
    pub fn commit(&self, commit: &str) -> String {
        let page = &self.page;
        match self.service {
            Service::GitLab => format!("{page}/-/commit/{commit}"),
            Service::Bitbucket => format!("{page}/commits/{commit}"),
            Service::GitHub | Service::Gitea | Service::AzureDevOps | Service::Sourcehut => {
                format!("{page}/commit/{commit}")
            }
        }
    }
}

/// The service a host's name gives away.
fn by_name(name: &str) -> Option<Service> {
    let named = |word: &str| name.split('.').any(|part| part.contains(word));
    Some(match name {
        "github.com" => Service::GitHub,
        "gitlab.com" => Service::GitLab,
        "bitbucket.org" => Service::Bitbucket,
        "codeberg.org" => Service::Gitea,
        "git.sr.ht" => Service::Sourcehut,
        _ if named("gitlab") => Service::GitLab,
        _ if named("github") => Service::GitHub,
        _ if named("gitea") || named("forgejo") => Service::Gitea,
        _ => return None,
    })
}

/// The pages of an Azure DevOps repository, whose addresses for https and ssh differ in shape: `dev.azure.com/org/
/// project/_git/repo`, `ssh.dev.azure.com:v3/org/project/repo`, and the same on `org.visualstudio.com`.
fn azure(name: &str, path: &str) -> Option<WebRepo> {
    let parts: Vec<&str> = path.split('/').collect();
    let (org, project, repo) = match (name, parts.as_slice()) {
        ("dev.azure.com", [org, project, "_git", repo]) => (*org, *project, *repo),
        ("ssh.dev.azure.com" | "vs-ssh.visualstudio.com", ["v3", org, project, repo]) => (*org, *project, *repo),
        (host, [project, "_git", repo]) => (host.strip_suffix(".visualstudio.com")?, *project, *repo),
        _ => return None,
    };
    Some(WebRepo {
        service: Service::AzureDevOps,
        page: format!("https://dev.azure.com/{org}/{project}/_git/{repo}"),
    })
}

/// `path` with every byte a URL path cannot hold as it is written as `%XX`; its slashes stay.
fn escape(path: &str) -> String {
    let mut out = String::with_capacity(path.len());
    for byte in path.bytes() {
        if byte.is_ascii_alphanumeric() || b"/-._~!$'()*+,;=@:".contains(&byte) {
            out.push(char::from(byte));
        } else {
            out.push_str(&format!("%{byte:02X}"));
        }
    }
    out
}

#[cfg(test)]
mod tests;
