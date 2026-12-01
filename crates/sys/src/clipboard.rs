//! Clipboard read/write (text and images) plus a cheap change counter.

use std::borrow::Cow;
use std::io::Cursor;

use baton_core::protocol::ClipboardItem;

#[derive(Debug, thiserror::Error)]
pub enum ClipboardError {
    #[error("clipboard: {0}")]
    Backend(String),
    #[error("image: {0}")]
    Image(String),
}

/// A number that changes whenever the clipboard contents change.
pub fn change_count() -> u64 {
    crate::platform::clipboard_change_count()
}

/// Read the current clipboard. Images are PNG-encoded; anything larger than
/// `max_bytes` is skipped.
pub fn read(images: bool, max_bytes: usize) -> Result<ClipboardItem, ClipboardError> {
    let mut cb = arboard::Clipboard::new().map_err(|e| ClipboardError::Backend(e.to_string()))?;
    let mut item = ClipboardItem::default();
    if let Ok(text) = cb.get_text() {
        if !text.is_empty() && text.len() <= max_bytes {
            item.text = Some(text);
        }
    }
    if images && item.text.is_none() {
        if let Ok(img) = cb.get_image() {
            if img.bytes.len() <= max_bytes.saturating_mul(4) {
                let png = encode_png(img.width as u32, img.height as u32, &img.bytes)?;
                if png.len() <= max_bytes {
                    item.png = Some(png);
                }
            }
        }
    }
    Ok(item)
}

pub fn write(item: &ClipboardItem) -> Result<(), ClipboardError> {
    let mut cb = arboard::Clipboard::new().map_err(|e| ClipboardError::Backend(e.to_string()))?;
    if let Some(text) = &item.text {
        cb.set_text(text.clone())
            .map_err(|e| ClipboardError::Backend(e.to_string()))?;
        return Ok(());
    }
    if let Some(png) = &item.png {
        let (w, h, rgba) = decode_png(png)?;
        cb.set_image(arboard::ImageData {
            width: w as usize,
            height: h as usize,
            bytes: Cow::Owned(rgba),
        })
        .map_err(|e| ClipboardError::Backend(e.to_string()))?;
    }
    Ok(())
}

fn encode_png(w: u32, h: u32, rgba: &[u8]) -> Result<Vec<u8>, ClipboardError> {
    let mut out = Vec::new();
    {
        let mut enc = png::Encoder::new(&mut out, w, h);
        enc.set_color(png::ColorType::Rgba);
        enc.set_depth(png::BitDepth::Eight);
        enc.set_compression(png::Compression::Fast);
        let mut writer = enc
            .write_header()
            .map_err(|e| ClipboardError::Image(e.to_string()))?;
        writer
            .write_image_data(rgba)
            .map_err(|e| ClipboardError::Image(e.to_string()))?;
    }
    Ok(out)
}

fn decode_png(data: &[u8]) -> Result<(u32, u32, Vec<u8>), ClipboardError> {
    let mut dec = png::Decoder::new(Cursor::new(data));
    dec.set_transformations(png::Transformations::EXPAND | png::Transformations::ALPHA);
    let mut reader = dec
        .read_info()
        .map_err(|e| ClipboardError::Image(e.to_string()))?;
    let size = reader
        .output_buffer_size()
        .ok_or_else(|| ClipboardError::Image("image too large".into()))?;
    let mut buf = vec![0; size];
    let info = reader
        .next_frame(&mut buf)
        .map_err(|e| ClipboardError::Image(e.to_string()))?;
    buf.truncate(info.buffer_size());
    let (w, h) = (info.width, info.height);
    let rgba = match info.color_type {
        png::ColorType::Rgba => buf,
        png::ColorType::Rgb => buf
            .chunks_exact(3)
            .flat_map(|p| [p[0], p[1], p[2], 255])
            .collect(),
        png::ColorType::GrayscaleAlpha => buf
            .chunks_exact(2)
            .flat_map(|p| [p[0], p[0], p[0], p[1]])
            .collect(),
        png::ColorType::Grayscale => buf.iter().flat_map(|g| [*g, *g, *g, 255]).collect(),
        png::ColorType::Indexed => {
            return Err(ClipboardError::Image("indexed PNG not expanded".into()));
        }
    };
    Ok((w, h, rgba))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn png_roundtrip() {
        let rgba: Vec<u8> = (0..4 * 3 * 2).map(|i| i as u8).collect();
        let png = encode_png(3, 2, &rgba).unwrap();
        let (w, h, back) = decode_png(&png).unwrap();
        assert_eq!((w, h), (3, 2));
        assert_eq!(back, rgba);
    }
}
