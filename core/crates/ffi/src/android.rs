// The JVM interface of the Android app: the native methods of app.cue.screen.core.CueCore over
// the same client the C interface drives, and the listener that receives what the session
// reports. JNI_OnLoad registers the methods with their signatures, which `native_method!` checks
// against each function at compile time and ART against CueCore.kt's declarations at load time,
// so that a mismatch fails loading the library instead of passing arguments the function does not
// expect. A handle is a boxed Client as a Long; CueClient.kt passes only 0 or a live one, and
// never one that is being freed, as its lock sees to. No panic and no Java exception crosses
// either way: the entry points catch them, and a listener's exception is cleared where it is
// thrown.

use std::ffi::c_void;
use std::panic::{AssertUnwindSafe, catch_unwind};

use cue_rfb::client::{ScrollFlags, ScrollWheel};
use cue_rfb::pasteboard::Item;
use cue_rfb::{CursorShape, Fingerprint, KeyboardSource, Layout, ServerInit};
use jni::errors::{Error, Result, ThrowRuntimeExAndDefault};
use jni::objects::{
    Global, JByteArray, JByteBuffer, JClass, JIntArray, JLongArray, JMethodID, JObject, JString,
};
use jni::signature::{Primitive, ReturnType};
use jni::sys::{JNI_ERR, JNI_VERSION_1_6, jboolean, jfloat, jint, jlong, jvalue};
use jni::{Env, EnvUnowned, JavaVM, NativeMethod, bind_java_type, jni_sig, jni_str, native_method};
use zeroize::Zeroizing;

use crate::abi::{
    self, CUE_ABI_VERSION, CUE_ALL_DISPLAYS, CUE_KEY_LEN, CueResult, SetupFields, checked_setup,
};
use crate::callbacks::{self, Callbacks, Sink};
use crate::client::{self, Client, Command};
use crate::end::End;
use crate::pack;

struct Methods {
    state: JMethodID,
    server_key: JMethodID,
    session: JMethodID,
    layout: JMethodID,
    frame_ready: JMethodID,
    cursor: JMethodID,
    cursor_position: JMethodID,
    status: JMethodID,
    keyboard: JMethodID,
    quality: JMethodID,
    bell: JMethodID,
    ended: JMethodID,
}

// The app's CueListener. Its methods are looked up once, on the thread that creates the client,
// whose class loader knows the app's classes; the core's thread that calls back is attached to
// the JVM at its first callback and stays attached until it ends.
struct Listener {
    vm: JavaVM,
    object: Global<JObject<'static>>,
    methods: Methods,
}

impl Listener {
    fn new(env: &mut Env, object: &JObject) -> Result<Self> {
        let class = env.get_object_class(object)?;
        let mut method = |name, signature| env.get_method_id(&class, name, signature);
        let methods = Methods {
            state: method(jni_str!("onState"), jni_sig!("(I)V"))?,
            server_key: method(jni_str!("onServerKey"), jni_sig!("([B)I"))?,
            session: method(jni_str!("onSession"), jni_sig!("(Ljava/lang/String;[BII)V"))?,
            layout: method(jni_str!("onLayout"), jni_sig!("([I[DIIII)V"))?,
            frame_ready: method(jni_str!("onFrameReady"), jni_sig!("()V"))?,
            cursor: method(jni_str!("onCursor"), jni_sig!("(I[BIIII)V"))?,
            cursor_position: method(jni_str!("onCursorPosition"), jni_sig!("(II)V"))?,
            status: method(jni_str!("onStatus"), jni_sig!("(I)V"))?,
            keyboard: method(jni_str!("onKeyboard"), jni_sig!("(Ljava/lang/String;Z)V"))?,
            quality: method(jni_str!("onQuality"), jni_sig!("(I)V"))?,
            bell: method(jni_str!("onBell"), jni_sig!("()V"))?,
            ended: method(jni_str!("onEnded"), jni_sig!("(ILjava/lang/String;)V"))?,
        };
        Ok(Self {
            vm: env.get_java_vm()?,
            object: env.new_global_ref(object)?,
            methods,
        })
    }

