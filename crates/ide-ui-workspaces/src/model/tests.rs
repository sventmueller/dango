use super::*;

fn entry() -> Entry {
    Entry {
        id: 1,
        kind: Kind::Terminal,
        icon: ide_ui_icons::SHELL,
        others: Vec::new(),
        title: None,
        folder: "/Users/me/Repos/tapa".into(),
        place: None,
        branch: Some("main".into()),
        last_command: Some(("cargo test".into(), Duration::from_secs(75))),
        status: Status::Succeeded,
        progress: None,
        notice: None,
        reports: false,
    }
}

fn progress(state: ProgressState, percent: Option<u8>) -> Option<Progress> {
    Some(Progress { state, percent })
}

#[test]
fn a_remote_workspace_shows_where_the_shell_is_there_in_place_of_its_placeholder() {
    let home = Path::new("/Users/me");
    let entry = Entry {
        folder: "/Users/me/Library/Caches/t/remote/0123456789abcdef/evo-1".into(),
        place: Some("evo-1:~/project".into()),
        branch: None,
        last_command: None,
        ..entry()
    };
    assert_eq!(entry.heading(home), "evo-1:~/project");
    let titled = Entry {
        title: Some("htop".into()),
        ..entry.clone()
    };
    assert_eq!(titled.heading(home), "htop");
    assert_eq!(titled.detail(home), "evo-1:~/project");
}

#[test]
fn a_row_without_title_shows_the_folder_and_below_branch_and_command() {
    let home = Path::new("/Users/me");
    let entry = entry();
    assert_eq!(entry.heading(home), "~/Repos/tapa");
    assert_eq!(entry.detail(home), "main · cargo test · 1 min 15 s");
}

#[test]
fn an_agents_title_moves_the_folder_to_the_second_line() {
    let home = Path::new("/Users/me");
    let mut entry = entry();
    entry.title = Some("Fixing the parser".into());
    entry.last_command = None;
    assert_eq!(entry.heading(home), "Fixing the parser");
    assert_eq!(entry.detail(home), "~/Repos/tapa · main");
}

#[test]
fn an_unseen_notification_takes_the_place_of_branch_and_command() {
    let home = Path::new("/Users/me");
    let mut entry = entry();
    entry.notice = Some("Build done".into());
    assert_eq!(entry.detail(home), "Build done");
    entry.title = Some("Claude".into());
    assert_eq!(entry.detail(home), "~/Repos/tapa · Build done");
}

#[test]
fn the_ring_fills_with_the_progress_and_shows_how_the_work_goes() {
    let mut entry = entry();
    assert_eq!(entry.ring(), None);
    let ring = |filled, tone| Some(Ring { filled, tone });
    entry.progress = progress(ProgressState::Normal, Some(40));
    assert_eq!(entry.ring(), ring(Some(0.4), Tone::Normal));
    entry.progress = progress(ProgressState::Indeterminate, None);
    assert_eq!(entry.ring(), ring(None, Tone::Normal));
    entry.progress = progress(ProgressState::Error, None);
    assert_eq!(entry.ring(), ring(Some(1.0), Tone::Error));
    entry.progress = progress(ProgressState::Paused, Some(70));
    assert_eq!(entry.ring(), ring(Some(0.7), Tone::Paused));
}

#[test]
fn voiceover_reads_status_and_progress_and_skips_what_is_empty() {
    let home = Path::new("/Users/me");
    let mut entry = entry();
    entry.last_command = None;
    entry.branch = None;
    entry.status = Status::Running;
    entry.progress = progress(ProgressState::Normal, Some(40));
    assert_eq!(entry.spoken(home), "~/Repos/tapa, läuft, 40 % erledigt");
    entry.status = Status::Idle;
    entry.progress = None;
    assert_eq!(entry.spoken(home), "~/Repos/tapa");
}

fn workspace(statuses: &[Status]) -> Workspace {
    Workspace {
        id: 7,
        name: "tapa".into(),
        base: "/Users/me/Repos/tapa".into(),
        branch: Some("main".into()),
        tabs: statuses
            .iter()
            .map(|status| Entry {
                status: *status,
                ..entry()
            })
            .collect(),
        trusted: false,
        fixed: false,
        panels: Vec::new(),
        changes: 0,
        remote: None,
    }
}

