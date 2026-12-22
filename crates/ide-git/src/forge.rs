//! Which CI service a git remote belongs to, and where its API is.

use std::fmt;

/// The kind of service.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Kind {
    /// GitHub, on github.com or an Enterprise Server.
    GitHub,
    /// GitLab, on gitlab.com or a self-managed instance.
    GitLab,
    /// Forgejo, on codeberg.org or a server of one's own.
    Forgejo,
    /// Gitea, on gitea.com or a server of one's own.
    Gitea,
}

impl Kind {
    /// Every service.
    pub const ALL: [Kind; 4] = [Kind::GitHub, Kind::GitLab, Kind::Forgejo, Kind::Gitea];

    /// Its name, the same in every language.
    pub fn name(self) -> &'static str {
        match self {
            Kind::GitHub => "GitHub",
            Kind::GitLab => "GitLab",
            Kind::Forgejo => "Forgejo",
            Kind::Gitea => "Gitea",
        }
    }

    /// Whether its CI runs workflow files as GitHub Actions does, and its changes are pull requests.
    pub fn runs_workflows(self) -> bool {
        self != Kind::GitLab
    }

    /// The word for it in host rules and keychain accounts.
    pub fn word(self) -> &'static str {
        match self {
            Kind::GitHub => "github",
            Kind::GitLab => "gitlab",
            Kind::Forgejo => "forgejo",
            Kind::Gitea => "gitea",
        }
    }

    /// The service [`Kind::word`] names, in any case.
    pub fn from_word(word: &str) -> Option<Kind> {
        let word = word.trim().to_ascii_lowercase();
        Kind::ALL.into_iter().find(|kind| kind.word() == word)
    }
}

/// A repository on a CI service: where its API is and how the API names it.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct Forge {
    pub kind: Kind,
    /// The host with its port when it is not the scheme's, such as `gitlab.example.com:8443`; tokens belong to it.
    pub host: String,
    /// Where the instance lives, such as `https://gitlab.example.com:8443/gitlab`.
    pub web: String,
    /// The API's base, such as `https://api.github.com` or `https://gitlab.example.com/api/v4`.
    pub api: String,
    /// The repository's path, such as `owner/repo` or `group/subgroup/project`.
    pub project: String,
}

impl Forge {
    /// Reaches every host but this Mac over https, since an http remote would carry its token in plain text (B99).
    fn new(kind: Kind, scheme: &str, host: &str, prefix: &str, project: &str) -> Forge {
        let scheme = if loopback(host) { scheme } else { "https" };
        let web = format!("{scheme}://{host}{prefix}");
        let api = match (kind, host) {
            (Kind::GitHub, "github.com") => "https://api.github.com".to_string(),
            (Kind::GitHub, _) => format!("{web}/api/v3"),
            (Kind::GitLab, _) => format!("{web}/api/v4"),
            (Kind::Forgejo | Kind::Gitea, _) => format!("{web}/api/v1"),
        };
        Forge {
            kind,
            host: host.to_string(),
            web,
            api,
            project: project.to_string(),
        }
    }

    /// The repository's page.
    pub fn page(&self) -> String {
        format!("{}/{}", self.web, self.project)
    }
}

impl fmt::Display for Forge {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{} · {}", self.host, self.project)
    }
}

/// A host and the path an instance lives under there: `host[:port][/prefix]`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Place {
    /// The host with its port, in lower case.
    pub host: String,
    /// The path, such as `/gitlab`; empty for none.
    pub prefix: String,
}

impl Place {
    /// The place `text` names; `None` for one that makes no sense.
    pub fn parse(text: &str) -> Option<Place> {
        let text = text.trim().trim_end_matches('/');
        let (host, prefix) = match text.split_once('/') {
            Some((host, rest)) => (host, format!("/{rest}")),
            None => (text, String::new()),
        };
        let (name, port) = host.split_once(':').unwrap_or((host, "0"));
        // SSH aliases, unlike names in the DNS, may hold an underscore.
        let fits = !name.is_empty()
            && name
                .chars()
                .all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '-' | '_'))
            && port.parse::<u16>().is_ok()
            && !prefix
                .chars()
                .any(|c| c.is_whitespace() || matches!(c, '?' | '#' | '=' | '@'));
        fits.then(|| Place {
            host: host.to_ascii_lowercase(),
            prefix,
        })
    }
}

