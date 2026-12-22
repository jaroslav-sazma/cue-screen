use std::sync::{Condvar, Mutex, MutexGuard};

use cue_rfb::{BYTES_PER_PIXEL, DirtyRegion, Framebuffer, Rect};

use crate::abi::{CueFrame, CueRect};
use crate::lock;

// The picture handed from the decoder to the renderer. The decoder owns the framebuffer it decodes
// into and, at the end of each update, copies what changed into this front buffer, so that the
// renderer never sees half an update. While the renderer holds the front buffer locked the
// decoder waits to copy and the renderer reads it without the mutex; both hold it only for a copy
// of the dirty rectangles.
pub(crate) struct FrameShare {
    front: Mutex<Front>,
    unlocked: Condvar,
}

#[derive(Default)]
struct Front {
    pixels: Vec<u8>,
    width: u16,
    height: u16,
    // 0 until the first picture; then one more with every new size.
    generation: u64,
    dirty: DirtyRegion,
    // The rectangles the renderer was given, which it reads until it unlocks.
    handed: Vec<CueRect>,
    locked: bool,
    signalled: bool,
    closed: bool,
}

impl FrameShare {
    pub fn new() -> Self {
        Self {
            front: Mutex::new(Front::default()),
            unlocked: Condvar::new(),
        }
    }

    // True when the renderer is to be told that a new picture waits: once until it locks.
    pub fn publish(&self, framebuffer: &mut Framebuffer) -> bool {
        let dirty = framebuffer.take_dirty();
        let mut front = self.wait_unlocked();
        if front.closed {
            return false;
        }
        let size = (framebuffer.width(), framebuffer.height());
        if (front.width, front.height) != size || front.generation == 0 {
            (front.width, front.height) = size;
            front.generation += 1;
            front.pixels.clear();
            front.pixels.extend_from_slice(framebuffer.pixels());
            front.dirty = DirtyRegion::default();
            front.dirty.add(framebuffer.bounds());
        } else {
            for &rect in dirty.rects() {
                copy_rect(&mut front.pixels, framebuffer, rect);
                front.dirty.add(rect);
            }
        }
        if front.dirty.is_empty() || front.signalled {
            return false;
        }
        front.signalled = true;
        true
    }

    // Ends every wait of the decoder; the last picture can still be locked.
    pub fn close(&self) {
        lock(&self.front).closed = true;
        self.unlocked.notify_all();
    }

    pub fn lock(&self) -> Option<CueFrame> {
        let mut front = lock(&self.front);
        if front.locked || front.generation == 0 {
            return None;
        }
        front.locked = true;
        front.signalled = false;
        let dirty = std::mem::take(&mut front.dirty);
        front.handed = dirty
            .rects()
            .iter()
            .map(|&rect| CueRect::from(rect))
            .collect();
        Some(CueFrame {
            pixels: front.pixels.as_ptr(),
            dirty: front.handed.as_ptr(),
            dirty_count: front.handed.len(),
            stride: usize::from(front.width) * BYTES_PER_PIXEL,
            generation: front.generation,
            width: u32::from(front.width),
            height: u32::from(front.height),
        })
    }

    pub fn unlock(&self) {
        let mut front = lock(&self.front);
        if front.locked {
            front.locked = false;
            front.handed.clear();
            drop(front);
            self.unlocked.notify_all();
        }
    }

    fn wait_unlocked(&self) -> MutexGuard<'_, Front> {
        let mut front = lock(&self.front);
        while front.locked && !front.closed {
            front = self
                .unlocked
                .wait(front)
                .unwrap_or_else(std::sync::PoisonError::into_inner);
        }
        front
    }
}

fn copy_rect(pixels: &mut [u8], framebuffer: &Framebuffer, rect: Rect) {
    let left = usize::from(rect.x) * BYTES_PER_PIXEL;
    let len = usize::from(rect.width) * BYTES_PER_PIXEL;
    let stride = framebuffer.stride();
    for y in rect.y..rect.y + rect.height {
        let at = usize::from(y) * stride + left;
        pixels[at..at + len].copy_from_slice(&framebuffer.row(y)[left..left + len]);
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;
    use std::thread;
    use std::time::Duration;

    use super::*;

    #[test]
    fn hands_over_whole_pictures_and_what_changed_since_the_last_lock() {
        let share = FrameShare::new();
        assert!(share.lock().is_none(), "no picture yet");
        let mut fb = Framebuffer::new(4, 3).unwrap();
        assert!(share.publish(&mut fb));
        let frame = share.lock().unwrap();
        assert_eq!((frame.width, frame.height, frame.stride), (4, 3, 16));
        assert_eq!(frame.generation, 1);
        assert_eq!(frame.dirty_count, 1);
        assert!(share.lock().is_none(), "locked already");
        share.unlock();
        assert!(!share.publish(&mut fb), "nothing changed");
        let frame = share.lock().unwrap();
        assert_eq!(frame.dirty_count, 0);
        share.unlock();
        share.unlock();
    }

    #[test]
    fn a_new_size_is_a_new_generation_wholly_dirty() {
        let share = FrameShare::new();
        let mut fb = Framebuffer::new(4, 3).unwrap();
        share.publish(&mut fb);
        fb.resize(2, 2).unwrap();
        fb.take_dirty();
        assert!(
            !share.publish(&mut fb),
            "told once until the renderer locks"
        );
        let frame = share.lock().unwrap();
        assert_eq!((frame.width, frame.height, frame.generation), (2, 2, 2));
        assert_eq!(frame.dirty_count, 1);
        share.unlock();
    }

    #[test]
    fn the_decoder_waits_for_the_renderer_to_unlock() {
        let share = Arc::new(FrameShare::new());
        let mut fb = Framebuffer::new(8, 8).unwrap();
        share.publish(&mut fb);
        share.lock().unwrap();
        let publisher = {
            let share = Arc::clone(&share);
            thread::spawn(move || {
                let mut fb = Framebuffer::new(16, 16).unwrap();
                share.publish(&mut fb)
            })
        };
        thread::sleep(Duration::from_millis(50));
        assert!(!publisher.is_finished(), "waits while the frame is locked");
        share.unlock();
        assert!(publisher.join().unwrap());
        let frame = share.lock().unwrap();
        assert_eq!((frame.width, frame.generation), (16, 2));
        share.unlock();
    }

    #[test]
    fn closing_releases_a_waiting_decoder() {
        let share = Arc::new(FrameShare::new());
        let mut fb = Framebuffer::new(8, 8).unwrap();
        share.publish(&mut fb);
        share.lock().unwrap();
        let publisher = {
            let share = Arc::clone(&share);
            thread::spawn(move || share.publish(&mut Framebuffer::new(8, 8).unwrap()))
        };
        thread::sleep(Duration::from_millis(20));
        share.close();
        assert!(!publisher.join().unwrap());
    }
}
