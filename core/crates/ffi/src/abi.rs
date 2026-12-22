// The C boundary: the types of include/cue_ffi.h and the functions it declares. Every function
// checks its pointers, catches any panic and turns it into a result the header allows, so that a
// panic never unwinds into the caller.

use std::ffi::c_void;
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::ptr;

use cue_rfb::client::{
    self as messages, Buttons, GesturePhase, Mode, MomentumPhase, ScrollFlags, ScrollWheel,
};
use cue_rfb::pasteboard::{self, Flavor, Item};
use cue_rfb::{DisplayChoice, Edges, Fingerprint, Quality, Rect, SessionChoice};
use zeroize::{Zeroize, Zeroizing};

use crate::callbacks::Callbacks;
use crate::client::{Client, Command};
use crate::session::Setup;

pub const CUE_ABI_VERSION: u32 = 3;
pub const CUE_KEY_LEN: usize = 32;
pub const CUE_ALL_DISPLAYS: u32 = u32::MAX;
pub const CUE_BUTTON_LEFT: u8 = Buttons::LEFT.0;
pub const CUE_BUTTON_RIGHT: u8 = Buttons::RIGHT.0;
pub const CUE_BUTTON_MIDDLE: u8 = Buttons::MIDDLE.0;
pub const CUE_DEFAULT_GESTURE_MASK: u64 = messages::DEFAULT_GESTURE_MASK;
pub const CUE_GESTURE_SERIES_SCROLL: u32 = messages::GESTURE_SERIES_SCROLL;
pub const CUE_SCROLL_CONTINUOUS: u32 = ScrollFlags::CONTINUOUS.0;

const MAX_HOST_LEN: usize = 255;
const MAX_USER_LEN: usize = 234;

// The header's enums travel as their uint32_t; each is a namespace of its values here.
macro_rules! c_enum {
    ($name:ident { $($value:ident = $number:expr => $c:literal,)* }) => {
        pub struct $name;
        impl $name {
            $(pub const $value: u32 = $number;)*
            pub const NAMES: &[(&str, u32)] = &[$(($c, $number),)*];
        }
    };
}

c_enum!(CueSession {
    OWN = 0 => "CueSessionOwn",
    CONSOLE = 1 => "CueSessionConsole",
});

c_enum!(CueQuality {
    FULL = 1 => "CueQualityFull",
    ADAPTIVE = 2 => "CueQualityAdaptive",
});

c_enum!(CueDisplaySelection {
    UNCHANGED = 0 => "CueDisplaySelectionUnchanged",
    MAIN = 1 => "CueDisplaySelectionMain",
    ALL = 2 => "CueDisplaySelectionAll",
    ONE = 3 => "CueDisplaySelectionOne",
});

c_enum!(CueState {
    CONNECTING = 1 => "CueStateConnecting",
    LOGGING_IN = 2 => "CueStateLoggingIn",
    AWAITING_APPROVAL = 3 => "CueStateAwaitingApproval",
    RECONNECTING = 4 => "CueStateReconnecting",
    STREAMING = 5 => "CueStateStreaming",
    NOT_RESPONDING = 6 => "CueStateNotResponding",
});

c_enum!(CueKeyVerdict {
    REJECT = 0 => "CueKeyVerdictReject",
    ACCEPT = 1 => "CueKeyVerdictAccept",
    DEFER = 2 => "CueKeyVerdictDefer",
});

c_enum!(CueResult {
    OK = 0 => "CueResultOk",
    INVALID_ARGUMENT = 1 => "CueResultInvalidArgument",
    NOT_CONNECTED = 2 => "CueResultNotConnected",
    UNSUPPORTED = 3 => "CueResultUnsupported",
    FAILED = 4 => "CueResultFailed",
});