    // The attachment catches what the listener throws and clears it; a callback that failed is
    // as one not made.
    fn with_env<T>(&self, body: impl FnOnce(&mut Env) -> Result<T>) -> Option<T> {
        self.vm.attach_current_thread(body).ok()
    }

    fn void(&self, env: &mut Env, method: JMethodID, args: &[jvalue]) -> Result<()> {
        // SAFETY: the method was looked up on the listener's own class, and every caller passes
        // the arguments of the signature it was looked up with.
        unsafe {
            env.call_method_unchecked(
                self.object.as_obj(),
                method,
                ReturnType::Primitive(Primitive::Void),
                args,
            )
        }
        .map(drop)
    }

    fn notify(&self, method: JMethodID, args: &[jvalue]) {
        self.with_env(|env| self.void(env, method, args));
    }
}

fn int(value: u32) -> jvalue {
    jvalue { i: value as jint }
}

fn object(object: &JObject) -> jvalue {
    jvalue { l: object.as_raw() }
}

impl Sink for Listener {
    fn state(&self, state: u32) {
        self.notify(self.methods.state, &[int(state)]);
    }

    fn server_key(&self, key: &Fingerprint) -> Option<u32> {
        self.with_env(|env| {
            let key = env.byte_array_from_slice(key.as_bytes())?;
            // SAFETY: as in `void`; onServerKey returns an int.
            let verdict = unsafe {
                env.call_method_unchecked(
                    self.object.as_obj(),
                    self.methods.server_key,
                    ReturnType::Primitive(Primitive::Int),
                    &[object(&key)],
                )
            }?;
            Ok(verdict.i()? as u32)
        })
    }

    fn session(&self, init: &ServerInit, key: &Fingerprint) {
        self.with_env(|env| {
            let name = env.new_string(&init.name)?;
            let key = env.byte_array_from_slice(key.as_bytes())?;
            let args = [
                object(&name),
                object(&key),
                int(init.width.into()),
                int(init.height.into()),
            ];
            self.void(env, self.methods.session, &args)
        });
    }

    fn layout(&self, layout: &Layout) {
        let (fields, densities) = pack::displays(&callbacks::displays(layout));
        self.with_env(|env| {
            let displays = env.new_int_array(fields.len())?;
            displays.set_region(env, 0, &fields)?;
            let density = env.new_double_array(densities.len())?;
            density.set_region(env, 0, &densities)?;
            let args = [
                object(&displays),
                object(&density),
                int(layout.framebuffer.0.into()),
                int(layout.framebuffer.1.into()),
                int(layout.current.unwrap_or(CUE_ALL_DISPLAYS)),
                int(layout.flags.0),
            ];
            self.void(env, self.methods.layout, &args)
        });
    }

    fn frame_ready(&self) {
        self.notify(self.methods.frame_ready, &[]);
    }

    fn cursor(&self, shape: &CursorShape) {
        self.with_env(|env| {
            let bgra = env.byte_array_from_slice(&shape.bgra)?;
            let args = [
                int(shape.id),
                object(&bgra),
                int(shape.width.into()),
                int(shape.height.into()),
                int(shape.hotspot.0.into()),
                int(shape.hotspot.1.into()),
            ];
            self.void(env, self.methods.cursor, &args)
        });
    }

    fn cursor_position(&self, x: u16, y: u16) {
        self.notify(
            self.methods.cursor_position,
            &[int(x.into()), int(y.into())],
        );
    }

    fn status(&self, code: u16) {
        self.notify(self.methods.status, &[int(code.into())]);
    }

    fn keyboard(&self, source: &KeyboardSource) {
        self.with_env(|env| {
            let id = env.new_string(&source.id)?;
            let args = [
                object(&id),
                jvalue {
                    z: source.secure_input,
                },
            ];
            self.void(env, self.methods.keyboard, &args)
        });
    }

    // The Android app does not share the pasteboard and never asks the Mac to watch it.
    fn pasteboard(&self, _tag: u32, _promises: bool, _items: &[Item]) {}

    fn bell(&self) {
        self.notify(self.methods.bell, &[]);
    }

    fn quality(&self, quality: u32) {
        self.notify(self.methods.quality, &[int(quality)]);
    }

