use std::collections::HashMap;
use std::path::{Path, PathBuf};

use ide_lsp::lsp_types::{Location, Position, Range as LspRange, Uri};

use super::*;

/// The rows as the sheet built them before E314: sorted on the main thread, a full copy of every open text, and
/// each line found by reading its file from the start; the titles the new rows must match.
fn before(
    root: &Path,
    mut locations: Vec<Location>,
    mut files: HashMap<PathBuf, Option<String>>,
    read: bool,
) -> Vec<(PathBuf, LspRange, String)> {
    locations.sort_by(|a, b| {
        (a.uri.as_str(), a.range.start.line, a.range.start.character).cmp(&(
            b.uri.as_str(),
            b.range.start.line,
            b.range.start.character,
        ))
    });
    locations
        .into_iter()
        .filter_map(|location| {
            let path = ide_lsp::uri::to_path(&location.uri)?;
            let shown = path.strip_prefix(root).unwrap_or(&path).display().to_string();
            let line = location.range.start.line;
            let text = files
                .entry(path.clone())
                .or_insert_with(|| read.then(|| std::fs::read_to_string(&path).ok()).flatten());
            let excerpt: String = text
                .as_deref()
                .and_then(|t| t.lines().nth(usize::try_from(line).unwrap()))
                .map(|l| l.trim().chars().take(140).collect())
                .unwrap_or_default();
            Some((path, location.range, format!("{shown}:{}   {excerpt}", line + 1)))
        })
        .collect()
}

fn rows(entries: Vec<Entry>) -> Vec<(PathBuf, LspRange, String)> {
    entries.into_iter().map(|e| (e.path, e.range, e.title)).collect()
}

fn at(path: &Path, line: u32, character: u32) -> Location {
    let start = Position::new(line, character);
    Location::new(
        ide_lsp::uri::from_path(path),
        LspRange::new(start, Position::new(line, character + 3)),
    )
}