c_enum!(CueEnd {
    DISCONNECTED = 0 => "CueEndDisconnected",
    UNSUPPORTED_SERVER = 1 => "CueEndUnsupportedServer",
    SERVER_REFUSED = 2 => "CueEndServerRefused",
    UNSUPPORTED_SECURITY = 3 => "CueEndUnsupportedSecurity",
    PINNED_KEY_MISMATCH = 4 => "CueEndPinnedKeyMismatch",
    AUTHENTICATION_FAILED = 5 => "CueEndAuthenticationFailed",
    ACCESS_DENIED = 6 => "CueEndAccessDenied",
    SERVER_NOT_AUTHENTICATED = 7 => "CueEndServerNotAuthenticated",
    SESSION_REFUSED = 8 => "CueEndSessionRefused",
    UNREQUESTED_REKEY = 9 => "CueEndUnrequestedRekey",
    INVALID_INPUT = 10 => "CueEndInvalidInput",
    CLOSED_DURING_LOGIN = 11 => "CueEndClosedDuringLogin",
    PROTOCOL = 12 => "CueEndProtocol",
    FAILED = 13 => "CueEndFailed",
    SESSION_NOT_OFFERED = 14 => "CueEndSessionNotOffered",
    RECORD_LIMIT = 15 => "CueEndRecordLimit",
    UNREACHABLE = 100 => "CueEndUnreachable",
    TIMED_OUT = 101 => "CueEndTimedOut",
    CLOSED = 102 => "CueEndClosed",
    NETWORK = 103 => "CueEndNetwork",
    KEY_REJECTED = 104 => "CueEndKeyRejected",
    BACKLOG = 105 => "CueEndBacklog",
    INTERNAL = 106 => "CueEndInternal",
    SESSION_ENDED = 107 => "CueEndSessionEnded",
    NOT_FOUND = 108 => "CueEndNotFound",
});

c_enum!(CueStatus {
    SESSION_ENDED = 1 => "CueStatusSessionEnded",
    PASTEBOARD_CHANGED = 2 => "CueStatusPasteboardChanged",
    PROMISED_DATA_WANTED = 3 => "CueStatusPromisedDataWanted",
    DISPLAYS_ASLEEP = 5 => "CueStatusDisplaysAsleep",
    DISPLAYS_AWAKE = 6 => "CueStatusDisplaysAwake",
    CONTROL_ALLOWED = 9 => "CueStatusControlAllowed",
    OBSERVE_ONLY = 10 => "CueStatusObserveOnly",
    POINTER_HIDDEN = 11 => "CueStatusPointerHidden",
    POINTER_SHOWN = 12 => "CueStatusPointerShown",
    BUSY_CURSOR_1 = 13 => "CueStatusBusyCursor1",
    BUSY_CURSOR_2 = 14 => "CueStatusBusyCursor2",
    USER_SESSION_CHANGED = 17 => "CueStatusUserSessionChanged",
});

c_enum!(CueMode {
    OBSERVE = 0 => "CueModeObserve",
    CONTROL = 1 => "CueModeControl",
    CONTROL_EXCLUSIVELY = 2 => "CueModeControlExclusively",
});

c_enum!(CueGesturePhase {
    NONE = 0 => "CueGesturePhaseNone",
    BEGAN = 1 => "CueGesturePhaseBegan",
    CHANGED = 2 => "CueGesturePhaseChanged",
    ENDED = 4 => "CueGesturePhaseEnded",
    CANCELLED = 8 => "CueGesturePhaseCancelled",
    MAY_BEGIN = 128 => "CueGesturePhaseMayBegin",
});

c_enum!(CueMomentumPhase {
    NONE = 0 => "CueMomentumPhaseNone",
    BEGAN = 1 => "CueMomentumPhaseBegan",
    CHANGED = 2 => "CueMomentumPhaseChanged",
    ENDED = 3 => "CueMomentumPhaseEnded",
});

// Every constant of the header, for the test that keeps the two in step.
pub const CONSTANTS: &[&[(&str, u32)]] = &[
    CueSession::NAMES,
    CueQuality::NAMES,
    CueDisplaySelection::NAMES,
    CueState::NAMES,
    CueKeyVerdict::NAMES,
    CueResult::NAMES,
    CueEnd::NAMES,
    CueStatus::NAMES,
    CueMode::NAMES,
    CueGesturePhase::NAMES,
    CueMomentumPhase::NAMES,
];