    fn ended(&self, end: &End) {
        self.with_env(|env| {
            let message = env.new_string(&end.message)?;
            self.void(env, self.methods.ended, &[int(end.code), object(&message)])
        });
    }
}

// The secret is copied out and the Java array overwritten, so that only the core's copy, which
// it zeroizes, holds it.
fn take_secret(env: &Env, array: &JByteArray) -> Result<Zeroizing<Vec<u8>>> {
    let len = array.len(env)?;
    let mut signed = Zeroizing::new(vec![0i8; len]);
    array.get_region(env, 0, &mut signed)?;
    array.set_region(env, 0, &vec![0i8; len])?;
    Ok(Zeroizing::new(signed.iter().map(|&b| b as u8).collect()))
}

fn pinned_key(env: &Env, array: &JByteArray) -> Result<Option<Option<[u8; CUE_KEY_LEN]>>> {
    if array.is_null() {
        return Ok(Some(None));
    }
    if array.len(env)? != CUE_KEY_LEN {
        return Ok(None);
    }
    let mut signed = [0i8; CUE_KEY_LEN];
    array.get_region(env, 0, &mut signed)?;
    Ok(Some(Some(signed.map(|b| b as u8))))
}

fn coordinate(value: jint) -> Option<u16> {
    u16::try_from(value).ok()
}

// SAFETY: `handle` is 0 or a handle from `create` that was not freed.
unsafe fn resolve<'a>(handle: jlong) -> Option<&'a Client> {
    // SAFETY: see above; `create` hands out a boxed Client.
    unsafe { (handle as *const Client).as_ref() }
}

// SAFETY: as for `resolve`.
unsafe fn with_client(handle: jlong, body: impl FnOnce(&Client) -> u32) -> jint {
    // SAFETY: the caller's contract.
    match unsafe { resolve(handle) } {
        Some(client) => client.guarded(body) as jint,
        None => CueResult::INVALID_ARGUMENT as jint,
    }
}

fn abi_version<'local>(_env: EnvUnowned<'local>, _class: JClass<'local>) -> jint {
    CUE_ABI_VERSION as jint
}

fn live_clients<'local>(_env: EnvUnowned<'local>, _class: JClass<'local>) -> jint {
    catch_unwind(client::live_clients).map_or(-1, |count| count as jint)
}

// 0 for a configuration the core does not take; the password's array is overwritten either way.
#[allow(clippy::too_many_arguments)]
fn create<'local>(
    mut env: EnvUnowned<'local>,
    _class: JClass<'local>,
    host: JString<'local>,
    port: jint,
    user: JString<'local>,
    password: JByteArray<'local>,
    session: jint,
    quality: jint,
    display: jint,
    display_id: jint,
    pinned: JByteArray<'local>,
    listener: ListenerObject<'local>,
) -> jlong {
    env.with_env(|env| -> Result<jlong> {
        let password = take_secret(env, &password)?;
        let host = host.try_to_string(env)?;
        let user = user.try_to_string(env)?;
        let (Some(pinned), Ok(port)) = (pinned_key(env, &pinned)?, u16::try_from(port)) else {
            return Ok(0);
        };
        let Some(setup) = checked_setup(&SetupFields {
            host: host.as_bytes(),
            user: user.as_bytes(),
            password: &password,
            pinned,
            port,
            session: session as u32,
            quality: quality as u32,
            display: display as u32,
            display_id: display_id as u32,
            watch_pasteboard: false,
        }) else {
            return Ok(0);
        };
        if listener.is_null() {
            return Err(Error::NullPtr("listener"));
        }
        let sink = Listener::new(env, &listener)?;
        Ok(Client::start(setup, Callbacks::new(Box::new(sink)))
            .map_or(0, |client| Box::into_raw(Box::new(client)) as jlong))
    })
    .resolve::<ThrowRuntimeExAndDefault>()
}

fn trust_key<'local>(
    _env: EnvUnowned<'local>,
    _class: JClass<'local>,
    handle: jlong,
    trust: jboolean,
) -> jint {
    // SAFETY: the module's contract for handles.
    unsafe { with_client(handle, |c| c.trust_key(trust)) }
}

