use ide_companion::Detail;

use super::*;

#[test]
fn a_preview_answered_directly_carries_its_file_inline() {
    use base64::Engine;
    let folder = ide_core::testing::Scratch::new("server-direct-preview");
    let file = folder.path().join("heft.pdf");
    std::fs::write(&file, b"%PDF-1.7\x00\xff").unwrap();
    let preview = ide_companion::FilePreview {
        path: "heft.pdf".into(),
        size: 11,
        ..Default::default()
    };
    let answered = answered(Handled::DetailAsset(Detail::Preview(preview), file.clone()));
    assert_eq!(answered.outcome, Outcome::Done);
    let asset = base64::engine::general_purpose::STANDARD.decode(answered.asset.unwrap());
    assert_eq!(asset.unwrap(), std::fs::read(&file).unwrap());
    let gone = answered_gone(folder.path().join("missing.pdf"));
    assert!(
        matches!(gone.outcome, Outcome::Refused(_)),
        "a file that went is refused"
    );
}

fn answered_gone(file: std::path::PathBuf) -> Answered {
    answered(Handled::DetailAsset(Detail::Preview(Default::default()), file))
}
