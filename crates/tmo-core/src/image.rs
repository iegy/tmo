// Copyright (c) 2026 Mohammed Hussein (https://iegy.net)
// SPDX-License-Identifier: Apache-2.0

//! `IMAG` payloads (spec §4.5): recognizing PNG, JPEG and WebP files and
//! reading their size from the header, without decoding pixels.

/// The largest image a document may hold, in pixels per side and in total.
/// Decoding is what costs memory, so readers can rely on these limits.
pub const MAX_SIDE: u32 = 16_384;
pub const MAX_PIXELS: u64 = 64_000_000;

/// An image file format allowed in `IMAG` chunks.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ImageFormat {
    Png,
    Jpeg,
    Webp,
}

impl ImageFormat {
    pub fn mime(self) -> &'static str {
        match self {
            ImageFormat::Png => "image/png",
            ImageFormat::Jpeg => "image/jpeg",
            ImageFormat::Webp => "image/webp",
        }
    }

    pub fn extension(self) -> &'static str {
        match self {
            ImageFormat::Png => "png",
            ImageFormat::Jpeg => "jpg",
            ImageFormat::Webp => "webp",
        }
    }
}

/// What the header of an image file says.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ImageInfo {
    pub format: ImageFormat,
    pub width: u32,
    pub height: u32,
    /// Colour components of a JPEG (1 gray, 3 colour, 4 CMYK); 0 otherwise.
    pub components: u8,
}

impl ImageInfo {
    /// Whether the size is within [`MAX_SIDE`] and [`MAX_PIXELS`].
    pub fn within_limits(&self) -> bool {
        self.width > 0
            && self.height > 0
            && self.width <= MAX_SIDE
            && self.height <= MAX_SIDE
            && u64::from(self.width) * u64::from(self.height) <= MAX_PIXELS
    }
}

/// Reads the format and size of a PNG, JPEG or WebP file. `None` for
/// anything else, or a header too damaged to read.
///
/// ```
/// let png = b"\x89PNG\r\n\x1a\n\0\0\0\x0dIHDR\0\0\x01\x00\0\0\0\x80\x08\x06\0\0\0";
/// let info = tmo_core::image::image_info(png).unwrap();
/// assert_eq!((info.width, info.height), (256, 128));
/// ```
pub fn image_info(data: &[u8]) -> Option<ImageInfo> {
    if data.starts_with(b"\x89PNG\r\n\x1a\n") {
        png(data)
    } else if data.starts_with(&[0xFF, 0xD8, 0xFF]) {
        jpeg(data)
    } else if data.len() >= 16 && &data[0..4] == b"RIFF" && &data[8..12] == b"WEBP" {
        webp(data)
    } else {
        None
    }
}

fn be16(d: &[u8], at: usize) -> Option<u32> {
    Some(u32::from(u16::from_be_bytes(
        d.get(at..at + 2)?.try_into().ok()?,
    )))
}

fn be32(d: &[u8], at: usize) -> Option<u32> {
    Some(u32::from_be_bytes(d.get(at..at + 4)?.try_into().ok()?))
}

fn le24(d: &[u8], at: usize) -> Option<u32> {
    let b = d.get(at..at + 3)?;
    Some(u32::from(b[0]) | u32::from(b[1]) << 8 | u32::from(b[2]) << 16)
}

fn png(d: &[u8]) -> Option<ImageInfo> {
    if d.get(12..16)? != b"IHDR" {
        return None;
    }
    Some(ImageInfo {
        format: ImageFormat::Png,
        width: be32(d, 16)?,
        height: be32(d, 20)?,
        components: 0,
    })
}

fn jpeg(d: &[u8]) -> Option<ImageInfo> {
    let mut i = 2;
    loop {
        // Markers start with 0xFF, possibly padded with more 0xFF bytes.
        if *d.get(i)? != 0xFF {
            return None;
        }
        while *d.get(i)? == 0xFF {
            i += 1;
        }
        let marker = *d.get(i)?;
        i += 1;
        match marker {
            // Markers without a length.
            0x01 | 0xD0..=0xD7 => continue,
            // End of image, or start of scan before any frame header.
            0xD9 | 0xDA => return None,
            // Start of frame (every kind but DHT, JPG and DAC).
            0xC0..=0xCF if !matches!(marker, 0xC4 | 0xC8 | 0xCC) => {
                return Some(ImageInfo {
                    format: ImageFormat::Jpeg,
                    height: be16(d, i + 3)?,
                    width: be16(d, i + 5)?,
                    components: *d.get(i + 7)?,
                });
            }
            _ => {
                let len = be16(d, i)? as usize;
                if len < 2 {
                    return None;
                }
                i += len;
            }
        }
    }
}

