//! The scripts that run there in `/bin/sh`: the probe, the listing and the archive of files. They hold no content of
//! their own beyond quoted names; a job's input travels beside it as a base64 here-document (`channel`).

/// The exit code of a script whose folder there is gone.
pub(crate) const NO_FOLDER: i32 = 4;
pub(crate) const NO_LIST: i32 = 3;

pub(crate) use ide_core::shell_quote::quote;

/// A `cd` into `folder` there, as the user typed it: empty or `~` for the home folder, `~/…` below it, otherwise as it
/// is, relative ones from the home folder; where it is gone the script ends with `NO_FOLDER`.
pub(crate) fn cd(folder: &str) -> String {
    cd_or(folder, &format!("exit {NO_FOLDER}"))
}

fn cd_or(folder: &str, otherwise: &str) -> String {
    let trimmed = folder.trim_end_matches('/');
    let target = if folder.is_empty() || trimmed == "~" {
        "\"$HOME\"".to_string()
    } else if trimmed.is_empty() {
        "/".to_string()
    } else if let Some(rest) = trimmed.strip_prefix("~/") {
        format!("\"$HOME\"/{}", quote(rest))
    } else {
        quote(trimmed)
    };
    format!("cd \"$HOME\" 2>/dev/null;cd -- {target} 2>/dev/null||{{ {otherwise}; }}")
}

/// What the probe asks: the home folder, the folder there with its links resolved, the system and processor, how `stat`
/// speaks, the programs a copy needs and the `PATH` of the user's login shell, which later channels keep.
pub(crate) fn probe(folder: &str) -> String {
    let mut script = String::from(concat!(
        r#"p=$("${SHELL:-/bin/sh}" -lc 'printf %s "$PATH"' </dev/null 2>/dev/null);"#,
        r#"[ -n "$p" ]&&PATH=$p:$PATH;export PATH;printf 'path=%s\n' "$PATH";"#,
        r#"printf 'home=%s\n' "$HOME";printf 'system=%s\n' "$(uname -s)";printf 'machine=%s\n' "$(uname -m)";"#,
        "if stat --version 2>/dev/null|grep -q GNU;then ",
        "case $(stat -c %.9Z / 2>/dev/null) in *.?????????) echo stat=gnu-fine;; *) echo stat=gnu;; esac;",
        "elif stat -c %i / >/dev/null 2>&1;then echo stat=busybox;else echo stat=bsd;fi;",
        "for c in git tar find xargs setsid perl sha256sum shasum;do command -v $c >/dev/null 2>&1&&echo has=$c;done;",
    ));
    script.push_str(&cd_or(folder, "echo folder=;exit 0"));
    script.push_str(";printf 'folder=%s\\n' \"$(pwd -P)\"");
    script
}

/// How `stat` there speaks.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Flavour {
    #[default]
    Gnu,
    /// GNU coreutils whose `stat` gives the change time to the nanosecond.
    GnuFine,
    /// BusyBox, which takes GNU's format with fewer options.
    BusyBox,
    /// The BSDs and macOS.
    Bsd,
}

impl Flavour {
    /// `stat` printing inode, change time in seconds (with their fraction where `fine`), size, mode and the name
    /// given, one line per file, without following links.
    fn stat(self) -> &'static str {
        match self {
            // %f is the raw mode in hex.
            Flavour::Gnu | Flavour::BusyBox => "stat -c '%i %Z %s %f %n' --",
            Flavour::GnuFine => "stat -c '%i %.9Z %s %f %n' --",
            // %Op is the raw mode in octal, %Fc the change time with nanoseconds.
            Flavour::Bsd => "stat -f '%i %Fc %z %Op %N' --",
        }
    }

    /// `stat` printing inode, time of the last write, size and mode, which moving a file or folder leaves as they are.
    fn lasting(self) -> &'static str {
        match self {
            Flavour::Gnu | Flavour::BusyBox => "stat -c '%i %Y %s %f' --",
            Flavour::GnuFine => "stat -c '%i %.9Y %s %f' --",
            Flavour::Bsd => "stat -f '%i %Fm %z %Op' --",
        }
    }

    /// The base of the mode field `stat` prints.
    pub(crate) fn mode_radix(self) -> u32 {
        match self {
            Flavour::Gnu | Flavour::GnuFine | Flavour::BusyBox => 16,
            Flavour::Bsd => 8,
        }
    }
}

