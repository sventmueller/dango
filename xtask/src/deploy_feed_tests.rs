//! What the update feed has to offer before a deploy uploads anything.

use super::tests::deployment;
use super::*;
use crate::shell::fake::scratch;

/// A feed of `version` whose images for each processor have the length `images` and whose deltas those of `deltas`.
pub(super) fn feed_of(version: &str, signature: &str, images: u64, deltas: &[(&str, u64)]) -> String {
    let item = |processor: Processor| {
        let requirement = match processor {
            Processor::AppleSilicon => updates::APPLE_SILICON_ONLY,
            Processor::Intel => "",
        };
        let url = updates::image_url(updates::RELEASES, version, processor);
        let mut item = format!(
            "<item>\n<sparkle:version>{version}</sparkle:version>\n{requirement}\n<enclosure url=\"{url}\" \
             sparkle:edSignature=\"{signature}\" length=\"{images}\" type=\"application/octet-stream\"/>\n"
        );
        for (from, length) in deltas {
            item.push_str(&format!(
                "<enclosure url=\"{}\" sparkle:deltaFrom=\"{from}\" sparkle:edSignature=\"ZA==\" length=\"{length}\" \
                 type=\"application/octet-stream\"/>\n",
                updates::delta_url(updates::RELEASES, from, version, processor)
            ));
        }
        item + "</item>\n"
    };
    Processor::ALL.map(item).concat()
}

#[test]
fn only_a_feed_that_offers_the_signed_images_and_deltas_of_the_version_passes() {
    let dir = scratch("deploy-feed");
    for processor in Processor::ALL {
        files::write(dir.join(updates::image_name("0.1.3", processor)), [0u8; 42]).unwrap();
        for (from, length) in [("0.1.2", 7), ("0.1.1", 9)] {
            let delta = updates::delta_name(from, "0.1.3", processor);
            files::write(dir.join(delta), vec![0u8; length]).unwrap();
        }
    }
    let both = [("0.1.2", 7), ("0.1.1", 9)];
    let right = feed_of("0.1.3", "c2ln", 42, &both);
    files::write(dir.join(updates::FEED), &right).unwrap();
    deployment().check_feed(&dir).unwrap();
    let (arm, intel) = right.split_at(right.rfind("<item>").unwrap());
    for wrong in [
        feed_of("0.1.2", "c2ln", 42, &both),
        feed_of("0.1.3", "DRY-RUN-NOT-SIGNED", 42, &both),
        feed_of("0.1.3", "c2ln", 41, &both),
        feed_of("0.1.3", "c2ln", 42, &both[..1]),
        feed_of("0.1.3", "c2ln", 42, &[("0.1.2", 7), ("0.1.1", 8)]),
        feed_of("0.1.3", "c2ln", 42, &[("0.1.2", 7), ("0.1.1", 9), ("0.1.0", 5)]),
        arm.to_string(),
        format!("{intel}{arm}"),
        right.replace(updates::APPLE_SILICON_ONLY, ""),
    ] {
        files::write(dir.join(updates::FEED), wrong).unwrap();
        assert!(deployment().check_feed(&dir).is_err());
    }
    let mut without = deployment();
    without.files.retain(|file, _| !file.ends_with(".delta"));
    files::write(dir.join(updates::FEED), feed_of("0.1.3", "c2ln", 42, &[])).unwrap();
    without.check_feed(&dir).unwrap();
    files::remove_dir_all(&dir).unwrap();
}
