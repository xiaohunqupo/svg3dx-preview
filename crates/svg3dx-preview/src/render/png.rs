use std::io::Cursor;

use image::{ImageFormat, RgbaImage};

use crate::error::{Error, Result};
use crate::render::raster::Framebuffer;

pub fn encode_png(fb: &Framebuffer) -> Result<Vec<u8>> {
    let img = RgbaImage::from_raw(fb.width, fb.height, fb.rgba.clone())
        .ok_or_else(|| Error::Png("invalid framebuffer size".into()))?;
    let mut buf = Cursor::new(Vec::new());
    img.write_to(&mut buf, ImageFormat::Png)
        .map_err(|e| Error::Png(e.to_string()))?;
    Ok(buf.into_inner())
}