impl fmt::Display for Place {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}{}", self.host, self.prefix)
    }
}

/// The user's word on a host the name does not give away: the [`Place`] remotes name, `=` and [`Kind::word`], then,
/// where the service answers elsewhere, as behind an SSH alias, `@` and that [`Place`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HostRule {
    /// The host as remotes name it, with the path of the instance in them.
    pub place: Place,
    /// What runs there.
    pub kind: Kind,
    /// Where its pages and its API are; `None` when that is `place`.
    pub api: Option<Place>,
}

impl HostRule {
    /// The rule a settings entry writes; `None` for one that makes no sense.
    pub fn parse(text: &str) -> Option<HostRule> {
        let (place, service) = text.split_once('=')?;
        let (kind, api) = match service.split_once('@') {
            Some((kind, api)) => (kind, Some(Place::parse(api)?)),
            None => (service, None),
        };
        Some(HostRule {
            place: Place::parse(place)?,
            kind: Kind::from_word(kind)?,
            api,
        })
    }

    /// The rules the settings' `entries` write, without those that make no sense.
    pub fn read(entries: &[String]) -> Vec<HostRule> {
        entries.iter().filter_map(|entry| HostRule::parse(entry)).collect()
    }

    /// The settings entry that says this rule.
    pub fn entry(&self) -> String {
        let (place, kind) = (&self.place, self.kind.word());
        match &self.api {
            Some(api) => format!("{place}={kind}@{api}"),
            None => format!("{place}={kind}"),
        }
    }

    /// Where the service of `remote` answers and how it names the repository, when this rule is about that remote.
    pub(crate) fn applied<'a>(&'a self, remote: &'a RemoteUrl) -> Option<(&'a Place, &'a str)> {
        let Place { host, prefix } = &self.place;
        if *host != remote.host || !under(&remote.path, prefix) {
            return None;
        }
        let project = remote
            .path
            .strip_prefix(prefix.trim_matches('/'))
            .unwrap_or(&remote.path);
        Some((
            self.api.as_ref().unwrap_or(&self.place),
            project.trim_start_matches('/'),
        ))
    }
}

/// A remote URL taken apart.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RemoteUrl {
    /// `https`, or `http` for a remote that says so; ssh remotes reach the API over https.
    pub(crate) scheme: String,
    /// The host, with the port of an http(s) remote that names one.
    pub host: String,
    /// The path without slashes around it and without `.git`.
    pub(crate) path: String,
}

impl RemoteUrl {
    /// Takes apart the URLs git takes: `https://`, `http://`, `ssh://`, `git://` and `user@host:path`.
    pub fn parse(url: &str) -> Option<RemoteUrl> {
        let url = url.trim();
        let (scheme, rest) = match url.split_once("://") {
            Some((scheme, rest)) => (scheme.to_ascii_lowercase(), rest),
            None => {
                let (authority, path) = url.split_once(':')?;
                if authority.contains('/') || path.starts_with("//") {
                    return None;
                }
                return Self::finish("https", without_user(authority), path, false);
            }
        };
        let (authority, path) = rest.split_once('/').unwrap_or((rest, ""));
        let host = without_user(authority);
        match scheme.as_str() {
            "https" | "http" => Self::finish(&scheme, host, path, true),
            "ssh" | "git" | "git+ssh" | "ssh+git" => Self::finish("https", host, path, false),
            _ => None,
        }
    }

    fn finish(scheme: &str, host: &str, path: &str, keep_port: bool) -> Option<RemoteUrl> {
        let host = if keep_port {
            host.to_ascii_lowercase()
        } else {
            host.split(':').next().unwrap_or(host).to_ascii_lowercase()
        };
        let host = match (scheme, host.strip_suffix(":443"), host.strip_suffix(":80")) {
            ("https", Some(bare), _) | ("http", _, Some(bare)) => bare.to_string(),
            _ => host,
        };
        let path = path.trim_matches('/');
        let path = path.strip_suffix(".git").unwrap_or(path).trim_end_matches('/');
        (!host.is_empty() && path.contains('/')).then(|| RemoteUrl {
            scheme: scheme.to_string(),
            host,
            path: path.to_string(),
        })
    }
}

