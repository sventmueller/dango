//! Which dynamic source an argument wants (E8): from the spec's generator names and our own rules for the most used
//! CLIs, by the words alone.

/// What a dynamic source looks up.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub(crate) enum Source {
    GitBranches,
    GitRemotes,
    PackageScripts,
    MakeTargets,
    JustRecipes,
    CargoPackages,
    CargoTargets(&'static str),
    SshHosts,
    /// Containers of `docker` or `podman`, running ones or all.
    Containers(&'static str, bool),
    Images(&'static str),
    KubernetesKinds,
    KubernetesNames(String),
}

const GIT_BRANCH_COMMANDS: &[&str] = &[
    "checkout",
    "switch",
    "merge",
    "rebase",
    "branch",
    "cherry-pick",
    "log",
    "diff",
    "reset",
    "show",
];

const CONTAINER_COMMANDS: &[&str] = &[
    "exec", "logs", "stop", "start", "restart", "rm", "attach", "inspect", "kill", "pause", "unpause", "top", "port",
];

const KUBECTL_VERBS: &[&str] = &[
    "get",
    "describe",
    "delete",
    "edit",
    "logs",
    "exec",
    "port-forward",
    "rollout",
];

/// Whether one of our own rules gives the command whose words before the one being typed are `words` a source.
pub(crate) fn has_rule<S: AsRef<str>>(words: &[S]) -> bool {
    rule(&words.iter().map(|w| w.as_ref()).collect::<Vec<_>>()).is_some()
}

/// The source a marker of `program`'s spec stands for.
pub(crate) fn from_marker(program: &str, marker: &str) -> Option<Source> {
    let lower = marker.to_lowercase();
    Some(match () {
        () if program == "git" && lower.contains("remote") => Source::GitRemotes,
        () if program == "git" && (lower.contains("branch") || lower.contains("treeish")) => Source::GitBranches,
        () if lower.contains("package.json") => Source::PackageScripts,
        () if lower.contains("listtargets") => Source::MakeTargets,
        () if lower.contains("knownhosts") || lower.contains("confighosts") => Source::SshHosts,
        () if lower.contains("targetgenerator") && lower.contains("example") => Source::CargoTargets("example"),
        () if lower.contains("targetgenerator") => Source::CargoTargets("bin"),
        () if lower.contains(" ps") && matches!(program, "docker" | "podman") => {
            Source::Containers(engine(program), lower.contains("-a"))
        }
        () if lower.contains("image") && matches!(program, "docker" | "podman") => Source::Images(engine(program)),
        () if lower.contains("api-resources") => Source::KubernetesKinds,
        () => return None,
    })
}

fn engine(program: &str) -> &'static str {
    if program == "podman" { "podman" } else { "docker" }
}

/// The source our own rules give the words before the one being typed.
pub(crate) fn rule(words: &[&str]) -> Option<Source> {
    let (&program, rest) = words.split_first()?;
    let sub = rest.first().copied().unwrap_or_default();
    let last = words.last().copied().unwrap_or_default();
    Some(match program {
        "git" if matches!(sub, "push" | "pull" | "fetch") && rest.len() == 1 => Source::GitRemotes,
        "git" if matches!(sub, "push" | "pull") => Source::GitBranches,
        "git" if GIT_BRANCH_COMMANDS.contains(&sub) => Source::GitBranches,
        "npm" | "bun" | "pnpm" | "yarn" if sub == "run" && rest.len() == 1 => Source::PackageScripts,
        "make" | "gmake" if !last.starts_with('-') => Source::MakeTargets,
        "just" if !last.starts_with('-') => Source::JustRecipes,
        "cargo" if matches!(last, "-p" | "--package") => Source::CargoPackages,
        "cargo" if last == "--bin" => Source::CargoTargets("bin"),
        "cargo" if last == "--example" => Source::CargoTargets("example"),
        "ssh" | "scp" | "sftp" | "mosh" | "rsync" if !last.starts_with('-') => Source::SshHosts,
        "docker" | "podman" if CONTAINER_COMMANDS.contains(&sub) => Source::Containers(engine(program), sub == "rm"),
        "docker" | "podman" if matches!(sub, "rmi" | "run" | "create" | "pull" | "push" | "tag") => {
            Source::Images(engine(program))
        }
        "kubectl" if KUBECTL_VERBS.contains(&sub) => {
            let positional: Vec<&str> = rest[1..].iter().copied().filter(|w| !w.starts_with('-')).collect();
            match positional.first() {
                None if sub == "logs" || sub == "exec" || sub == "port-forward" => {
                    Source::KubernetesNames("pods".into())
                }
                None => Source::KubernetesKinds,
                Some(kind) if positional.len() == 1 => Source::KubernetesNames((*kind).to_string()),
                Some(_) => return None,
            }
        }
        _ => return None,
    })
}
