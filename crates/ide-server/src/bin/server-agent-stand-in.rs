//! `ide_acp::test_agent` as a program, for the tests of the server's ACP sessions; the first argument names its
//! scenario.

fn main() {
    let scenario = std::env::args().nth(1).unwrap_or_else(|| "basic".into());
    ide_acp::test_agent::run(std::io::stdin().lock(), std::io::stdout().lock(), &scenario);
}