/// How the files there are found.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Listing {
    /// `find`, with no program of the project's: before the user lets the workspace run anything there, as Git would
    /// run what `.git/config` names (`core.fsmonitor`).
    #[default]
    Find,
    /// `git ls-files -co --exclude-standard`, once the user lets it run there.
    Git,
}

/// The names `find` leaves out: Git's folder, and in `node_modules` all but `package.json` and type declarations.
const FIND: &str = concat!(
    "find . -name .git -prune -o -path '*/node_modules/*' ! -type d ! -name package.json ! -name '*.d.ts' ",
    "-o \\( -type f -o -type l \\) -print0"
);

/// The type declarations and package files in `node_modules`, which Git ignores and TypeScript needs.
const MODULES: &str = concat!(
    "find . -name .git -prune -o -path '*/node_modules/*' \\( -name package.json -o -name '*.d.ts' \\) ",
    "\\( -type f -o -type l \\) -print0"
);

/// What ends a listing whose `stat` lines are all there; no name can hold its NUL.
pub(crate) const WHOLE: &[u8] = b"\0whole\n";

/// The `stat` lines of the names in the file `names`, then `WHOLE` unless `stat` or a write failed for another reason
/// than a name that is gone. Through `cat`, as the `stat` of the BSDs does not say when its output could not be
/// written.
fn stat_lines(names: &str, flavour: Flavour) -> String {
    format!(
        "{{ LC_ALL=C xargs -0 {stat} <{names} 2>\"$D/x\";echo $? >\"$D/c\";}}|cat&&\
         {{ [ \"$(cat \"$D/c\")\" = 0 ]||{{ [ -s \"$D/x\" ]&&{gone};}};}}&&printf '\\000whole\\n';rm -f \"$D/x\" \"$D/c\"",
        stat = flavour.stat(),
        gone = only_says(&["No such file", "Not a directory"]),
    )
}

/// Whether every line of the errors in `$D/x` holds one of `reasons`.
fn only_says(reasons: &[&str]) -> String {
    let reasons: String = reasons.iter().map(|reason| format!(" -e {}", quote(reason))).collect();
    format!("{{ LC_ALL=C grep -v{reasons} \"$D/x\" >/dev/null;[ $? = 1 ];}}")
}

/// The listing of `folder` there: a line `lock` while Git holds its index, `partial` where the names are not all
/// there, as `find` met a folder it could not read, then `list <n>` and `n` bytes of names separated by NUL, then what
/// `stat_lines` prints of them.
pub(crate) fn listing(folder: &str, listing: Listing, flavour: Flavour) -> String {
    let names = match listing {
        Listing::Find => format!("{FIND} >\"$D/n\" 2>/dev/null||printf 'partial\\n'"),
        Listing::Git => format!(
            "git -c core.fsmonitor=false ls-files -z -co --exclude-standard >\"$D/n\" 2>/dev/null||exit {NO_LIST};\
             LC_ALL=C {MODULES} >>\"$D/n\" 2>\"$D/x\"||{{ [ -s \"$D/x\" ]&&{passed_over};}}||printf 'partial\\n'",
            passed_over = only_says(&["Permission denied", "No such file", "Not a directory"]),
        ),
    };
    format!(
        "{cd};printf 'now %s\\n' \"$(date +%s)\";[ -e .git/index.lock ]&&printf 'lock\\n';{names};printf 'list %s\\n' $(($(wc -c <\"$D/n\")));\
         cat \"$D/n\"||exit {NO_LIST};{stats};rm -f \"$D/n\";exit 0",
        cd = cd(folder),
        stats = stat_lines("\"$D/n\"", flavour),
    )
}

/// The archive of the files the job's input names, NUL-separated and each starting with `./`: plain tar, links as
/// links, without macOS's metadata files. Names gone meanwhile are left out.
pub(crate) fn archive(folder: &str) -> String {
    format!(
        "{};COPYFILE_DISABLE=1 xargs -0 tar -cf - <\"$D/i\" 2>/dev/null;exit 0",
        cd(folder)
    )
}