pub const DEFINES: &[(&str, u64)] = &[
    ("CUE_ABI_VERSION", CUE_ABI_VERSION as u64),
    ("CUE_KEY_LEN", CUE_KEY_LEN as u64),
    ("CUE_ALL_DISPLAYS", CUE_ALL_DISPLAYS as u64),
    ("CUE_BUTTON_LEFT", CUE_BUTTON_LEFT as u64),
    ("CUE_BUTTON_RIGHT", CUE_BUTTON_RIGHT as u64),
    ("CUE_BUTTON_MIDDLE", CUE_BUTTON_MIDDLE as u64),
    ("CUE_DEFAULT_GESTURE_MASK", CUE_DEFAULT_GESTURE_MASK),
    (
        "CUE_GESTURE_SERIES_SCROLL",
        CUE_GESTURE_SERIES_SCROLL as u64,
    ),
    ("CUE_SCROLL_CONTINUOUS", CUE_SCROLL_CONTINUOUS as u64),
];

pub enum CueClient {}

#[repr(C)]
#[derive(Clone, Copy, Debug)]
pub struct CueBytes {
    pub data: *const u8,
    pub len: usize,
}

impl CueBytes {
    pub fn of(bytes: &[u8]) -> Self {
        Self {
            data: bytes.as_ptr(),
            len: bytes.len(),
        }
    }

    // SAFETY: `data` points to `len` readable bytes that outlive 'a, or `len` is 0.
    unsafe fn slice<'a>(self) -> Option<&'a [u8]> {
        if self.len == 0 {
            return Some(&[]);
        }
        if self.data.is_null() || self.len > isize::MAX as usize {
            return None;
        }
        // SAFETY: not null, and the caller vouches for the rest.
        Some(unsafe { std::slice::from_raw_parts(self.data, self.len) })
    }
}

#[repr(C)]
pub struct CueConfig {
    pub host: CueBytes,
    pub user: CueBytes,
    pub password: CueBytes,
    pub pinned_key: *const u8,
    pub port: u16,
    pub session: u32,
    pub quality: u32,
    pub display: u32,
    pub display_id: u32,
    pub watch_pasteboard: bool,
}

#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct CueRect {
    pub x: i32,
    pub y: i32,
    pub width: i32,
    pub height: i32,
}

impl From<Rect> for CueRect {
    fn from(rect: Rect) -> Self {
        Self {
            x: rect.x.into(),
            y: rect.y.into(),
            width: rect.width.into(),
            height: rect.height.into(),
        }
    }
}

impl From<Edges> for CueRect {
    fn from(edges: Edges) -> Self {
        Self {
            x: edges.left.into(),
            y: edges.top.into(),
            width: edges.width().into(),
            height: edges.height().into(),
        }
    }
}

#[repr(C)]
pub struct CueSessionInfo {
    pub name: CueBytes,
    pub key: *const u8,
    pub capabilities: *const u8,
    pub server_flags: u32,
    pub width: u16,
    pub height: u16,
}

#[repr(C)]
#[derive(Clone, Copy, Debug)]
pub struct CueDisplay {
    pub id: u32,
    pub flags: u32,
    pub density: f64,
    pub points: CueRect,
    pub pixels: CueRect,
    pub framebuffer: CueRect,
}

#[repr(C)]
pub struct CueLayout {
    pub displays: *const CueDisplay,
    pub display_count: usize,
    pub framebuffer_width: u32,
    pub framebuffer_height: u32,
    pub current: u32,
    pub flags: u32,
}

#[repr(C)]
pub struct CueCursor {
    pub bgra: *const u8,
    pub scale: f64,
    pub id: u32,
    pub width: u32,
    pub height: u32,
    pub hotspot_x: u32,
    pub hotspot_y: u32,
}

#[repr(C)]
#[derive(Clone, Copy)]
pub struct CueFlavor {
    pub name: CueBytes,
    pub data: CueBytes,
}

#[repr(C)]
#[derive(Clone, Copy)]
pub struct CuePasteboardItem {
    pub flavors: *const CueFlavor,
    pub flavor_count: usize,
}

#[repr(C)]
pub struct CuePasteboard {
    pub items: *const CuePasteboardItem,
    pub item_count: usize,
    pub tag: u32,
    pub promises: bool,
}

