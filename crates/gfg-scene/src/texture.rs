//! A model's pictures as 8-bit RGBA (`Texture`): decoded from the PNG or JPEG bytes a glb
//! embeds (`decode_png`, `decode_jpeg`), and shrunk into the chain of smaller copies a GPU reads
//! a far-off surface from (`Texture::mip_chain`). `model` decodes each image of a file once;
//! `model_gpu` builds the chain when it uploads. Nothing here touches the GPU.
//!
//! Either decoder refuses a picture over `MAX_TEXTURE_SIDE` a side before decoding its pixels,
//! so an oversized one costs nothing: 2048 is the largest side every WebGL2 device must take.
//! A colour texture's chain is averaged in linear light (a base colour or a glow, sRGB-encoded
//! bytes); a data texture's (a normal map, the occlusion/roughness/metal map) byte by byte.

use zune_jpeg::zune_core::bytestream::ZCursor;
use zune_jpeg::zune_core::colorspace::ColorSpace;
use zune_jpeg::zune_core::options::DecoderOptions;
use zune_jpeg::JpegDecoder;

/// The largest side a texture may have: what every WebGL2 device must accept.
pub const MAX_TEXTURE_SIDE: u32 = 2048;

/// A picture: `width` by `height` pixels, four bytes each (red, green, blue, alpha), rows top
/// first.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Texture {
    pub width: u32,
    pub height: u32,
    pub rgba: Vec<u8>,
}

impl Texture {
    /// One pixel of `rgba`: what a material with no texture of a kind samples.
    pub fn solid(rgba: [u8; 4]) -> Texture {
        Texture {
            width: 1,
            height: 1,
            rgba: rgba.to_vec(),
        }
    }

    /// This picture and each half-size copy of it down to one pixel (a side that is odd loses
    /// its last row or column's half, as a GPU's own chain does), each pixel the average of the
    /// two by two above it. `colour` averages in linear light, for sRGB-encoded colour; else
    /// the bytes are averaged as they are, for data.
    pub fn mip_chain(&self, colour: bool) -> Vec<Texture> {
        let mut chain = vec![self.clone()];
        let to_linear = srgb_to_linear_table();
        while let Some(last) = chain.last() {
            if last.width == 1 && last.height == 1 {
                break;
            }
            let next = last.half(colour.then_some(&to_linear));
            chain.push(next);
        }
        chain
    }

    /// Half the size (at least one pixel a side), each pixel the average of the up to two by
    /// two it covers; the colour channels in linear light when `to_linear` is given.
    fn half(&self, to_linear: Option<&[f32; 256]>) -> Texture {
        let (w, h) = ((self.width / 2).max(1), (self.height / 2).max(1));
        let mut rgba = Vec::with_capacity((w * h * 4) as usize);
        for y in 0..h {
            for x in 0..w {
                let xs = [2 * x, (2 * x + 1).min(self.width - 1)];
                let ys = [2 * y, (2 * y + 1).min(self.height - 1)];
                for channel in 0..4 {
                    let mut sum = 0.0f32;
                    for &sy in &ys {
                        for &sx in &xs {
                            let byte = self.rgba[((sy * self.width + sx) * 4 + channel) as usize];
                            sum += match to_linear {
                                Some(table) if channel < 3 => table[byte as usize],
                                _ => f32::from(byte),
                            };
                        }
                    }
                    let mean = sum / 4.0;
                    let byte = match to_linear {
                        Some(_) if channel < 3 => linear_to_srgb_byte(mean),
                        _ => mean.round().clamp(0.0, 255.0) as u8,
                    };
                    rgba.push(byte);
                }
            }
        }
        Texture {
            width: w,
            height: h,
            rgba,
        }
    }
}

/// Each sRGB byte's linear light, 0 to 1.
fn srgb_to_linear_table() -> [f32; 256] {
    std::array::from_fn(|i| {
        let c = i as f32 / 255.0;
        if c <= 0.04045 {
            c / 12.92
        } else {
            ((c + 0.055) / 1.055).powf(2.4)
        }
    })
}

/// Linear light, 0 to 1, as the nearest sRGB byte.
fn linear_to_srgb_byte(l: f32) -> u8 {
    let l = l.clamp(0.0, 1.0);
    let c = if l <= 0.003_130_8 {
        l * 12.92
    } else {
        1.055 * l.powf(1.0 / 2.4) - 0.055
    };
    (c * 255.0).round().clamp(0.0, 255.0) as u8
}

/// Refuses a picture of `width` by `height` over `MAX_TEXTURE_SIDE` a side, or with no pixels.
fn check_side(width: u32, height: u32) -> Result<(), String> {
    if width == 0 || height == 0 {
        return Err(format!(
            "the picture is {width} by {height} pixels: it has none"
        ));
    }
    if width > MAX_TEXTURE_SIDE || height > MAX_TEXTURE_SIDE {
        return Err(format!(
            "the picture is {width} by {height} pixels: a texture is at most {MAX_TEXTURE_SIDE} \
             a side, the most every WebGL2 device takes"
        ));
    }
    Ok(())
}