/// The listing of just the names the job's input holds, NUL-separated and each starting with `./`, in the form of
/// `listing`.
pub(crate) fn listing_of_input(folder: &str, flavour: Flavour) -> String {
    format!(
        "{};printf 'now %s\\n' \"$(date +%s)\";printf 'list %s\\n' $(($(wc -c <\"$D/i\")));cat \"$D/i\"||exit {NO_LIST};{};exit 0",
        cd(folder),
        stat_lines("\"$D/i\"", flavour),
    )
}

/// The exit code of a script that met a link pointing in a circle.
pub(crate) const LINK_LOOP: i32 = 9;
/// The exit code of a write whose path there is no regular file.
pub(crate) const NOT_A_FILE: i32 = 10;
/// The exit code of a script whose change the server refused; what it said follows on standard error.
pub(crate) const REFUSED: i32 = 11;
/// The exit code of a script that would replace something that is there already.
pub(crate) const EXISTS: i32 = 12;
/// The exit code of a script whose path there is gone.
pub(crate) const GONE: i32 = 13;

/// The exit code of a script that found something else than it was sent for at its path.
pub(crate) const OTHER: i32 = 14;

/// The function `h` that prints the SHA-256 of a file in hex, with whichever program the machine has.
const CHECKSUM: &str = "if command -v sha256sum >/dev/null 2>&1;then h(){ sha256sum <\"$1\"|cut -c1-64;};\
                        else h(){ shasum -a 256 <\"$1\"|cut -c1-64;};fi";

/// Ends the script before it changes anything where the job's input does not have the checksum `$N`; a machine without
/// a program for checksums goes on.
const WHOLE_INPUT: &str =
    "c=$(h \"$D/i\");[ -z \"$c\" ]||[ \"$c\" = \"$N\" ]||{ echo 'the content did not arrive whole' >&2;exit 11;}";

/// The function `w` that writes the job's input over the file `$f` in place, whose old content goes back where that
/// fails, as on a full volume.
const IN_PLACE: &str = "w(){ cat \"$f\" >\"$D/b\"||{ rm -f \"$D/b\";exit 11;};\
                        cat \"$D/i\" >\"$f\"||{ cat \"$D/b\" >\"$f\" 2>/dev/null;rm -f \"$D/b\";exit 11;};rm -f \"$D/b\";}";

/// What a script that changed `path` there prints last: the time there, the path, and its `stat` line.
fn report(path: &str, flavour: Flavour) -> String {
    format!(
        "printf 'now %s\\n' \"$(date +%s)\";printf 'at %s\\n' {path};{} {path} 2>/dev/null;exit 0",
        flavour.stat()
    )
}

/// Follows the links from `$f` to the file at their end, which `$f` names afterwards.
const FOLLOW: &str = "n=0\nwhile [ -h \"$f\" ];do l=$(readlink \"$f\")||exit 9;\
                      case $l in /*) f=$l;; *) case $f in */*) f=${f%/*}/$l;; *) f=$l;; esac;; esac;\
                      n=$((n+1));[ $n -gt 40 ]&&exit 9;done";

/// What the file `rel` of `folder` there holds, after its links: `sum` and the checksum, empty where there is none,
/// then what `report` says of it; for a write whose answer was lost.
pub(crate) fn check(folder: &str, rel: &str, flavour: Flavour) -> String {
    format!(
        "{cd};{CHECKSUM}\nf={rel};{FOLLOW}\no=;[ -f \"$f\" ]&&o=$(h \"$f\");printf 'sum %s\\n' \"$o\"\n{report}",
        cd = cd(folder),
        rel = quote(rel),
        report = report("\"$f\"", flavour),
    )
}