#[repr(C)]
#[derive(Clone, Copy, Debug)]
pub struct CueFrame {
    pub pixels: *const u8,
    pub dirty: *const CueRect,
    pub dirty_count: usize,
    pub stride: usize,
    pub generation: u64,
    pub width: u32,
    pub height: u32,
}

impl Default for CueFrame {
    fn default() -> Self {
        Self {
            pixels: ptr::null(),
            dirty: ptr::null(),
            dirty_count: 0,
            stride: 0,
            generation: 0,
            width: 0,
            height: 0,
        }
    }
}

#[repr(C)]
#[derive(Clone, Copy, Debug, Default)]
pub struct CueScroll {
    pub lines: [i16; 3],
    pub fixed_lines: [i32; 3],
    pub points: [i32; 3],
    pub phase: u32,
    pub momentum: u32,
    pub count: u32,
    pub flags: u32,
    pub x: u16,
    pub y: u16,
}

#[repr(C)]
#[derive(Clone, Copy, Debug, Default)]
pub struct CueGestureScroll {
    pub dx: f32,
    pub dy: f32,
    pub dz: f32,
    pub phase: u32,
    pub mask: u32,
    pub natural: bool,
    pub x: u16,
    pub y: u16,
}

type Context = *mut c_void;

#[repr(C)]
#[derive(Clone, Copy, Default)]
pub struct CueCallbacks {
    pub state: Option<unsafe extern "C" fn(Context, u32)>,
    pub server_key: Option<unsafe extern "C" fn(Context, *const u8) -> u32>,
    pub session: Option<unsafe extern "C" fn(Context, *const CueSessionInfo)>,
    pub layout: Option<unsafe extern "C" fn(Context, *const CueLayout)>,
    pub frame_ready: Option<unsafe extern "C" fn(Context)>,
    pub cursor: Option<unsafe extern "C" fn(Context, *const CueCursor)>,
    pub cursor_position: Option<unsafe extern "C" fn(Context, u16, u16)>,
    pub status: Option<unsafe extern "C" fn(Context, u32)>,
    pub keyboard: Option<unsafe extern "C" fn(Context, CueBytes, bool)>,
    pub pasteboard: Option<unsafe extern "C" fn(Context, *const CuePasteboard)>,
    pub bell: Option<unsafe extern "C" fn(Context)>,
    pub quality: Option<unsafe extern "C" fn(Context, u32)>,
    pub ended: Option<unsafe extern "C" fn(Context, u32, CueBytes)>,
}

fn guard<T>(fallback: T, body: impl FnOnce() -> T) -> T {
    catch_unwind(AssertUnwindSafe(body)).unwrap_or(fallback)
}

// SAFETY: `client` is NULL or a pointer from cue_client_new that was not freed.
unsafe fn resolve<'a>(client: *mut CueClient) -> Option<&'a Client> {
    // SAFETY: see above; cue_client_new hands out a boxed Client.
    unsafe { client.cast::<Client>().as_ref() }
}

// Runs `body` on the client, or answers InvalidArgument for a NULL one. A panic in it ends the
// session, as one on the core's threads does: what it left half done is not to be trusted.
//
// SAFETY: as for `client`.
unsafe fn with_client(handle: *mut CueClient, body: impl FnOnce(&Client) -> u32) -> u32 {
    // SAFETY: the caller's contract.
    let Some(client) = (unsafe { resolve(handle) }) else {
        return CueResult::INVALID_ARGUMENT;
    };
    client.guarded(body)
}

fn text(bytes: &[u8], max: usize) -> Option<String> {
    let text = std::str::from_utf8(bytes).ok()?;
    (!text.is_empty() && text.len() <= max && !text.contains('\0')).then(|| text.to_owned())
}

pub(crate) fn phase(value: u32) -> Option<GesturePhase> {
    Some(match value {
        CueGesturePhase::NONE => GesturePhase::None,
        CueGesturePhase::BEGAN => GesturePhase::Began,
        CueGesturePhase::CHANGED => GesturePhase::Changed,
        CueGesturePhase::ENDED => GesturePhase::Ended,
        CueGesturePhase::CANCELLED => GesturePhase::Cancelled,
        CueGesturePhase::MAY_BEGIN => GesturePhase::MayBegin,
        _ => return None,
    })
}