/// A PNG's pixels as 8-bit RGBA, refused over `MAX_TEXTURE_SIDE` a side.
pub fn decode_png(bytes: &[u8]) -> Result<Texture, String> {
    let mut decoder = png::Decoder::new(bytes);
    // Palettes, low bit depths and 16-bit channels all come out as 8-bit channels.
    decoder.set_transformations(png::Transformations::normalize_to_color8());
    let mut reader = decoder.read_info().map_err(|e| format!("not a PNG: {e}"))?;
    check_side(reader.info().width, reader.info().height)?;
    let mut buffer = vec![0; reader.output_buffer_size()];
    let frame = reader
        .next_frame(&mut buffer)
        .map_err(|e| format!("the PNG's pixels did not read: {e}"))?;
    let pixels = &buffer[..frame.buffer_size()];
    let rgba = match frame.color_type {
        png::ColorType::Rgba => pixels.to_vec(),
        png::ColorType::Rgb => pixels
            .as_chunks::<3>()
            .0
            .iter()
            .flat_map(|&[r, g, b]| [r, g, b, 255])
            .collect(),
        png::ColorType::GrayscaleAlpha => pixels
            .as_chunks::<2>()
            .0
            .iter()
            .flat_map(|&[g, a]| [g, g, g, a])
            .collect(),
        png::ColorType::Grayscale => pixels.iter().flat_map(|&g| [g, g, g, 255]).collect(),
        png::ColorType::Indexed => return Err("an indexed PNG was not expanded".to_string()),
    };
    sized(frame.width, frame.height, rgba)
}

/// A JPEG's pixels as 8-bit RGBA with alpha 255 (a JPEG has none), refused over
/// `MAX_TEXTURE_SIDE` a side. A colour (YCbCr or RGB) and a greyscale JPEG are read; a CMYK one,
/// a print format no texture tool writes, is refused, saying so.
pub fn decode_jpeg(bytes: &[u8]) -> Result<Texture, String> {
    // The header is read with the decoder's own size limits opened to the most a JPEG can say,
    // so a picture too large is refused by `check_side` in these words.
    let largest = usize::from(u16::MAX);
    let open = DecoderOptions::default()
        .set_max_width(largest)
        .set_max_height(largest);
    let mut decoder = JpegDecoder::new_with_options(ZCursor::new(bytes), open);
    decoder
        .decode_headers()
        .map_err(|e| format!("not a JPEG: {e}"))?;
    let info = decoder
        .info()
        .ok_or_else(|| "the JPEG's header did not read".to_string())?;
    let (width, height) = (u32::from(info.width), u32::from(info.height));
    check_side(width, height)?;
    let input = decoder
        .input_colorspace()
        .ok_or_else(|| "the JPEG's header did not read".to_string())?;
    let grey = match input {
        ColorSpace::YCbCr | ColorSpace::RGB => false,
        // An Adobe marker's transform 0 is labelled CMYK on three channels too, which the
        // decoder reads as untransformed RGB.
        ColorSpace::CMYK if info.components == 3 => false,
        ColorSpace::Luma => true,
        other => {
            return Err(format!(
                "the JPEG's colours are {other:?}: a texture is a colour (RGB) or greyscale JPEG"
            ))
        }
    };
    let (out, channels) = if grey {
        (ColorSpace::Luma, 1)
    } else {
        (ColorSpace::RGB, 3)
    };
    // The decoder picks its conversion as it reads the header, so the pixels are read by a
    // second decoder told the output from the start.
    let options = DecoderOptions::default().jpeg_set_out_colorspace(out);
    let mut decoder = JpegDecoder::new_with_options(ZCursor::new(bytes), options);
    let pixels = decoder
        .decode()
        .map_err(|e| format!("the JPEG's pixels did not read: {e}"))?;
    let expected = (width as usize) * (height as usize) * channels;
    if pixels.len() != expected {
        return Err(format!(
            "the JPEG decoded to {} bytes, not the {expected} of {width} by {height} pixels",
            pixels.len()
        ));
    }
    let rgba = if grey {
        pixels.iter().flat_map(|&g| [g, g, g, 255]).collect()
    } else {
        pixels
            .as_chunks::<3>()
            .0
            .iter()
            .flat_map(|&[r, g, b]| [r, g, b, 255])
            .collect()
    };
    sized(width, height, rgba)
}

/// A texture, refused when its bytes are not four a pixel.
fn sized(width: u32, height: u32, rgba: Vec<u8>) -> Result<Texture, String> {
    if rgba.len() != (width as usize) * (height as usize) * 4 {
        return Err(format!(
            "the picture decoded to {} bytes, not four for each of {width} by {height} pixels",
            rgba.len()
        ));
    }
    Ok(Texture {
        width,
        height,
        rgba,
    })
}