#[test]
fn a_workspace_row_marks_its_agents_as_dango_does() {
    let home = Path::new("/Users/me");
    let mut row = workspace(&[Status::Succeeded, Status::Running, Status::Attention]);
    assert_eq!(row.detail(home), "~/Repos/tapa · main");
    assert_eq!(row.mark(), None, "terminals mark nothing");
    row.tabs[1].kind = Kind::Agent;
    assert_eq!(row.mark(), Some(Mark::Works));
    assert_eq!(row.spoken(home), "tapa, ~/Repos/tapa · main, Arbeitet");
    row.tabs[0].kind = Kind::Agent;
    row.tabs[0].status = Status::Waiting;
    assert_eq!(row.mark(), Some(Mark::Waits), "waiting for the user comes first");
    row.tabs[1].notice = Some("Build done".into());
    assert_eq!(row.detail(home), "~/Repos/tapa · Build done");
    let mut resting = workspace(&[Status::Idle, Status::Attention]);
    resting.tabs[0].kind = Kind::Agent;
    resting.tabs[1].kind = Kind::Agent;
    assert_eq!(resting.mark(), None);
}

#[test]
fn a_row_looks_the_same_while_only_what_it_does_not_show_changes() {
    let row = workspace(&[Status::Running]);
    let mut later = row.clone();
    later.tabs[0].last_command = Some(("cargo build".into(), Duration::from_secs(9)));
    later.tabs[0].title = Some("vim".into());
    later.trusted = true;
    assert_ne!(
        later, row,
        "what the rows were compared by before, which drew them again"
    );
    assert!(
        later.looks_like(&row),
        "a running command's time, a tab's title and the trust"
    );
    let mut noticed = row.clone();
    noticed.tabs[0].notice = Some("Build done".into());
    assert!(!noticed.looks_like(&row));
    let mut marked = row.clone();
    marked.tabs[0].kind = Kind::Agent;
    assert!(!marked.looks_like(&row), "an agent at work shows its dot");
    let mut counted = row.clone();
    counted.changes = 3;
    assert!(!counted.looks_like(&row));
}

#[test]
fn a_workspace_is_named_after_its_folder() {
    let home = Path::new("/Users/me");
    assert_eq!(folder_name(Path::new("/Users/me/Repos/tapa"), home), "tapa");
    assert_eq!(folder_name(home, home), "~");
    assert_eq!(folder_name(Path::new("/"), home), "/");
}

#[test]
fn paths_in_titles_and_commands_start_from_the_home_folder() {
    let home = Path::new("/Users/me");
    assert_eq!(tilde("cd /Users/me/Library/Caches", home), "cd ~/Library/Caches");
    assert_eq!(tilde("/Users/me", home), "~");
    assert_eq!(tilde("cd /private/tmp/x", home), "cd /tmp/x");
    assert_eq!(tilde("cp /Users/me/a \"/Users/me/b c\"", home), "cp ~/a \"~/b c\"");
    assert_eq!(tilde("ls --dir=/Users/me/x", home), "ls --dir=~/x");
    assert_eq!(
        tilde("ls /Users/meyer /x/Users/me", home),
        "ls /Users/meyer /x/Users/me"
    );
    assert_eq!(tilde("echo hi", home), "echo hi");
    assert_eq!(tilde("ls /Users/me/", Path::new("/Users/me/")), "ls ~/");
    let mut entry = entry();
    entry.title = Some("vim /Users/me/notes.md".into());
    entry.last_command = Some(("cd /Users/me/Library/Caches".into(), Duration::from_millis(5)));
    assert_eq!(entry.heading(home), "vim ~/notes.md");
    assert_eq!(entry.detail(home), "~/Repos/tapa · main · cd ~/Library/Caches · 5 ms");
    entry.title = None;
    entry.folder = "/Users/me/Library/Caches/some/deep/folder".into();
    assert_eq!(entry.heading(home), "~/Library/Caches/some/deep/folder");
    entry.folder = "/opt/homebrew/var/log".into();
    assert_eq!(entry.heading(home), "/opt/homebrew/var/log");
}

#[test]
fn folders_and_durations_read_short() {
    let home = Path::new("/Users/me");
    assert_eq!(short_folder(home, home), "~");
    assert_eq!(short_folder(Path::new("/opt/homebrew/var/log"), home), "…/var/log");
    assert_eq!(duration(Duration::from_millis(850)), "850 ms");
    assert_eq!(duration(Duration::from_secs(7500)), "2 h 5 min");
    let long = format!("cd /{}/end", "x".repeat(100));
    assert_eq!(short_command(&long).chars().count(), 80);
    assert!(short_command(&long).starts_with("cd /x") && short_command(&long).ends_with("x/end"));
    assert_eq!(short_command("ls\nmore"), "ls");
}

#[test]
fn urgency_orders_every_status_and_only_idle_goes_unspoken() {
    let ordered = [
        Status::Idle,
        Status::Ended,
        Status::Succeeded,
        Status::Running,
        Status::Failed,
        Status::Attention,
        Status::Waiting,
    ];
    assert!(ordered.windows(2).all(|pair| pair[0].urgency() < pair[1].urgency()));
    assert!(ordered.iter().all(|s| s.spoken().is_empty() == (*s == Status::Idle)));
}