pub(crate) fn momentum(value: u32) -> Option<MomentumPhase> {
    Some(match value {
        CueMomentumPhase::NONE => MomentumPhase::None,
        CueMomentumPhase::BEGAN => MomentumPhase::Began,
        CueMomentumPhase::CHANGED => MomentumPhase::Changed,
        CueMomentumPhase::ENDED => MomentumPhase::Ended,
        _ => return None,
    })
}

pub(crate) fn quality(value: u32) -> Option<Quality> {
    Some(match value {
        CueQuality::FULL => Quality::Full,
        CueQuality::ADAPTIVE => Quality::Adaptive,
        _ => return None,
    })
}

pub(crate) fn display(selection: u32, id: u32) -> Option<DisplayChoice> {
    Some(match selection {
        CueDisplaySelection::UNCHANGED => DisplayChoice::Unchanged,
        CueDisplaySelection::MAIN => DisplayChoice::Main,
        CueDisplaySelection::ALL => DisplayChoice::All,
        CueDisplaySelection::ONE => DisplayChoice::Display(id),
        _ => return None,
    })
}

// SAFETY: every pointer in `config` is valid for what the header says.
unsafe fn setup(config: &CueConfig) -> Option<Setup> {
    // SAFETY: the caller's contract, for each of the three buffers.
    let (host, user, password) = unsafe {
        (
            config.host.slice()?,
            config.user.slice()?,
            config.password.slice()?,
        )
    };
    let pinned = if config.pinned_key.is_null() {
        None
    } else {
        let mut key = [0u8; CUE_KEY_LEN];
        // SAFETY: a pinned key is CUE_KEY_LEN bytes.
        key.copy_from_slice(unsafe { std::slice::from_raw_parts(config.pinned_key, CUE_KEY_LEN) });
        Some(key)
    };
    checked_setup(&SetupFields {
        host,
        user,
        password,
        pinned,
        port: config.port,
        session: config.session,
        quality: config.quality,
        display: config.display,
        display_id: config.display_id,
        watch_pasteboard: config.watch_pasteboard,
    })
}

// What a caller of either interface asks a client to start with, before it is checked.
pub(crate) struct SetupFields<'a> {
    pub host: &'a [u8],
    pub user: &'a [u8],
    pub password: &'a [u8],
    pub pinned: Option<[u8; CUE_KEY_LEN]>,
    pub port: u16,
    pub session: u32,
    pub quality: u32,
    pub display: u32,
    pub display_id: u32,
    pub watch_pasteboard: bool,
}

pub(crate) fn checked_setup(fields: &SetupFields) -> Option<Setup> {
    let password = Zeroizing::new(std::str::from_utf8(fields.password).ok()?.to_owned());
    let session = match fields.session {
        CueSession::OWN => SessionChoice::OwnSession,
        CueSession::CONSOLE => SessionChoice::ShareConsole,
        _ => return None,
    };
    if fields.port == 0 {
        return None;
    }
    Some(Setup {
        host: text(fields.host, MAX_HOST_LEN)?,
        port: fields.port,
        user: text(fields.user, MAX_USER_LEN)?,
        password,
        session,
        quality: quality(fields.quality)?,
        display: display(fields.display, fields.display_id)?,
        pinned: fields.pinned.map(Fingerprint::from),
        watch_pasteboard: fields.watch_pasteboard,
    })
}

