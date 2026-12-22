use crate::Error;

pub const BYTES_PER_PIXEL: usize = 4;
// 64 Mpx, 256 MiB of pixels: three 6K displays side by side fit.
pub const MAX_FRAMEBUFFER_PIXELS: usize = 1 << 26;
const MAX_DIRTY_RECTS: usize = 64;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub struct Rect {
    pub x: u16,
    pub y: u16,
    pub width: u16,
    pub height: u16,
}

impl Rect {
    pub const fn new(x: u16, y: u16, width: u16, height: u16) -> Self {
        Self {
            x,
            y,
            width,
            height,
        }
    }

    pub fn is_empty(&self) -> bool {
        self.width == 0 || self.height == 0
    }

    pub fn right(&self) -> u32 {
        u32::from(self.x) + u32::from(self.width)
    }

    pub fn bottom(&self) -> u32 {
        u32::from(self.y) + u32::from(self.height)
    }

    pub fn area(&self) -> u64 {
        u64::from(self.width) * u64::from(self.height)
    }

    pub fn contains(&self, other: &Rect) -> bool {
        other.x >= self.x
            && other.y >= self.y
            && other.right() <= self.right()
            && other.bottom() <= self.bottom()
    }

    pub fn union(&self, other: &Rect) -> Rect {
        let x = self.x.min(other.x);
        let y = self.y.min(other.y);
        let right = self.right().max(other.right());
        let bottom = self.bottom().max(other.bottom());
        Rect::new(
            x,
            y,
            (right - u32::from(x)) as u16,
            (bottom - u32::from(y)) as u16,
        )
    }

    pub fn fits_in(&self, width: u16, height: u16) -> bool {
        self.right() <= u32::from(width) && self.bottom() <= u32::from(height)
    }

    // Edge to edge without overlap, so that their union covers nothing more than the two.
    fn adjoins(&self, other: &Rect) -> bool {
        let stacked = self.x == other.x
            && self.width == other.width
            && (self.bottom() == u32::from(other.y) || other.bottom() == u32::from(self.y));
        let side_by_side = self.y == other.y
            && self.height == other.height
            && (self.right() == u32::from(other.x) || other.right() == u32::from(self.x));
        stacked || side_by_side
    }
}

// The rectangles changed since the renderer last took them: strips that adjoin are merged, and
// past a limit everything is merged into one bounding rectangle.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct DirtyRegion {
    rects: Vec<Rect>,
}

impl DirtyRegion {
    pub fn rects(&self) -> &[Rect] {
        &self.rects
    }

    pub fn is_empty(&self) -> bool {
        self.rects.is_empty()
    }

    pub fn bounds(&self) -> Option<Rect> {
        self.rects.iter().copied().reduce(|a, b| a.union(&b))
    }

    pub fn add(&mut self, rect: Rect) {
        if rect.is_empty() {
            return;
        }
        let mut rect = rect;
        loop {
            let mut merged = false;
            let mut index = 0;
            while index < self.rects.len() {
                let existing = self.rects[index];
                if existing.contains(&rect) {
                    return;
                }
                if rect.contains(&existing) || rect.adjoins(&existing) {
                    rect = rect.union(&existing);
                    self.rects.swap_remove(index);
                    merged = true;
                } else {
                    index += 1;
                }
            }
            if !merged {
                break;
            }
        }
        self.rects.push(rect);
        if self.rects.len() > MAX_DIRTY_RECTS {
            let bounds = self.bounds().expect("not empty");
            self.rects.clear();
            self.rects.push(bounds);
        }
    }
}

// The remote screen in the pixel format this client sets: four bytes a pixel, blue, green, red
// and a fourth byte that carries nothing, rows top to bottom without padding.
pub struct Framebuffer {
    width: u16,
    height: u16,
    pixels: Vec<u8>,
    dirty: DirtyRegion,
}

impl Framebuffer {
    pub fn new(width: u16, height: u16) -> Result<Self, Error> {
        check_size(width, height)?;
        let mut framebuffer = Self {
            width,
            height,
            pixels: vec![0; usize::from(width) * usize::from(height) * BYTES_PER_PIXEL],
            dirty: DirtyRegion::default(),
        };
        framebuffer.mark_dirty(framebuffer.bounds());
        Ok(framebuffer)
    }

    pub fn width(&self) -> u16 {
        self.width
    }

    pub fn height(&self) -> u16 {
        self.height
    }

    pub fn stride(&self) -> usize {
        usize::from(self.width) * BYTES_PER_PIXEL
    }

    pub fn bounds(&self) -> Rect {
        Rect::new(0, 0, self.width, self.height)
    }

