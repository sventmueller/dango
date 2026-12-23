use super::*;

/// A project and a home folder, neither of which exists.
fn places() -> Places {
    Places::new(Path::new("/nonexistent-work/shop"), Path::new("/nonexistent-home/me"))
}

fn refused(command: &str) -> Option<Forbidden> {
    forbidden(command, &places())
}

#[test]
fn deleting_the_root_the_home_folder_or_the_project_recursively_is_refused() {
    for (command, path) in [
        ("rm -rf /", "/"),
        ("rm -fr /*", "/"),
        ("rm -r -f ~", "/nonexistent-home/me"),
        ("rm -rf ~/", "/nonexistent-home/me"),
        ("rm -rf $HOME", "/nonexistent-home/me"),
        ("rm -rf \"${HOME}\"/", "/nonexistent-home/me"),
        ("rm -R ~/*", "/nonexistent-home/me"),
        ("rm -rf .", "/nonexistent-work/shop"),
        ("rm -rf *", "/nonexistent-work/shop"),
        ("rm -rf ../shop", "/nonexistent-work/shop"),
        ("rm -rf ..", "/nonexistent-work"),
        ("rm --recursive /nonexistent-home", "/nonexistent-home"),
        ("rm -rf build /nonexistent-work/shop/src/..", "/nonexistent-work/shop"),
        ("sudo -u root rm -rf /", "/"),
        ("FOO=1 /bin/rm -rf -- /", "/"),
        ("cd / && rm -rf usr/..", "/"),
        ("cd && rm -rf .", "/nonexistent-home/me"),
        ("sh -c 'rm -rf ~'", "/nonexistent-home/me"),
        ("echo x; bash -lc \"eval rm -rf /\"", "/"),
        ("bash -euo pipefail -c 'rm -rf ~'", "/nonexistent-home/me"),
        ("ls # don't\nrm -rf /", "/"),
        ("rm \\\n  -rf /", "/"),
        ("for f in a; do rm -rf /; done", "/"),
        ("(cd /tmp); rm -rf .", "/nonexistent-work/shop"),
        ("rm -rf / 'open", "/"),
    ] {
        assert_eq!(refused(command), Some(Forbidden::Delete(path.to_string())), "{command}");
    }
}

#[test]
fn deleting_inside_the_project_or_without_recursion_runs_on() {
    for command in [
        "rm -rf target",
        "rm -rf ./target/*",
        "rm -rf src/*/generated",
        "rm -f ~/notes.txt",
        "rm *",
        "rm -rf /tmp/build-cache",
        "rm -rf ~/Library/Caches/shop",
        "cargo clean && rm -rf node_modules 2>/dev/null",
        "echo rm -rf /",
        "cat > notes.md <<'EOF'\nrm -rf /\nEOF",
        "chmod -R u+w target",
        "chmod 644 /",
        "dd if=/dev/zero of=out.img bs=1m count=1",
        "dd if=disk.img of=/dev/null",
        "diskutil list",
    ] {
        assert_eq!(refused(command), None, "{command}");
    }
}

#[test]
fn a_dangerous_command_whose_target_the_shell_decides_later_is_refused() {
    for (command, program) in [
        ("rm -rf $TARGET", "rm"),
        ("rm -rf \"$(git rev-parse --show-toplevel)\"", "rm"),
        ("rm -rf `pwd`", "rm"),
        ("rm -rf ~other/x", "rm"),
        ("cd $DIR && rm -rf build", "rm"),
        ("cd - && rm -rf build", "rm"),
        ("chown -R me $X", "chown"),
        ("dd if=a of=$DEVICE", "dd"),
    ] {
        assert_eq!(
            refused(command),
            Some(Forbidden::Unresolved(program.to_string())),
            "{command}"
        );
    }
}

#[test]
fn file_systems_devices_and_recursive_permissions_on_the_root_or_home_are_refused() {
    for command in [
        "mkfs.ext4 /dev/sdb1",
        "sudo mkfs -t ext4 /dev/sdb",
        "newfs_apfs disk4s1",
        "diskutil eraseDisk APFS X disk4",
    ] {
        assert_eq!(refused(command), Some(Forbidden::Format), "{command}");
    }
    assert_eq!(
        refused("dd if=image.iso of=/dev/disk4 bs=4m"),
        Some(Forbidden::Device("/dev/disk4".into()))
    );
    for (command, path) in [
        ("chmod -R 777 /", "/"),
        ("chown -R me:staff ~", "/nonexistent-home/me"),
        ("chmod -Rf go-w ~/", "/nonexistent-home/me"),
        ("chgrp -R staff /nonexistent-home", "/nonexistent-home"),
    ] {
        assert_eq!(
            refused(command),
            Some(Forbidden::Permissions(path.to_string())),
            "{command}"
        );
    }
}

#[test]
fn the_model_reads_why() {
    let why = Forbidden::Unresolved("rm".into()).for_model();
    assert!(why.contains("name the path literally"), "{why}");
    assert!(Forbidden::Delete("/".into()).for_model().contains("never allowed"));
}