/// The write of the job's input as the file `rel` of `folder` there. The file's links are followed to their end; a file
/// that already holds the bytes whose checksum is `new` counts as written, which settles a write whose answer was lost;
/// one that holds neither them nor the bytes `expected` sums to stays and the script prints `changed`. Otherwise the
/// bytes go to a file beside it named after their checksum, which takes the mode, group and times of the old one, and
/// is renamed over it, so an abort at any step leaves the old content or the new one. A file with further hard links or
/// of another owner is written in place, as a save on this Mac does. Input that did not arrive whole changes nothing.
/// It prints `same`, `written` or `changed`, then what `report` says of the file.
pub(crate) fn write(folder: &str, rel: &str, expected: Option<&str>, new: &str, flavour: Flavour) -> String {
    format!(
        "{cd};{CHECKSUM}\n{IN_PLACE}\n\
         f={rel};E={expected};N={new}\n{FOLLOW}\n\
         o=;if [ -e \"$f\" ];then [ -f \"$f\" ]||exit {NOT_A_FILE};o=$(h \"$f\");fi\n\
         if [ \"$o\" = \"$N\" ];then printf 'same\\n'\n\
         elif [ -n \"$E\" ]&&[ \"$o\" != \"$E\" ];then printf 'changed\\n';exit 0\n\
         else\n\
         {WHOLE_INPUT}\n\
         case $f in */*) d=${{f%/*}};b=${{f##*/}};; *) d=.;b=$f;; esac\n\
         t=\"$d/.$b.$(printf %.12s \"$N\").tmp\";s=\n\
         [ -e \"$f\" ]&&s=$(ls -ldn \"$f\"|awk '{{print $2\" \"$3\" \"$4}}')\n\
         set -- $s\n\
         if [ -n \"$s\" ]&&{{ [ \"$1\" != 1 ]||[ \"$2\" != \"$(id -u)\" ];}};then w\n\
         else\n\
         rm -f \"$t\"\n\
         if [ -n \"$s\" ];then cp -p \"$f\" \"$t\"||exit {REFUSED};\
         if [ \"$(ls -ldn \"$t\"|awk '{{print $4}}')\" != \"$3\" ];then rm -f \"$t\";w;t=;fi\n\
         else : >\"$t\"||exit {REFUSED};fi\n\
         if [ -n \"$t\" ];then cat \"$D/i\" >\"$t\"||{{ rm -f \"$t\";exit {REFUSED};}};\
         mv -f \"$t\" \"$f\"||{{ rm -f \"$t\";exit {REFUSED};}};fi\n\
         fi\n\
         printf 'written\\n'\n\
         fi\n\
         {report}",
        cd = cd(folder),
        rel = quote(rel),
        expected = quote(expected.unwrap_or_default()),
        new = quote(new),
        report = report("\"$f\"", flavour),
    )
}

/// Makes `rel` of `folder` there: a file holding the job's input, whose checksum is `sum`, which appears whole, or a
/// folder for `None`; `EXISTS` where something has that name.
pub(crate) fn create(folder: &str, rel: &str, sum: Option<&str>, flavour: Flavour) -> String {
    let make = if let Some(sum) = sum {
        // A hard link to a whole file never replaces another one, unlike a rename; without hard links a rename does.
        format!(
            "{CHECKSUM}\nN={sum}\n{WHOLE_INPUT}\nt=\"$p.$$.tmp\";cat \"$D/i\" >\"$t\"||{{ rm -f \"$t\";exit {REFUSED};}}\n\
             if ln \"$t\" \"$p\" 2>/dev/null;then rm -f \"$t\";\
             elif [ -e \"$p\" ]||[ -h \"$p\" ];then rm -f \"$t\";exit {EXISTS};\
             else mv -f \"$t\" \"$p\"||{{ rm -f \"$t\";exit {REFUSED};}};fi",
            sum = quote(sum),
        )
    } else {
        format!("mkdir -- \"$p\"||exit {REFUSED}")
    };
    format!(
        "{cd};p={rel}\nif [ -e \"$p\" ]||[ -h \"$p\" ];then exit {EXISTS};fi\n{make}\n{report}",
        cd = cd(folder),
        rel = quote(rel),
        report = report("\"$p\"", flavour),
    )
}

/// What lies at `rel` of `folder` there, as the line of [`Flavour::lasting`]; `GONE` where nothing does.
pub(crate) fn identify(folder: &str, rel: &str, flavour: Flavour) -> String {
    format!(
        "{cd};p={rel}\n[ -e \"$p\" ]||[ -h \"$p\" ]||exit {GONE}\n{lasting} \"$p\"||exit {REFUSED};exit 0",
        cd = cd(folder),
        rel = quote(rel),
        lasting = flavour.lasting(),
    )
}

/// Ends with 0 where `rel` of `folder` there is a folder with nothing in it, else with `OTHER`.
pub(crate) fn is_empty_folder(folder: &str, rel: &str) -> String {
    format!(
        "{cd};p={rel}\n[ -d \"$p\" ]&&! [ -h \"$p\" ]||exit {OTHER}\n\
         l=$(ls -A -- \"$p\")||exit {REFUSED}\n[ -z \"$l\" ]||exit {OTHER};exit 0",
        cd = cd(folder),
        rel = quote(rel),
    )
}

