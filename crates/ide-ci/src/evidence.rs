//! What a service says about who released an issue (E600): the last change of its label and who made it, what that
//! person may do in the project now, and when title and text last changed. What the service does not tell reads as
//! unknown, never as harmless; only a service that cannot be asked at all is an error.

use serde::Deserialize;
use serde::de::DeserializeOwned;

use crate::api::{Client, encode};
use crate::error::{Error, Result};
use crate::forge::Kind;
use crate::http::{self, MAX_PAGES};
use crate::model::{Issue, seconds};
use crate::{github, gitlab};

/// What a person may do in the project now.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Standing {
    /// Maintainer, or more.
    Maintainer,
    Below,
    Unknown,
}

/// The last change of a label on an issue.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum LabelSet {
    /// The issue does not carry it, or it was taken off again.
    Not,
    By {
        /// `None` for a deleted account.
        person: Option<String>,
        /// In seconds since 1970.
        at: i64,
    },
    Unknown,
}

/// When a part of an issue last changed.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Changed {
    Never,
    /// In seconds since 1970.
    At(i64),
    Unknown,
}

/// What speaks for or against a label as a maintainer's release of an issue.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LabelEvidence {
    pub set: LabelSet,
    /// What the person who set it may do.
    pub standing: Standing,
    pub title: Changed,
    pub body: Changed,
    /// Whether the issue still reads as the one the evidence was asked for.
    pub same_text: bool,
}

impl LabelEvidence {
    fn without(set: LabelSet) -> LabelEvidence {
        LabelEvidence {
            set,
            standing: Standing::Unknown,
            title: Changed::Unknown,
            body: Changed::Unknown,
            same_text: true,
        }
    }
}

/// The account the token belongs to.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Account {
    /// `None` where the token may not read it.
    pub name: Option<String>,
    pub standing: Standing,
}

/// GitLab's access level of a maintainer; owners have 50.
const MAINTAINER: u64 = 40;
const LISTED: usize = 100;

impl Client {
    /// Who set `label` on `issue` last and what changed; the issue has to be read before, so a change of its title in
    /// between is noticed.
    pub fn label_evidence(&self, issue: &Issue, label: &str) -> Result<LabelEvidence> {
        if !issue.labels.iter().any(|l| l.eq_ignore_ascii_case(label)) {
            return Ok(LabelEvidence::without(LabelSet::Not));
        }
        match self.forge.kind {
            Kind::GitHub => self.github_evidence(issue, label),
            Kind::GitLab => self.gitlab_evidence(issue, label),
            // Neither tells when a text was last edited, so a label never counts there.
            Kind::Forgejo | Kind::Gitea => Ok(LabelEvidence::without(LabelSet::Unknown)),
        }
    }

    /// The token's own account and what it may do in the project.
    pub fn own_account(&self) -> Result<Account> {
        match self.forge.kind {
            Kind::GitHub | Kind::Forgejo | Kind::Gitea => {
                let user: Option<RawAccount> = self.known(&format!("{}/user", self.forge.api), "account")?;
                let project: Option<RawProject> = self.known(&github::repo(self), "repository")?;
                let standing = match project.and_then(|p| p.permissions) {
                    Some(may) if may.maintain || may.admin => Standing::Maintainer,
                    // Forgejo and Gitea know no maintainers between writing and administering.
                    Some(_) => Standing::Below,
                    None => Standing::Unknown,
                };
                Ok(Account {
                    name: user.and_then(|u| u.login),
                    standing,
                })
            }
            Kind::GitLab => {
                let Some(user) = self.known::<RawAccount>(&format!("{}/user", self.forge.api), "account")? else {
                    return Ok(Account {
                        name: None,
                        standing: Standing::Unknown,
                    });
                };
                let standing = match user.id {
                    _ if user.is_admin => Standing::Maintainer,
                    Some(id) => self.gitlab_standing(id)?,
                    None => Standing::Unknown,
                };
                Ok(Account {
                    name: user.username,
                    standing,
                })
            }
        }
    }

    fn github_evidence(&self, issue: &Issue, label: &str) -> Result<LabelEvidence> {
        let url = format!(
            "{}/issues/{}/events?per_page={LISTED}",
            github::repo(self),
            issue.number
        );
        let Some(events) = self.whole_list::<RawEvent>(&url, "issue events")? else {
            return Ok(LabelEvidence::without(LabelSet::Unknown));
        };
        let of_label = |e: &&RawEvent| {
            let named = e.label.as_ref().and_then(|l| l.name.as_deref());
            matches!(e.event.as_str(), "labeled" | "unlabeled") && named.is_some_and(|n| n.eq_ignore_ascii_case(label))
        };
        let last = events.iter().rev().find(of_label);
        let set = label_set(last.map(|e| (e.event == "labeled", &e.actor, &e.created_at)));
        let renamed = events.iter().rev().find(|e| e.event == "renamed");
        let standing = match &set {
            LabelSet::By { person: Some(name), .. } => self.github_standing(name)?,
            _ => Standing::Unknown,
        };
        let (owner, name) = self.forge.project.split_once('/').unwrap_or_default();
        let query = "query($owner:String!,$name:String!,$number:Int!){repository(owner:$owner,name:$name)\
                     {issue(number:$number){title body lastEditedAt}}}";
        let variables = serde_json::json!({ "owner": owner, "name": name, "number": issue.number });
        let now = self
            .graphql(query, variables)?
            .and_then(|data| text_now(data.pointer("/repository/issue")?, "/body", "/lastEditedAt"));
        Ok(evidence(
            issue,
            set,
            standing,
            changed(renamed.map(|e| &e.created_at)),
            now,
        ))
    }

