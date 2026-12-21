//! Normalize only bitmaps pasted from the clipboard. Existing files keep their bytes and
//! storage names, including images attached by older clients.

use std::io::Cursor;

use fern_core::attachment::{AttachmentTooLarge, MAX_ATTACHMENT_BYTES};
use image::{ImageFormat, ImageReader, Limits};

pub(super) fn storage_bytes(image: gpui::Image) -> anyhow::Result<Vec<u8>> {
    if image.format() != gpui::ImageFormat::Bmp {
        return Ok(image.bytes);
    }

    // A single raw 4096 x 2160 screenshot can exceed the 32 MiB sync limit.
    // Bound decoding separately and apply the attachment size limit to the encoded file.
    let budget = 4 * MAX_ATTACHMENT_BYTES;
    if image.bytes.len() as u64 > budget {
        return Err(AttachmentTooLarge.into());
    }
    let mut limits = Limits::default();
    limits.max_image_width = Some(16_384);
    limits.max_image_height = Some(16_384);
    limits.max_alloc = Some(budget);
    let mut reader = ImageReader::with_format(Cursor::new(image.bytes), ImageFormat::Bmp);
    reader.limits(limits);
    let decoded = reader.decode()?;
    let mut encoded = Cursor::new(Vec::new());
    decoded.write_to(&mut encoded, ImageFormat::Png)?;
    Ok(encoded.into_inner())
}

/// GPUI's Linux backend caches an image inside the application but only advertises
/// text targets to other programs. Own the original encoded MIME data for as long
/// as the X11 selection is ours, also supporting native Wayland data control.
#[cfg(all(target_os = "linux", not(test)))]
pub(super) fn copy_linux(format: gpui::ImageFormat, bytes: Vec<u8>) -> anyhow::Result<()> {
    use clipboard_rs::{Clipboard, ClipboardContext};
    use std::sync::Mutex;

    static OWNER: Mutex<Option<ClipboardContext>> = Mutex::new(None);
    let mut guard = OWNER.lock().unwrap_or_else(|e| e.into_inner());
    if guard.is_none() {
        *guard = Some(ClipboardContext::new().map_err(|err| anyhow::anyhow!("{err}"))?);
    }
    if let Some(clipboard) = &*guard {
        clipboard
            .set_buffer(format.mime_type(), bytes)
            .map_err(|err| anyhow::anyhow!("{err}"))?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use gpui::{Image, ImageFormat as ClipboardFormat};

    #[test]
    fn bitmap_paste_is_lossless_and_existing_encodings_pass_through() {
        let pixels = image::RgbImage::from_fn(256, 64, |x, y| image::Rgb([x as u8, y as u8, 223]));
        let mut bytes = Cursor::new(Vec::new());
        pixels.write_to(&mut bytes, ImageFormat::Bmp).unwrap();
        let bmp = bytes.into_inner();
        let png = storage_bytes(Image::from_bytes(ClipboardFormat::Bmp, bmp.clone())).unwrap();
        assert_eq!(image::guess_format(&png).unwrap(), ImageFormat::Png);
        assert!(png.len() < bmp.len());
        assert_eq!(image::load_from_memory(&png).unwrap().to_rgb8(), pixels);
        assert_eq!(
            storage_bytes(Image::from_bytes(ClipboardFormat::Png, png.clone())).unwrap(),
            png
        );
        for format in [
            ClipboardFormat::Jpeg,
            ClipboardFormat::Gif,
            ClipboardFormat::Webp,
        ] {
            let original = vec![3, 2, 1];
            assert_eq!(
                storage_bytes(Image::from_bytes(format, original.clone())).unwrap(),
                original
            );
        }
    }

    #[test]
    fn damaged_or_unbounded_bitmap_is_not_saved_under_a_png_extension() {
        assert!(storage_bytes(Image::from_bytes(ClipboardFormat::Bmp, b"BM".to_vec())).is_err());
        let mut bytes = Cursor::new(Vec::new());
        image::RgbImage::new(16_385, 1)
            .write_to(&mut bytes, ImageFormat::Bmp)
            .unwrap();
        assert!(
            storage_bytes(Image::from_bytes(ClipboardFormat::Bmp, bytes.into_inner())).is_err()
        );
    }
}
