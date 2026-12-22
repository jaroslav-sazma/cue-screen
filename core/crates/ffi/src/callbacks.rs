use std::ffi::c_void;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Mutex, OnceLock};
use std::thread::{self, ThreadId};

use cue_rfb::pasteboard::Item;
use cue_rfb::{CursorShape, Fingerprint, KeyboardSource, Layout, ServerInit};

use crate::abi::{
    CueBytes, CueCallbacks, CueCursor, CueDisplay, CueFlavor, CueLayout, CuePasteboard,
    CuePasteboardItem, CueRect, CueSessionInfo,
};
use crate::end::End;
use crate::lock;

// What the session reports, to the C caller's table or to the JVM's listener.
pub(crate) trait Sink: Send + Sync {
    fn state(&self, state: u32);
    fn server_key(&self, key: &Fingerprint) -> Option<u32>;
    fn session(&self, init: &ServerInit, key: &Fingerprint);
    fn layout(&self, layout: &Layout);
    fn frame_ready(&self);
    fn cursor(&self, shape: &CursorShape);
    fn cursor_position(&self, x: u16, y: u16);
    fn status(&self, code: u16);
    fn keyboard(&self, source: &KeyboardSource);
    fn pasteboard(&self, tag: u32, promises: bool, items: &[Item]);
    fn bell(&self);
    fn quality(&self, quality: u32);
    fn ended(&self, end: &End);
}

// The caller's sink behind a gate. Every call passes the gate, which closing the client closes;
// it waits for a callback in flight, except one that frees the client from inside.
pub(crate) struct Callbacks {
    sink: Box<dyn Sink>,
    open: Mutex<bool>,
    closing: AtomicBool,
    thread: OnceLock<ThreadId>,
}

impl Callbacks {
    pub fn new(sink: Box<dyn Sink>) -> Self {
        Self {
            sink,
            open: Mutex::new(true),
            closing: AtomicBool::new(false),
            thread: OnceLock::new(),
        }
    }

    pub fn table(table: CueCallbacks, context: *mut c_void) -> Self {
        Self::new(Box::new(Table { table, context }))
    }

    // The thread that calls back; a close from it comes from inside a callback.
    pub fn bind_to_current_thread(&self) {
        let _ = self.thread.set(thread::current().id());
    }

    pub fn close(&self) {
        self.closing.store(true, Ordering::Release);
        if self.thread.get() != Some(&thread::current().id()) {
            *lock(&self.open) = false;
        }
    }

    fn call<T>(&self, body: impl FnOnce(&dyn Sink) -> T) -> Option<T> {
        if self.closing.load(Ordering::Acquire) {
            return None;
        }
        let open = lock(&self.open);
        if !*open || self.closing.load(Ordering::Acquire) {
            return None;
        }
        let result = body(self.sink.as_ref());
        drop(open);
        Some(result)
    }

    pub fn state(&self, state: u32) {
        self.call(|sink| sink.state(state));
    }

    pub fn server_key(&self, key: &Fingerprint) -> Option<u32> {
        self.call(|sink| sink.server_key(key)).flatten()
    }

    pub fn session(&self, init: &ServerInit, key: &Fingerprint) {
        self.call(|sink| sink.session(init, key));
    }

    pub fn layout(&self, layout: &Layout) {
        self.call(|sink| sink.layout(layout));
    }

    pub fn frame_ready(&self) {
        self.call(|sink| sink.frame_ready());
    }

    pub fn cursor(&self, shape: &CursorShape) {
        self.call(|sink| sink.cursor(shape));
    }

    pub fn cursor_position(&self, x: u16, y: u16) {
        self.call(|sink| sink.cursor_position(x, y));
    }

    pub fn status(&self, code: u16) {
        self.call(|sink| sink.status(code));
    }

    pub fn keyboard(&self, source: &KeyboardSource) {
        self.call(|sink| sink.keyboard(source));
    }

    pub fn pasteboard(&self, tag: u32, promises: bool, items: &[Item]) {
        self.call(|sink| sink.pasteboard(tag, promises, items));
    }

    pub fn bell(&self) {
        self.call(|sink| sink.bell());
    }

    pub fn quality(&self, quality: u32) {
        self.call(|sink| sink.quality(quality));
    }

    pub fn ended(&self, end: &End) {
        self.call(|sink| sink.ended(end));
    }
}

// Each display with the part of the framebuffer it fills, an empty one while it is not sent.
pub(crate) fn displays(layout: &Layout) -> Vec<CueDisplay> {
    let regions = layout.regions();
    layout
        .displays
        .iter()
        .map(|display| CueDisplay {
            id: display.id,
            flags: display.flags.0,
            density: display.effective_density(),
            points: display.points.into(),
            pixels: display.pixels.into(),
            framebuffer: regions
                .iter()
                .find(|(id, _)| *id == display.id)
                .map(|&(_, rect)| CueRect::from(rect))
                .unwrap_or_default(),
        })
        .collect()
}