// SAFETY: `items` points to `count` items whose flavors are valid as the header says.
unsafe fn items(items: *const CuePasteboardItem, count: usize) -> Option<Vec<Item>> {
    if count == 0 {
        return Some(Vec::new());
    }
    if items.is_null() {
        return None;
    }
    // SAFETY: the caller's contract.
    let items = unsafe { std::slice::from_raw_parts(items, count) };
    let mut out = Vec::with_capacity(count);
    for item in items {
        let flavors = if item.flavor_count == 0 {
            &[][..]
        } else if item.flavors.is_null() {
            return None;
        } else {
            // SAFETY: the caller's contract.
            unsafe { std::slice::from_raw_parts(item.flavors, item.flavor_count) }
        };
        let mut converted = Vec::with_capacity(flavors.len());
        for flavor in flavors {
            // SAFETY: the caller's contract.
            let (name, data) = unsafe { (flavor.name.slice()?, flavor.data.slice()?) };
            converted.push(Flavor {
                name: std::str::from_utf8(name).ok()?.to_owned(),
                tags: Vec::new(),
                data: data.to_vec(),
            });
        }
        out.push(Item { flavors: converted });
    }
    Some(out)
}

#[unsafe(no_mangle)]
pub extern "C" fn cue_abi_version() -> u32 {
    CUE_ABI_VERSION
}

/// # Safety
/// `config` and `callbacks` are NULL or valid as the header describes.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cue_client_new(
    config: *const CueConfig,
    callbacks: *const CueCallbacks,
    context: *mut c_void,
) -> *mut CueClient {
    guard(ptr::null_mut(), || {
        // SAFETY: the caller's contract.
        let (Some(config), Some(callbacks)) = (unsafe { (config.as_ref(), callbacks.as_ref()) })
        else {
            return ptr::null_mut();
        };
        // SAFETY: the caller's contract.
        let Some(setup) = (unsafe { setup(config) }) else {
            return ptr::null_mut();
        };
        match Client::start(setup, Callbacks::table(*callbacks, context)) {
            Some(client) => Box::into_raw(Box::new(client)).cast(),
            None => ptr::null_mut(),
        }
    })
}

/// # Safety
/// `client` is NULL or a client that was not freed; so for every function below.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cue_client_trust_key(client: *mut CueClient, trust: bool) -> u32 {
    // SAFETY: the caller's contract.
    unsafe { with_client(client, |c| c.trust_key(trust)) }
}

/// # Safety
/// As for `cue_client_trust_key`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cue_client_pause(client: *mut CueClient) -> u32 {
    // SAFETY: the caller's contract.
    unsafe { with_client(client, |c| c.command(Command::Pause)) }
}

/// # Safety
/// As for `cue_client_trust_key`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cue_client_resume(client: *mut CueClient) -> u32 {
    // SAFETY: the caller's contract.
    unsafe { with_client(client, |c| c.command(Command::Resume)) }
}

/// # Safety
/// As for `cue_client_trust_key`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cue_client_select_display(
    client: *mut CueClient,
    selection: u32,
    display_id: u32,
) -> u32 {
    // SAFETY: the caller's contract.
    unsafe {
        with_client(client, |c| match display(selection, display_id) {
            Some(choice) => c.command(Command::Select(choice)),
            None => CueResult::INVALID_ARGUMENT,
        })
    }
}

/// # Safety
/// As for `cue_client_trust_key`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cue_client_set_quality(client: *mut CueClient, value: u32) -> u32 {
    // SAFETY: the caller's contract.
    unsafe {
        with_client(client, |c| match quality(value) {
            Some(quality) => c.command(Command::Quality(quality)),
            None => CueResult::INVALID_ARGUMENT,
        })
    }
}

/// # Safety
/// As for `cue_client_trust_key`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cue_client_refresh(client: *mut CueClient) -> u32 {
    // SAFETY: the caller's contract.
    unsafe { with_client(client, |c| c.command(Command::Refresh)) }
}

/// # Safety
/// As for `cue_client_trust_key`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cue_client_disconnect(client: *mut CueClient) {
    guard((), || {
        // SAFETY: the caller's contract.
        if let Some(client) = unsafe { resolve(client) } {
            client.disconnect();
        }
    });
}

/// # Safety
/// `client` is NULL or a client that was not freed, and is not used after this call.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cue_client_free(client: *mut CueClient) {
    if client.is_null() {
        return;
    }
    // SAFETY: the caller's contract: the box cue_client_new made, freed once.
    let client = unsafe { Box::from_raw(client.cast::<Client>()) };
    guard((), move || client.close());
}

