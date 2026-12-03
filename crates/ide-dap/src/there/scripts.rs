//! The shell scripts that run on the server: the environment each starts with, the look for an adapter, the adapter
//! itself with the guard that ends everything of it when the connection goes, and the unpacking of js-debug.

use crate::install::JS_DEBUG;

/// The marker before the socket's path on the standard output of an adapter that listens.
pub(crate) const SOCKET_MARK: &str = "\u{1e}dap ";

/// `text` in single quotes for `/bin/sh`.
pub(crate) fn quote(text: &str) -> String {
    format!("'{}'", text.replace('\'', r"'\''"))
}

/// The start of every script: the `PATH` of the user's login shell there, since a command over ssh reads none of the
/// login files, with the tools folder `T` before it and the usual folders of Go and of user-installed programs after
/// it. A tools folder the app was given also takes what the programs write for themselves.
pub(crate) fn prelude(tools: Option<&str>) -> String {
    let mut script = String::from(concat!(
        r#"p=$("${SHELL:-/bin/sh}" -lc 'printf %s "$PATH"' </dev/null 2>/dev/null);[ -n "$p" ]&&PATH=$p"#,
        "\n",
    ));
    match tools {
        Some(tools) => {
            script.push_str(&format!("T={tools}\n"));
            script.push_str(concat!(
                "s=\"$T/state\";mkdir -p \"$s\"\n",
                "XDG_CONFIG_HOME=\"$s/config\";XDG_CACHE_HOME=\"$s/cache\";XDG_DATA_HOME=\"$s/data\"\n",
                "GOPATH=\"$s/go\";GOCACHE=\"$s/cache/go-build\";GOTELEMETRY=off;GOTOOLCHAIN=local\n",
                "export XDG_CONFIG_HOME XDG_CACHE_HOME XDG_DATA_HOME GOPATH GOCACHE GOTELEMETRY GOTOOLCHAIN\n",
            ));
        }
        None => script.push_str(&format!(
            "T=\"${{XDG_CACHE_HOME:-$HOME/.cache}}\"/{}/debug\n",
            ide_product::BUNDLE_ID
        )),
    }
    script.push_str(concat!(
        "PATH=\"$T/bin:$T/go/bin:$PATH:$HOME/go/bin:/usr/local/go/bin:$HOME/.local/bin:/usr/local/bin\"\n",
        "export PATH\n",
    ));
    script
}

/// Prints where `dlv` and `go` are.
pub(crate) const FIND_DELVE: &str = concat!(
    "d=$(command -v dlv 2>/dev/null)\n",
    "g=$(command -v go 2>/dev/null)\n",
    "if [ -z \"$d\" ] && [ -n \"$g\" ];then x=$(\"$g\" env GOPATH 2>/dev/null|cut -d: -f1);",
    "[ -x \"$x/bin/dlv\" ]&&d=$x/bin/dlv;fi\n",
    "printf 'dlv=%s\\ngo=%s\\n' \"$d\" \"$g\"\n",
);

/// Prints where `node` is and whether the tools folder holds the pinned js-debug.
pub(crate) fn find_js_debug() -> String {
    format!(
        concat!(
            "printf 'node=%s\\n' \"$(command -v node 2>/dev/null)\"\n",
            "[ -f \"$T\"/{server} ]&&printf 'server=%s\\n' \"$T\"/{server}\n",
            "printf 'tools=%s\\n' \"$T\"\n",
        ),
        server = js_debug_server()
    )
}

/// The pinned js-debug's server below the tools folder.
pub(crate) fn js_debug_server() -> String {
    format!("js-debug-{}/js-debug/src/dapDebugServer.js", JS_DEBUG.version)
}

/// Prints where lldb-dap is: by its names in the `PATH`, then by a versioned name as Linux distributions install it,
/// then through Xcode's `xcrun` on a Mac.
pub(crate) const FIND_LLDB: &str = concat!(
    "l=\n",
    "for c in lldb-dap lldb-vscode;do [ -z \"$l\" ]&&l=$(command -v $c 2>/dev/null);done\n",
    "if [ -z \"$l\" ];then IFS=:;for d in $PATH;do for f in \"$d\"/lldb-dap-[0-9]* \"$d\"/lldb-vscode-[0-9]*;do ",
    "[ -z \"$l\" ]&&[ -x \"$f\" ]&&l=$f;done;done;unset IFS;fi\n",
    "if [ -z \"$l\" ]&&[ \"$(uname -s)\" = Darwin ];then l=$(xcrun --find lldb-dap 2>/dev/null);fi\n",
    "printf 'lldb=%s\\n' \"$l\"\n",
);

