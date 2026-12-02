if [ ! -e "$root" ]; then
    sudo -n install -d -o "$(id -un)" -g "$(id -gn)" -m 0750 "$root"
    : >"$marker"
fi
[ -f "$marker" ] || fail "$root exists without the testbed's marker; nothing was changed"
cd "$root"
mkdir -p repos remotes tools run .done home
# npm and Go keep caches and counters in the home folder.
export HOME="$root/home"
unset XDG_CONFIG_HOME XDG_CACHE_HOME XDG_DATA_HOME
export GIT_CONFIG_GLOBAL=/dev/null GIT_CONFIG_NOSYSTEM=1
commit() { git init -q -b main && git add -A && git -c user.name=testbed -c user.email=testbed@invalid commit -q -m "$1"; }
# Runs the step $1 in the empty folder $2 unless it is done.
step() {
    if [ -e ".done/$1" ]; then return; fi
    case $2 in repos/* | remotes/* | tools/*) ;; *) fail "step $1: $2" ;; esac
    find "$2" -xdev -delete 2>/dev/null || :
    mkdir -p "$2"
    # The script itself comes on standard input.
    (cd "$2" && "$1") </dev/null
    : >".done/$1"
    echo "made $2"
}

ts() {
    mkdir src
    printf '{"name":"ts","private":true,"dependencies":{"zod":"3.25.76"}}\n' >package.json
    printf '{"compilerOptions":{"strict":true,"module":"nodenext","target":"es2022","noEmit":true},"include":["src"]}\n' >tsconfig.json
    printf 'node_modules/\n.env\n' >.gitignore
    printf 'export function greet(name: string): string {\n  return `Hello ${name}`;\n}\n' >src/greet.ts
    printf 'import { z } from "zod";\nimport { greet } from "./greet.js";\n\nconst Person = z.object({ name: z.string() });\nexport const text: number = greet(Person.parse({ name: "x" }).name);\n' >src/main.ts
    npm install --ignore-scripts --no-audit --no-fund --silent
    commit "TypeScript with one type error"
}
go_project() {
    mkdir util
    printf 'module example.invalid/app\n\ngo 1.24\n' >go.mod
    printf 'package util\n\nfunc Double(n int) int { return 2 * n }\n' >util/util.go
    printf 'package util\n\nimport "testing"\n\nfunc TestDouble(t *testing.T) {\n\tif Double(2) != 4 {\n\t\tt.Fatal("no")\n\t}\n}\n' >util/util_test.go
    printf 'package main\n\nimport (\n\t"fmt"\n\n\t"example.invalid/app/util"\n)\n\nfunc main() {\n\tvar s string = util.Double(2)\n\tfmt.Println(s)\n}\n' >main.go
    printf '//go:build linux\n\npackage main\n\nimport "syscall"\n\nvar _ = syscall.EPOLLIN\n' >linux.go
    commit "Go with one type error"
}
rust_project() {
    mkdir src
    printf '[package]\nname = "app"\nversion = "0.1.0"\nedition = "2021"\n' >Cargo.toml
    printf 'fn main() {\n    std::fs::write("BUILD_SCRIPT_RAN", "").unwrap();\n}\n' >build.rs
    printf 'fn double(n: u32) -> u32 {\n    2 * n\n}\n\nfn main() {\n    let s: String = double(2);\n    println!("{s}");\n}\n' >src/main.rs
    printf 'target/\n' >.gitignore
    commit "Rust with one type error and a build script that leaves a trace"
}
big() {
    awk 'BEGIN { for (d = 0; d < 100; d++) { dir = sprintf("pkg%02d", d); system("mkdir " dir); for (f = 0; f < 100; f++) { file = sprintf("%s/file%02d.ts", dir, f); printf "export const value%d_%d: number = %d;\n// %s\n", d, f, d * f, file > file; close(file) } } }'
    printf '{"compilerOptions":{"strict":true,"noEmit":true},"include":["pkg*"]}\n' >tsconfig.json
    commit "10000 files"
}
plain() { mkdir sub && echo one >a.txt && echo two >sub/b.txt; }
odd() {
    echo lower >readme.md
    echo upper >README.md
    printf 'nfc\n' >"$(printf 'caf\303\251.txt')"
    printf 'nfd\n' >"$(printf 'cafe\314\201.txt')"
    printf 'bytes\n' >"$(printf 'latin\351.txt')"
    printf 'newline\n' >"$(printf 'two\nlines.txt')"
    ln -s readme.md inside
    ln -s /etc/hostname outside
    ln -s ../../.. above
    printf 'TOKEN=not-a-secret\n' >.env
    printf '.env\n' >.gitignore
    commit "Names and links a Mac cannot hold as they are"
}
remote_ts() { git clone -q --bare ../../repos/ts . && git -C ../../repos/ts remote add origin "$root/remotes/ts.git"; }
go_tools() {
    curl -fsSLo go.tar.gz "https://go.dev/dl/$go_archive"
    echo "$go_sha256  go.tar.gz" | sha256sum -c --quiet
    tar -xzf go.tar.gz && find go.tar.gz -delete
    GOTOOLCHAIN=local GOFLAGS=-modcacherw GOPATH=$PWD/path GOCACHE=$PWD/cache GOBIN=$PWD/bin \
        ./go/bin/go install "github.com/go-delve/delve/cmd/dlv@$delve"
}

step ts repos/ts
step go_project repos/go
step rust_project repos/rust
step big repos/big
step plain repos/plain
step odd repos/odd
step remote_ts remotes/ts.git
step go_tools tools/go
echo "ready: $root"
