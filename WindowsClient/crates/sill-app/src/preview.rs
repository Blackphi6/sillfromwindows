//! A saved Mac's last-frame preview: the tile's picture, as a JPEG under `previews/`.
//! OWNER: worker U1. The oracle is `iOSClient/ConnectionList.swift` (`previewPixels`,
//! `looksBlack`) and `KeyframePicture.swift`: the picture is at most 640 px wide, in the
//! video's shape, and a decode that came out black never replaces a good picture. What differs
//! from iOS is the source: iOS decodes the session's last *keyframe* at its end; this client
//! keeps the last *decoded frame* (the decoder's newest `VideoFrame`), which on a live session
//! is the same picture the person was looking at.

use crate::connection_list::{preview_pixels, BLACK_LEVEL};
use crate::model::{Picture, VideoFrame};
use std::sync::Arc;

/// Whether a decoded picture is black: no pixel with a colour channel brighter than
/// `BLACK_LEVEL`. `pixels`: `height` rows of `bytes_per_row` bytes, each pixel 4 bytes whose
/// first three are its colour (BGRX or RGBX: the fourth, alpha or padding, is not looked at);
/// the bytes after `width` pixels in a row are padding.
pub fn looks_black(pixels: &[u8], width: usize, height: usize, bytes_per_row: usize) -> bool {
    if width == 0
        || height == 0
        || bytes_per_row < width * 4
        || pixels.len() < bytes_per_row * (height - 1) + width * 4
    {
        return true;
    }
    for row in 0..height {
        let start = row * bytes_per_row;
        for x in 0..width {
            let p = start + x * 4;
            if pixels[p] > BLACK_LEVEL || pixels[p + 1] > BLACK_LEVEL || pixels[p + 2] > BLACK_LEVEL
            {
                return false;
            }
        }
    }
    true
}

/// The preview JPEG for a frame: at most 640 px wide, in the frame's shape. None when there is
/// no video, or when the picture came out black (a black decode must never replace a good
/// picture, so the old file stays).
pub fn preview_jpeg(frame: &VideoFrame) -> Option<Vec<u8>> {
    let (w, h) = preview_pixels(frame.width as f64, frame.height as f64)?;
    let mut rgba = Vec::with_capacity((w * h * 4) as usize);
    // Downscale by sampling the source BGRA frame: the tile shows the picture small, and a
    // nearest sample keeps the black test honest (no interpolation inventing brightness).
    for y in 0..h {
        let sy = (y as usize * frame.height as usize) / h as usize;
        for x in 0..w {
            let sx = (x as usize * frame.width as usize) / w as usize;
            let p = sy * frame.stride as usize + sx * 4;
            let px = frame.bgra.get(p..p + 4)?;
            rgba.extend_from_slice(&[px[2], px[1], px[0], px[3]]);
        }
    }
    if looks_black(&rgba, w as usize, h as usize, w as usize * 4) {
        return None;
    }
    let img = image::RgbaImage::from_raw(w, h, rgba)?;
    let mut out = Vec::new();
    let mut enc = image::codecs::jpeg::JpegEncoder::new_with_quality(&mut out, 80);
    enc.encode_image(&img).ok()?;
    Some(out)
}

/// Reads a stored preview JPEG back into a picture for a tile. `generation` changes when the
/// file is replaced, so the tile's texture is re-uploaded.
pub fn load_preview(bytes: &[u8], generation: u64) -> Option<Picture> {
    let img = image::load_from_memory(bytes).ok()?.to_rgba8();
    let (width, height) = img.dimensions();
    Some(Picture {
        width,
        height,
        rgba: Arc::new(img.into_raw()),
        generation,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn frame(w: u32, h: u32, bgra: Vec<u8>) -> VideoFrame {
        VideoFrame {
            width: w,
            height: h,
            stride: w * 4,
            bgra,
            serial: 1,
        }
    }

    #[test]
    fn a_bright_pixel_makes_a_jpeg_and_a_black_frame_makes_none() {
        let mut px = vec![0u8; 4 * 4 * 4];
        px[0] = 200; // one bright blue pixel in a 4x4 black frame
        let jpeg = preview_jpeg(&frame(4, 4, px)).expect("a picture with something in it");
        assert!(jpeg.starts_with(&[0xFF, 0xD8, 0xFF]));
        let pic = load_preview(&jpeg, 3).expect("the stored JPEG reads back");
        assert_eq!((pic.width, pic.height, pic.generation), (4, 4, 3));
        assert_eq!(pic.rgba.len(), 4 * 4 * 4);

        let black = frame(4, 4, vec![0u8; 4 * 4 * 4]);
        assert_eq!(preview_jpeg(&black), None);
        // At the black level itself, still black; one step above, a picture.
        let mut dim = vec![24u8; 4 * 4 * 4];
        assert_eq!(preview_jpeg(&frame(4, 4, dim.clone())), None);
        dim[0] = 25;
        assert!(preview_jpeg(&frame(4, 4, dim)).is_some());
    }

    #[test]
    fn a_big_frame_is_capped_at_640_wide_in_its_shape() {
        let bright = vec![255u8; 1920 * 1080 * 4];
        let jpeg = preview_jpeg(&frame(1920, 1080, bright)).expect("16:9 frame");
        let pic = load_preview(&jpeg, 0).unwrap();
        assert_eq!((pic.width, pic.height), (640, 360));
    }

    #[test]
    fn looks_black_ignores_alpha_and_row_padding() {
        // Bright alpha only: still black. Bright padding after the row's pixels: still black.
        let px = vec![0, 0, 0, 255, 0, 0, 0, 255, 200, 200, 200, 255];
        assert!(looks_black(&px, 2, 1, 12));
        let px = vec![0, 0, 0, 255, 30, 0, 0, 255];
        assert!(!looks_black(&px, 2, 1, 8));
        assert!(looks_black(&[], 0, 0, 0));
    }
}