    pub fn pixels(&self) -> &[u8] {
        &self.pixels
    }

    pub fn row(&self, y: u16) -> &[u8] {
        let start = usize::from(y) * self.stride();
        &self.pixels[start..start + self.stride()]
    }

    // A new size starts black, all of it dirty; the same size keeps the picture.
    pub fn resize(&mut self, width: u16, height: u16) -> Result<bool, Error> {
        if (width, height) == (self.width, self.height) {
            return Ok(false);
        }
        check_size(width, height)?;
        self.width = width;
        self.height = height;
        self.pixels.clear();
        self.pixels.resize(
            usize::from(width) * usize::from(height) * BYTES_PER_PIXEL,
            0,
        );
        self.dirty = DirtyRegion::default();
        self.mark_dirty(self.bounds());
        Ok(true)
    }

    pub fn take_dirty(&mut self) -> DirtyRegion {
        std::mem::take(&mut self.dirty)
    }

    pub(crate) fn mark_dirty(&mut self, rect: Rect) {
        self.dirty.add(rect);
    }

    pub(crate) fn pixels_mut(&mut self) -> &mut [u8] {
        &mut self.pixels
    }

    pub(crate) fn rows_mut(&mut self, rect: Rect) -> &mut [u8] {
        let stride = self.stride();
        let start = usize::from(rect.y) * stride;
        &mut self.pixels[start..start + usize::from(rect.height) * stride]
    }

    pub(crate) fn blit(&mut self, rect: Rect, source: &[u8]) {
        let stride = self.stride();
        let row_len = usize::from(rect.width) * BYTES_PER_PIXEL;
        let left = usize::from(rect.x) * BYTES_PER_PIXEL;
        for (row, line) in source.chunks_exact(row_len).enumerate() {
            let start = (usize::from(rect.y) + row) * stride + left;
            self.pixels[start..start + row_len].copy_from_slice(line);
        }
    }
}

fn check_size(width: u16, height: u16) -> Result<(), Error> {
    if usize::from(width) * usize::from(height) > MAX_FRAMEBUFFER_PIXELS {
        return Err(Error::protocol(format!(
            "a {width}×{height} framebuffer is larger than the {MAX_FRAMEBUFFER_PIXELS} pixels \
             this client holds"
        )));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn merges_strips_and_keeps_apart_what_does_not_adjoin() {
        let mut dirty = DirtyRegion::default();
        dirty.add(Rect::new(0, 0, 100, 64));
        dirty.add(Rect::new(0, 64, 100, 64));
        dirty.add(Rect::new(0, 128, 100, 10));
        assert_eq!(dirty.rects(), &[Rect::new(0, 0, 100, 138)]);
        dirty.add(Rect::new(10, 10, 5, 5));
        assert_eq!(dirty.rects().len(), 1);
        dirty.add(Rect::new(500, 500, 5, 5));
        assert_eq!(dirty.rects().len(), 2);
        dirty.add(Rect::new(0, 0, 0, 7));
        assert_eq!(dirty.rects().len(), 2);
        assert_eq!(dirty.bounds(), Some(Rect::new(0, 0, 505, 505)));
    }

    #[test]
    fn collapses_into_one_rectangle_past_the_limit() {
        let mut dirty = DirtyRegion::default();
        for i in 0..(MAX_DIRTY_RECTS as u16 + 1) {
            dirty.add(Rect::new(i * 3, i * 3, 1, 1));
        }
        assert_eq!(dirty.rects(), &[Rect::new(0, 0, 193, 193)]);
    }

    #[test]
    fn a_new_size_is_black_and_dirty_and_the_same_size_keeps_the_picture() {
        let mut fb = Framebuffer::new(4, 2).unwrap();
        assert_eq!(fb.take_dirty().rects(), &[Rect::new(0, 0, 4, 2)]);
        fb.blit(Rect::new(1, 1, 2, 1), &[1, 2, 3, 4, 5, 6, 7, 8]);
        assert_eq!(&fb.row(1)[4..12], &[1, 2, 3, 4, 5, 6, 7, 8]);
        assert!(!fb.resize(4, 2).unwrap());
        assert_eq!(fb.row(1)[4], 1);
        assert!(fb.resize(3, 3).unwrap());
        assert!(fb.pixels().iter().all(|&b| b == 0));
        assert_eq!(fb.stride(), 12);
        assert_eq!(fb.take_dirty().rects(), &[Rect::new(0, 0, 3, 3)]);
        assert!(Framebuffer::new(65535, 65535).is_err());
    }
}
