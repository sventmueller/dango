/// Whether a self-test runs, which opens no page of the web.
pub(super) fn opened() -> bool {
    std::env::var_os("IDE_SELFTEST").is_some()
}
