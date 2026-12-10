use super::*;
use crate::shell::fake::scratch;

fn entry(name: &str, bytes: u64) -> Entry {
    Entry {
        name: name.into(),
        bytes,
    }
}

fn sizes(parts: &[(&str, u64)], crates: &[(&str, u64)]) -> Sizes {
    Sizes {
        version: Some("1.0.0".into()),
        parts: parts.iter().map(|(n, b)| entry(n, *b)).collect(),
        crates: crates.iter().map(|(n, b)| entry(n, *b)).collect(),
    }
}

fn relocation(symbol: &str, address: u64, size: u64) -> String {
    format!(
        "  - {{ offset: 0x10, size: 0x8, addend: 0x0, symName: {symbol}, symObjAddr: 0x0, symBinAddr: 0x{address:X}, \
         symSize: 0x{size:X} }}\n"
    )
}

/// A 64-bit Mach-O of `cpu` with `length` bytes, signed from `signature` on when given.
fn macho(cpu: u32, length: usize, signature: Option<u32>) -> Vec<u8> {
    let mut bytes = vec![0; length];
    let mut put = |at: usize, value: u32| bytes[at..at + 4].copy_from_slice(&value.to_le_bytes());
    put(0, MACHO_MAGIC_64);
    put(4, cpu);
    put(16, 2);
    // A segment command that is no signature, then the signature's.
    put(32, 0x19);
    put(36, 72);
    if let Some(offset) = signature {
        put(104, LC_CODE_SIGNATURE);
        put(108, 16);
        put(112, offset);
        put(116, u32::try_from(length).unwrap() - offset);
    }
    bytes
}

fn fat(slices: &[(u32, &[u8])]) -> Vec<u8> {
    let mut bytes = Vec::new();
    bytes.extend(FAT_MAGIC.to_be_bytes());
    bytes.extend(u32::try_from(slices.len()).unwrap().to_be_bytes());
    let mut offset = 4096;
    for (cpu, slice) in slices {
        for value in [*cpu, 0, offset, u32::try_from(slice.len()).unwrap(), 12] {
            bytes.extend(value.to_be_bytes());
        }
        offset += u32::try_from(slice.len()).unwrap();
    }
    bytes.resize(4096, 0);
    for (_, slice) in slices {
        bytes.extend(*slice);
    }
    bytes
}

#[test]
fn a_v0_symbol_belongs_to_the_crate_its_path_starts_in() {
    let cases = [
        ("__RNvCs1JodCd80cd8_10serde_json4from", Some("serde_json")),
        (
            "__RINvMNtCsaHfKWZq67oM_4core3stre12trim_matchesNvMNtNtB5_4char7methodsc13is_whitespaceECskTCgqYXbfDn_3ide",
            Some("core"),
        ),
        (
            "__RINvCsfbTpAZmWFom_10ide_ui_git6detachNtNtCskTCgqYXbfDn_3ide6window16WindowControllerEBD_",
            Some("ide_ui_git"),
        ),
        ("__RNCNvCs1_6ide_vt5parse0", Some("ide_vt")),
        ("__RNvXs0_NtCs1_5serde2deNtB4_3FooNtB4_3Bar3baz", Some("serde")),
        ("__RNvC7similar4diff", Some("similar")),
        ("__ZN4core3fmt5write17h0123456789abcdefE", Some("core")),
        ("__ZN5ggml6tensor4initEv", None),
        ("_sqlite3_open", None),
        ("__RNvC99short", None),
    ];
    for (symbol, krate) in cases {
        assert_eq!(rust_crate(symbol), krate, "{symbol}");
    }
}

#[test]
fn each_function_counts_once_for_its_crate_or_the_c_library_before_it() {
    let map = [
        "---\ntriple: 'arm64-apple-darwin'\nrelocations:\n".to_string(),
        relocation("__RNvCs1_10serde_json4from", 0x1000, 0x100),
        relocation("__RNvCs1_10serde_json4from", 0x1000, 0x100),
        relocation("__RNvCs1_6ide_vt5parse", 0x2000, 0x40),
        relocation("_OUTLINED_FUNCTION_3", 0x2100, 0x8),
        relocation("_rust_eh_personality", 0x2200, 0x10),
        relocation("_tree_sitter_rust", 0x3000, 0x20),
        relocation("_ts_lex", 0x3100, 0x200),
        relocation("_tree_sitter_rust_external_scanner_scan", 0x3400, 0x30),
        relocation("_ts_malloc_default", 0x3500, 0x4),
        relocation("_ts_subtree_compress", 0x3600, 0x60),
        relocation("_sqlite3_status64", 0x4000, 0x80),
        relocation("_vdbeCommit", 0x4100, 0x400),
        relocation("__RNvCs1_6ide_vt5print", 0x5000, 0x10),
        relocation("_helper", 0x5100, 0x7),
        "...\n".to_string(),
    ]
    .concat();
    let expected: BTreeMap<String, u64> = [
        ("serde_json", 0x100),
        ("ide_vt", 0x50),
        ("[outlined]", 0x8),
        ("[C]", 0x10 + 0x7),
        ("tree-sitter-rust (C)", 0x250),
        ("tree-sitter (C)", 0x64),
        ("sqlite3 (C)", 0x480),
    ]
    .into_iter()
    .map(|(name, bytes)| (name.to_string(), bytes))
    .collect();
    assert_eq!(by_crate(&map), expected);
}

