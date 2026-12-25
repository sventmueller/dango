use super::*;
use crate::shell::fake::{Fake, scratch};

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

/// A bundle of a program for Apple Silicon, the decoder service and resources, with the dSYM of the app's program only.
fn bundle(test: &str) -> (PathBuf, PathBuf, PathBuf) {
    let dir = scratch(test);
    let app = dir.join("Dango.app");
    let contents = app.join("Contents");
    files::create_dir_all(contents.join("MacOS")).unwrap();
    files::create_dir_all(contents.join("Resources/js")).unwrap();
    files::create_dir_all(contents.join("_CodeSignature")).unwrap();
    files::write(contents.join("Info.plist"), vec![0; 100]).unwrap();
    let arm = macho(0x0100_000C, 2000, Some(1500));
    files::write(executable(&app), arm).unwrap();
    files::write(contents.join("_CodeSignature/CodeResources"), vec![0; 700]).unwrap();
    let decoder = SERVICES[0].executable(&app);
    files::create_dir_all(decoder.parent().unwrap()).unwrap();
    files::write(&decoder, macho(0x0100_000C, 800, None)).unwrap();
    files::write(contents.join("Resources/js/app.js"), vec![0; 300]).unwrap();
    files::write(contents.join("Resources/strings"), vec![0; 200]).unwrap();
    let dsyms = dir.join("dSYMs");
    let map = relocations(&dsyms.join(format!("{PROGRAM}.dSYM")), Processor::AppleSilicon, PROGRAM);
    files::create_dir_all(map.parent().unwrap()).unwrap();
    let text = [
        relocation("__RNvCs1_10serde_json4from", 0x1000, 0x3000),
        relocation("__RNvCs1_7similar4diff", 0x5000, 0x2400),
        relocation("__RNvCs1_5small4tiny", 0x8000, 0x100),
    ]
    .concat();
    files::write(&map, text).unwrap();
    (dir, app, dsyms)
}

fn plutil() -> Fake<impl FnMut(&Command, &str) -> crate::shell::fake::Answer> {
    Fake::new(|_: &Command, line: &str| {
        if line.starts_with("plutil -extract CFBundleShortVersionString raw -o - ") {
            (0, "1.2.3\n".into())
        } else {
            (1, String::new())
        }
    })
}

#[test]
fn a_bundle_is_measured_by_its_parts_and_the_crates_its_dsyms_record() {
    let (dir, app, dsyms) = bundle("size-measure");
    let mut sh = plutil();
    let (processor, sizes) = measure(&mut sh, &app, Some(&dsyms)).unwrap();
    assert_eq!(processor, Processor::AppleSilicon);
    assert_eq!(sizes.version.as_deref(), Some("1.2.3"));
    let parts: Vec<(&str, u64)> = sizes.parts.iter().map(|p| (p.name.as_str(), p.bytes)).collect();
    assert_eq!(
        parts,
        [
            ("bundle", 100 + 1500 + 800 + 300 + 200),
            ("program", 1500),
            ("service Decoder", 800),
            ("service Extensions", 0),
            ("resources", 500),
            ("resources/js", 300),
            ("frameworks", 0),
        ]
    );
    assert_eq!(
        sizes.crates,
        [
            entry(&format!("{PROGRAM}: serde_json"), 0x3000),
            entry(&format!("{PROGRAM}: similar"), 0x2400)
        ],
        "the small crate stays out, the decoder has no dSYM"
    );
    assert!(
        relocations(Path::new("/d"), Processor::Intel, "ide-decoder").ends_with("Relocations/x86_64/ide_decoder.yml")
    );
    files::remove_dir_all(&dir).unwrap();
}

#[test]
fn measuring_needs_a_bundle_and_reads_the_version_only_if_plutil_can() {
    let (dir, app, dsyms) = bundle("size-measure-odd");
    let mut sh = Fake::new(|_: &Command, _: &str| (1, String::new()));
    let error = measure(&mut sh, &dir.join("missing.app"), None).unwrap_err();
    assert!(
        error.starts_with("no bundle at ") && error.ends_with("cargo xtask release builds one"),
        "{error}"
    );
    assert!(sh.commands.is_empty());
    assert_eq!(measure(&mut sh, &app, Some(&dsyms)).unwrap().1.version, None);
    let (arm, intel) = (macho(0x0100_000C, 2000, None), macho(0x0100_0007, 1000, None));
    files::write(executable(&app), fat(&[(0x0100_000C, &arm), (0x0100_0007, &intel)])).unwrap();
    let both = measure(&mut sh, &app, Some(&dsyms)).unwrap_err();
    assert!(both.ends_with("is not built for one processor alone"), "{both}");
    files::remove_dir_all(&dir).unwrap();
}

