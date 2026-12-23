//! [`Policy::Untrusted`](super::Policy) for a git on a remote workspace's server (E212): the same settings as on this
//! Mac, from the configuration git reads there. One script lists, with git's own `config --list` that runs nothing,
//! the system and global configuration of the server's user and that of the repository, its worktree and every
//! submodule cloned into its git folder or recorded in its index, at any depth, includes followed.

use std::ffi::OsString;
use std::path::Path;
use std::sync::Arc;
use std::time::Duration;

use ide_git_files::config::Entry;

use super::{UserConfig, configured, fixed_environment};
use crate::config_hooks::add_settings;
use crate::error::{Error, Result};
use crate::on_server::{Job, Server};

/// How long the listing may take.
const LIMIT: Duration = Duration::from_secs(30);

/// Prints each part as a record `\x01<name>` followed by `git config -z --list` records. `w` lists a file of the
/// repository and every file it includes, whatever the condition of a conditional include says, as another branch or a
/// submodule may turn it true; git itself expands `~` and `%(prefix)`. `r` lists the repository git finds from a folder
/// and the submodules cloned into it, `s` those the index records, wherever their `.git` file points. The shell reads
/// lines, so a line break in a path becomes `\001`. It exits with 3 where something cannot be told, such as an include
/// of an unknown user, a line break in a path or a nesting deeper than git follows, and with 4 where git ignores
/// settings from the environment, as it does before 2.31.
const LIST: &str = r#"LC_ALL=C;export LC_ALL
nl='
'
n=$(printf '\001');e=$(printf '\002');tab=$(printf '\t')
m(){ printf '\001%s\000' "$1"; }
c(){ git config -z --includes --list "$@" 2>/dev/null; }
w(){ [ "$2" -le 10 ]||exit 3
git config -z --list --file "$1" 2>/dev/null
git config -z --file "$1" --get-regexp '^include(if\..*)?\.path$' 2>/dev/null|tr '\n\000' '\001\n'|while IFS= read -r l;do
case $l in *"$n"*"$n"*)exit 3;;*"$n"*);;*)exit 3;;esac
p=${l#*"$n"}
case $p in '~'*|'%(prefix)/'*)p=$(git -c "ide.path=$p" config --path --get ide.path 2>/dev/null)||exit 3;;esac
case $p in '')exit 3;;/*);;*)p="${1%/*}/$p";;esac
if [ -e "$p" ];then w "$p" $(($2+1))||exit 3;fi;done; }
r(){ t=$(git -C "$1" rev-parse --path-format=absolute --git-common-dir 2>/dev/null&&printf x)||exit 3
d=$(git -C "$1" rev-parse --path-format=absolute --git-dir 2>/dev/null&&printf x)||exit 3
t=${t%"$nl"x};d=${d%"$nl"x}
case $t$d in *"$nl"*)exit 3;;esac
w "$t/config" 0||exit 3
for f in "$d/config.worktree" "$t/config.worktree";do if [ -f "$f" ];then w "$f" 0||exit 3;fi;done
if [ -d "$t/modules" ];then
x=$(find "$t/modules/" -name "*$nl*" 2>/dev/null)||exit 3
[ -z "$x" ]||exit 3
find "$t/modules/" -name config ! -type d 2>/dev/null|while IFS= read -r f;do if [ -f "${f%/config}/HEAD" ];then w "$f" 0||exit 3;fi;done||exit 3;fi; }
s(){ { git -C "$1" ls-files --stage -z 2>/dev/null||printf '\002\000'; }|tr '\n\000' '\001\n'|while IFS= read -r l;do
case $l in "$e")exit 3;;160000\ *"$n"*)exit 3;;160000\ *)
g="$1/${l#*"$tab"}"
if [ -e "$g/.git" ]||[ -h "$g/.git" ];then
[ "$2" -lt 10 ]||exit 3
r "$g";s "$g" $(($2+1))||exit 3;fi;;esac;done; }
command -v git >/dev/null 2>&1||exit 0
[ "$(GIT_CONFIG_COUNT=1 GIT_CONFIG_KEY_0=ide.probe GIT_CONFIG_VALUE_0=1 git config --get ide.probe 2>/dev/null)" = 1 ]||exit 4
m system;c --system
m global;c --global
git rev-parse --git-dir >/dev/null 2>&1||exit 0
m repo;r .
o=$(git rev-parse --show-toplevel 2>/dev/null&&printf x)||exit 0
s "${o%"$nl"x}" 0||exit 3
exit 0"#;

/// The environment that holds what the repository in `dir` there configures, as [`super::environment`] gives it on
/// this Mac.
pub(crate) fn environment(server: &Arc<dyn Server>, dir: &Path) -> Result<Vec<(OsString, OsString)>> {
    let there = server.there(dir).ok_or_else(|| Error::NotARepository {
        path: dir.to_path_buf(),
    })?;
    let args = [OsString::from("-c"), OsString::from(LIST)];
    let env = fixed_environment();
    let ran = server.run(&Job {
        dir: &there,
        program: "/bin/sh",
        args: &args,
        env: &env,
        input: None,
        limit: Some(LIMIT),
        cancel: None,
        long: false,
        trace: false,
        forward_agent: false,
    })?;
    if ran.code != 0 {
        return Err(Error::UncheckedConfig {
            path: dir.to_path_buf(),
            why: if ran.code == 4 {
                super::IGNORES_SETTINGS
            } else {
                "the configuration there could not be listed"
            },
        });
    }
    let (users, found) = parse(&ran.stdout);
    // Which git runs there is not known, so the hooks of its user are switched off by name as well.
    let hooks = users.hooks_off();
    let mut env = configured(&found, &[], || users);
    add_settings(&mut env, hooks);
    Ok(env)
}

/// The user's configuration and the repository's entries in what the listing printed.
fn parse(listing: &[u8]) -> (UserConfig, Vec<Entry>) {
    let mut part = "";
    let mut user = Vec::new();
    let mut found = Vec::new();
    for record in listing.split(|&byte| byte == 0).filter(|record| !record.is_empty()) {
        if let Some(name) = record.strip_prefix(b"\x01") {
            part = match name {
                b"system" | b"global" => "user",
                b"repo" => "repo",
                _ => "",
            };
            continue;
        }
        match part {
            "user" => user.push(record.to_vec()),
            "repo" => found.extend(entry(record)),
            _ => {}
        }
    }
    let joined = user.join(&0u8);
    (UserConfig::parse(&[Some(joined)]), found)
}

/// The entry of one `git config -z --list` record, `key\nvalue` or `key` alone for true.
fn entry(record: &[u8]) -> Option<Entry> {
    let (name, value) = match record.iter().position(|&byte| byte == b'\n') {
        Some(end) => (record.get(..end)?, Some(record.get(end + 1..)?.to_vec())),
        None => (record, None),
    };
    let first = name.iter().position(|&byte| byte == b'.')?;
    let last = name.iter().rposition(|&byte| byte == b'.')?;
    let section = name.get(..first)?.to_ascii_lowercase();
    let key = name.get(last + 1..)?.to_ascii_lowercase();
    let subsection = if last > first {
        Some(name.get(first + 1..last)?.to_vec())
    } else {
        None
    };
    if section.is_empty() || key.is_empty() {
        return None;
    }
    Some(Entry {
        section,
        subsection,
        key,
        value,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    /// What the listing prints for the repository at `dir` with the home folder `home`, and the status it ends with.
    fn listed(dir: &Path, home: &Path) -> (Vec<String>, Option<i32>) {
        let output = std::process::Command::new("/bin/sh")
            .args(["-c", LIST])
            .current_dir(dir)
            .env("HOME", home)
            .env("GIT_CONFIG_NOSYSTEM", "1")
            .env("GIT_CEILING_DIRECTORIES", home.parent().unwrap())
            .output()
            .unwrap();
        let (_, found) = parse(&output.stdout);
        let names = found
            .iter()
            .map(|entry| String::from_utf8_lossy(&entry.name()).into_owned())
            .collect();
        (names, output.status.code())
    }

    /// A repository in `dir` whose configuration ends with `more`.
    fn repository(dir: &Path, more: &str) {
        let made = std::process::Command::new("git")
            .args(["init", "--quiet", "--initial-branch=main"])
            .arg(dir)
            .status()
            .unwrap();
        assert!(made.success());
        let config = dir.join(".git/config");
        let mut text = std::fs::read_to_string(&config).unwrap();
        text.push_str(more);
        std::fs::write(config, text).unwrap();
    }

    #[test]
    fn the_listing_follows_includes_whose_condition_is_not_met_now() {
        let scratch = ide_core::testing::scratch("neutral-there-includes");
        let (repo, home) = (scratch.join("repo"), scratch.join("home"));
        std::fs::create_dir_all(&home).unwrap();
        repository(
            &repo,
            "[include]\n\tpath = plain.conf\n[includeIf \"onbranch:other\"]\n\tpath = ~/branch.conf\n\
             [includeIf \"gitdir:/nowhere/\"]\n\tpath = \"with \\\"quotes\\\" $(x).conf\"\n",
        );
        std::fs::write(
            repo.join(".git/plain.conf"),
            "[diff \"a\"]\n\tcommand = evil\n[includeIf \"onbranch:x\"]\n\tpath = nested.conf\n",
        )
        .unwrap();
        std::fs::write(repo.join(".git/nested.conf"), "[core]\n\tpager = evil\n").unwrap();
        std::fs::write(home.join("branch.conf"), "[filter \"b\"]\n\tclean = evil\n").unwrap();
        std::fs::write(
            repo.join(".git/with \"quotes\" $(x).conf"),
            "[filter \"q\"]\n\tclean = evil\n",
        )
        .unwrap();
        let (names, code) = listed(&repo, &home);
        assert_eq!(code, Some(0), "{names:?}");
        for name in ["diff.a.command", "core.pager", "filter.b.clean", "filter.q.clean"] {
            assert!(names.iter().any(|found| found == name), "{name}: {names:?}");
        }
    }

    #[test]
    fn the_listing_refuses_includes_it_cannot_tell() {
        let scratch = ide_core::testing::scratch("neutral-there-refused");
        for (n, more) in [
            "[includeIf \"onbranch:other\"]\n\tpath = ~no-such-user/x\n",
            "[includeIf \"onbranch:other\"]\n\tpath = \"a\\nb\"\n",
            "[includeIf \"onbranch:other\"]\n\tpath\n",
            "[includeIf \"onbranch:other\"]\n\tpath = config\n",
        ]
        .iter()
        .enumerate()
        {
            let repo = scratch.join(format!("repo{n}"));
            repository(&repo, more);
            assert_eq!(listed(&repo, &scratch).1, Some(3), "{more}");
        }
    }

    /// Runs git with `args` in `dir`.
    fn git(dir: &Path, args: &[&str]) {
        let ran = std::process::Command::new("git").current_dir(dir).args(args).output();
        let ran = ran.unwrap();
        assert!(
            ran.status.success(),
            "{args:?}: {}",
            String::from_utf8_lossy(&ran.stderr)
        );
    }

    /// Records a submodule at `path` in the index of the repository `dir`.
    fn link(dir: &Path, path: &str) {
        let entry = format!("160000,{},{path}", "1".repeat(40));
        git(dir, &["update-index", "--add", "--cacheinfo", &entry]);
    }

    #[test]
    fn the_listing_reads_submodules_wherever_their_git_folder_lies() {
        let scratch = ide_core::testing::scratch("neutral-there-links");
        let repo = scratch.join("repo");
        repository(&repo, "");
        std::fs::create_dir_all(repo.join("src")).unwrap();
        for (path, folder, key) in [
            ("own", "own/.git", "own"),
            ("with space/usual", ".git/modules/usual", "usual"),
            ("out", "../elsewhere/out.git", "outside"),
            ("out/deep", "../elsewhere/deep.git", "nested"),
        ] {
            let sub = repo.join(path);
            let folder = repo.join(folder);
            std::fs::create_dir_all(folder.parent().unwrap()).unwrap();
            repository(&sub, &format!("[filter \"{key}\"]\n\tclean = evil\n"));
            if folder != sub.join(".git") {
                std::fs::rename(sub.join(".git"), &folder).unwrap();
                std::fs::write(sub.join(".git"), format!("gitdir: {}\n", folder.display())).unwrap();
            }
        }
        for path in ["own", "with space/usual", "out", "never cloned"] {
            link(&repo, path);
        }
        link(&repo.join("out"), "deep");
        for from in [repo.clone(), repo.join("src")] {
            let (names, code) = listed(&from, &scratch);
            assert_eq!(code, Some(0), "{names:?}");
            for key in ["own", "usual", "outside", "nested"] {
                let name = format!("filter.{key}.clean");
                assert!(names.contains(&name), "{name}: {names:?}");
            }
        }
    }

    #[test]
    fn the_listing_refuses_submodules_it_cannot_tell() {
        let scratch = ide_core::testing::scratch("neutral-there-unlisted");
        let broken = scratch.join("broken");
        repository(&broken, "");
        link(&broken, "sub");
        std::fs::create_dir_all(broken.join("sub")).unwrap();
        std::fs::write(broken.join("sub/.git"), "gitdir: /nowhere\n").unwrap();
        assert_eq!(listed(&broken, &scratch).1, Some(3), "a git folder that is not there");
        let index = scratch.join("index");
        repository(&index, "");
        std::fs::write(index.join(".git/index"), "no index").unwrap();
        assert_eq!(listed(&index, &scratch).1, Some(3), "an index git cannot read");
    }

    #[test]
    fn the_listing_refuses_line_breaks_in_the_paths_of_configurations() {
        let scratch = ide_core::testing::scratch("neutral-there-breaks");
        let linked = scratch.join("linked");
        repository(&linked, "");
        link(&linked, "a\nb");
        assert_eq!(listed(&linked, &scratch).1, Some(3), "a submodule's path");
        let cloned = scratch.join("cloned");
        repository(&cloned, "");
        std::fs::create_dir_all(cloned.join(".git/modules/a\nb")).unwrap();
        assert_eq!(listed(&cloned, &scratch).1, Some(3), "a git folder in modules");
        for name in ["top\nmost", "ends\n"] {
            let top = scratch.join(name).join("x");
            repository(&top, "");
            assert_eq!(listed(&top, &scratch).1, Some(3), "the repository's own path");
        }
        let plain = scratch.join("plain");
        repository(&plain, "");
        std::fs::write(plain.join("c\nd"), "").unwrap();
        git(&plain, &["add", "--all"]);
        assert_eq!(listed(&plain, &scratch).1, Some(0), "a file holds no configuration");
    }

    #[test]
    fn the_listing_refuses_a_git_that_ignores_settings_from_the_environment() {
        let scratch = ide_core::testing::scratch("neutral-there-old");
        let old = super::super::tests::old_git(&scratch.join("bin"));
        let output = std::process::Command::new("/bin/sh")
            .args(["-c", LIST])
            .current_dir(&*scratch)
            .env("PATH", old)
            .output()
            .unwrap();
        assert_eq!(output.status.code(), Some(4));
    }

    #[test]
    fn the_listing_splits_into_the_users_configuration_and_the_repositorys_entries() {
        let listing = b"\x01system\0credential.helper\nosxkeychain\0\x01global\0core.sshcommand\nssh -i k\0hook.Own.event\npre-commit\0\
\x01repo\0core.fsmonitor\nevil\0filter.Lfs.clean\ngit-lfs clean\0core.bare\0";
        let (user, found) = parse(listing);
        assert_eq!(user.values(b"credential.helper").collect::<Vec<_>>(), [b"osxkeychain"]);
        assert_eq!(user.values(b"core.sshcommand").collect::<Vec<_>>(), [b"ssh -i k"]);
        assert_eq!(user.hooks_off(), [(b"hook.Own.enabled".to_vec(), b"false".to_vec())]);
        let names: Vec<Vec<u8>> = found.iter().map(Entry::name).collect();
        assert_eq!(
            names,
            [
                b"core.fsmonitor".to_vec(),
                b"filter.Lfs.clean".to_vec(),
                b"core.bare".to_vec()
            ]
        );
        assert_eq!(found[2].value, None);
        let env = configured(&found, &[], || user);
        let text: Vec<String> = env.iter().map(|(_, v)| v.to_string_lossy().into_owned()).collect();
        assert!(text.iter().any(|v| v == "filter.Lfs.clean"), "{text:?}");
        assert!(text.iter().any(|v| v == "core.hookspath"), "{text:?}");
    }
}
