//! What a row of the sidebar and a tab of the tab bar show, decided without AppKit.

use std::path::{Path, PathBuf};
use std::time::Duration;

use ide_terminal::event::{Progress, ProgressState};
use ide_ui_icons::Icon;
use splat_i18n::{t, tf};

/// A panel that takes the sidebar's place of the workspaces' list for a workspace: the file list and the Git
/// panel.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Panel {
    /// The files of the base folder.
    Files,
    Git,
}

impl Panel {
    /// Both panels, in the order of their switches in a row.
    pub const ALL: [Panel; 2] = [Panel::Files, Panel::Git];
}

/// A row the host pins above the workspaces, which is none of them: it is not moved, renamed or removed.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PinnedRow {
    pub label: String,
    /// The number at its end; none shows for 0.
    pub count: usize,
    /// The name of an SF Symbol.
    pub symbol: String,
    /// What VoiceOver reads after the label; may be empty.
    pub spoken: String,
    /// Whether what it stands for shows in the window.
    pub shown: bool,
}

/// The state of a tab's session, as its dot shows it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Status {
    /// The shell waits for input, nothing ran yet.
    #[default]
    Idle,
    Running,
    Succeeded,
    Failed,
    /// The program rang the bell or sent a notification while the tab was not in front.
    Attention,
    /// An agent waits for the user's approval.
    Waiting,
    Ended,
}

impl Status {
    /// How much the status asks of the user, so that where tabs or panes differ the most urgent shows.
    pub fn urgency(self) -> u8 {
        match self {
            Status::Waiting => 6,
            Status::Attention => 5,
            Status::Failed => 4,
            Status::Running => 3,
            Status::Succeeded => 2,
            Status::Ended => 1,
            Status::Idle => 0,
        }
    }

    /// What VoiceOver reads for the status; empty while nothing ran.
    pub fn spoken(self) -> &'static str {
        match self {
            Status::Idle => "",
            Status::Running => t("läuft"),
            Status::Succeeded => t("erfolgreich"),
            Status::Failed => t("fehlgeschlagen"),
            Status::Attention => t("braucht Aufmerksamkeit"),
            Status::Waiting => t("wartet auf Freigabe"),
            Status::Ended => t("beendet"),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Kind {
    /// A terminal with its panes, one session each.
    #[default]
    Terminal,
    Agent,
    Browser,
    File,
}

/// One tab of a workspace, as the tab bar shows it and the workspace's row sums it up.
#[derive(Debug, Clone, PartialEq)]
pub struct Entry {
    /// The tab's id in its window.
    pub id: u64,
    pub kind: Kind,
    /// The icon of the program in front of its active pane.
    pub icon: Icon,
    /// The icons of the tab's other panes.
    pub others: Vec<Icon>,
    /// The title an agent or program set, if it is worth showing.
    pub title: Option<String>,
    /// The active pane's folder.
    pub folder: PathBuf,
    /// Where the active pane is in a remote workspace, `account:folder` there, shown in place of `folder`,
    /// which is a placeholder on this Mac.
    pub place: Option<String>,
    pub branch: Option<String>,
    /// The last command and how long it ran, or how long it runs so far.
    pub last_command: Option<(String, Duration)>,
    /// The dot.
    pub status: Status,
    /// The progress a program reports (OSC 9;4).
    pub progress: Option<Progress>,
    /// The text of a notification the user has not seen yet (OSC 9, OSC 777), or what a program reports of itself
    /// (OSC 7501).
    pub notice: Option<String>,
    /// A program in it reports its status (OSC 7501), which makes it an agent to the dot.
    pub reports: bool,
}

impl Entry {
    /// The dot of the tab: an agent's, or a program's that reports its status, while it works or waits for the user.
    pub fn mark(&self) -> Option<Mark> {
        if self.kind != Kind::Agent && !self.reports {
            return None;
        }
        match self.status {
            Status::Waiting => Some(Mark::Waits),
            Status::Running => Some(Mark::Works),
            _ => None,
        }
    }
}

/// The dot of a workspace's row.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Mark {
    Works,
    /// An agent waits for the user.
    Waits,
}

impl Mark {
    /// What VoiceOver reads for the dot.
    pub fn spoken(self) -> &'static str {
        match self {
            Mark::Works => t("Arbeitet"),
            Mark::Waits => t("Wartet auf dich"),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Ring {
    /// How much of the ring is filled, from 0 to 1; none for work that does not know how far it is.
    pub filled: Option<f64>,
    pub tone: Tone,
}

/// The colour of a progress ring.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Tone {
    Normal,
    Error,
    Paused,
}

impl Entry {
    /// The first line: the title, else the whole folder from `~`, which the row cuts in the middle where it is too
    /// long.
    pub fn heading(&self, home: &Path) -> String {
        self.title
            .as_deref()
            .map_or_else(|| self.shown_folder(home), |title| tilde(title, home))
    }

    /// The folder as headings show it: from `~`, or where it is on a remote workspace's machine.
    pub fn shown_folder(&self, home: &Path) -> String {
        self.place
            .clone()
            .unwrap_or_else(|| tilde(&self.folder.to_string_lossy(), home))
    }

