use super::*;

const SHA: &str = "0123456789abcdef0123456789abcdef01234567";

fn of(url: &str) -> WebRepo {
    WebRepo::of(url, &[]).unwrap_or_else(|| panic!("{url}"))
}

#[test]
fn github_links_lines_and_commits() {
    let repo = of("git@github.com:acme/widget.git");
    assert_eq!(repo.service, Service::GitHub);
    assert_eq!(
        repo.lines(SHA, "src/main.rs", 3, 7),
        format!("https://github.com/acme/widget/blob/{SHA}/src/main.rs#L3-L7")
    );
    assert_eq!(
        repo.lines(SHA, "src/main.rs", 3, 3),
        format!("https://github.com/acme/widget/blob/{SHA}/src/main.rs#L3")
    );
    assert_eq!(repo.commit(SHA), format!("https://github.com/acme/widget/commit/{SHA}"));
    let enterprise = of("https://github.corp.example/acme/widget.git");
    assert_eq!(enterprise.page, "https://github.corp.example/acme/widget");
}

#[test]
fn gitlab_links_also_self_hosted_under_a_path_and_by_rule() {
    let repo = of("https://gitlab.com/group/sub/app.git");
    assert_eq!(
        repo.lines(SHA, "a b.rs", 1, 2),
        format!("https://gitlab.com/group/sub/app/-/blob/{SHA}/a%20b.rs#L1-2")
    );
    assert_eq!(
        repo.commit(SHA),
        format!("https://gitlab.com/group/sub/app/-/commit/{SHA}")
    );
    let prefixed = of("ssh://git@gitlab.example.com:2222/tools/group/app.git");
    assert_eq!(prefixed.page, "https://gitlab.example.com/tools/group/app");
    assert_eq!(WebRepo::of("https://git.example.com:8443/team/app.git", &[]), None);
    let rules = [HostRule::parse("git.example.com:8443=gitlab").unwrap()];
    let ruled = WebRepo::of("https://git.example.com:8443/team/app.git", &rules).unwrap();
    assert_eq!(ruled.service, Service::GitLab);
    assert_eq!(
        ruled.lines(SHA, "x.rs", 4, 4),
        format!("https://git.example.com:8443/team/app/-/blob/{SHA}/x.rs#L4")
    );
}

#[test]
fn links_of_a_remote_behind_an_ssh_alias_lead_to_the_host_the_rule_names() {
    let rules = [HostRule::parse("forgejo=forgejo@code.example.com/git").unwrap()];
    let repo = WebRepo::of("forgejo:acme/widget.git", &rules).unwrap();
    assert_eq!(repo.service, Service::Gitea);
    assert_eq!(
        repo.commit(SHA),
        format!("https://code.example.com/git/acme/widget/commit/{SHA}")
    );
}

#[test]
fn bitbucket_links_lines_and_commits() {
    let repo = of("git@bitbucket.org:team/repo.git");
    assert_eq!(
        repo.lines(SHA, "lib/a.py", 10, 12),
        format!("https://bitbucket.org/team/repo/src/{SHA}/lib/a.py#lines-10:12")
    );
    assert_eq!(
        repo.lines(SHA, "lib/a.py", 10, 10),
        format!("https://bitbucket.org/team/repo/src/{SHA}/lib/a.py#lines-10")
    );
    assert_eq!(
        repo.commit(SHA),
        format!("https://bitbucket.org/team/repo/commits/{SHA}")
    );
}

#[test]
fn gitea_forgejo_and_codeberg_link_lines_and_commits() {
    let repo = of("https://codeberg.org/owner/project.git");
    assert_eq!(repo.service, Service::Gitea);
    assert_eq!(
        repo.lines(SHA, "README.md", 5, 9),
        format!("https://codeberg.org/owner/project/src/commit/{SHA}/README.md#L5-L9")
    );
    assert_eq!(
        repo.commit(SHA),
        format!("https://codeberg.org/owner/project/commit/{SHA}")
    );
    assert_eq!(of("git@gitea.example.org:o/p.git").service, Service::Gitea);
    assert_eq!(of("https://forgejo.example.org/o/p").service, Service::Gitea);
}

#[test]
fn azure_devops_links_over_https_ssh_and_the_old_domain() {
    let page = "https://dev.azure.com/org/project/_git/repo";
    for url in [
        "https://org@dev.azure.com/org/project/_git/repo",
        "git@ssh.dev.azure.com:v3/org/project/repo",
        "https://org.visualstudio.com/project/_git/repo",
        "org@vs-ssh.visualstudio.com:v3/org/project/repo",
    ] {
        let repo = of(url);
        assert_eq!(
            (repo.service, repo.page.as_str()),
            (Service::AzureDevOps, page),
            "{url}"
        );
    }
    let repo = of("git@ssh.dev.azure.com:v3/org/project/repo");
    assert_eq!(
        repo.lines(SHA, "src/a.cs", 2, 4),
        format!(
            "{page}?path=/src/a.cs&version=GC{SHA}&line=2&lineEnd=5&lineStartColumn=1&lineEndColumn=1\
             &lineStyle=plain&_a=contents"
        )
    );
    assert_eq!(repo.commit(SHA), format!("{page}/commit/{SHA}"));
}

#[test]
fn sourcehut_links_lines_and_commits() {
    let repo = of("git@git.sr.ht:~ada/tool");
    assert_eq!(repo.page, "https://git.sr.ht/~ada/tool");
    assert_eq!(
        repo.lines(SHA, "main.go", 1, 3),
        format!("https://git.sr.ht/~ada/tool/tree/{SHA}/item/main.go#L1-3")
    );
    assert_eq!(repo.commit(SHA), format!("https://git.sr.ht/~ada/tool/commit/{SHA}"));
}

#[test]
fn unknown_services_and_local_remotes_have_no_pages() {
    for url in [
        "https://git.example.com/a/b.git",
        "/srv/repo.git",
        "../remote.git",
        "file:///srv/x.git",
    ] {
        assert_eq!(WebRepo::of(url, &[]), None, "{url}");
    }
}

#[test]
fn characters_a_url_path_cannot_hold_are_escaped() {
    assert_eq!(escape("dir/a b#c?d%e.rs"), "dir/a%20b%23c%3Fd%25e.rs");
    assert_eq!(escape("ü.rs"), "%C3%BC.rs");
}
