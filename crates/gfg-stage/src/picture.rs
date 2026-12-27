//! Pictures of a widget tree nobody has a window on.

use agg_gui::{App, Color, Size};
use agg_gui_wgpu::headless::{HeadlessFrame, HeadlessGpu};

use crate::Said;

/// A picture, four bytes a pixel, from the top left.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Picture {
    pub size: [u32; 2],
    pub rgba: Vec<u8>,
}

/// Where pictures are painted. It keeps the last size it was asked for.
#[derive(Default)]
pub struct Easel {
    frame: Option<HeadlessFrame>,
}

impl Easel {
    /// Lays `app` out at `size` and paints it.
    pub fn paint(&mut self, app: &mut App, [w, h]: [u32; 2]) -> Said<Picture> {
        app.layout(Size::new(f64::from(w), f64::from(h)));
        if self.frame.as_ref().is_none_or(|f| f.size() != (w, h)) {
            let gpu = HeadlessGpu::shared().map_err(|e| format!("no GPU to paint on: {e}"))?;
            match &mut self.frame {
                Some(f) => f.resize(w, h),
                None => self.frame = Some(HeadlessFrame::new(gpu, w, h)),
            }
        }
        let frame = self.frame.as_mut().ok_or("no frame")?;
        frame
            .try_render_app(Color::rgb(0.0, 0.0, 0.0), app)
            .map_err(|e| format!("the GPU did not paint: {e}"))?;
        let rgba = frame
            .target()
            .read_rgba()
            .map_err(|e| format!("the picture could not be read back: {e}"))?;
        Ok(Picture { size: [w, h], rgba })
    }
}

/// Pictures of one size as one, `across` to a row, a dark line between them.
pub fn sheet(shots: &[Picture], across: usize) -> Said<Picture> {
    const GAP: usize = 4;
    let first = shots.first().ok_or("no pictures to lay out")?;
    if shots.iter().any(|s| s.size != first.size) {
        return Err("pictures on one sheet must be one size".into());
    }
    let [w, h] = first.size.map(|n| n as usize);
    let across = across.clamp(1, shots.len());
    let down = shots.len().div_ceil(across);
    let (wide, high) = (across * (w + GAP) - GAP, down * (h + GAP) - GAP);
    let mut rgba = [20u8, 22, 28, 255].repeat(wide * high);
    for (i, s) in shots.iter().enumerate() {
        let (x, y) = ((i % across) * (w + GAP), (i / across) * (h + GAP));
        for row in 0..h {
            let to = ((y + row) * wide + x) * 4;
            rgba[to..to + w * 4].copy_from_slice(&s.rgba[row * w * 4..(row + 1) * w * 4]);
        }
    }
    Ok(Picture {
        size: [wide as u32, high as u32],
        rgba,
    })
}

impl Picture {
    pub fn png(&self) -> Said<Vec<u8>> {
        let mut out = Vec::new();
        let mut e = png::Encoder::new(&mut out, self.size[0], self.size[1]);
        e.set_color(png::ColorType::Rgba);
        e.set_depth(png::BitDepth::Eight);
        e.write_header()
            .and_then(|mut w| w.write_image_data(&self.rgba))
            .map_err(|e| format!("the picture could not be written: {e}"))?;
        Ok(out)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn plain(shade: u8, size: [u32; 2]) -> Picture {
        let rgba = vec![shade; (size[0] * size[1] * 4) as usize];
        Picture { size, rgba }
    }

    #[test]
    fn a_sheet_has_every_picture_in_its_place() {
        let shots: Vec<Picture> = [50, 100, 150].map(|s| plain(s, [2, 3])).to_vec();
        let s = sheet(&shots, 2).expect("a sheet");
        assert_eq!(s.size, [8, 10]);
        let at = |x: usize, y: usize| s.rgba[(y * 8 + x) * 4];
        assert_eq!([at(0, 0), at(6, 2), at(1, 7)], [50, 100, 150]);
        // The gap, and the place nobody took.
        assert_eq!([at(3, 0), at(7, 9)], [20, 20]);
        assert_eq!(&s.png().expect("a png")[1..4], b"PNG");
        assert!(sheet(&[], 2).is_err());
        assert!(sheet(&[plain(0, [1, 1]), plain(0, [2, 1])], 2).is_err());
    }
}
