//! The host with the real language servers on real projects, as an agent without the app has them (docs/phase-44.md, E643):
//! `REAL_PROJECTS='<folder>|<file>|<line>|<symbol>;…' REAL_TOOLS=<folder> cargo test -p ide-server-code --test
//! real_projects -- --ignored --nocapture`. The projects count as trusted.

#![expect(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    reason = "test helpers, which the allow-*-in-tests settings miss"
)]

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, Instant};

use ide_agent_core::language::{At, Cancellation, LanguageError, LanguageTools, Reply};
use ide_process::Supervisor;
use ide_process::shell_env::{capture, user_shell};
use ide_server_code::{Host, Surroundings, Tools};

struct Real(Vec<(String, String)>);

impl Surroundings for Real {
    fn trusts(&self, _: &Path) -> bool {
        true
    }
    fn app_has(&self, _: &Path) -> bool {
        false
    }
    fn environment(&self) -> Vec<(String, String)> {
        self.0.clone()
    }
    fn installed(&self) -> PathBuf {
        std::env::var_os("REAL_TOOLS").map_or_else(ide_lsp::default_tools, PathBuf::from)
    }
}

/// Asks until the server is done indexing, as an agent does that is told to try again.
fn asked<T: Send + 'static>(what: &str, tools: &Tools, ask: impl Fn(Reply<T>)) -> T {
    let since = Instant::now();
    loop {
        let (tell, heard) = std::sync::mpsc::channel();
        ask(Box::new(move |answer| tell.send(answer).unwrap_or_default()));
        match heard.recv().expect("an answer") {
            Ok(answer) => {
                println!(
                    "  {what} after {:.1} s, notes {:?}",
                    since.elapsed().as_secs_f32(),
                    tools.notes()
                );
                return answer;
            }
            Err(LanguageError::Failed(why)) if why.contains("again") && since.elapsed() < Duration::from_secs(600) => {
                std::thread::sleep(Duration::from_secs(2));
            }
            Err(why) => panic!("{what}: {why:?}"),
        }
    }
}

/// What the processes below this one hold, in megabytes.
fn held() -> u64 {
    let told = std::process::Command::new("ps")
        .args(["-axo", "pid=,ppid=,rss="])
        .output()
        .unwrap();
    let rows: Vec<[u64; 3]> = String::from_utf8_lossy(&told.stdout)
        .lines()
        .filter_map(|line| {
            let row: Vec<u64> = line.split_whitespace().filter_map(|word| word.parse().ok()).collect();
            row.try_into().ok()
        })
        .collect();
    let mut below = vec![u64::from(std::process::id())];
    let mut sum = 0;
    while let Some(parent) = below.pop() {
        for [pid, _, rss] in rows.iter().filter(|[_, above, _]| *above == parent) {
            below.push(*pid);
            sum += rss;
        }
    }
    sum / 1024
}

#[test]
#[ignore = "needs real projects and language servers"]
fn an_agent_reads_real_projects_without_the_app() {
    let supervisor = Supervisor::new();
    let home = std::env::temp_dir();
    let environment = capture(&supervisor, &user_shell(), &home, Duration::from_secs(30)).expect("an environment");
    let named = std::env::var("REAL_PROJECTS").expect("REAL_PROJECTS names them");
    for project in named.split(';') {
        let [folder, file, line, symbol] = project.split('|').collect::<Vec<_>>().try_into().expect("four parts");
        let host: Arc<Host> = Host::new(&supervisor, Real(environment.clone()));
        let folder = PathBuf::from(folder);
        println!("{}", folder.display());
        let at = || At {
            path: folder.join(file),
            line: line.parse().expect("a line"),
            symbol: Some(symbol.into()),
            occurrence: 1,
        };
        let tools = host
            .tools(&folder, &folder, &Cancellation::new())
            .expect("no app has it");
        let found = asked("definition", &tools, |reply| {
            tools.definition(at(), tools.over(), reply)
        });
        println!("  {:?}", found.first());
        let names_it = |path: &Path, line: u32| {
            let text = std::fs::read_to_string(path).expect("a file");
            let line = text.lines().nth(usize::try_from(line).unwrap() - 1);
            line.is_some_and(|line| line.contains(symbol))
        };
        assert!(found.iter().any(|place| names_it(&place.path, place.line)));
        let used = asked("references", &tools, |reply| {
            tools.references(at(), tools.over(), reply)
        });
        assert!(!used.is_empty());
        println!("  used at {} places", used.len());
        let problems = asked("problems", &tools, |reply| {
            tools.problems(Some(folder.join(file)), tools.over(), reply);
        });
        println!("  {} problems; {:?} hold {} MB", problems.len(), host.running(), held());
        drop(tools);
        let since = Instant::now();
        host.hand_over(1, &folder);
        assert!(host.running().is_empty(), "it gives way to the app");
        println!(
            "  gave way after {:.1} s; {} MB left",
            since.elapsed().as_secs_f32(),
            held()
        );
    }
}