#[test]
fn a_pattern_followed_by_a_slash_or_in_a_middle_part_is_judged_by_what_it_can_name() {
    for (command, path) in [
        ("rm -rf ~/*/", "/nonexistent-home/me"),
        ("rm -rf /*/", "/"),
        ("rm -rf /nonexistent-home/*/", "/nonexistent-home"),
        ("rm -rf /*/me", "/nonexistent-home/me"),
        ("rm -rf /nonexistent-*/shop", "/nonexistent-work/shop"),
        ("rm -rf /nonexistent-h?me/m[a-z]", "/nonexistent-home/me"),
    ] {
        assert_eq!(refused(command), Some(Forbidden::Delete(path.to_string())), "{command}");
    }
    assert_eq!(
        refused("chmod -R 777 /*/me/"),
        Some(Forbidden::Permissions("/nonexistent-home/me".into()))
    );
    assert_eq!(refused("rm -rf /tmp/*/../x"), Some(Forbidden::Unresolved("rm".into())));
    for command in [
        "rm -rf src/*/generated",
        "rm -rf ./target/*/",
        "rm -rf /*/you",
        "rm -rf /*/*/src",
        "rm -rf /nonexistent-home/[!m]*/x",
    ] {
        assert_eq!(refused(command), None, "{command}");
    }
}

#[test]
fn wrappers_with_valued_options_and_shortened_long_options_are_seen_through() {
    for (command, path) in [
        ("env -u FOO rm -rf ~", "/nonexistent-home/me"),
        ("env -C /tmp rm -rf ~", "/nonexistent-home/me"),
        ("env -S 'rm -rf ~'", "/nonexistent-home/me"),
        ("exec -a x rm -rf ~", "/nonexistent-home/me"),
        ("sudo -p x rm -rf /", "/"),
        ("sudo -U me -r role -t type rm -rf /", "/"),
        ("timeout 5 rm -rf ~", "/nonexistent-home/me"),
        ("timeout -s KILL 5 rm -rf ~", "/nonexistent-home/me"),
        ("stdbuf -o L rm -rf ~", "/nonexistent-home/me"),
        ("setsid nohup nice -n 5 rm -rf ~", "/nonexistent-home/me"),
        ("caffeinate -t 10 rm -rf ~", "/nonexistent-home/me"),
        ("xargs -n 1 rm -rf ~", "/nonexistent-home/me"),
        ("rm --rec -f ~", "/nonexistent-home/me"),
        ("rm --recursive ~", "/nonexistent-home/me"),
    ] {
        assert_eq!(refused(command), Some(Forbidden::Delete(path.to_string())), "{command}");
    }
    assert_eq!(
        refused("find . -name build | xargs rm -rf"),
        Some(Forbidden::Unresolved("rm".into())),
        "xargs names the targets only when it runs"
    );
    assert_eq!(refused("timeout 5 rm -rf target"), None);
}

#[test]
fn a_redirection_onto_a_device_is_refused_as_dd_is() {
    for command in [
        "cat x > /dev/disk4",
        "cat x >> /dev/disk4",
        "cat x >| /dev/disk4",
        "cat x &> /dev/disk4",
        "cat x >& /dev/disk4",
        "cat x 1<> /dev/disk4",
        "> /dev/disk4",
        "echo ok; { cat x; } > /dev/disk4",
        "(cat x) 2>/dev/disk4",
        "bash -c '{ cat x; } > /dev/disk4'",
        "sudo sh -c 'cat x > /dev/disk4'",
        "cat x > /dev/../dev/disk4",
        "cat x > //dev/disk4",
        "cd /dev && cat x > disk4",
        "cat x > \"/dev/disk4\"",
    ] {
        assert_eq!(
            refused(command),
            Some(Forbidden::Device("/dev/disk4".into())),
            "{command}"
        );
    }
    for command in ["cat x > /dev/$DISK", "cat x > \"/dev/disk$N\"", "cat x >& /dev/$DISK"] {
        assert!(matches!(refused(command), Some(Forbidden::Device(_))), "{command}");
    }
}

#[test]
fn redirections_to_streams_and_files_run_on() {
    for command in [
        "make > /dev/null 2>&1",
        "make &>/dev/null",
        "echo no > /dev/stderr",
        "echo yes >> /dev/stdout",
        "echo hi > /dev/tty",
        "echo hi > /dev/fd/3",
        "echo hi > /dev/fd/$FD",
        "echo > /dev/tcp/localhost/80",
        "echo x > /dev/shm/cache",
        "cd /dev && ls 2>&1",
        "head -c 512 < /dev/disk4",
        "make > \"$LOG\"",
        "cd \"$DIR\" && make > build.log",
        "echo '> /dev/disk4'",
        "cat <<EOF\n> /dev/disk4\nEOF",
    ] {
        assert_eq!(refused(command), None, "{command}");
    }
}

#[test]
fn a_program_behind_options_in_one_word_is_seen() {
    for command in [
        "sudo -nu root rm -rf /",
        "env -iu HOME rm -rf /",
        "env -iS 'rm -rf /'",
        "env -S \"bash -c 'rm -rf /'\"",
        "timeout -vk 5 10 rm -rf /",
        "nice -n5 rm -rf /",
        "gtimeout 5 rm -rf /",
        "xargs -0n 1 rm -rf /",
    ] {
        assert_eq!(refused(command), Some(Forbidden::Delete("/".into())), "{command}");
    }
}