fn pause<'local>(_env: EnvUnowned<'local>, _class: JClass<'local>, handle: jlong) -> jint {
    // SAFETY: the module's contract for handles.
    unsafe { with_client(handle, |c| c.command(Command::Pause)) }
}

fn resume<'local>(_env: EnvUnowned<'local>, _class: JClass<'local>, handle: jlong) -> jint {
    // SAFETY: the module's contract for handles.
    unsafe { with_client(handle, |c| c.command(Command::Resume)) }
}

fn select_display<'local>(
    _env: EnvUnowned<'local>,
    _class: JClass<'local>,
    handle: jlong,
    selection: jint,
    display_id: jint,
) -> jint {
    // SAFETY: the module's contract for handles.
    unsafe {
        with_client(handle, |c| {
            match abi::display(selection as u32, display_id as u32) {
                Some(choice) => c.command(Command::Select(choice)),
                None => CueResult::INVALID_ARGUMENT,
            }
        })
    }
}

fn set_quality<'local>(
    _env: EnvUnowned<'local>,
    _class: JClass<'local>,
    handle: jlong,
    value: jint,
) -> jint {
    // SAFETY: the module's contract for handles.
    unsafe {
        with_client(handle, |c| match abi::quality(value as u32) {
            Some(quality) => c.command(Command::Quality(quality)),
            None => CueResult::INVALID_ARGUMENT,
        })
    }
}

fn refresh<'local>(_env: EnvUnowned<'local>, _class: JClass<'local>, handle: jlong) -> jint {
    // SAFETY: the module's contract for handles.
    unsafe { with_client(handle, |c| c.command(Command::Refresh)) }
}

fn disconnect<'local>(_env: EnvUnowned<'local>, _class: JClass<'local>, handle: jlong) {
    // SAFETY: the module's contract for handles.
    if let Some(client) = unsafe { resolve(handle) } {
        let _ = catch_unwind(AssertUnwindSafe(|| client.disconnect()));
    }
}

// No callback comes once this returns, but one in flight on another thread is waited for.
fn free<'local>(_env: EnvUnowned<'local>, _class: JClass<'local>, handle: jlong) {
    if handle == 0 {
        return;
    }
    // SAFETY: the module's contract for handles: the box `create` made, freed once.
    let client = unsafe { Box::from_raw(handle as *mut Client) };
    let _ = catch_unwind(AssertUnwindSafe(move || client.close()));
}

// The direct buffer reads the core's own memory, and only until unlockFrame: after it the decoder
// writes into that memory again, and once the client is freed it is gone. CueClient.kt hands it
// out only inside its frame lock, read-only. `info` receives pack::FRAME_INFO_LEN values and
// `dirty` as many rectangles as fit, x, y, width, height each.
fn lock_frame<'local>(
    mut env: EnvUnowned<'local>,
    _class: JClass<'local>,
    handle: jlong,
    info: JLongArray<'local>,
    dirty: JIntArray<'local>,
) -> JByteBuffer<'local> {
    env.with_env(|env| -> Result<JByteBuffer<'local>> {
        // SAFETY: the module's contract for handles.
        let Some(client) = (unsafe { resolve(handle) }) else {
            return Ok(JByteBuffer::null());
        };
        if info.len(env)? < pack::FRAME_INFO_LEN {
            return Err(Error::WrongJValueType("info", "long[5]"));
        }
        let capacity = dirty.len(env)? / 4;
        let Some(frame) = client.lock_frame() else {
            return Ok(JByteBuffer::null());
        };
        let handed = (|| {
            let rects = if frame.dirty_count == 0 {
                &[][..]
            } else {
                // SAFETY: the locked frame's rectangles stay put until it is unlocked.
                unsafe { std::slice::from_raw_parts(frame.dirty, frame.dirty_count) }
            };
            let fields = pack::dirty(rects, capacity);
            dirty.set_region(env, 0, &fields)?;
            info.set_region(env, 0, &pack::frame_info(&frame, fields.len() / 4))?;
            let len = frame.stride * frame.height as usize;
            // SAFETY: the locked front buffer holds `len` bytes that do not move or change until
            // unlockFrame, which the module's contract has the app call before it reads no more.
            // The app only reads through the buffer.
            unsafe { env.new_direct_byte_buffer(frame.pixels.cast_mut(), len) }
        })();
        if handed.is_err() {
            client.unlock_frame();
        }
        handed
    })
    .resolve::<ThrowRuntimeExAndDefault>()
}

