//! Reads the text of a PDF the user attached for the central agent (docs/phase-43.md, E669): the server app started as
//! a program of its own, which ends with the file whatever is wrong with it.

use std::fmt::Write as _;
use std::io::{Read, Write as _};
use std::time::{Duration, Instant};

use objc2::rc::{Retained, autoreleasepool};
use objc2::{AllocAnyThread, ClassType};
use objc2_foundation::{NSArray, NSData, NSDictionary, NSSize};
use objc2_pdf_kit::{PDFDisplayBox, PDFDocument, PDFPage};
use objc2_vision::{VNImageRequestHandler, VNRecognizeTextRequest, VNRequest};

/// How long pictures of text are read; the pages after that are only named.
const LOOKS: Duration = Duration::from_secs(40);
/// The longer side of the picture of a page, in points: 200 dots per inch of A4.
const SIDE: f64 = 2340.0;

/// Reads the PDF at standard input and writes its text to standard output, or why there is none to standard error.
pub(crate) fn serve() {
    let mut content = Vec::new();
    let read = std::io::stdin().lock().read_to_end(&mut content);
    let text = match read {
        Ok(_) => text(&content, Instant::now() + LOOKS),
        Err(_) => Err("it did not arrive"),
    };
    let written = match text {
        Ok(text) => std::io::stdout().lock().write_all(text.as_bytes()).is_ok(),
        Err(why) => {
            eprint!("{why}");
            false
        }
    };
    if !written {
        std::process::exit(1);
    }
}

fn text(content: &[u8], until: Instant) -> Result<String, &'static str> {
    let data = NSData::with_bytes(content);
    // SAFETY: the data is valid, and PDFKit gives none for one it cannot read.
    let document = unsafe { PDFDocument::initWithData(PDFDocument::alloc(), &data) };
    let document = document.ok_or("it is damaged")?;
    // SAFETY: plain getters of a valid document.
    let (is_locked, pages) = unsafe { (document.isLocked(), document.pageCount()) };
    if is_locked {
        return Err("it needs a password");
    }
    let mut text = String::new();
    for at in 0..pages {
        // SAFETY: the index is below the count of the pages.
        let Some(page) = (unsafe { document.pageAtIndex(at) }) else {
            continue;
        };
        let found = autoreleasepool(|_| of_page(&page, until));
        let _infallible = writeln!(text, "## Page {} of {pages}\n\n{}\n", at + 1, found.trim());
    }
    Ok(text)
}

fn of_page(page: &PDFPage, until: Instant) -> String {
    // SAFETY: a plain getter of a valid page.
    let own = unsafe { page.string() }
        .map(|text| text.to_string())
        .unwrap_or_default();
    if !own.trim().is_empty() {
        return own;
    }
    if Instant::now() >= until {
        return "(This page is a picture, and there was no time left to read it.)".to_owned();
    }
    match seen(page) {
        Some(text) if !text.is_empty() => format!("(Read from a picture, so letters may be wrong.)\n{text}"),
        Some(_) => "(There is no text on this page.)".to_owned(),
        None => "(This page is a picture that could not be read.)".to_owned(),
    }
}

/// The text macOS recognizes in the picture of `page`.
fn seen(page: &PDFPage) -> Option<String> {
    // SAFETY: a valid page draws itself into a picture that fits the size.
    let picture = unsafe { page.thumbnailOfSize_forBox(NSSize::new(SIDE, SIDE), PDFDisplayBox::CropBox) };
    // SAFETY: no rectangle, context or hints are given, which AppKit allows.
    let picture = unsafe { picture.CGImageForProposedRect_context_hints(std::ptr::null_mut(), None, None) }?;
    let request = VNRecognizeTextRequest::new();
    request.setUsesLanguageCorrection(true);
    request.setAutomaticallyDetectsLanguage(true);
    // SAFETY: the picture is valid and the options are empty.
    let handler = unsafe {
        VNImageRequestHandler::initWithCGImage_options(VNImageRequestHandler::alloc(), &picture, &NSDictionary::new())
    };
    let requests: Retained<NSArray<VNRequest>> = NSArray::from_slice(&[request.as_super().as_super()]);
    handler.performRequests_error(&requests).ok()?;
    let lines = request.results()?;
    let lines = lines.iter().filter_map(|line| line.topCandidates(1).firstObject());
    Some(
        lines
            .map(|line| line.string().to_string())
            .collect::<Vec<_>>()
            .join("\n"),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    const PLAIN: &[u8] = b"%PDF-1.4\n1 0 obj<</Type/Catalog/Pages 2 0 R>>endobj\n2 0 obj<</Type/Pages/Kids[3 0 R 5 0 R]/Count 2>>endobj\n3 0 obj<</Type/Page/Parent 2 0 R/MediaBox[0 0 300 200]/Contents 4 0 R/Resources<</Font<</F1 6 0 R>>>>>>endobj\n4 0 obj<</Length 44>>stream\nBT /F1 24 Tf 20 100 Td (Invoice 4711) Tj ET \nendstream endobj\n5 0 obj<</Type/Page/Parent 2 0 R/MediaBox[0 0 300 200]>>endobj\n6 0 obj<</Type/Font/Subtype/Type1/BaseFont/Helvetica>>endobj\ntrailer<</Root 1 0 R>>\n%%EOF";

    #[test]
    fn the_text_of_every_page_is_read_and_a_broken_file_says_so() {
        let read = text(PLAIN, Instant::now() + LOOKS).expect("a PDF");
        assert!(read.contains("## Page 1 of 2\n\nInvoice 4711"), "{read}");
        assert!(read.contains("## Page 2 of 2\n\n(There is no text"), "{read}");
        assert_eq!(text(b"%PDF-1.7", Instant::now()), Err("it is damaged"));
    }

    #[test]
    fn a_page_that_is_a_picture_is_read_too() {
        let data = NSData::with_bytes(PLAIN);
        // SAFETY: as in `text`.
        let document = unsafe { PDFDocument::initWithData(PDFDocument::alloc(), &data) }.expect("a PDF");
        // SAFETY: the document has two pages.
        let page = unsafe { document.pageAtIndex(0) }.expect("the page");
        assert_eq!(seen(&page).as_deref(), Some("Invoice 4711"));
    }
}