/// Whether `host`, with or without its port, names this Mac: `localhost` or a loopback address.
fn loopback(host: &str) -> bool {
    let name = match host.strip_prefix('[') {
        Some(rest) => rest.split(']').next().unwrap_or(rest),
        None => host.split(':').next().unwrap_or(host),
    };
    name.eq_ignore_ascii_case("localhost") || name.parse::<std::net::IpAddr>().is_ok_and(|ip| ip.is_loopback())
}

/// Whether a token or refresh token may go to `url`: an https address, or a plain one on this Mac.
pub fn may_carry_secrets(url: &str) -> bool {
    let Some((scheme, rest)) = url.split_once("://") else {
        return false;
    };
    let authority = rest.split(['/', '?', '#']).next().unwrap_or(rest);
    scheme.eq_ignore_ascii_case("https") || (scheme.eq_ignore_ascii_case("http") && loopback(without_user(authority)))
}

fn without_user(authority: &str) -> &str {
    authority.rsplit_once('@').map_or(authority, |(_, host)| host)
}

/// The places the repository of `url` may live: one for a known service or a host rule; for a GitLab instance the
/// name points at, one per way to split the path into an instance prefix and a project, shortest prefix first, which
/// the API tells apart. Empty when nothing says which service runs there.
pub fn candidates(url: &str, rules: &[HostRule]) -> Vec<Forge> {
    let Some(remote) = RemoteUrl::parse(url) else {
        return Vec::new();
    };
    let RemoteUrl { scheme, host, path } = &remote;
    let ruled = rules.iter().find_map(|rule| Some((rule.kind, rule.applied(&remote)?)));
    if let Some((kind, (place, project))) = ruled {
        return vec![Forge::new(kind, scheme, &place.host, &place.prefix, project)];
    }
    let name = host.split(':').next().unwrap_or(host);
    let named = |word: &str| name.split('.').any(|part| part.contains(word));
    let kind = match name {
        "github.com" => return vec![Forge::new(Kind::GitHub, "https", "github.com", "", path)],
        "gitlab.com" => return vec![Forge::new(Kind::GitLab, "https", "gitlab.com", "", path)],
        "codeberg.org" => Kind::Forgejo,
        _ if named("gitlab") => Kind::GitLab,
        _ if named("github") => Kind::GitHub,
        _ if named("forgejo") => Kind::Forgejo,
        _ if named("gitea") => Kind::Gitea,
        _ => return Vec::new(),
    };
    if kind == Kind::GitHub {
        return vec![Forge::new(kind, scheme, host, "", path)];
    }
    let parts: Vec<&str> = path.split('/').collect();
    if kind != Kind::GitLab {
        // A repository there is always `owner/name`, so what comes before is the instance's own path.
        let (prefix, project) = parts.split_at(parts.len().saturating_sub(2));
        let prefix: String = prefix.iter().map(|p| format!("/{p}")).collect();
        return vec![Forge::new(kind, scheme, host, &prefix, &project.join("/"))];
    }
    (0..parts.len().saturating_sub(1))
        .map(|cut| {
            let prefix: String = parts[..cut].iter().map(|p| format!("/{p}")).collect();
            Forge::new(kind, scheme, host, &prefix, &parts[cut..].join("/"))
        })
        .collect()
}