fn unlock_frame<'local>(_env: EnvUnowned<'local>, _class: JClass<'local>, handle: jlong) {
    // SAFETY: the module's contract for handles.
    if let Some(client) = unsafe { resolve(handle) } {
        let _ = catch_unwind(AssertUnwindSafe(|| client.unlock_frame()));
    }
}

fn key<'local>(
    _env: EnvUnowned<'local>,
    _class: JClass<'local>,
    handle: jlong,
    keysym: jint,
    down: jboolean,
) -> jint {
    // SAFETY: the module's contract for handles.
    unsafe { with_client(handle, |c| c.key(keysym as u32, down)) }
}

fn pointer<'local>(
    _env: EnvUnowned<'local>,
    _class: JClass<'local>,
    handle: jlong,
    x: jint,
    y: jint,
    buttons: jint,
) -> jint {
    // SAFETY: the module's contract for handles.
    unsafe {
        with_client(handle, |c| {
            match (coordinate(x), coordinate(y), u8::try_from(buttons)) {
                (Some(x), Some(y), Ok(buttons)) => c.pointer(x, y, buttons),
                _ => CueResult::INVALID_ARGUMENT,
            }
        })
    }
}

fn click<'local>(
    _env: EnvUnowned<'local>,
    _class: JClass<'local>,
    handle: jlong,
    x: jint,
    y: jint,
    buttons: jint,
    clicks: jint,
) -> jint {
    // SAFETY: the module's contract for handles.
    unsafe {
        with_client(handle, |c| {
            let (x, y) = (coordinate(x), coordinate(y));
            match (x, y, u8::try_from(buttons), u8::try_from(clicks)) {
                (Some(x), Some(y), Ok(buttons), Ok(clicks)) => c.click(x, y, buttons, clicks),
                _ => CueResult::INVALID_ARGUMENT,
            }
        })
    }
}

// A precise scroll of `dx`, `dy` points, up and left positive; `natural` for deltas that follow
// the fingers, as macOS's natural scrolling gives them, which the event's flags then say.
#[allow(clippy::too_many_arguments)]
fn scroll<'local>(
    _env: EnvUnowned<'local>,
    _class: JClass<'local>,
    handle: jlong,
    dx: jint,
    dy: jint,
    x: jint,
    y: jint,
    phase: jint,
    momentum: jint,
    natural: jboolean,
) -> jint {
    // SAFETY: the module's contract for handles.
    unsafe {
        with_client(handle, |c| {
            let phases = (abi::phase(phase as u32), abi::momentum(momentum as u32));
            match (coordinate(x), coordinate(y), phases) {
                (Some(x), Some(y), (Some(phase), Some(momentum))) => {
                    let mut scroll = ScrollWheel::precise(dx, dy, x, y, phase, momentum);
                    if natural {
                        scroll.flags = ScrollFlags(
                            ScrollFlags::CONTINUOUS.0 | ScrollFlags::INVERTED_BY_DEVICE.0,
                        );
                    }
                    c.scroll(&scroll)
                }
                _ => CueResult::INVALID_ARGUMENT,
            }
        })
    }
}

fn gesture_series<'local>(
    _env: EnvUnowned<'local>,
    _class: JClass<'local>,
    handle: jlong,
    begin: jboolean,
    series: jint,
    x: jint,
    y: jint,
) -> jint {
    // SAFETY: the module's contract for handles.
    unsafe {
        with_client(handle, |c| match (coordinate(x), coordinate(y)) {
            (Some(x), Some(y)) => c.gesture_series(begin, series as u32, x, y),
            _ => CueResult::INVALID_ARGUMENT,
        })
    }
}