#[test]
fn a_program_counts_each_architecture_up_to_its_signature() {
    let arm = macho(0x0100_000C, 2000, Some(1500));
    let intel = macho(0x0100_0007, 1000, None);
    assert_eq!(slices(&arm).unwrap(), [("arm64", 1500)]);
    assert_eq!(slices(&intel).unwrap(), [("x86_64", 1000)]);
    let universal = fat(&[(0x0100_000C, &arm), (0x0100_0007, &intel)]);
    assert_eq!(slices(&universal).unwrap(), [("arm64", 1500), ("x86_64", 1000)]);
    assert!(slices(b"console.log(1)").unwrap().is_empty());
    assert!(slices(&universal[..4200]).is_err());
}

#[test]
fn a_folder_counts_its_files_without_signatures() {
    let dir = scratch("size-folder");
    files::create_dir_all(dir.join("MacOS")).unwrap();
    files::create_dir_all(dir.join("_CodeSignature")).unwrap();
    files::write(dir.join("MacOS/program"), macho(0x0100_000C, 3000, Some(2000))).unwrap();
    files::write(dir.join("_CodeSignature/CodeResources"), vec![0; 500]).unwrap();
    files::write(dir.join("Info.plist"), vec![0; 100]).unwrap();
    assert_eq!(folder_bytes(&dir).unwrap(), 2100);
    assert_eq!(folder_bytes(&dir.join("missing")).unwrap(), 0);
}

#[test]
fn a_part_fails_beyond_three_percent_and_a_crate_beyond_its_bytes() {
    let baseline = sizes(
        &[("bundle", 100_000_000), ("program arm64", 40_000_000)],
        &[("ide: serde_json", 1_000_000), ("ide: similar", 400_000)],
    );
    let within = sizes(
        &[("bundle", 102_900_000), ("program arm64", 39_000_000)],
        &[("ide: serde_json", 1_090_000), ("ide: rustfft", 90_000)],
    );
    let (lines, grown) = comparison(&within, &baseline);
    assert!(grown.is_empty(), "{lines:?}");
    assert!(
        lines.iter().any(|l| l.contains("similar") && l.contains("-400 KB")),
        "{lines:?}"
    );

    let larger = sizes(
        &[
            ("bundle", 103_100_000),
            ("program arm64", 40_000_000),
            ("frameworks", 1),
        ],
        &[
            ("ide: serde_json", 1_110_000),
            ("ide: similar", 400_000),
            ("ide: rustfft", 110_000),
        ],
    );
    let (lines, grown) = comparison(&larger, &baseline);
    assert_eq!(grown, ["bundle", "ide: rustfft", "ide: serde_json"], "{lines:?}");
    assert!(
        lines
            .iter()
            .any(|l| l.starts_with("  new") && l.ends_with("frameworks")),
        "{lines:?}"
    );
}

#[test]
fn without_a_baseline_everything_is_new_and_nothing_fails() {
    let measured = sizes(&[("bundle", 1)], &[("ide: core", 200_000)]);
    let (lines, grown) = comparison(&measured, &Sizes::default());
    assert!(grown.is_empty());
    assert!(lines[0].ends_with("baseline of none"));
    assert_eq!(lines.len(), 3);
    assert!(lines[2].starts_with("  new") && lines[2].ends_with("ide: core"));
}

#[test]
fn the_size_task_takes_only_its_options_with_their_paths() {
    let args = |list: &[&str]| list.iter().map(ToString::to_string).collect::<Vec<_>>();
    assert!(size(&args(&["--app"])).unwrap_err().contains("--app needs a path"));
    assert!(
        size(&args(&["--fast"]))
            .unwrap_err()
            .starts_with("unknown argument --fast")
    );
}