/// Whether `path` starts with the folders of `prefix`.
fn under(path: &str, prefix: &str) -> bool {
    let prefix = prefix.trim_matches('/');
    prefix.is_empty() || path.strip_prefix(prefix).is_some_and(|rest| rest.starts_with('/'))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn forgejo_and_gitea_are_known_by_name_or_rule_also_under_a_path() {
        let place = |url: &str, rules: &[HostRule]| {
            let found = candidates(url, rules);
            assert_eq!(found.len(), 1, "{url}");
            (found[0].kind, found[0].api.clone(), found[0].project.clone())
        };
        let forge = |kind, api: &str, project: &str| (kind, api.to_string(), project.to_string());
        assert_eq!(
            place("git@codeberg.org:acme/widget.git", &[]),
            forge(Kind::Forgejo, "https://codeberg.org/api/v1", "acme/widget")
        );
        assert_eq!(
            place("https://gitea.com/acme/widget.git", &[]),
            forge(Kind::Gitea, "https://gitea.com/api/v1", "acme/widget")
        );
        assert_eq!(
            place("https://forgejo.example.com:8443/git/acme/widget.git", &[]),
            forge(
                Kind::Forgejo,
                "https://forgejo.example.com:8443/git/api/v1",
                "acme/widget"
            )
        );
        let rules = [HostRule::parse("code.example.com/scm = Gitea").unwrap()];
        assert_eq!(
            place("ssh://git@code.example.com/scm/acme/widget.git", &rules),
            forge(Kind::Gitea, "https://code.example.com/scm/api/v1", "acme/widget")
        );
        assert_eq!(rules[0].entry(), "code.example.com/scm=gitea");
    }

    #[test]
    fn every_url_form_git_takes_names_host_and_path() {
        for (url, scheme, host, path) in [
            (
                "https://github.com/acme/widget.git",
                "https",
                "github.com",
                "acme/widget",
            ),
            (
                "https://user:secret@github.com/acme/widget",
                "https",
                "github.com",
                "acme/widget",
            ),
            ("git@github.com:acme/widget.git", "https", "github.com", "acme/widget"),
            (
                "ssh://git@gitlab.example.com:2222/group/sub/app.git",
                "https",
                "gitlab.example.com",
                "group/sub/app",
            ),
            (
                "https://gitlab.example.com:8443/gitlab/group/app.git/",
                "https",
                "gitlab.example.com:8443",
                "gitlab/group/app",
            ),
            (
                "https://github.com:443/acme/widget.git",
                "https",
                "github.com",
                "acme/widget",
            ),
            (
                "http://127.0.0.1:8080/acme/widget.git",
                "http",
                "127.0.0.1:8080",
                "acme/widget",
            ),
        ] {
            let remote = RemoteUrl::parse(url).unwrap_or_else(|| panic!("{url}"));
            assert_eq!(
                (remote.scheme.as_str(), remote.host.as_str(), remote.path.as_str()),
                (scheme, host, path),
                "{url}"
            );
        }
        for url in ["/local/path/repo", "file:///repo.git", "https://github.com/onlyone", ""] {
            assert_eq!(RemoteUrl::parse(url), None, "{url}");
        }
    }

    #[test]
    fn known_services_and_names_choose_the_api() {
        let github = candidates("git@github.com:acme/widget.git", &[]);
        assert_eq!(github.len(), 1);
        assert_eq!(github[0].api, "https://api.github.com");
        assert_eq!(github[0].project, "acme/widget");
        let enterprise = candidates("https://github.corp.example/acme/widget.git", &[]);
        assert_eq!(enterprise[0].api, "https://github.corp.example/api/v3");
        assert_eq!(enterprise[0].kind, Kind::GitHub);
        let gitlab = candidates("git@gitlab.com:group/sub/app.git", &[]);
        assert_eq!(gitlab[0].api, "https://gitlab.com/api/v4");
        assert_eq!(gitlab[0].project, "group/sub/app");
        assert!(candidates("https://git.example.com/a/b.git", &[]).is_empty());
    }

    #[test]
    fn a_self_managed_gitlab_under_a_path_offers_each_split_shortest_prefix_first() {
        let forges = candidates("https://gitlab.example.com:8443/tools/gitlab/group/app.git", &[]);
        let splits: Vec<(&str, &str)> = forges.iter().map(|f| (f.api.as_str(), f.project.as_str())).collect();
        assert_eq!(
            splits,
            [
                ("https://gitlab.example.com:8443/api/v4", "tools/gitlab/group/app"),
                ("https://gitlab.example.com:8443/tools/api/v4", "gitlab/group/app"),
                ("https://gitlab.example.com:8443/tools/gitlab/api/v4", "group/app"),
            ]
        );
        assert!(forges.iter().all(|f| f.host == "gitlab.example.com:8443"));
    }

    #[test]
    fn a_plain_http_remote_reaches_its_api_over_https_unless_it_is_on_this_mac() {
        let rules = [HostRule::parse("git.example.com:8080=gitlab").unwrap()];
        let forge = &candidates("http://git.example.com:8080/group/app.git", &rules)[0];
        assert_eq!(forge.web, "https://git.example.com:8080");
        assert_eq!(forge.api, "https://git.example.com:8080/api/v4");
        let named = candidates("http://gitlab.corp.example/group/app.git", &[]);
        assert!(named.iter().all(|f| f.api.starts_with("https://")), "{named:?}");
        let github = candidates("http://github.corp.example/acme/widget.git", &[]);
        assert_eq!(github[0].api, "https://github.corp.example/api/v3");
        for local in ["localhost:8080", "127.0.0.1:8080", "[::1]:8080"] {
            let rules = [HostRule {
                place: Place {
                    host: local.to_string(),
                    prefix: String::new(),
                },
                kind: Kind::GitLab,
                api: None,
            }];
            let forge = &candidates(&format!("http://{local}/group/app.git"), &rules)[0];
            assert_eq!(forge.web, format!("http://{local}"), "{local}");
        }
    }

    #[test]
    fn secrets_go_only_to_https_or_to_this_mac() {
        for url in [
            "https://gitlab.example.com/oauth/token",
            "HTTPS://api.github.com/user",
            "http://127.0.0.1:8080/api/v4/user",
            "http://localhost/oauth/token",
            "http://[::1]:9000/api/v3",
        ] {
            assert!(may_carry_secrets(url), "{url}");
        }
        for url in [
            "http://gitlab.example.com/oauth/token",
            "http://127.0.0.1.example.com/api",
            "http://user@evil.example/?127.0.0.1",
            "ftp://127.0.0.1/x",
            "gitlab.example.com/api",
        ] {
            assert!(!may_carry_secrets(url), "{url}");
        }
    }

    #[test]
    fn a_rule_leads_from_an_ssh_alias_to_the_host_of_the_api() {
        let rules = HostRule::read(&[
            "forgejo=forgejo@Forgejo.Example.com".to_string(),
            "lab_work/old = gitlab @ code.example.com:8443/gitlab/".to_string(),
            "github-work=github@github.com".to_string(),
        ]);
        let place = |url: &str| {
            let forge = candidates(url, &rules).remove(0);
            (forge.host.clone(), forge.api.clone(), forge.page())
        };
        let expected = |host: &str, api: &str, page: &str| (host.to_string(), api.to_string(), page.to_string());
        assert_eq!(
            place("forgejo:acme/widget.git"),
            expected(
                "forgejo.example.com",
                "https://forgejo.example.com/api/v1",
                "https://forgejo.example.com/acme/widget"
            )
        );
        assert_eq!(
            place("ssh://git@lab_work:2222/old/group/app.git"),
            expected(
                "code.example.com:8443",
                "https://code.example.com:8443/gitlab/api/v4",
                "https://code.example.com:8443/gitlab/group/app"
            )
        );
        assert_eq!(
            place("git@github-work:acme/widget.git"),
            expected("github.com", "https://api.github.com", "https://github.com/acme/widget")
        );
        assert_eq!(rules[0].entry(), "forgejo=forgejo@forgejo.example.com");
        assert_eq!(rules[1].entry(), "lab_work/old=gitlab@code.example.com:8443/gitlab");
        for odd in [
            "a=forgejo@",
            "a=forgejo@bad host",
            "a=forgejo@b@c",
            "a=@b",
            "a=forgejo@b/c@d",
        ] {
            assert_eq!(HostRule::parse(odd), None, "{odd}");
        }
    }

    #[test]
    fn a_host_rule_names_the_service_and_its_prefix() {
        let rules = [
            HostRule::parse("git.example.com/scm = GitLab").unwrap(),
            HostRule::parse("127.0.0.1:8080=github").unwrap(),
        ];
        assert_eq!(rules[0].place.prefix, "/scm");
        let forge = &candidates("ssh://git@git.example.com/scm/group/app.git", &rules)[0];
        assert_eq!(forge.api, "https://git.example.com/scm/api/v4");
        assert_eq!(forge.project, "group/app");
        assert_eq!(forge.page(), "https://git.example.com/scm/group/app");
        let local = &candidates("http://127.0.0.1:8080/acme/widget.git", &rules)[0];
        assert_eq!(local.api, "http://127.0.0.1:8080/api/v3");
        assert!(candidates("https://git.example.com/other/group/app.git", &rules).is_empty());
        assert_eq!(HostRule::parse("example.com=bitbucket"), None);
        assert_eq!(HostRule::parse("=github"), None);
        for odd in [
            "bad host!=gitlab",
            "git.example.com:http=gitlab",
            "a.b/x y=github",
            "a.b:99999=github",
        ] {
            assert_eq!(HostRule::parse(odd), None, "{odd}");
        }
        assert_eq!(
            HostRule::parse(" Git.Example.com:8443/scm/ = GitLab ").unwrap().entry(),
            "git.example.com:8443/scm=gitlab"
        );
    }
}