// The C caller's table and context.
struct Table {
    table: CueCallbacks,
    context: *mut c_void,
}

// SAFETY: the header has the caller accept callbacks and its context on a thread of the core.
// The context is only handed back to the caller, one callback at a time, under the gate.
unsafe impl Send for Table {}
// SAFETY: as above; nothing here reads or writes through the context.
unsafe impl Sync for Table {}

impl Sink for Table {
    fn state(&self, state: u32) {
        if let Some(callback) = self.table.state {
            // SAFETY: a callback of the caller's, with its context.
            unsafe { callback(self.context, state) };
        }
    }

    fn server_key(&self, key: &Fingerprint) -> Option<u32> {
        let callback = self.table.server_key?;
        // SAFETY: as above; the key is CUE_KEY_LEN bytes for the length of the call.
        Some(unsafe { callback(self.context, key.as_bytes().as_ptr()) })
    }

    fn session(&self, init: &ServerInit, key: &Fingerprint) {
        let Some(callback) = self.table.session else {
            return;
        };
        let info = CueSessionInfo {
            name: CueBytes::of(init.name.as_bytes()),
            key: key.as_bytes().as_ptr(),
            capabilities: init.capabilities.0.as_ptr(),
            server_flags: init.flags.0,
            width: init.width,
            height: init.height,
        };
        // SAFETY: as above; `info` and what it points to outlive the call.
        unsafe { callback(self.context, &info) };
    }

    fn layout(&self, layout: &Layout) {
        let Some(callback) = self.table.layout else {
            return;
        };
        let displays = displays(layout);
        let layout = CueLayout {
            displays: displays.as_ptr(),
            display_count: displays.len(),
            framebuffer_width: layout.framebuffer.0.into(),
            framebuffer_height: layout.framebuffer.1.into(),
            current: layout.current.unwrap_or(crate::abi::CUE_ALL_DISPLAYS),
            flags: layout.flags.0,
        };
        // SAFETY: as above; the displays outlive the call.
        unsafe { callback(self.context, &layout) };
    }

    fn frame_ready(&self) {
        if let Some(callback) = self.table.frame_ready {
            // SAFETY: as above.
            unsafe { callback(self.context) };
        }
    }

    fn cursor(&self, shape: &CursorShape) {
        let Some(callback) = self.table.cursor else {
            return;
        };
        let cursor = CueCursor {
            bgra: shape.bgra.as_ptr(),
            scale: 1.0,
            id: shape.id,
            width: shape.width.into(),
            height: shape.height.into(),
            hotspot_x: shape.hotspot.0.into(),
            hotspot_y: shape.hotspot.1.into(),
        };
        // SAFETY: as above; the pixels outlive the call.
        unsafe { callback(self.context, &cursor) };
    }

    fn cursor_position(&self, x: u16, y: u16) {
        if let Some(callback) = self.table.cursor_position {
            // SAFETY: as above.
            unsafe { callback(self.context, x, y) };
        }
    }

    fn status(&self, code: u16) {
        if let Some(callback) = self.table.status {
            // SAFETY: as above.
            unsafe { callback(self.context, code.into()) };
        }
    }

    fn keyboard(&self, source: &KeyboardSource) {
        if let Some(callback) = self.table.keyboard {
            // SAFETY: as above; the identifier outlives the call.
            unsafe {
                callback(
                    self.context,
                    CueBytes::of(source.id.as_bytes()),
                    source.secure_input,
                )
            };
        }
    }

    fn pasteboard(&self, tag: u32, promises: bool, items: &[Item]) {
        let Some(callback) = self.table.pasteboard else {
            return;
        };
        let flavors: Vec<Vec<CueFlavor>> = items
            .iter()
            .map(|item| {
                item.flavors
                    .iter()
                    .map(|flavor| CueFlavor {
                        name: CueBytes::of(flavor.name.as_bytes()),
                        data: CueBytes::of(&flavor.data),
                    })
                    .collect()
            })
            .collect();
        let items: Vec<CuePasteboardItem> = flavors
            .iter()
            .map(|flavors| CuePasteboardItem {
                flavors: flavors.as_ptr(),
                flavor_count: flavors.len(),
            })
            .collect();
        let pasteboard = CuePasteboard {
            items: items.as_ptr(),
            item_count: items.len(),
            tag,
            promises,
        };
        // SAFETY: as above; the items and their flavors outlive the call.
        unsafe { callback(self.context, &pasteboard) };
    }

    fn bell(&self) {
        if let Some(callback) = self.table.bell {
            // SAFETY: as above.
            unsafe { callback(self.context) };
        }
    }

    fn quality(&self, quality: u32) {
        if let Some(callback) = self.table.quality {
            // SAFETY: as above.
            unsafe { callback(self.context, quality) };
        }
    }

    fn ended(&self, end: &End) {
        if let Some(callback) = self.table.ended {
            // SAFETY: as above; the message outlives the call.
            unsafe { callback(self.context, end.code, CueBytes::of(end.message.as_bytes())) };
        }
    }
}