    /// The second line: the folder below a title; then a notification not seen yet, else the branch and the last
    /// command.
    pub fn detail(&self, home: &Path) -> String {
        let mut parts = Vec::new();
        if self.title.is_some() {
            parts.push(self.shown_folder(home));
        }
        if let Some(notice) = &self.notice {
            parts.push(notice.clone());
            return parts.join(" · ");
        }
        if let Some(branch) = &self.branch {
            parts.push(branch.clone());
        }
        if let Some((command, took)) = &self.last_command {
            parts.push(format!("{} · {}", tilde(command, home), duration(*took)));
        }
        parts.join(" · ")
    }

    /// The progress ring, while a program reports progress.
    pub fn ring(&self) -> Option<Ring> {
        let progress = self.progress?;
        let filled = progress.percent.map(|percent| f64::from(percent) / 100.0);
        let (filled, tone) = match progress.state {
            ProgressState::Normal => (filled, Tone::Normal),
            ProgressState::Indeterminate => (None, Tone::Normal),
            ProgressState::Error => (Some(filled.unwrap_or(1.0)), Tone::Error),
            ProgressState::Paused => (Some(filled.unwrap_or(1.0)), Tone::Paused),
        };
        Some(Ring { filled, tone })
    }

    /// What VoiceOver reads for the tab.
    pub fn spoken(&self, home: &Path) -> String {
        let parts = [
            self.heading(home),
            self.detail(home),
            self.status.spoken().to_string(),
            spoken_progress(self.progress),
        ];
        parts
            .into_iter()
            .filter(|part| !part.is_empty())
            .collect::<Vec<_>>()
            .join(", ")
    }
}

/// One row of the sidebar: a workspace with its base folder and its tabs.
#[derive(Debug, Clone, PartialEq)]
pub struct Workspace {
    /// The workspace's id in its window.
    pub id: u64,
    /// Its name, by default the base folder's.
    pub name: String,
    /// The folder its tabs start in.
    pub base: PathBuf,
    /// The branch of the base folder's repository.
    pub branch: Option<String>,
    /// Its tabs in the order of the tab bar.
    pub tabs: Vec<Entry>,
    /// Whether the user trusts it, so that its agents load the project's configuration.
    pub trusted: bool,
    /// Whether it is the window's Terminal, which the user can neither rename nor remove.
    pub fixed: bool,
    /// The panels open for it, which show in place of the list while it is the selected workspace.
    pub panels: Vec<Panel>,
    /// How many files of its repository have changes, as its Git panel counted them last.
    pub changes: usize,
    /// The machine and folder of a remote workspace, whose second line takes the colour of its connection.
    pub remote: Option<Remote>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Remote {
    /// `user@host`, with `:port` where one is set.
    pub account: String,
    /// The folder there; empty for the home folder.
    pub folder: String,
    pub connection: Connection,
}

/// How a remote workspace's connection is, as the colour of its row's second line shows.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Connection {
    /// Opening, perhaps waiting for an answer.
    Connecting,
    Connected,
    /// Not open: closed by the user, or ended.
    Disconnected,
    /// It did not open.
    Failed,
}

impl Connection {
    /// What VoiceOver says of it.
    pub fn spoken(self) -> &'static str {
        match self {
            Connection::Connecting => t("verbindet"),
            Connection::Connected => t("verbunden"),
            Connection::Disconnected => t("getrennt"),
            Connection::Failed => t("Verbindung fehlgeschlagen"),
        }
    }
}

impl Remote {
    /// `user@host:folder`, `~` standing for the home folder.
    pub fn place(&self) -> String {
        let folder = if self.folder.is_empty() { "~" } else { &self.folder };
        format!("{}:{folder}", self.account)
    }
}

impl Workspace {
    /// The second line: the base folder from `~`, or `ssh://` and the place of a remote workspace, and its branch, or
    /// a notification of a tab not seen yet.
    pub fn detail(&self, home: &Path) -> String {
        let folder = match &self.remote {
            Some(remote) => format!("ssh://{}", remote.place()),
            None => tilde(&self.base.to_string_lossy(), home),
        };
        // The home folder's title already reads `~`.
        let mut parts: Vec<String> = (folder != "~").then_some(folder).into_iter().collect();
        if let Some(notice) = self.tabs.iter().find_map(|tab| tab.notice.clone()) {
            parts.push(notice);
        } else if let Some(branch) = &self.branch {
            parts.push(branch.clone());
        }
        parts.join(" · ")
    }

    /// The dot of the row, as an agent's tab is marked: red while one of its agents waits for the user, else green
    /// while one works, also on subagents or background work; none otherwise. Terminals mark nothing.
    pub fn mark(&self) -> Option<Mark> {
        let marks = || self.tabs.iter().filter_map(Entry::mark);
        if marks().any(|mark| mark == Mark::Waits) {
            Some(Mark::Waits)
        } else {
            marks().next()
        }
    }