    fn github_standing(&self, name: &str) -> Result<Standing> {
        let url = format!("{}/collaborators/{}/permission", github::repo(self), encode(name));
        let Some(raw) = self.known::<RawPermission>(&url, "permission")? else {
            return Ok(Standing::Unknown);
        };
        let may = raw.user.and_then(|u| u.permissions);
        Ok(match raw.role_name.as_deref() {
            Some("admin" | "maintain") => Standing::Maintainer,
            Some("write" | "triage" | "read" | "none") => Standing::Below,
            // A role the organisation made itself, which names the rights it is built on.
            _ => match may {
                Some(may) if may.maintain || may.admin => Standing::Maintainer,
                Some(_) => Standing::Below,
                None => Standing::Unknown,
            },
        })
    }

    fn gitlab_evidence(&self, issue: &Issue, label: &str) -> Result<LabelEvidence> {
        let of_issue = format!("{}/issues/{}", gitlab::project_url(self), issue.number);
        let url = format!("{of_issue}/resource_label_events?per_page={LISTED}");
        let Some(events) = self.whole_list::<RawLabelEvent>(&url, "label events")? else {
            return Ok(LabelEvidence::without(LabelSet::Unknown));
        };
        let of_label = |e: &&RawLabelEvent| {
            let named = e.label.as_ref().and_then(|l| l.name.as_deref());
            named.is_some_and(|n| n.eq_ignore_ascii_case(label))
        };
        let last = events.iter().rev().find(of_label);
        let set = label_set(last.map(|e| (e.action == "add", &e.user, &e.created_at)));
        let standing = match (&set, last.and_then(|e| e.user.as_ref()?.id)) {
            (LabelSet::By { .. }, Some(id)) => self.gitlab_standing(id)?,
            _ => Standing::Unknown,
        };
        let url = format!("{of_issue}/notes?activity_filter=only_activity&sort=asc&per_page={LISTED}");
        let title = match self.whole_list::<RawNote>(&url, "system notes")? {
            Some(notes) => {
                let retitled = |n: &&RawNote| n.system && n.body.starts_with("changed title from");
                changed(notes.iter().rev().find(retitled).map(|n| &n.created_at))
            }
            None => Changed::Unknown,
        };
        let query = "query($path:ID!,$iid:String!){namespace(fullPath:$path){workItem(iid:$iid)\
                     {title features{description{description lastEditedAt}}}}}";
        let variables = serde_json::json!({ "path": self.forge.project, "iid": issue.number.to_string() });
        let now = self.graphql(query, variables)?.and_then(|data| {
            let of_text = "/features/description";
            let item = data.pointer("/namespace/workItem")?;
            text_now(
                item,
                &format!("{of_text}/description"),
                &format!("{of_text}/lastEditedAt"),
            )
        });
        Ok(evidence(issue, set, standing, title, now))
    }

    fn gitlab_standing(&self, user: u64) -> Result<Standing> {
        let url = format!("{}/members/all/{user}", gitlab::project_url(self));
        match self.get(&url, "member") {
            Ok(response) => Ok(match http::json::<RawMember>(&response) {
                Ok(m) if m.access_level >= MAINTAINER && m.state.as_deref().is_none_or(|s| s == "active") => {
                    Standing::Maintainer
                }
                Ok(_) => Standing::Below,
                Err(_) => Standing::Unknown,
            }),
            // The issue was read from the same project, so this is no member of it.
            Err(Error::NotFound { .. }) => Ok(Standing::Below),
            Err(error) => untold(error).map(|()| Standing::Unknown),
        }
    }

    /// What `url` answers, or `None` where the service does not tell this token.
    fn known<T: DeserializeOwned>(&self, url: &str, what: &str) -> Result<Option<T>> {
        match self.get(url, what).and_then(|response| http::json(&response)) {
            Ok(told) => Ok(Some(told)),
            Err(error) => untold(error).map(|()| None),
        }
    }

