//! A cover for the preview to theme from: a JPEG or PNG, from a file or the
//! track's own art, made into the square rox would send. rox fits a cover
//! inside 256 by 256 keeping its shape, centred, with transparent bands
//! round it, and so does this, so the cover's colours come out the way the
//! renderer gets them.

use std::io::Cursor;

use zune_jpeg::JpegDecoder;
use zune_jpeg::zune_core::bytestream::ZCursor;
use zune_jpeg::zune_core::colorspace::ColorSpace;
use zune_jpeg::zune_core::options::DecoderOptions;

use roxr_ember::cover::SIDE;

/// An image's size and its RGBA8 pixels, top row first.
pub struct Image {
    pub width: usize,
    pub height: usize,
    pub rgba: Vec<u8>,
}

/// Decodes a JPEG or a PNG by its first bytes.
pub fn decode(bytes: &[u8]) -> Result<Image, String> {
    if bytes.starts_with(b"\x89PNG") {
        png(bytes)
    } else if bytes.starts_with(&[0xff, 0xd8]) {
        jpeg(bytes)
    } else {
        Err("the cover isn't a JPEG or a PNG".into())
    }
}

fn jpeg(bytes: &[u8]) -> Result<Image, String> {
    let options = DecoderOptions::default().jpeg_set_out_colorspace(ColorSpace::RGBA);
    let mut decoder = JpegDecoder::new_with_options(ZCursor::new(bytes), options);
    let rgba = decoder.decode().map_err(|e| format!("cover: {e:?}"))?;
    let info = decoder.info().ok_or("cover: no size in the JPEG")?;

    Ok(Image {
        width: usize::from(info.width),
        height: usize::from(info.height),
        rgba,
    })
}

fn png(bytes: &[u8]) -> Result<Image, String> {
    let mut decoder = png::Decoder::new(Cursor::new(bytes));
    decoder.set_transformations(png::Transformations::normalize_to_color8());
    let mut reader = decoder.read_info().map_err(|e| format!("cover: {e}"))?;
    let mut buffer = vec![0; reader.output_buffer_size().ok_or("cover: too big")?];
    let frame = reader
        .next_frame(&mut buffer)
        .map_err(|e| format!("cover: {e}"))?;
    buffer.truncate(frame.buffer_size());

    // Every colour type comes out as eight bits a channel, in one to four
    // channels.
    let rgba = match frame.color_type {
        png::ColorType::Rgba => buffer,
        png::ColorType::Rgb => buffer
            .as_chunks::<3>()
            .0
            .iter()
            .flat_map(|&[r, g, b]| [r, g, b, 255])
            .collect(),
        png::ColorType::GrayscaleAlpha => buffer
            .as_chunks::<2>()
            .0
            .iter()
            .flat_map(|&[g, a]| [g, g, g, a])
            .collect(),
        png::ColorType::Grayscale => buffer.iter().flat_map(|&g| [g, g, g, 255]).collect(),
        png::ColorType::Indexed => return Err("cover: a palette PNG wasn't expanded".into()),
    };

    Ok(Image {
        width: frame.width as usize,
        height: frame.height as usize,
        rgba,
    })
}

/// The image fitted into rox's 256 by 256 square. Each square pixel takes
/// the average of the image pixels under it, so a big cover isn't reduced
/// to every hundredth pixel.
pub fn square(image: &Image) -> Vec<u8> {
    let mut out = vec![0u8; SIDE * SIDE * 4];
    if image.width == 0 || image.height == 0 || image.rgba.len() < image.width * image.height * 4 {
        return out;
    }

    let scale = (SIDE as f32 / image.width as f32).min(SIDE as f32 / image.height as f32);
    let (w, h) = (
        ((image.width as f32 * scale).round() as usize).clamp(1, SIDE),
        ((image.height as f32 * scale).round() as usize).clamp(1, SIDE),
    );
    let (left, top) = ((SIDE - w) / 2, (SIDE - h) / 2);

    for y in 0..h {
        // The rows and columns of the image this pixel covers, at least one.
        let y0 = y * image.height / h;
        let y1 = ((y + 1) * image.height / h).max(y0 + 1);
        for x in 0..w {
            let x0 = x * image.width / w;
            let x1 = ((x + 1) * image.width / w).max(x0 + 1);

            let mut sum = [0u32; 4];
            for sy in y0..y1 {
                for sx in x0..x1 {
                    let at = (sy * image.width + sx) * 4;
                    for (total, &channel) in sum.iter_mut().zip(&image.rgba[at..at + 4]) {
                        *total += u32::from(channel);
                    }
                }
            }

            let count = ((y1 - y0) * (x1 - x0)) as u32;
            let at = ((top + y) * SIDE + left + x) * 4;
            for (out, total) in out[at..at + 4].iter_mut().zip(sum) {
                *out = (total / count) as u8;
            }
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_wide_cover_is_letterboxed() {
        let image = Image {
            width: 512,
            height: 256,
            rgba: [200, 40, 40, 255].repeat(512 * 256),
        };
        let square = square(&image);
        let alpha = |y: usize| square[(y * SIDE + 128) * 4 + 3];

        // A 2:1 cover fills rows 64 to 191, as the guide says.
        assert_eq!(alpha(63), 0);
        assert_eq!(alpha(64), 255);
        assert_eq!(alpha(191), 255);
        assert_eq!(alpha(192), 0);
        assert_eq!(&square[(128 * SIDE + 128) * 4..][..3], &[200, 40, 40]);
    }
}