/// # Safety
/// As for `cue_client_trust_key`; `frame` is NULL or writable.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cue_client_lock_frame(
    client: *mut CueClient,
    frame: *mut CueFrame,
) -> bool {
    guard(false, || {
        // SAFETY: the caller's contract.
        let (Some(client), Some(frame)) = (unsafe { (resolve(client), frame.as_mut()) }) else {
            return false;
        };
        match client.lock_frame() {
            Some(locked) => {
                *frame = locked;
                true
            }
            None => false,
        }
    })
}

/// # Safety
/// As for `cue_client_trust_key`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cue_client_unlock_frame(client: *mut CueClient) {
    guard((), || {
        // SAFETY: the caller's contract.
        if let Some(client) = unsafe { resolve(client) } {
            client.unlock_frame();
        }
    });
}

/// # Safety
/// As for `cue_client_trust_key`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cue_client_key(client: *mut CueClient, keysym: u32, down: bool) -> u32 {
    // SAFETY: the caller's contract.
    unsafe { with_client(client, |c| c.key(keysym, down)) }
}

/// # Safety
/// As for `cue_client_trust_key`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cue_client_pointer(
    client: *mut CueClient,
    x: u16,
    y: u16,
    buttons: u8,
) -> u32 {
    // SAFETY: the caller's contract.
    unsafe { with_client(client, |c| c.pointer(x, y, buttons)) }
}

/// # Safety
/// As for `cue_client_trust_key`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cue_client_click(
    client: *mut CueClient,
    x: u16,
    y: u16,
    buttons: u8,
    clicks: u8,
) -> u32 {
    // SAFETY: the caller's contract.
    unsafe { with_client(client, |c| c.click(x, y, buttons, clicks)) }
}

/// # Safety
/// As for `cue_client_trust_key`; `scroll` is NULL or readable.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cue_client_scroll(
    client: *mut CueClient,
    scroll: *const CueScroll,
) -> u32 {
    // SAFETY: the caller's contract.
    let scroll = unsafe { scroll.as_ref() }.copied();
    // SAFETY: the caller's contract.
    unsafe {
        with_client(client, |c| {
            let Some(scroll) = scroll else {
                return CueResult::INVALID_ARGUMENT;
            };
            let (Some(phase), Some(momentum)) = (phase(scroll.phase), momentum(scroll.momentum))
            else {
                return CueResult::INVALID_ARGUMENT;
            };
            c.scroll(&ScrollWheel {
                lines: scroll.lines,
                fixed_lines: scroll.fixed_lines,
                points: scroll.points,
                phase,
                momentum,
                count: scroll.count,
                flags: ScrollFlags(scroll.flags),
                x: scroll.x,
                y: scroll.y,
            })
        })
    }
}

/// # Safety
/// As for `cue_client_trust_key`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cue_client_magnify(
    client: *mut CueClient,
    by: f64,
    x: u16,
    y: u16,
    gesture_phase: u32,
    mask: u64,
) -> u32 {
    // SAFETY: the caller's contract.
    unsafe {
        with_client(client, |c| match phase(gesture_phase) {
            Some(phase) if by.is_finite() => c.send(&messages::magnify(by, x, y, phase, mask)),
            _ => CueResult::INVALID_ARGUMENT,
        })
    }
}

/// # Safety
/// As for `cue_client_trust_key`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cue_client_rotate(
    client: *mut CueClient,
    degrees: f64,
    x: u16,
    y: u16,
    gesture_phase: u32,
    mask: u64,
) -> u32 {
    // SAFETY: the caller's contract.
    unsafe {
        with_client(client, |c| match phase(gesture_phase) {
            Some(phase) if degrees.is_finite() => {
                c.send(&messages::rotate(degrees, x, y, phase, mask))
            }
            _ => CueResult::INVALID_ARGUMENT,
        })
    }
}

/// # Safety
/// As for `cue_client_trust_key`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cue_client_smart_magnify(client: *mut CueClient, x: u16, y: u16) -> u32 {
    // SAFETY: the caller's contract.
    unsafe { with_client(client, |c| c.send(&messages::smart_magnify(x, y))) }
}

