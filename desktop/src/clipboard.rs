//! What a ⌘V in the composer should do: paste the text, or attach a picture or a file copied from Finder.
//!
//! egui only ever hands the app `Event::Paste(String)`: `egui-winit` asks the windowing layer for the *text* of the
//! clipboard, so a copied screenshot or a file copied in Finder arrives as no event at all — ⌘V did nothing there.
//! This module looks at the clipboard itself, through `arboard`, and decides before egui sees the keystroke.
//!
//! The rule is the one the iPhone, iPad and Mac Swift apps use (⌘V with an image or with image/PDF files on the
//! clipboard attaches them instead of pasting text), and the one `Attach` uses for dropped files: pictures are read by
//! a vision model, PDFs and text files become their text.

use std::path::PathBuf;

/// What the user had copied.
#[derive(Debug, Clone, PartialEq)]
pub enum Contents {
    /// Pictures and other files copied in Finder.
    Files(Vec<PathBuf>),
    /// A copied image without a file behind it: a screenshot, or a picture copied out of a browser or a document.
    /// Encoded the way a file would be, as PNG, so that every reader of attachments sees a picture.
    Picture(Vec<u8>),
}

/// The file types the composer attaches, lowercased and without the dot; the same list as the Swift app's.
const ATTACHABLE: [&str; 10] = ["png", "jpg", "jpeg", "heic", "gif", "tiff", "tif", "webp", "bmp", "pdf"];

pub fn is_attachable(path: &std::path::Path) -> bool {
    path.extension().is_some_and(|extension| ATTACHABLE.contains(&extension.to_string_lossy().to_lowercase().as_str()))
}

/// What is on the clipboard, if it is something to attach.
///
/// `Ok(None)` means "not for us": an empty clipboard, plain text, or a file the composer would only make text of
/// anyway — ⌘V then pastes text as it always did.
pub fn attachment() -> Result<Option<Contents>, String> {
    let mut clipboard = arboard::Clipboard::new().map_err(|e| format!("The clipboard isn't available: {e}"))?;

    // Files copied in Finder come first: some of them also carry an image representation (a copied .png among them),
    // but only the file list knows the picture's name and that it really is a picture on disk.
    let files = match clipboard.get().file_list() {
        Ok(files) => files,
        // A clipboard with a picture rather than files answers `ContentNotAvailable`, as does one without any file
        // list at all; neither is an error worth telling the user about.
        Err(_) => Vec::new(),
    };
    let attachable: Vec<PathBuf> = files.into_iter().filter(|path| is_attachable(path)).collect();
    if !attachable.is_empty() {
        return Ok(Some(Contents::Files(attachable)));
    }

    // A copied image whose bytes are a picture file format (what a browser or Acorn puts there) is passed on as it is.
    // A screenshot is raw pixels, and is written out as PNG.
    match clipboard.get_image() {
        Ok(image) => {
            let bytes = image.bytes.into_owned();
            if crate::extract::is_picture(&bytes) {
                return Ok(Some(Contents::Picture(bytes)));
            }
            Ok(Some(Contents::Picture(png(image.width, image.height, &bytes)?)))
        }
        Err(_) => Ok(None),
    }
}

/// Raw RGBA pixels as a PNG file.
fn png(width: usize, height: usize, rgba: &[u8]) -> Result<Vec<u8>, String> {
    let width = u32::try_from(width).map_err(|_| "That picture is too wide to read".to_string())?;
    let height = u32::try_from(height).map_err(|_| "That picture is too tall to read".to_string())?;
    let picture = image::RgbaImage::from_raw(width, height, rgba.to_vec())
        .ok_or_else(|| "The clipboard's picture is damaged".to_string())?;
    let mut bytes = Vec::new();
    image::DynamicImage::ImageRgba8(picture)
        .write_to(&mut std::io::Cursor::new(&mut bytes), image::ImageFormat::Png)
        .map_err(|e| format!("Can't save the clipboard's picture: {e}"))?;
    Ok(bytes)
}

/// Whether ⌘V should attach rather than paste, asked before the clipboard is read twice.
pub fn has_attachment() -> bool {
    matches!(attachment(), Ok(Some(_)))
}

/// The name an attachment of a pasted picture gets, numbered so that several in one message stay apart.
pub fn picture_name(existing: &[String]) -> String {
    let copied = existing.iter().filter(|name| name.starts_with("Copied picture")).count();
    if copied == 0 { "Copied picture.png".to_string() } else { format!("Copied picture {}.png", copied + 1) }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_file_types_attached_are_the_swift_apps() {
        assert!(is_attachable(std::path::Path::new("/tmp/shot.png")));
        assert!(is_attachable(std::path::Path::new("/tmp/SHOT.PNG")));
        assert!(is_attachable(std::path::Path::new("/tmp/report.pdf")));
        assert!(!is_attachable(std::path::Path::new("/tmp/notes.txt")));
        assert!(!is_attachable(std::path::Path::new("/tmp/movie.mp4")));
        assert!(!is_attachable(std::path::Path::new("/tmp/README")));
    }

    #[test]
    fn a_pasted_picture_gets_a_name_of_its_own() {
        assert_eq!(picture_name(&[]), "Copied picture.png");
        assert_eq!(picture_name(&["notes.txt".into()]), "Copied picture.png");
        assert_eq!(picture_name(&["Copied picture.png".into()]), "Copied picture 2.png");
    }

    #[test]
    fn a_screenshot_becomes_a_png_a_vision_model_can_read() {
        // Two raw pixels, the way a screenshot reaches the clipboard.
        let rgba = vec![255, 0, 0, 255, 0, 255, 0, 255];
        let bytes = png(2, 1, &rgba).unwrap();
        assert!(bytes.starts_with(b"\x89PNG"), "not a PNG");
        // A 2x1 picture, according to its header.
        assert_eq!(&bytes[16..24], &[0, 0, 0, 2, 0, 0, 0, 1]);
        assert!(crate::extract::is_picture(&bytes), "the attachment reader wouldn't see a picture");
    }

    #[test]
    fn pixels_that_are_not_a_whole_picture_are_refused() {
        assert!(png(2, 2, &[0, 0, 0, 255]).is_err());
    }
}
