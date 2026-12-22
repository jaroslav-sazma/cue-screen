// How the JVM binding flattens what it hands over into primitive arrays, so that the core never
// builds a Java object of the app's: CueCore.kt reads them back with the same constants.

use crate::abi::{CueDisplay, CueFrame, CueRect};

// id, flags, then the points, the pixels and the part of the framebuffer, each x, y, width, height.
pub const DISPLAY_FIELDS: usize = 14;
// width, height, stride, generation, dirty rectangle count.
pub const FRAME_INFO_LEN: usize = 5;

// Display ids and flags are the header's uint32_t, carried bit for bit in an Int.
pub fn displays(displays: &[CueDisplay]) -> (Vec<i32>, Vec<f64>) {
    let mut fields = Vec::with_capacity(displays.len() * DISPLAY_FIELDS);
    let mut densities = Vec::with_capacity(displays.len());
    for display in displays {
        fields.extend([display.id as i32, display.flags as i32]);
        for rect in [display.points, display.pixels, display.framebuffer] {
            fields.extend(rect_fields(rect));
        }
        densities.push(display.density);
    }
    (fields, densities)
}

pub fn frame_info(frame: &CueFrame, dirty_count: usize) -> [i64; FRAME_INFO_LEN] {
    [
        frame.width.into(),
        frame.height.into(),
        frame.stride as i64,
        // A u64 that counts sizes, far from the sign bit.
        frame.generation as i64,
        dirty_count as i64,
    ]
}

// The rectangles as x, y, width, height, or their bounds when more of them than `capacity` would
// not fit: uploading more than changed is never wrong.
pub fn dirty(rects: &[CueRect], capacity: usize) -> Vec<i32> {
    if rects.len() <= capacity {
        return rects.iter().flat_map(|&rect| rect_fields(rect)).collect();
    }
    if capacity == 0 {
        return Vec::new();
    }
    let left = rects.iter().map(|r| r.x).min().unwrap_or(0);
    let top = rects.iter().map(|r| r.y).min().unwrap_or(0);
    let right = rects.iter().map(|r| r.x + r.width).max().unwrap_or(0);
    let bottom = rects.iter().map(|r| r.y + r.height).max().unwrap_or(0);
    vec![left, top, right - left, bottom - top]
}

fn rect_fields(rect: CueRect) -> [i32; 4] {
    [rect.x, rect.y, rect.width, rect.height]
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rect(x: i32, y: i32, width: i32, height: i32) -> CueRect {
        CueRect {
            x,
            y,
            width,
            height,
        }
    }

    #[test]
    fn displays_go_field_by_field_with_their_densities_apart() {
        let display = CueDisplay {
            id: u32::MAX - 1,
            flags: 0x8000_0001,
            density: 2.0,
            points: rect(0, 0, 1470, 923),
            pixels: rect(0, 0, 2940, 1846),
            framebuffer: rect(0, 0, 2940, 1846),
        };
        let (fields, densities) = displays(&[display, display]);
        assert_eq!(fields.len(), 2 * DISPLAY_FIELDS);
        assert_eq!(fields[0] as u32, u32::MAX - 1);
        assert_eq!(fields[1] as u32, 0x8000_0001);
        assert_eq!(&fields[2..6], &[0, 0, 1470, 923]);
        assert_eq!(&fields[10..14], &[0, 0, 2940, 1846]);
        assert_eq!(densities, vec![2.0, 2.0]);
    }

    #[test]
    fn dirty_rectangles_that_do_not_fit_become_their_bounds() {
        let rects = [rect(10, 20, 5, 5), rect(100, 2, 10, 50)];
        assert_eq!(dirty(&rects, 2), vec![10, 20, 5, 5, 100, 2, 10, 50]);
        assert_eq!(dirty(&rects, 1), vec![10, 2, 100, 50]);
        assert!(dirty(&rects, 0).is_empty());
        assert!(dirty(&[], 4).is_empty());
    }

    #[test]
    fn frame_info_holds_the_size_and_the_generation() {
        let frame = CueFrame {
            width: 2940,
            height: 1846,
            stride: 2940 * 4,
            generation: 3,
            ..CueFrame::default()
        };
        assert_eq!(frame_info(&frame, 7), [2940, 1846, 11760, 3, 7]);
    }
}