#[test]
fn a_terminal_whose_program_reports_marks_like_an_agent_but_only_while_working_or_waiting() {
    let mut reporting = Entry {
        reports: true,
        status: Status::Running,
        ..entry()
    };
    assert_eq!(reporting.mark(), Some(Mark::Works));
    reporting.status = Status::Waiting;
    assert_eq!(reporting.mark(), Some(Mark::Waits));
    for status in [Status::Failed, Status::Attention, Status::Ended, Status::Idle] {
        let agent = Entry {
            kind: Kind::Agent,
            status,
            ..entry()
        };
        assert_eq!(agent.mark(), None, "{status:?}");
    }
}

#[test]
fn a_remote_workspace_names_its_machine_and_folder_with_tilde_for_home() {
    let home = Path::new("/Users/me");
    let mut row = workspace(&[]);
    row.remote = Some(Remote {
        account: "sven@evo-1:2222".into(),
        folder: String::new(),
        connection: Connection::Connected,
    });
    assert_eq!(row.detail(home), "ssh://sven@evo-1:2222:~ · main");
    assert_eq!(
        row.spoken(home),
        format!(
            "tapa, ssh://sven@evo-1:2222:~ · main, {}",
            Connection::Connected.spoken()
        )
    );
    let mut other = row.clone();
    if let Some(remote) = other.remote.as_mut() {
        remote.connection = Connection::Failed;
    }
    assert!(!other.looks_like(&row), "the second line shows the connection");
}

#[test]
fn the_home_folders_row_does_not_repeat_the_tilde_of_its_title() {
    let home = Path::new("/Users/me");
    let mut row = workspace(&[]);
    row.base = home.into();
    assert_eq!(row.detail(home), "main");
    row.branch = None;
    assert_eq!(row.detail(home), "");
    assert_eq!(row.spoken(home), "tapa");
}

#[test]
fn short_folders_keep_two_parts_below_home_and_the_last_two_elsewhere() {
    let home = Path::new("/Users/me");
    assert_eq!(short_folder(Path::new("/Users/me/Repos/tapa"), home), "~/Repos/tapa");
    assert_eq!(short_folder(Path::new("/Users/me/a/b/c"), home), "…/b/c");
    assert_eq!(short_folder(Path::new("/opt/x"), home), "/opt/x");
    assert_eq!(short_folder(Path::new("/"), home), "/");
}

#[test]
fn durations_switch_unit_at_each_boundary() {
    assert_eq!(duration(Duration::ZERO), "0 ms");
    assert_eq!(duration(Duration::from_millis(999)), "999 ms");
    assert_eq!(duration(Duration::from_secs(59)), "59 s");
    assert_eq!(duration(Duration::from_secs(60)), "1 min 0 s");
    assert_eq!(duration(Duration::from_secs(3599)), "59 min 59 s");
    assert_eq!(duration(Duration::from_secs(3600)), "1 h 0 min");
}

#[test]
fn a_command_line_of_eighty_characters_stays_whole_and_one_more_is_cut_in_the_middle() {
    let exact = "ä".repeat(80);
    assert_eq!(short_command(&exact), exact);
    let over = format!("{}{}", "a".repeat(40), "b".repeat(41));
    let cut = short_command(&over);
    assert_eq!(cut, format!("{}…{}", "a".repeat(39), "b".repeat(40)));
    assert_eq!(short_command("   git status  "), "git status");
    assert_eq!(short_command(""), "");
}

#[test]
fn progress_is_spoken_with_its_percent_where_there_is_one() {
    assert_eq!(spoken_progress(None), "");
    assert_eq!(spoken_progress(progress(ProgressState::Normal, None)), "in Arbeit");
    assert_eq!(
        spoken_progress(progress(ProgressState::Indeterminate, Some(5))),
        "in Arbeit"
    );
    assert_eq!(
        spoken_progress(progress(ProgressState::Error, Some(30))),
        "Fehler bei 30 %"
    );
    assert_eq!(spoken_progress(progress(ProgressState::Error, None)), "Fehler");
    assert_eq!(
        spoken_progress(progress(ProgressState::Paused, Some(70))),
        "angehalten bei 70 %"
    );
    assert_eq!(spoken_progress(progress(ProgressState::Paused, None)), "angehalten");
}

#[test]
fn tilde_replaces_every_home_path_but_leaves_a_root_home_alone() {
    let home = Path::new("/Users/me");
    assert_eq!(
        tilde("PATH=/Users/me/bin:/Users/me/.cargo/bin", home),
        "PATH=~/bin:~/.cargo/bin"
    );
    assert_eq!(tilde("(/Users/me)", home), "(~)");
    assert_eq!(tilde("'/Users/me'", home), "'~'");
    assert_eq!(
        tilde("ls /private/var/log /Users/me", Path::new("/")),
        "ls /var/log /Users/me"
    );
}