/// The check that `$<name>` is still what `identify` said, else the script ends with `OTHER`; nothing for `None`.
fn still(name: char, identity: Option<&str>, flavour: Flavour) -> String {
    identity.map_or_else(String::new, |identity| {
        format!(
            "[ \"$({} \"${name}\" 2>/dev/null)\" = {} ]||exit {OTHER}\n",
            flavour.lasting(),
            quote(identity)
        )
    })
}

/// Gives `from` of `folder` there the name `to`; `GONE` where `from` is not there, `OTHER` where it is not what
/// `identity` says, `EXISTS` where something else has the name `to`, as a name that differs only in case on a volume
/// that ignores it is the same file.
pub(crate) fn rename(folder: &str, from: &str, to: &str, identity: Option<&str>, flavour: Flavour) -> String {
    format!(
        "{cd};a={from};z={to}\n[ -e \"$a\" ]||[ -h \"$a\" ]||exit {GONE}\n{still}\
         if {{ [ -e \"$z\" ]||[ -h \"$z\" ];}}&&! [ \"$a\" -ef \"$z\" ];then exit {EXISTS};fi\n\
         mv -- \"$a\" \"$z\"||exit {REFUSED};exit 0",
        cd = cd(folder),
        from = quote(from),
        to = quote(to),
        still = still('a', identity, flavour),
    )
}

/// Deletes `rel` of `folder` there, a folder with everything in it; nothing there is no error, something else than
/// `identity` says ends with `OTHER`.
pub(crate) fn delete(folder: &str, rel: &str, identity: Option<&str>, flavour: Flavour) -> String {
    format!(
        "{cd};p={rel}\n[ -e \"$p\" ]||[ -h \"$p\" ]||exit 0\n{still}rm -rf -- \"$p\"||exit {REFUSED};exit 0",
        cd = cd(folder),
        rel = quote(rel),
        still = still('p', identity, flavour),
    )
}

/// Ends the job whose process there is `pid`, with its process group where it has one of its own.
pub(crate) fn kill(pid: u32, group: bool) -> String {
    if group {
        format!("kill -TERM -{pid} 2>/dev/null;sleep 1;kill -KILL -{pid} 2>/dev/null;exit 0")
    } else {
        format!("kill -TERM {pid} 2>/dev/null;sleep 1;kill -KILL {pid} 2>/dev/null;exit 0")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sh(script: &str) -> (i32, String) {
        let output = std::process::Command::new("/bin/sh")
            .args(["-c", script])
            .output()
            .unwrap();
        (
            output.status.code().unwrap_or(-1),
            String::from_utf8_lossy(&output.stdout).into_owned(),
        )
    }

    #[test]
    fn quoting_keeps_every_character() {
        let tricky = r#"it's "$HOME" `x` \n"#;
        assert_eq!(sh(&format!("printf %s {}", quote(tricky))).1, tricky);
    }

    #[test]
    fn cd_takes_the_folder_as_typed_and_fails_for_one_that_is_gone() {
        let home = std::env::var("HOME").unwrap();
        assert_eq!(sh(&format!("{};pwd", cd(""))).1.trim(), home);
        assert_eq!(sh(&format!("{};pwd", cd("~"))).1.trim(), home);
        assert_eq!(sh(&format!("{};pwd", cd("/tmp/"))).1.trim(), "/tmp");
        assert_eq!(sh(&format!("{};pwd", cd("/no/such/folder"))).0, NO_FOLDER);
    }

    #[test]
    fn the_probe_says_what_the_machine_has() {
        let (code, out) = sh(&probe("/tmp"));
        assert_eq!(code, 0);
        assert!(out.contains("system=Darwin"), "{out}");
        assert!(out.contains("machine=arm64") || out.contains("machine=x86_64"), "{out}");
        assert!(
            out.lines()
                .any(|line| line.starts_with("folder=/") && line.ends_with("tmp")),
            "{out}"
        );
        assert!(out.contains("has=find"), "{out}");
        let (_, gone) = sh(&probe("/no/such/folder"));
        assert!(gone.lines().any(|line| line == "folder="), "{gone}");
    }
}