fn webp(d: &[u8]) -> Option<ImageInfo> {
    let (width, height) = match d.get(12..16)? {
        b"VP8 " => {
            // Key frame start code, then 14-bit sizes.
            if d.get(23..26)? != [0x9D, 0x01, 0x2A] {
                return None;
            }
            let w = u32::from(u16::from_le_bytes(d.get(26..28)?.try_into().ok()?)) & 0x3FFF;
            let h = u32::from(u16::from_le_bytes(d.get(28..30)?.try_into().ok()?)) & 0x3FFF;
            (w, h)
        }
        b"VP8L" => {
            if *d.get(20)? != 0x2F {
                return None;
            }
            let b = d.get(21..25)?;
            let bits = u32::from_le_bytes(b.try_into().ok()?);
            (1 + (bits & 0x3FFF), 1 + ((bits >> 14) & 0x3FFF))
        }
        b"VP8X" => (1 + le24(d, 24)?, 1 + le24(d, 27)?),
        _ => return None,
    };
    Some(ImageInfo {
        format: ImageFormat::Webp,
        width,
        height,
        components: 0,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn jpeg_skips_segments_to_the_frame_header() {
        let mut d = vec![0xFF, 0xD8];
        // APP0 with a 16-byte body, then SOF2 (progressive).
        d.extend([0xFF, 0xE0, 0x00, 0x10]);
        d.extend([0u8; 14]);
        d.extend([
            0xFF, 0xFF, 0xC2, 0x00, 0x11, 0x08, 0x01, 0xE0, 0x02, 0x80, 0x03,
        ]);
        let info = image_info(&d).unwrap();
        assert_eq!(
            (info.format, info.width, info.height, info.components),
            (ImageFormat::Jpeg, 640, 480, 3)
        );
        // DHT (0xC4) is not a frame header.
        let mut bad = vec![0xFF, 0xD8, 0xFF, 0xC4, 0x00, 0x02, 0xFF, 0xD9];
        assert_eq!(image_info(&bad), None);
        bad.truncate(5);
        assert_eq!(image_info(&bad), None);
    }

    #[test]
    fn webp_variants() {
        let riff = |chunk: &[u8], body: &[u8]| {
            let mut d = b"RIFF\0\0\0\0WEBP".to_vec();
            d.extend(chunk);
            d.extend([0u8; 4]);
            d.extend(body);
            d
        };
        let lossy = riff(
            b"VP8 ",
            &[0, 0, 0, 0x9D, 0x01, 0x2A, 0x20, 0x03, 0x58, 0x02],
        );
        assert_eq!(
            image_info(&lossy).map(|i| (i.width, i.height)),
            Some((800, 600))
        );
        // 100 x 50: (w-1) = 99 in bits 0-13, (h-1) = 49 in bits 14-27.
        let bits: u32 = 99 | (49 << 14);
        let mut body = vec![0x2F];
        body.extend(bits.to_le_bytes());
        let lossless = riff(b"VP8L", &body);
        assert_eq!(
            image_info(&lossless).map(|i| (i.width, i.height)),
            Some((100, 50))
        );
        let ext = riff(b"VP8X", &[0, 0, 0, 0, 0x3F, 0x01, 0x00, 0xC7, 0x00, 0x00]);
        assert_eq!(
            image_info(&ext).map(|i| (i.width, i.height)),
            Some((320, 200))
        );
    }

    #[test]
    fn limits() {
        let info = |w, h| ImageInfo {
            format: ImageFormat::Png,
            width: w,
            height: h,
            components: 0,
        };
        assert!(info(4000, 3000).within_limits());
        assert!(!info(0, 10).within_limits());
        assert!(!info(16_385, 10).within_limits());
        assert!(!info(16_000, 16_000).within_limits());
    }
}