#[test]
fn a_check_writes_the_measurement_and_fails_only_beyond_the_baseline() {
    let (dir, app, dsyms) = bundle("size-check");
    let out = dir.join("out");
    let baselines = dir.join("perf");
    files::create_dir_all(&baselines).unwrap();
    let baseline = baselines.join("size-arm64.json");
    let mut sh = plutil();
    check_against(&mut sh, &app, Some(&dsyms), &out, &baselines).unwrap();
    let measured = read(&out.join("size-arm64.json")).unwrap();
    assert_eq!(measured.version.as_deref(), Some("1.2.3"));
    assert_eq!(measured.crates.len(), 2);

    accept_into(&out.join("size-arm64.json"), &baseline).unwrap();
    assert_eq!(read(&baseline).unwrap(), measured);
    check_against(&mut sh, &app, Some(&dsyms), &out, &baselines).unwrap();

    let mut smaller = measured;
    smaller.parts[0].bytes = 1000;
    write(&baseline, &smaller).unwrap();
    let error = check_against(&mut sh, &app, Some(&dsyms), &out, &baselines).unwrap_err();
    assert!(error.contains("allows: bundle; if that is meant"), "{error}");
    assert!(
        error.ends_with(&format!(
            "{} as the new baseline",
            out.join("size-arm64.json").display()
        )),
        "{error}"
    );
    files::remove_dir_all(&dir).unwrap();
}

#[test]
fn accepting_needs_a_measurement_and_a_baseline_must_be_valid() {
    let dir = scratch("size-accept");
    let error = accept_into(&dir.join("size.json"), &dir.join("baseline.json")).unwrap_err();
    assert!(
        error.ends_with("; cargo xtask size or a release measures it"),
        "{error}"
    );
    assert!(!dir.join("baseline.json").exists());
    files::write(dir.join("broken.json"), "{").unwrap();
    assert!(
        read(&dir.join("broken.json"))
            .unwrap_err()
            .starts_with(&dir.join("broken.json").display().to_string())
    );
    files::remove_dir_all(&dir).unwrap();
}

#[test]
fn crates_without_a_relocation_map_are_reported_as_unmeasured() {
    let baseline = sizes(&[("bundle", 10)], &[("ide: serde_json", 1_000_000)]);
    let (lines, grown) = comparison(&sizes(&[("bundle", 10)], &[]), &baseline);
    assert!(grown.is_empty());
    assert_eq!(
        lines.last().unwrap(),
        "  crates unmeasured: no relocation map in the dSYMs"
    );
    assert!(
        lines
            .iter()
            .any(|l| l.starts_with("  changed") && l.contains("ide: serde_json")),
        "{lines:?}"
    );
    assert_eq!(change(20_000, 0), "+20 KB");
    assert_eq!(change(1_000, 2_000), "-1 KB, -50.0 %");
    assert_eq!(megabytes(1_234_567), "1.23 MB");
}

#[test]
fn c_libraries_are_named_by_their_symbols() {
    assert_eq!(c_library("_ring_core_0_17_sha256").as_deref(), Some("ring (C)"));
    assert_eq!(c_library("_ggml_add").as_deref(), Some("whisper.cpp (C)"));
    assert_eq!(c_library("_whisper_full").as_deref(), Some("whisper.cpp (C)"));
    assert_eq!(c_library("_ts_parser_new").as_deref(), Some("tree-sitter (C)"));
    assert_eq!(
        c_library("_tree_sitter_python").as_deref(),
        Some("tree-sitter-python (C)")
    );
    assert_eq!(c_library("_memcpy"), None);
    assert_eq!(field("symName: _a, symSize: 0x10 }", "symSize: 0x"), Some("10"));
    assert_eq!(field("nothing", "symName: "), None);
}