/// # Safety
/// As for `cue_client_trust_key`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cue_client_quick_look(client: *mut CueClient, x: u16, y: u16) -> u32 {
    // SAFETY: the caller's contract.
    unsafe { with_client(client, |c| c.send(&messages::quick_look(x, y))) }
}

/// # Safety
/// As for `cue_client_trust_key`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cue_client_gesture_series(
    client: *mut CueClient,
    begin: bool,
    series: u32,
    x: u16,
    y: u16,
) -> u32 {
    // SAFETY: the caller's contract.
    unsafe { with_client(client, |c| c.gesture_series(begin, series, x, y)) }
}

/// # Safety
/// As for `cue_client_trust_key`; `scroll` is NULL or readable.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cue_client_gesture_scroll(
    client: *mut CueClient,
    scroll: *const CueGestureScroll,
) -> u32 {
    // SAFETY: the caller's contract.
    let scroll = unsafe { scroll.as_ref() }.copied();
    // SAFETY: the caller's contract.
    unsafe {
        with_client(client, |c| {
            let Some(scroll) = scroll else {
                return CueResult::INVALID_ARGUMENT;
            };
            match phase(scroll.phase) {
                Some(phase) => c.gesture_scroll(
                    [scroll.dx, scroll.dy, scroll.dz],
                    scroll.natural,
                    phase,
                    scroll.mask,
                    scroll.x,
                    scroll.y,
                ),
                None => CueResult::INVALID_ARGUMENT,
            }
        })
    }
}

/// # Safety
/// As for `cue_client_trust_key`; `id` is valid as the header says.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cue_client_set_input_source(client: *mut CueClient, id: CueBytes) -> u32 {
    // SAFETY: the caller's contract.
    let id = unsafe { id.slice() };
    // SAFETY: the caller's contract.
    unsafe {
        with_client(client, |c| {
            let message = id
                .and_then(|bytes| std::str::from_utf8(bytes).ok())
                .and_then(|id| messages::set_keyboard_input_source(id).ok());
            match message {
                Some(message) => c.send(&message),
                None => CueResult::INVALID_ARGUMENT,
            }
        })
    }
}

/// # Safety
/// As for `cue_client_trust_key`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cue_client_set_mode(client: *mut CueClient, mode: u32) -> u32 {
    // SAFETY: the caller's contract.
    unsafe {
        with_client(client, |c| {
            let mode = match mode {
                CueMode::OBSERVE => Mode::Observe,
                CueMode::CONTROL => Mode::Control,
                CueMode::CONTROL_EXCLUSIVELY => Mode::ControlExclusively,
                _ => return CueResult::INVALID_ARGUMENT,
            };
            c.send(&messages::set_mode(mode))
        })
    }
}

/// # Safety
/// As for `cue_client_trust_key`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cue_client_pasteboard_watch(client: *mut CueClient, watch: bool) -> u32 {
    // SAFETY: the caller's contract.
    unsafe { with_client(client, |c| c.watch_pasteboard(watch)) }
}

/// # Safety
/// As for `cue_client_trust_key`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cue_client_pasteboard_fetch(
    client: *mut CueClient,
    promises_only: bool,
    tag: u32,
) -> u32 {
    // SAFETY: the caller's contract.
    unsafe { with_client(client, |c| c.send(&pasteboard::fetch(promises_only, tag))) }
}

/// # Safety
/// As for `cue_client_trust_key`; `items` points to `item_count` items valid as the header
/// says.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cue_client_pasteboard_send(
    client: *mut CueClient,
    items: *const CuePasteboardItem,
    item_count: usize,
    promises: bool,
) -> u32 {
    // SAFETY: the caller's contract, for the client and the items.
    unsafe {
        with_client(client, |c| {
            let Some(mut items) = self::items(items, item_count) else {
                return CueResult::INVALID_ARGUMENT;
            };
            let message = pasteboard::send(&items, promises).map(Zeroizing::new);
            for flavor in items.iter_mut().flat_map(|item| item.flavors.iter_mut()) {
                flavor.data.zeroize();
            }
            match message {
                Ok(message) => c.send(&message),
                Err(_) => CueResult::INVALID_ARGUMENT,
            }
        })
    }
}