#[allow(clippy::too_many_arguments)]
fn gesture_scroll<'local>(
    _env: EnvUnowned<'local>,
    _class: JClass<'local>,
    handle: jlong,
    dx: jfloat,
    dy: jfloat,
    natural: jboolean,
    phase: jint,
    mask: jint,
    x: jint,
    y: jint,
) -> jint {
    // SAFETY: the module's contract for handles.
    unsafe {
        with_client(handle, |c| {
            match (coordinate(x), coordinate(y), abi::phase(phase as u32)) {
                (Some(x), Some(y), Some(phase)) => {
                    c.gesture_scroll([dx, dy, 0.0], natural, phase, mask as u32, x, y)
                }
                _ => CueResult::INVALID_ARGUMENT,
            }
        })
    }
}

bind_java_type! { ListenerObject => app.cue.screen.core.CueListener }

macro_rules! core_method {
    ($($property:tt)*) => {
        native_method! {
            type_map = { ListenerObject => app.cue.screen.core.CueListener },
            $($property)*
        }
    };
}

const METHODS: &[NativeMethod] = &[
    core_method! { static raw fn abi_version() -> jint },
    core_method! { static raw fn live_clients() -> jint },
    core_method! {
        static raw fn create(
            host: JString,
            port: jint,
            user: JString,
            password: jbyte[],
            session: jint,
            quality: jint,
            display: jint,
            display_id: jint,
            pinned: jbyte[],
            listener: ListenerObject,
        ) -> jlong
    },
    core_method! { static raw fn trust_key(handle: jlong, trust: jboolean) -> jint },
    core_method! { static raw fn pause(handle: jlong) -> jint },
    core_method! { static raw fn resume(handle: jlong) -> jint },
    core_method! {
        static raw fn select_display(handle: jlong, selection: jint, display_id: jint) -> jint
    },
    core_method! { static raw fn set_quality(handle: jlong, quality: jint) -> jint },
    core_method! { static raw fn refresh(handle: jlong) -> jint },
    core_method! { static raw fn disconnect(handle: jlong) },
    core_method! { static raw fn free(handle: jlong) },
    core_method! {
        static raw fn lock_frame(handle: jlong, info: jlong[], dirty: jint[]) -> JByteBuffer
    },
    core_method! { static raw fn unlock_frame(handle: jlong) },
    core_method! { static raw fn key(handle: jlong, keysym: jint, down: jboolean) -> jint },
    core_method! { static raw fn pointer(handle: jlong, x: jint, y: jint, buttons: jint) -> jint },
    core_method! {
        static raw fn click(handle: jlong, x: jint, y: jint, buttons: jint, clicks: jint) -> jint
    },
    core_method! {
        static raw fn scroll(
            handle: jlong,
            dx: jint,
            dy: jint,
            x: jint,
            y: jint,
            phase: jint,
            momentum: jint,
            natural: jboolean,
        ) -> jint
    },
    core_method! {
        static raw fn gesture_series(
            handle: jlong,
            begin: jboolean,
            series: jint,
            x: jint,
            y: jint,
        ) -> jint
    },
    core_method! {
        static raw fn gesture_scroll(
            handle: jlong,
            dx: jfloat,
            dy: jfloat,
            natural: jboolean,
            phase: jint,
            mask: jint,
            x: jint,
            y: jint,
        ) -> jint
    },
];

// Runs on the thread of System.loadLibrary, whose class loader knows CueCore; the app's R8 rules
// keep the class's name and every one of its native methods. A method CueCore.kt does not declare
// with the same signature fails the registration, and with it loading the library.
#[unsafe(no_mangle)]
pub extern "system" fn JNI_OnLoad(vm: *mut jni::sys::JavaVM, _reserved: *mut c_void) -> jint {
    let registered = catch_unwind(|| {
        if vm.is_null() {
            return false;
        }
        // SAFETY: the VM that loads the library passes a valid pointer to itself.
        let vm = unsafe { JavaVM::from_raw(vm) };
        vm.attach_current_thread(|env| -> Result<()> {
            let class = env.find_class(jni_str!("app/cue/screen/core/CueCore"))?;
            // SAFETY: `native_method!` made every entry's function pointer from a function whose
            // parameters and result it checked against the entry's signature.
            unsafe { env.register_native_methods(&class, METHODS) }
        })
        .is_ok()
    });
    if registered.unwrap_or(false) {
        JNI_VERSION_1_6
    } else {
        JNI_ERR
    }
}