    /// Whether its row shows what `other`'s shows, which leaves out what no row shows, such as how long the commands
    /// of its tabs have run, and the trust its menu reads.
    pub fn looks_like(&self, other: &Workspace) -> bool {
        let notice = |row: &Workspace| row.tabs.iter().find_map(|tab| tab.notice.clone());
        self.id == other.id
            && self.name == other.name
            && self.base == other.base
            && self.branch == other.branch
            && self.fixed == other.fixed
            && self.panels == other.panels
            && self.changes == other.changes
            && self.remote == other.remote
            && self.mark() == other.mark()
            && notice(self) == notice(other)
    }

    /// What VoiceOver reads for the row.
    pub fn spoken(&self, home: &Path) -> String {
        let mut parts = vec![self.name.clone(), self.detail(home)];
        parts.extend(
            self.remote
                .as_ref()
                .map(|remote| remote.connection.spoken().to_string()),
        );
        parts.extend(self.mark().map(|mark| mark.spoken().to_string()));
        parts
            .into_iter()
            .filter(|part| !part.is_empty())
            .collect::<Vec<_>>()
            .join(", ")
    }
}

/// The name a workspace gets from its base folder: the folder's own name, `~` for the home folder.
pub fn folder_name(base: &Path, home: &Path) -> String {
    if base == home {
        return "~".into();
    }
    base.file_name().map_or_else(
        || base.display().to_string(),
        |name| name.to_string_lossy().into_owned(),
    )
}

fn spoken_progress(progress: Option<Progress>) -> String {
    let Some(progress) = progress else {
        return String::new();
    };
    let percent = progress.percent.map(|percent| percent.to_string());
    match (progress.state, percent) {
        (ProgressState::Normal, Some(percent)) => tf("{} % erledigt", &[&percent]),
        (ProgressState::Normal | ProgressState::Indeterminate, _) => t("in Arbeit").to_string(),
        (ProgressState::Error, Some(percent)) => tf("Fehler bei {} %", &[&percent]),
        (ProgressState::Error, None) => t("Fehler").to_string(),
        (ProgressState::Paused, Some(percent)) => tf("angehalten bei {} %", &[&percent]),
        (ProgressState::Paused, None) => t("angehalten").to_string(),
    }
}

/// `folder` with the home folder as `~` and only its last two parts beyond.
pub fn short_folder(folder: &Path, home: &Path) -> String {
    if folder == home {
        return "~".into();
    }
    let parts: Vec<String> = folder
        .components()
        .map(|part| part.as_os_str().to_string_lossy().into_owned())
        .collect();
    if folder.starts_with(home) && parts.len() <= home.components().count() + 2 {
        return format!("~/{}", folder.strip_prefix(home).unwrap_or(folder).display());
    }
    match parts.as_slice() {
        [.., parent, last] if parts.len() > 3 => format!("…/{parent}/{last}"),
        _ => folder.display().to_string(),
    }
}

/// `text` with each path that starts at the home folder written from `~`, as a shell shows it.
pub fn tilde(text: &str, home: &Path) -> String {
    // Canonical paths go through macOS's `/private` firmlinks, which people know as `/tmp`, `/var` and `/etc`.
    let text = &["tmp", "var", "etc"].iter().fold(text.to_string(), |text, dir| {
        text.replace(&format!("/private/{dir}"), &format!("/{dir}"))
    });
    let home = home.to_string_lossy();
    let home = home.trim_end_matches('/');
    if home.is_empty() {
        return text.to_string();
    }
    let starts = |before: Option<char>| before.is_none_or(|c| c.is_whitespace() || "\"'=:(".contains(c));
    let ends = |after: Option<char>| after.is_none_or(|c| c == '/' || c.is_whitespace() || "\"')".contains(c));
    let mut out = String::with_capacity(text.len());
    let mut copied = 0;
    for (at, _) in text.match_indices(home) {
        let end = at + home.len();
        if at < copied || !starts(text[..at].chars().last()) || !ends(text[end..].chars().next()) {
            continue;
        }
        out.push_str(&text[copied..at]);
        out.push('~');
        copied = end;
    }
    out.push_str(&text[copied..]);
    out
}

/// A duration as people read it: `850 ms`, `12 s`, `3 min 4 s`, `2 h 5 min`.
pub fn duration(took: Duration) -> String {
    let seconds = took.as_secs();
    match seconds {
        0 => format!("{} ms", took.as_millis()),
        1..60 => format!("{seconds} s"),
        60..3600 => format!("{} min {} s", seconds / 60, seconds % 60),
        _ => format!("{} h {} min", seconds / 3600, seconds % 3600 / 60),
    }
}

/// The command line as the sidebar shows it: its first line, at most 80 characters, cut in the middle so that both
/// the program and the end of its arguments stay.
pub fn short_command(line: &str) -> String {
    const MOST: usize = 80;
    let first = line.lines().next().unwrap_or_default().trim();
    let count = first.chars().count();
    if count <= MOST {
        return first.to_string();
    }
    let head = (MOST - 1) / 2;
    let tail = MOST - 1 - head;
    let start: String = first.chars().take(head).collect();
    let end: String = first.chars().skip(count - tail).collect();
    format!("{start}…{end}")
}

#[cfg(test)]
mod tests;
