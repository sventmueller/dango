//! The fake adapter as a process, for the tests of who owns which process: it serves the script in the file its
//! first argument names, or the default script, on standard input and output, and may start a program to own.

fn main() {
    let script = std::env::args().nth(1).map_or_else(Default::default, |path| {
        std::fs::read(&path)
            .and_then(|bytes| serde_json::from_slice(&bytes).map_err(Into::into))
            .unwrap_or_else(|error| {
                eprintln!("fake adapter: {path}: {error}");
                std::process::exit(2);
            })
    });
    ide_dap::fake::serve(script, std::io::stdin(), std::io::stdout().lock(), true);
}