/// Prints the project's Python in the folder there, its virtual environment first, and whether it has debugpy.
pub(crate) const FIND_PYTHON: &str = concat!(
    "y=\n",
    "for v in .venv venv env;do [ -z \"$y\" ]&&[ -x \"$PWD/$v/bin/python\" ]&&y=$PWD/$v/bin/python;done\n",
    "[ -z \"$y\" ]&&y=$(command -v python3 2>/dev/null)\n",
    "printf 'python=%s\\n' \"$y\"\n",
    "[ -n \"$y\" ]&&\"$y\" -c 'import debugpy' >/dev/null 2>&1&&printf 'debugpy=yes\\n'\n",
    "exit 0\n",
);

/// The words that start an adapter, each already a shell word; `"$S/s"` names the socket of one that listens.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Launch {
    pub(crate) words: Vec<String>,
    /// Whether the adapter listens on the socket `"$S/s"` instead of speaking on its standard streams.
    pub(crate) listens: bool,
}

/// The function that ends everything the script started: its socket folder, every process of its session, which a
/// program the adapter started in a group of its own also belongs to, and its own process group.
const END: &str = "e(){ [ -n \"$S\" ]&&rm -rf \"$S\";pkill -TERM -s 0 2>/dev/null;kill -TERM 0;}\n";

/// The script that runs `launch` in `folder` there. Its standard input stays open as long as the session wants the
/// adapter; when it closes, as when the client ends or the connection breaks, the guard ends the adapter and
/// whatever it started, and so does the adapter's own end.
pub(crate) fn adapter(tools: Option<&str>, folder: &str, launch: &Launch) -> String {
    let mut script = prelude(tools);
    script.push_str(&format!("cd {} || exit 125\nS=\n", quote(folder)));
    script.push_str(END);
    script.push_str("exec 3<&0\n");
    let command = launch.words.join(" ");
    if launch.listens {
        script.push_str(concat!(
            "S=$(umask 077;mktemp -d \"${TMPDIR:-/tmp}/dap.XXXXXX\")||exit 126\n",
            "{ cat <&3 >/dev/null;e;} &\n",
        ));
        script.push_str(&format!("{command} </dev/null >&2 3<&- &\n"));
        script.push_str(concat!(
            "a=$!;n=0\n",
            "while [ ! -S \"$S/s\" ]&&kill -0 $a 2>/dev/null&&[ $n -lt 300 ];do n=$((n+1));sleep 0.1;done\n",
        ));
        script.push_str(&format!(
            "printf '{}%s\\n' \"$S/s\"\n",
            SOCKET_MARK.replace('\u{1e}', "\\036")
        ));
    } else {
        // Through a named pipe rather than `cat | adapter`: a shell's `wait` for one process of a pipeline waits for
        // the whole pipeline, so an adapter that ended by itself would keep the script until the input closes.
        script.push_str(concat!(
            "S=$(umask 077;mktemp -d \"${TMPDIR:-/tmp}/dap.XXXXXX\")||exit 126\n",
            "mkfifo \"$S/i\"||{ e;exit 126;}\n",
            "{ cat <&3 >\"$S/i\";e;} &\n",
        ));
        script.push_str(&format!("{command} <\"$S/i\" 3<&- &\na=$!\n"));
    }
    script.push_str("wait $a\ne\n");
    script
}

/// The script that unpacks js-debug, a gzipped tar on its standard input, into the tools folder there; a half
/// unpacked one never takes the place of the finished one.
pub(crate) fn unpack_js_debug(tools: Option<&str>) -> String {
    let mut script = prelude(tools);
    script.push_str(&format!(
        concat!(
            "set -e\nmkdir -p \"$T\"\nu=$(mktemp -d \"$T/.js-debug.XXXXXX\")\ntrap 'rm -rf \"$u\"' EXIT\n",
            "tar -xzf - -C \"$u\"\n",
            "[ -f \"$T\"/{server} ]||mv \"$u\"/js-debug-{version} \"$T\"/\n",
            "printf 'server=%s\\n' \"$T\"/{server}\n",
        ),
        server = js_debug_server(),
        version = JS_DEBUG.version,
    ));
    script
}

/// The script that lists the user's processes there: the user's number, then `pid uid name` and `pid command`, each
/// after a line `--`.
pub(crate) const PROCESSES: &str = concat!(
    "id -u\necho --\n",
    "ps -A -o pid=,uid=,comm= 2>/dev/null||ps -o pid,uid,comm\necho --\n",
    "ps -A -o pid=,args= 2>/dev/null||ps -o pid,args\n",
);

/// `program` with `args` in `dir` there, with the variables `env`, as a script after the prelude.
pub(crate) fn command(tools: Option<&str>, dir: &str, program: &str, args: &[&str], env: &[(&str, &str)]) -> String {
    let mut script = prelude(tools);
    script.push_str(&format!("cd {} || exit 125\n", quote(dir)));
    for (name, value) in env {
        script.push_str(&format!("{name}={};export {name}\n", quote(value)));
    }
    script.push_str("exec ");
    script.push_str(&quote(program));
    for arg in args {
        script.push(' ');
        script.push_str(&quote(arg));
    }
    script.push('\n');
    script
}