    /// The whole list at `url`, or `None` where the service does not tell this token or the list is too long to read.
    fn whole_list<T: DeserializeOwned>(&self, url: &str, what: &str) -> Result<Option<Vec<T>>> {
        match self.pages(url, what, http::json::<Vec<T>>) {
            Ok(items) => Ok(Some(items).filter(|items| items.len() < MAX_PAGES * LISTED)),
            Err(error) => untold(error).map(|()| None),
        }
    }

    /// The data of a GraphQL answer; `None` where it names errors or the service does not tell this token.
    fn graphql(&self, query: &str, variables: serde_json::Value) -> Result<Option<serde_json::Value>> {
        let api = &self.forge.api;
        let base = api
            .strip_suffix("/v3")
            .or_else(|| api.strip_suffix("/v4"))
            .unwrap_or(api);
        let body = serde_json::json!({ "query": query, "variables": variables });
        let answer = self.post_json(&format!("{base}/graphql"), "issue", &body);
        match answer.and_then(|response| http::json::<RawAnswer>(&response)) {
            Ok(answer) => Ok(answer.data.filter(|_| answer.errors.is_none())),
            Err(error) => untold(error).map(|()| None),
        }
    }
}

/// An error that only says the service does not tell this token; others stop the whole question.
fn untold(error: Error) -> Result<()> {
    match error {
        Error::Unauthorized { .. }
        | Error::Forbidden { .. }
        | Error::MissingScope { .. }
        | Error::NotFound { .. }
        | Error::Decode(_) => Ok(()),
        error => Err(error),
    }
}

fn label_set(last: Option<(bool, &Option<RawAccount>, &String)>) -> LabelSet {
    let Some((added, person, at)) = last else {
        return LabelSet::Unknown;
    };
    if !added {
        return LabelSet::Not;
    }
    match seconds(at) {
        Some(at) => LabelSet::By {
            person: person
                .as_ref()
                .and_then(|p| p.login.clone().or_else(|| p.username.clone())),
            at,
        },
        None => LabelSet::Unknown,
    }
}

fn changed(at: Option<&String>) -> Changed {
    match at {
        None => Changed::Never,
        Some(at) => seconds(at).map_or(Changed::Unknown, Changed::At),
    }
}

/// An issue's title and text as GraphQL gives them, and when the text was last edited.
struct TextNow {
    title: String,
    body: String,
    edited: Changed,
}

fn text_now(issue: &serde_json::Value, body: &str, edited: &str) -> Option<TextNow> {
    let edited = match issue.pointer(edited)? {
        serde_json::Value::Null => Changed::Never,
        at => at.as_str().and_then(seconds).map_or(Changed::Unknown, Changed::At),
    };
    Some(TextNow {
        title: issue.get("title")?.as_str()?.to_string(),
        body: issue.pointer(body)?.as_str().unwrap_or_default().to_string(),
        edited,
    })
}

fn evidence(issue: &Issue, set: LabelSet, standing: Standing, title: Changed, now: Option<TextNow>) -> LabelEvidence {
    let plain = |text: &str| text.replace("\r\n", "\n");
    let same_text = now
        .as_ref()
        .is_none_or(|now| now.title == issue.title && plain(&now.body) == plain(&issue.body));
    LabelEvidence {
        set,
        standing,
        title: if now.is_some() { title } else { Changed::Unknown },
        body: now.map_or(Changed::Unknown, |now| now.edited),
        same_text,
    }
}

#[derive(Deserialize)]
struct RawAccount {
    id: Option<u64>,
    login: Option<String>,
    username: Option<String>,
    #[serde(default)]
    is_admin: bool,
}

#[derive(Deserialize)]
struct RawLabel {
    name: Option<String>,
}

#[derive(Deserialize)]
struct RawEvent {
    event: String,
    actor: Option<RawAccount>,
    created_at: String,
    label: Option<RawLabel>,
}

#[derive(Deserialize)]
struct RawLabelEvent {
    action: String,
    user: Option<RawAccount>,
    created_at: String,
    label: Option<RawLabel>,
}

/// A note of an issue; servers that do not know the filter send comments along, which are passed over.
#[derive(Deserialize)]
struct RawNote {
    #[serde(default)]
    system: bool,
    #[serde(default)]
    body: String,
    created_at: String,
}

#[derive(Deserialize)]
struct RawMember {
    access_level: u64,
    state: Option<String>,
}

#[derive(Deserialize)]
struct RawPermission {
    role_name: Option<String>,
    user: Option<RawCollaborator>,
}

#[derive(Deserialize)]
struct RawCollaborator {
    permissions: Option<RawRights>,
}

#[derive(Deserialize)]
struct RawRights {
    #[serde(default)]
    maintain: bool,
    #[serde(default)]
    admin: bool,
}

#[derive(Deserialize)]
struct RawProject {
    permissions: Option<RawRights>,
}

#[derive(Deserialize)]
struct RawAnswer {
    data: Option<serde_json::Value>,
    errors: Option<serde_json::Value>,
}