/// A folder of its own for one test, empty.
fn folder(name: &str) -> PathBuf {
    let root = std::env::temp_dir().join(format!("ide-lsp-listing-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&root);
    std::fs::create_dir_all(&root).unwrap();
    root
}

/// A large text with indented, empty, blank, long, non-ASCII and CRLF lines and trailing whitespace.
fn large_text(lines: usize) -> String {
    let mut text = String::new();
    for n in 0..lines {
        let line = match n % 9 {
            0 => format!("    fn item_{n}() {{}}   "),
            1 => String::new(),
            2 => "\t \t".to_string(),
            3 => format!("\t// {}", "ä€😀".repeat(80)),
            4 => format!("  {} end", "x".repeat(200)),
            5 => format!("{}{} ", " ".repeat(10), "y".repeat(139)),
            6 => format!("{}  \t", "z".repeat(140)),
            7 => format!("let value_{n} = {n};\r"),
            _ => format!("\u{a0}nbsp {n}\u{3000}"),
        };
        text.push_str(&line);
        text.push('\n');
    }
    text
}

/// Pseudo-random numbers, the same in every run.
fn numbers(seed: u64) -> impl Iterator<Item = u64> {
    let mut state = seed;
    std::iter::repeat_with(move || {
        state = state
            .wrapping_mul(6_364_136_223_846_793_005)
            .wrapping_add(1_442_695_040_888_963_407);
        state >> 33
    })
}

#[test]
fn many_hits_in_one_large_file_keep_their_order_and_excerpts_open_or_closed() {
    let root = folder("large");
    let path = root.join("src/big.rs");
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    let text = large_text(20_000);
    std::fs::write(&path, &text).unwrap();
    let mut locations: Vec<Location> = numbers(7)
        .take(5_000)
        .map(|n| at(&path, u32::try_from(n % 20_010).unwrap(), u32::try_from(n % 7).unwrap()))
        .collect();
    locations.push(at(&path, 42, 0));
    locations.push(at(&path, 42, 0));

    let closed = before(&root, locations.clone(), HashMap::new(), true);
    assert_eq!(rows(entries(&root, locations.clone(), &Open::new(), true)), closed);

    let open = Open::from([(path.clone(), Text::new(&text))]);
    let copied = HashMap::from([(path.clone(), Some(text.clone()))]);
    assert_eq!(
        rows(entries(&root, locations.clone(), &open, false)),
        before(&root, locations, copied, false)
    );
    assert!(closed.iter().any(|(_, _, title)| title.starts_with("src/big.rs:")));
    let _ = std::fs::remove_dir_all(&root);
}

#[test]
fn hits_spread_over_open_modified_and_closed_files_keep_their_order_and_excerpts() {
    let root = folder("spread");
    let (open_file, modified, closed, missing) = (
        root.join("a.rs"),
        root.join("b/c.rs"),
        root.join("d.rs"),
        root.join("gone.rs"),
    );
    std::fs::create_dir_all(root.join("b")).unwrap();
    std::fs::write(&open_file, "fn a() {}\n  call();\n").unwrap();
    std::fs::write(&modified, "on disk 0\non disk 1\non disk 2\n").unwrap();
    std::fs::write(&closed, large_text(300)).unwrap();
    let outside = PathBuf::from("/elsewhere/lib.rs");
    let edited = "edited 0\r\n    edited 1\r\nedited 2 \r\nadded 3\r\n";
    let mut locations = vec![
        at(&closed, 250, 2),
        at(&modified, 3, 0),
        at(&open_file, 1, 4),
        at(&missing, 0, 0),
        at(&closed, 4, 0),
        at(&modified, 1, 0),
        at(&outside, 9, 0),
        at(&open_file, 0, 3),
        at(&closed, 4, 0),
        at(&closed, 999, 0),
        at(&modified, 1, 0),
    ];
    let other: Uri = "untitled:Untitled-1".parse().unwrap();
    locations.push(Location::new(other, LspRange::default()));

    let open = Open::from([
        (
            open_file.clone(),
            Text::new(&std::fs::read_to_string(&open_file).unwrap()),
        ),
        (modified.clone(), Text::new(edited)),
    ]);
    let copied: HashMap<PathBuf, Option<String>> = open
        .iter()
        .map(|(path, text)| (path.clone(), Some(text.to_string())))
        .collect();
    let now = rows(entries(&root, locations.clone(), &open, true));
    assert_eq!(now, before(&root, locations.clone(), copied.clone(), true));
    assert_eq!(
        rows(entries(&root, locations.clone(), &open, false)),
        before(&root, locations, copied, false)
    );
    let titles: Vec<&str> = now.iter().map(|(_, _, title)| title.as_str()).collect();
    assert!(
        titles.contains(&"b/c.rs:2   edited 1"),
        "the modified file shows the editor's text: {titles:?}"
    );
    assert!(titles.contains(&"b/c.rs:4   added 3"));
    assert!(titles.contains(&"gone.rs:1   "));
    assert!(titles.contains(&"/elsewhere/lib.rs:10   "));
    let _ = std::fs::remove_dir_all(&root);
}

#[test]
fn a_lone_carriage_return_breaks_a_line_in_a_closed_file_as_in_an_open_one() {
    let root = folder("cr");
    let path = root.join("mac.txt");
    let text = "first\rsecond\r\nthird\nfourth";
    std::fs::write(&path, text).unwrap();
    let locations: Vec<Location> = (0..5).map(|line| at(&path, line, 0)).collect();
    let open = Open::from([(path.clone(), Text::new(text))]);
    let read = rows(entries(&root, locations.clone(), &Open::new(), true));
    assert_eq!(read, rows(entries(&root, locations, &open, false)));
    let titles: Vec<&str> = read.iter().map(|(_, _, title)| title.as_str()).collect();
    assert_eq!(
        titles,
        [
            "mac.txt:1   first",
            "mac.txt:2   second",
            "mac.txt:3   third",
            "mac.txt:4   fourth",
            "mac.txt:5   "
        ]
    );
    let _ = std::fs::remove_dir_all(&root);
}

#[test]
fn an_excerpt_is_the_trimmed_line_cut_after_its_characters() {
    for line in [
        "",
        "   ",
        "  a  ",
        "\tword\u{3000}",
        &"q".repeat(200),
        &format!("  {}   ", "r".repeat(140)),
        &format!("{} s", "t".repeat(139)),
    ] {
        let expected: String = line.trim().chars().take(EXCERPT).collect();
        assert_eq!(excerpt(line.chars()), expected, "{line:?}");
    }
}
