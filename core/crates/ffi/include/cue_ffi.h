// The C interface of the Rust core of Cue: Screen & Share. Written by hand and checked against
// the Rust side by core/crates/ffi/tests/header.rs: every constant, every function, the size of
// every struct below and the offset of each field it asserts.
//
// A CueClient owns one connection to a Mac: it connects, logs in, decodes the picture into a
// framebuffer and sends input. Its functions may be called from any thread, but cue_client_free
// never at the same time as another call on the same client. Its callbacks come from one thread
// of the core, one at a time and never from inside a call into it; they must return quickly and
// must not wait for a thread that may call cue_client_free. Every pointer a callback receives is
// valid only until it returns.

#ifndef CUE_FFI_H
#define CUE_FFI_H

#include <stdbool.h>
#include <stddef.h>
#include <stdint.h>

#ifdef __cplusplus
extern "C" {
#endif

#pragma clang assume_nonnull begin

#define CUE_ABI_VERSION 3u
#define CUE_KEY_LEN 32u
#define CUE_ALL_DISPLAYS UINT32_MAX
#define CUE_BUTTON_LEFT 0x01u
#define CUE_BUTTON_RIGHT 0x02u
#define CUE_BUTTON_MIDDLE 0x04u
#define CUE_DEFAULT_GESTURE_MASK 4u
#define CUE_GESTURE_SERIES_SCROLL 6u
#define CUE_SCROLL_CONTINUOUS 0x02u

#define CUE_ENUM(name)                                                                             \
    typedef enum __attribute__((enum_extensibility(open))) name : uint32_t name;                  \
    enum __attribute__((enum_extensibility(open))) name : uint32_t

CUE_ENUM(CueSession){
    CueSessionOwn = 0,
    CueSessionConsole = 1,
};

CUE_ENUM(CueQuality){
    CueQualityFull = 1,
    CueQualityAdaptive = 2,
};

CUE_ENUM(CueDisplaySelection){
    CueDisplaySelectionUnchanged = 0,
    CueDisplaySelectionMain = 1,
    CueDisplaySelectionAll = 2,
    CueDisplaySelectionOne = 3,
};

CUE_ENUM(CueState){
    CueStateConnecting = 1,
    CueStateLoggingIn = 2,
    // Asked to share the console: the person at the Mac has to accept.
    CueStateAwaitingApproval = 3,
    // Logging in again on a new connection to ask for a session of the account's own.
    CueStateReconnecting = 4,
    CueStateStreaming = 5,
    // The Mac sent nothing for 8 s after it had sent its heartbeat; Streaming again once it does,
    // and after 20 s more the session ends with CueEndTimedOut.
    CueStateNotResponding = 6,
};

CUE_ENUM(CueKeyVerdict){
    CueKeyVerdictReject = 0,
    CueKeyVerdictAccept = 1,
    // The login waits for cue_client_trust_key.
    CueKeyVerdictDefer = 2,
};

CUE_ENUM(CueResult){
    CueResultOk = 0,
    CueResultInvalidArgument = 1,
    CueResultNotConnected = 2,
    // The Mac does not accept this message: its ServerInit leaves it out.
    CueResultUnsupported = 3,
    // The connection failed, or the core failed unexpectedly; the session ends and `ended` says
    // why, CueEndInternal for the core.
    CueResultFailed = 4,
};

// 1 to 99 are the core's protocol errors, whose numbers never change; 100 and up are the
// connection's.
CUE_ENUM(CueEnd){
    CueEndDisconnected = 0,
    CueEndUnsupportedServer = 1,
    CueEndServerRefused = 2,
    CueEndUnsupportedSecurity = 3,
    CueEndPinnedKeyMismatch = 4,
    CueEndAuthenticationFailed = 5,
    CueEndAccessDenied = 6,
    CueEndServerNotAuthenticated = 7,
    CueEndSessionRefused = 8,
    CueEndUnrequestedRekey = 9,
    CueEndInvalidInput = 10,
    CueEndClosedDuringLogin = 11,
    CueEndProtocol = 12,
    CueEndFailed = 13,
    CueEndSessionNotOffered = 14,
    CueEndRecordLimit = 15,
    CueEndUnreachable = 100,
    CueEndTimedOut = 101,
    CueEndClosed = 102,
    CueEndNetwork = 103,
    CueEndKeyRejected = 104,
    CueEndBacklog = 105,
    CueEndInternal = 106,
    // The Mac's user ended the session before the Mac closed it.
    CueEndSessionEnded = 107,
    // The Mac's name has no address: the lookup failed or found none.
    CueEndNotFound = 108,
};

// The Mac's MiscStatus codes, as it sends them; its heartbeat, 4, is not passed on.
CUE_ENUM(CueStatus){
    CueStatusSessionEnded = 1,
    CueStatusPasteboardChanged = 2,
    CueStatusPromisedDataWanted = 3,
    CueStatusDisplaysAsleep = 5,
    CueStatusDisplaysAwake = 6,
    CueStatusControlAllowed = 9,
    CueStatusObserveOnly = 10,
    CueStatusPointerHidden = 11,
    CueStatusPointerShown = 12,
    // The Mac's two busy-cursor notifications, not yet told apart.
    CueStatusBusyCursor1 = 13,
    CueStatusBusyCursor2 = 14,
    CueStatusUserSessionChanged = 17,
};

CUE_ENUM(CueMode){
    CueModeObserve = 0,
    CueModeControl = 1,
    CueModeControlExclusively = 2,
};

CUE_ENUM(CueGesturePhase){
    CueGesturePhaseNone = 0,
    CueGesturePhaseBegan = 1,
    CueGesturePhaseChanged = 2,
    CueGesturePhaseEnded = 4,
    CueGesturePhaseCancelled = 8,
    CueGesturePhaseMayBegin = 128,
};

CUE_ENUM(CueMomentumPhase){
    CueMomentumPhaseNone = 0,
    CueMomentumPhaseBegan = 1,
    CueMomentumPhaseChanged = 2,
    CueMomentumPhaseEnded = 3,
};

typedef struct CueClient CueClient;

// `data` may be NULL only when `len` is 0.
typedef struct CueBytes {
    const uint8_t *_Nullable data;
    size_t len;
} CueBytes;

typedef struct CueConfig {
    CueBytes host;
    CueBytes user;
    // UTF-8. Copied by cue_client_new, which overwrites its copy when it is no longer needed;
    // the caller overwrites its own.
    CueBytes password;
    // CUE_KEY_LEN bytes, or NULL to have `server_key` decide on first use.
    const uint8_t *_Nullable pinned_key;
    uint16_t port;
    CueSession session;
    CueQuality quality;
    CueDisplaySelection display;
    // For CueDisplaySelectionOne.
    uint32_t display_id;
    // Whether the Mac announces the changes of its pasteboard; false keeps the core from ever
    // asking it to. cue_client_pasteboard_watch changes it later.
    bool watch_pasteboard;
} CueConfig;

typedef struct CueRect {
    int32_t x;
    int32_t y;
    int32_t width;
    int32_t height;
} CueRect;

typedef struct CueSessionInfo {
    // The Mac's name, UTF-8.
    CueBytes name;
    // CUE_KEY_LEN bytes: the SHA-256 of the key the Mac presented, to pin.
    const uint8_t *key;
    // The 16 bytes of ServerInit's bitmap of the client messages the Mac accepts.
    const uint8_t *capabilities;
    uint32_t server_flags;
    uint16_t width;
    uint16_t height;
} CueSessionInfo;

typedef struct CueDisplay {
    uint32_t id;
    // Bit 0 the main display, bit 1 mirrored, bit 2 dynamic.
    uint32_t flags;
    // Pixels per point as sent.
    double density;
    // In the Mac's arrangement of its displays, in points and in pixels.
    CueRect points;
    CueRect pixels;
    // Where the display lies in the framebuffer; empty when it is not sent.
    CueRect framebuffer;
} CueDisplay;

typedef struct CueLayout {
    const CueDisplay *displays;
    size_t display_count;
    uint32_t framebuffer_width;
    uint32_t framebuffer_height;
    // The display being sent, or CUE_ALL_DISPLAYS for all of them in one framebuffer.
    uint32_t current;
    // Bit 0 a virtual display or off the console, 1 switchable, 2 on the console, 3 the lock
    // screen, 4 the login window.
    uint32_t flags;
} CueLayout;

// A shape of `width` × `height` image pixels, straight alpha, blue, green, red, alpha, and its
// hotspot in those pixels.
typedef struct CueCursor {
    const uint8_t *bgra;
    // Image pixels per point, always 1: the Mac sends its shapes in points at any density.
    double scale;
    uint32_t id;
    uint32_t width;
    uint32_t height;
    uint32_t hotspot_x;
    uint32_t hotspot_y;
} CueCursor;

typedef struct CueFlavor {
    // A uniform type identifier, such as public.utf8-plain-text.
    CueBytes name;
    // Empty in a promise.
    CueBytes data;
} CueFlavor;

typedef struct CuePasteboardItem {
    const CueFlavor *_Nullable flavors;
    size_t flavor_count;
} CuePasteboardItem;

typedef struct CuePasteboard {
    const CuePasteboardItem *_Nullable items;
    size_t item_count;
    uint32_t tag;
    bool promises;
} CuePasteboard;

// The framebuffer as the renderer may read it between cue_client_lock_frame and
// cue_client_unlock_frame: four bytes a pixel, blue, green, red and one unused, rows top first.
// `dirty` lists what changed since the last lock; all of it after the generation changed, which
// it does with the size.
typedef struct CueFrame {
    const uint8_t *_Nullable pixels;
    const CueRect *_Nullable dirty;
    size_t dirty_count;
    size_t stride;
    uint64_t generation;
    uint32_t width;
    uint32_t height;
} CueFrame;

// A scroll wheel's CGEvent fields: horizontal, vertical, a third axis; up and left positive.
typedef struct CueScroll {
    int16_t lines[3];
    // 16.16 fixed point.
    int32_t fixed_lines[3];
    int32_t points[3];
    CueGesturePhase phase;
    CueMomentumPhase momentum;
    uint32_t count;
    uint32_t flags;
    uint16_t x;
    uint16_t y;
} CueScroll;

typedef struct CueGestureScroll {
    float dx;
    float dy;
    float dz;
    CueGesturePhase phase;
    uint32_t mask;
    bool natural;
    uint16_t x;
    uint16_t y;
} CueGestureScroll;

// Every callback may be NULL. Without `server_key` a Mac without a pinned key is refused.
typedef struct CueCallbacks {
    void (*_Nullable state)(void *_Nullable context, CueState state);
    // `key` is CUE_KEY_LEN bytes. Asked only when the config pins no key.
    CueKeyVerdict (*_Nullable server_key)(void *_Nullable context, const uint8_t *key);
    void (*_Nullable session)(void *_Nullable context, const CueSessionInfo *info);
    // After the framebuffer took the layout's size.
    void (*_Nullable layout)(void *_Nullable context, const CueLayout *layout);
    // Once until the next cue_client_lock_frame, however much changes meanwhile.
    void (*_Nullable frame_ready)(void *_Nullable context);
    void (*_Nullable cursor)(void *_Nullable context, const CueCursor *cursor);
    // The Mac moved its pointer, in framebuffer pixels.
    void (*_Nullable cursor_position)(void *_Nullable context, uint16_t x, uint16_t y);
    void (*_Nullable status)(void *_Nullable context, CueStatus status);
    void (*_Nullable keyboard)(void *_Nullable context, CueBytes source, bool secure_input);
    void (*_Nullable pasteboard)(void *_Nullable context, const CuePasteboard *pasteboard);
    void (*_Nullable bell)(void *_Nullable context);
    // The quality the Mac is asked for, when streaming starts and after each change.
    void (*_Nullable quality)(void *_Nullable context, CueQuality quality);
    // The last callback. `message` is English, for a log.
    void (*_Nullable ended)(void *_Nullable context, CueEnd code, CueBytes message);
} CueCallbacks;

// Static assertions that the Rust side checks against its own sizes.
_Static_assert(sizeof(CueBytes) == 16, "CueBytes");
_Static_assert(sizeof(CueConfig) == 80, "CueConfig");
_Static_assert(offsetof(CueConfig, watch_pasteboard) == 76, "CueConfig.watch_pasteboard");
_Static_assert(sizeof(CueRect) == 16, "CueRect");
_Static_assert(sizeof(CueSessionInfo) == 40, "CueSessionInfo");
_Static_assert(sizeof(CueDisplay) == 64, "CueDisplay");
_Static_assert(sizeof(CueLayout) == 32, "CueLayout");
_Static_assert(sizeof(CueCursor) == 40, "CueCursor");
_Static_assert(sizeof(CueFlavor) == 32, "CueFlavor");
_Static_assert(sizeof(CuePasteboardItem) == 16, "CuePasteboardItem");
_Static_assert(sizeof(CuePasteboard) == 24, "CuePasteboard");
_Static_assert(sizeof(CueFrame) == 48, "CueFrame");
_Static_assert(sizeof(CueScroll) == 52, "CueScroll");
_Static_assert(sizeof(CueGestureScroll) == 28, "CueGestureScroll");
_Static_assert(sizeof(CueCallbacks) == 104, "CueCallbacks");

// The library's CUE_ABI_VERSION.
uint32_t cue_abi_version(void);

// Starts connecting at once. NULL when the config is invalid: a host or user name that is
// empty, too long or not UTF-8, a password that is not UTF-8, port 0, or a value out of range.
CueClient *_Nullable cue_client_new(const CueConfig *config, const CueCallbacks *callbacks,
                                    void *_Nullable context);

// The answer to a deferred `server_key`.
CueResult cue_client_trust_key(CueClient *client, bool trust);

// While no window shows the picture: the Mac stops sending it. Resuming asks for all of it.
CueResult cue_client_pause(CueClient *client);
CueResult cue_client_resume(CueClient *client);
CueResult cue_client_select_display(CueClient *client, CueDisplaySelection selection,
                                    uint32_t display_id);
CueResult cue_client_set_quality(CueClient *client, CueQuality quality);
// Asks for the whole picture again.
CueResult cue_client_refresh(CueClient *client);

// Ends the session with a reset, which makes the Mac stop at once, and interrupts a blocked
// write at once; `ended` follows with CueEndDisconnected, usually at once, later while the core
// connects, a connection attempt taking up to 10 s, or resolves the Mac's name, which only the
// system's resolver bounds.
void cue_client_disconnect(CueClient *client);

// Disconnects and releases the client. No callback starts after it returns, and one that is
// running when it is called is waited for, unless it is called from that callback. The frame
// must be unlocked first.
void cue_client_free(CueClient *client);

// False when there is no frame yet or it is already locked. Lock only as long as the copy of
// the dirty rectangles takes: the decoder waits for the unlock to publish the next picture.
bool cue_client_lock_frame(CueClient *client, CueFrame *frame);
void cue_client_unlock_frame(CueClient *client);

// Input, in framebuffer pixels. Send Command as Super (0xffeb, 0xffec) and Option as Meta
// (0xffe7, 0xffe8). This function and the ones below write to the connection from the calling
// thread: on a stalled connection they may block for up to the write timeout of 10 s, so never
// call them from the main thread. cue_client_disconnect ends such a wait at once.
CueResult cue_client_key(CueClient *client, uint32_t keysym, bool down);
// A move; presses and releases go as clicks. `buttons` is a mask of CUE_BUTTON_*.
CueResult cue_client_pointer(CueClient *client, uint16_t x, uint16_t y, uint8_t buttons);
// `clicks` is AppKit's click count of the press, 1 to 7, repeated on its release; 0 for none.
CueResult cue_client_click(CueClient *client, uint16_t x, uint16_t y, uint8_t buttons,
                           uint8_t clicks);
CueResult cue_client_scroll(CueClient *client, const CueScroll *scroll);
CueResult cue_client_magnify(CueClient *client, double by, uint16_t x, uint16_t y,
                             CueGesturePhase phase, uint64_t mask);
CueResult cue_client_rotate(CueClient *client, double degrees, uint16_t x, uint16_t y,
                            CueGesturePhase phase, uint64_t mask);
CueResult cue_client_smart_magnify(CueClient *client, uint16_t x, uint16_t y);
CueResult cue_client_quick_look(CueClient *client, uint16_t x, uint16_t y);
CueResult cue_client_gesture_series(CueClient *client, bool begin, uint32_t series, uint16_t x,
                                    uint16_t y);
CueResult cue_client_gesture_scroll(CueClient *client, const CueGestureScroll *scroll);
// Switches the Mac's input source to `id`, such as com.apple.keylayout.ABC.
CueResult cue_client_set_input_source(CueClient *client, CueBytes id);
CueResult cue_client_set_mode(CueClient *client, CueMode mode);

// The pasteboard: whether the Mac announces its changes, which also sets `watch_pasteboard` of
// the config for the rest of the session, a fetch whose reply comes to `pasteboard` with `tag`,
// and items for the Mac's pasteboard, or promises of them.
CueResult cue_client_pasteboard_watch(CueClient *client, bool watch);
CueResult cue_client_pasteboard_fetch(CueClient *client, bool promises_only, uint32_t tag);
CueResult cue_client_pasteboard_send(CueClient *client, const CuePasteboardItem *_Nullable items,
                                     size_t item_count, bool promises);

#pragma clang assume_nonnull end

#ifdef __cplusplus
}
#endif

#endif
