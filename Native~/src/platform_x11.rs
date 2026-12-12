//! X11 platform layer (Linux): one window per instance, event loop on a dedicated
//! thread. Best-effort port of platform_x11.cpp (raw Xlib, XInitThreads for multi-thread access).

#![allow(non_camel_case_types, non_snake_case)]

use std::ffi::{c_char, c_int, c_long, c_short, c_ulong, c_void, CString};
use std::ptr;
use std::sync::atomic::{AtomicBool, AtomicI32, AtomicPtr, AtomicU64, Ordering};
use std::sync::{mpsc, Mutex, Once};
use std::thread::JoinHandle;

use once_cell::sync::Lazy;

use crate::event::*;
use crate::window::{NativeHandle, Window};

type Display = *mut c_void;
type XWindow = c_ulong;
type Atom = c_ulong;

const KEY_PRESS_MASK: c_long = 1 << 0;
const KEY_RELEASE_MASK: c_long = 1 << 1;
const BUTTON_PRESS_MASK: c_long = 1 << 2;
const BUTTON_RELEASE_MASK: c_long = 1 << 3;
const ENTER_WINDOW_MASK: c_long = 1 << 4;
const LEAVE_WINDOW_MASK: c_long = 1 << 5;
const POINTER_MOTION_MASK: c_long = 1 << 6;
const STRUCTURE_NOTIFY_MASK: c_long = 1 << 17;
const SUBSTRUCTURE_NOTIFY_MASK: c_long = 1 << 19;
const SUBSTRUCTURE_REDIRECT_MASK: c_long = 1 << 20;
const FOCUS_CHANGE_MASK: c_long = 1 << 21;
const PROPERTY_CHANGE_MASK: c_long = 1 << 22;

const KEY_PRESS: c_int = 2;
const KEY_RELEASE: c_int = 3;
const BUTTON_PRESS: c_int = 4;
const BUTTON_RELEASE: c_int = 5;
const MOTION_NOTIFY: c_int = 6;
const ENTER_NOTIFY: c_int = 7;
const LEAVE_NOTIFY: c_int = 8;
const FOCUS_IN: c_int = 9;
const FOCUS_OUT: c_int = 10;
const CONFIGURE_NOTIFY: c_int = 22;
const PROPERTY_NOTIFY: c_int = 28;
const CLIENT_MESSAGE: c_int = 33;

const SHIFT_MASK: c_uint = 1 << 0;
const CONTROL_MASK: c_uint = 1 << 2;
const MOD1_MASK: c_uint = 1 << 3;
const MOD4_MASK: c_uint = 1 << 6;

type c_uint = std::os::raw::c_uint;

#[repr(C)]
struct PollFd {
    fd: c_int,
    events: c_short,
    revents: c_short,
}

#[repr(C)]
struct XConfigureEvent {
    r#type: c_int,
    serial: c_ulong,
    send_event: c_int,
    display: Display,
    event: XWindow,
    window: XWindow,
    x: c_int,
    y: c_int,
    width: c_int,
    height: c_int,
    border_width: c_int,
    above: XWindow,
    override_redirect: c_int,
}

#[repr(C)]
struct XMotionEvent {
    r#type: c_int,
    serial: c_ulong,
    send_event: c_int,
    display: Display,
    window: XWindow,
    root: XWindow,
    subwindow: XWindow,
    time: c_ulong,
    x: c_int,
    y: c_int,
    x_root: c_int,
    y_root: c_int,
    state: c_uint,
    same_screen: c_int,
}

#[repr(C)]
struct XButtonEvent {
    r#type: c_int,
    serial: c_ulong,
    send_event: c_int,
    display: Display,
    window: XWindow,
    root: XWindow,
    subwindow: XWindow,
    time: c_ulong,
    x: c_int,
    y: c_int,
    x_root: c_int,
    y_root: c_int,
    state: c_uint,
    button: c_uint,
    same_screen: c_int,
}

#[repr(C)]
struct XCrossingEvent {
    r#type: c_int,
    serial: c_ulong,
    send_event: c_int,
    display: Display,
    window: XWindow,
    root: XWindow,
    subwindow: XWindow,
    time: c_ulong,
    x: c_int,
    y: c_int,
    x_root: c_int,
    y_root: c_int,
    mode: c_int,
    detail: c_int,
    same_screen: c_int,
    focus: c_int,
    state: c_uint,
}

#[repr(C)]
struct XClientMessageEvent {
    r#type: c_int,
    serial: c_ulong,
    send_event: c_int,
    display: Display,
    window: XWindow,
    message_type: Atom,
    format: c_int,
    data: [c_long; 5],
}

#[repr(C)]
struct XPropertyEvent {
    r#type: c_int,
    serial: c_ulong,
    send_event: c_int,
    display: Display,
    window: XWindow,
    atom: Atom,
    time: c_ulong,
    state: c_int,
}

// `libX11` is resolved at run time: linking against it would require X11 development
// files, which the cross builds (cargo-zigbuild) do not have.
const RTLD_NOW: c_int = 2;

extern "C" {
    fn dlopen(filename: *const c_char, flags: c_int) -> *mut c_void;
    fn dlsym(handle: *mut c_void, symbol: *const c_char) -> *mut c_void;
}

struct Xlib {
    init_threads: unsafe extern "C" fn() -> c_int,
    open_display: unsafe extern "C" fn(name: *const c_char) -> Display,
    close_display: unsafe extern "C" fn(dpy: Display) -> c_int,
    default_screen: unsafe extern "C" fn(dpy: Display) -> c_int,
    root_window: unsafe extern "C" fn(dpy: Display, screen: c_int) -> XWindow,
    create_simple_window: unsafe extern "C" fn(
        dpy: Display,
        parent: XWindow,
        x: c_int,
        y: c_int,
        width: c_uint,
        height: c_uint,
        border_width: c_uint,
        border: c_ulong,
        background: c_ulong,
    ) -> XWindow,
    destroy_window: unsafe extern "C" fn(dpy: Display, w: XWindow) -> c_int,
    map_window: unsafe extern "C" fn(dpy: Display, w: XWindow) -> c_int,
    unmap_window: unsafe extern "C" fn(dpy: Display, w: XWindow) -> c_int,
    move_window: unsafe extern "C" fn(dpy: Display, w: XWindow, x: c_int, y: c_int) -> c_int,
    resize_window:
        unsafe extern "C" fn(dpy: Display, w: XWindow, width: c_uint, height: c_uint) -> c_int,
    store_name: unsafe extern "C" fn(dpy: Display, w: XWindow, name: *const c_char) -> c_int,
    select_input: unsafe extern "C" fn(dpy: Display, w: XWindow, mask: c_long) -> c_int,
    next_event: unsafe extern "C" fn(dpy: Display, ev: *mut c_void) -> c_int,
    flush: unsafe extern "C" fn(dpy: Display) -> c_int,
    intern_atom:
        unsafe extern "C" fn(dpy: Display, name: *const c_char, only_if_exists: c_int) -> Atom,
    set_wm_protocols:
        unsafe extern "C" fn(dpy: Display, w: XWindow, protocols: *mut Atom, count: c_int) -> c_int,
    send_event: unsafe extern "C" fn(
        dpy: Display,
        w: XWindow,
        propagate: c_int,
        mask: c_long,
        ev: *mut c_void,
    ) -> c_int,
    lookup_string: unsafe extern "C" fn(
        ev: *mut c_void,
        buf: *mut c_char,
        nbytes: c_int,
        keysym: *mut c_ulong,
        status: *mut c_void,
    ) -> c_int,
    lookup_keysym: unsafe extern "C" fn(ev: *mut c_void, index: c_int) -> c_ulong,
    define_cursor: unsafe extern "C" fn(dpy: Display, w: XWindow, cursor: c_ulong) -> c_int,
    create_font_cursor: unsafe extern "C" fn(dpy: Display, shape: c_uint) -> c_ulong,
    free_cursor: unsafe extern "C" fn(dpy: Display, cursor: c_ulong) -> c_int,
    get_window_property: unsafe extern "C" fn(
        dpy: Display,
        w: XWindow,
        property: Atom,
        offset: c_long,
        length: c_long,
        delete: c_int,
        req_type: Atom,
        actual_type: *mut Atom,
        actual_format: *mut c_int,
        nitems: *mut c_ulong,
        bytes_after: *mut c_ulong,
        prop: *mut *mut u8,
    ) -> c_int,
    iconify_window: unsafe extern "C" fn(dpy: Display, w: XWindow, screen: c_int) -> c_int,
    free: unsafe extern "C" fn(data: *mut c_void) -> c_int,
    translate_coordinates: unsafe extern "C" fn(
        dpy: Display,
        src: XWindow,
        dest: XWindow,
        src_x: c_int,
        src_y: c_int,
        dest_x: *mut c_int,
        dest_y: *mut c_int,
        child: *mut XWindow,
    ) -> c_int,
}

unsafe fn resolve<T: Copy>(handle: *mut c_void, name: &str) -> T {
    let cname = xstr(name);
    let p = dlsym(handle, cname.as_ptr());
    assert!(!p.is_null(), "libX11.so.6: missing symbol {name}");
    std::mem::transmute_copy::<*mut c_void, T>(&p)
}

static XLIB: Lazy<Xlib> = Lazy::new(|| unsafe {
    let handle = dlopen(b"libX11.so.6\0".as_ptr() as *const c_char, RTLD_NOW);
    if handle.is_null() {
        panic!("libX11.so.6 not found: native windows on Linux require X11");
    }
    Xlib {
        init_threads: resolve(handle, "XInitThreads"),
        open_display: resolve(handle, "XOpenDisplay"),
        close_display: resolve(handle, "XCloseDisplay"),
        default_screen: resolve(handle, "XDefaultScreen"),
        root_window: resolve(handle, "XRootWindow"),
        create_simple_window: resolve(handle, "XCreateSimpleWindow"),
        destroy_window: resolve(handle, "XDestroyWindow"),
        map_window: resolve(handle, "XMapWindow"),
        unmap_window: resolve(handle, "XUnmapWindow"),
        move_window: resolve(handle, "XMoveWindow"),
        resize_window: resolve(handle, "XResizeWindow"),
        store_name: resolve(handle, "XStoreName"),
        select_input: resolve(handle, "XSelectInput"),
        next_event: resolve(handle, "XNextEvent"),
        flush: resolve(handle, "XFlush"),
        intern_atom: resolve(handle, "XInternAtom"),
        set_wm_protocols: resolve(handle, "XSetWMProtocols"),
        send_event: resolve(handle, "XSendEvent"),
        lookup_string: resolve(handle, "XLookupString"),
        lookup_keysym: resolve(handle, "XLookupKeysym"),
        define_cursor: resolve(handle, "XDefineCursor"),
        create_font_cursor: resolve(handle, "XCreateFontCursor"),
        free_cursor: resolve(handle, "XFreeCursor"),
        get_window_property: resolve(handle, "XGetWindowProperty"),
        iconify_window: resolve(handle, "XIconifyWindow"),
        free: resolve(handle, "XFree"),
        translate_coordinates: resolve(handle, "XTranslateCoordinates"),
    }
});

unsafe fn XInitThreads() -> c_int {
    (XLIB.init_threads)()
}

unsafe fn XOpenDisplay(name: *const c_char) -> Display {
    (XLIB.open_display)(name)
}

unsafe fn XCloseDisplay(dpy: Display) -> c_int {
    (XLIB.close_display)(dpy)
}

unsafe fn XDefaultScreen(dpy: Display) -> c_int {
    (XLIB.default_screen)(dpy)
}

unsafe fn XRootWindow(dpy: Display, screen: c_int) -> XWindow {
    (XLIB.root_window)(dpy, screen)
}

unsafe fn XCreateSimpleWindow(
    dpy: Display,
    parent: XWindow,
    x: c_int,
    y: c_int,
    width: c_uint,
    height: c_uint,
    border_width: c_uint,
    border: c_ulong,
    background: c_ulong,
) -> XWindow {
    (XLIB.create_simple_window)(
        dpy,
        parent,
        x,
        y,
        width,
        height,
        border_width,
        border,
        background,
    )
}

unsafe fn XDestroyWindow(dpy: Display, w: XWindow) -> c_int {
    (XLIB.destroy_window)(dpy, w)
}

unsafe fn XMapWindow(dpy: Display, w: XWindow) -> c_int {
    (XLIB.map_window)(dpy, w)
}

unsafe fn XUnmapWindow(dpy: Display, w: XWindow) -> c_int {
    (XLIB.unmap_window)(dpy, w)
}

unsafe fn XMoveWindow(dpy: Display, w: XWindow, x: c_int, y: c_int) -> c_int {
    (XLIB.move_window)(dpy, w, x, y)
}

unsafe fn XResizeWindow(dpy: Display, w: XWindow, width: c_uint, height: c_uint) -> c_int {
    (XLIB.resize_window)(dpy, w, width, height)
}

unsafe fn XStoreName(dpy: Display, w: XWindow, name: *const c_char) -> c_int {
    (XLIB.store_name)(dpy, w, name)
}

unsafe fn XSelectInput(dpy: Display, w: XWindow, mask: c_long) -> c_int {
    (XLIB.select_input)(dpy, w, mask)
}

unsafe fn XNextEvent(dpy: Display, ev: *mut c_void) -> c_int {
    (XLIB.next_event)(dpy, ev)
}

unsafe fn XFlush(dpy: Display) -> c_int {
    (XLIB.flush)(dpy)
}

unsafe fn XInternAtom(dpy: Display, name: *const c_char, only_if_exists: c_int) -> Atom {
    (XLIB.intern_atom)(dpy, name, only_if_exists)
}

unsafe fn XSetWMProtocols(dpy: Display, w: XWindow, protocols: *mut Atom, count: c_int) -> c_int {
    (XLIB.set_wm_protocols)(dpy, w, protocols, count)
}

unsafe fn XSendEvent(
    dpy: Display,
    w: XWindow,
    propagate: c_int,
    mask: c_long,
    ev: *mut c_void,
) -> c_int {
    (XLIB.send_event)(dpy, w, propagate, mask, ev)
}

unsafe fn XLookupString(
    ev: *mut c_void,
    buf: *mut c_char,
    nbytes: c_int,
    keysym: *mut c_ulong,
    status: *mut c_void,
) -> c_int {
    (XLIB.lookup_string)(ev, buf, nbytes, keysym, status)
}

unsafe fn XLookupKeysym(ev: *mut c_void, index: c_int) -> c_ulong {
    (XLIB.lookup_keysym)(ev, index)
}

unsafe fn XDefineCursor(dpy: Display, w: XWindow, cursor: c_ulong) -> c_int {
    (XLIB.define_cursor)(dpy, w, cursor)
}

unsafe fn XCreateFontCursor(dpy: Display, shape: c_uint) -> c_ulong {
    (XLIB.create_font_cursor)(dpy, shape)
}

unsafe fn XFreeCursor(dpy: Display, cursor: c_ulong) -> c_int {
    (XLIB.free_cursor)(dpy, cursor)
}

unsafe fn XGetWindowProperty(
    dpy: Display,
    w: XWindow,
    property: Atom,
    offset: c_long,
    length: c_long,
    delete: c_int,
    req_type: Atom,
    actual_type: *mut Atom,
    actual_format: *mut c_int,
    nitems: *mut c_ulong,
    bytes_after: *mut c_ulong,
    prop: *mut *mut u8,
) -> c_int {
    (XLIB.get_window_property)(
        dpy,
        w,
        property,
        offset,
        length,
        delete,
        req_type,
        actual_type,
        actual_format,
        nitems,
        bytes_after,
        prop,
    )
}

unsafe fn XIconifyWindow(dpy: Display, w: XWindow, screen: c_int) -> c_int {
    (XLIB.iconify_window)(dpy, w, screen)
}

unsafe fn XFree(data: *mut c_void) -> c_int {
    (XLIB.free)(data)
}

unsafe fn XTranslateCoordinates(
    dpy: Display,
    src: XWindow,
    dest: XWindow,
    src_x: c_int,
    src_y: c_int,
    dest_x: *mut c_int,
    dest_y: *mut c_int,
    child: *mut XWindow,
) -> c_int {
    (XLIB.translate_coordinates)(dpy, src, dest, src_x, src_y, dest_x, dest_y, child)
}

static INIT: Once = Once::new();

struct X11Window {
    owner: *const Window,
    dpy: AtomicPtr<c_void>,
    win: AtomicU64,
    quit: AtomicBool,
    last_x: AtomicI32,
    last_y: AtomicI32,
    last_state: AtomicI32,
    thread: Mutex<Option<JoinHandle<()>>>,
}

fn xstr(s: &str) -> CString {
    CString::new(s).unwrap_or_default()
}

struct Atoms {
    net_wm_state: Atom,
    max_vert: Atom,
    max_horz: Atom,
    hidden: Atom,
    wm_state: Atom,
}

unsafe fn intern_atoms(dpy: Display) -> Atoms {
    Atoms {
        net_wm_state: XInternAtom(dpy, b"_NET_WM_STATE\0".as_ptr() as *const c_char, 0),
        max_vert: XInternAtom(
            dpy,
            b"_NET_WM_STATE_MAXIMIZED_VERT\0".as_ptr() as *const c_char,
            0,
        ),
        max_horz: XInternAtom(
            dpy,
            b"_NET_WM_STATE_MAXIMIZED_HORZ\0".as_ptr() as *const c_char,
            0,
        ),
        hidden: XInternAtom(dpy, b"_NET_WM_STATE_HIDDEN\0".as_ptr() as *const c_char, 0),
        wm_state: XInternAtom(dpy, b"WM_STATE\0".as_ptr() as *const c_char, 0),
    }
}

/// Reads a 32-bit property as a list of atoms; empty when absent or malformed.
unsafe fn read_atoms(dpy: Display, win: XWindow, prop: Atom) -> Vec<Atom> {
    let mut actual_type: Atom = 0;
    let mut format: c_int = 0;
    let mut nitems: c_ulong = 0;
    let mut bytes_after: c_ulong = 0;
    let mut data: *mut u8 = ptr::null_mut();
    let status = XGetWindowProperty(
        dpy,
        win,
        prop,
        0,
        64,
        0,
        0,
        &mut actual_type,
        &mut format,
        &mut nitems,
        &mut bytes_after,
        &mut data,
    );
    if status != 0 || data.is_null() {
        return Vec::new();
    }
    let mut out = Vec::new();
    if format == 32 {
        let items = data as *const c_ulong;
        for i in 0..nitems as usize {
            out.push(*items.add(i));
        }
    }
    XFree(data as *mut c_void);
    out
}

/// 0 = normal, 1 = minimized, 2 = maximized (same codes as the Win32 backend).
unsafe fn window_state(dpy: Display, win: XWindow, a: &Atoms) -> i32 {
    let props = read_atoms(dpy, win, a.net_wm_state);
    if props.contains(&a.hidden) {
        return 1;
    }
    if props.contains(&a.max_vert) && props.contains(&a.max_horz) {
        return 2;
    }
    if read_atoms(dpy, win, a.wm_state).first() == Some(&3) {
        return 1;
    }
    0
}

unsafe fn sync_state(p: &X11Window, dpy: Display, win: XWindow, a: &Atoms) {
    let state = window_state(dpy, win, a);
    if p.last_state.swap(state, Ordering::SeqCst) != state {
        emit(p, EVENT_STATE, 0, state, 0, 0.0, 0.0, 0, 0, 0);
    }
}

fn map_keysym(ks: c_ulong) -> i32 {
    let k = ks as u32;
    if (b'A' as u32..=b'Z' as u32).contains(&k) {
        return (k + 32) as i32;
    }
    if (0x20..0x7f).contains(&k) {
        return k as i32;
    }
    if (0xffbe..=0xffc9).contains(&k) {
        return 282 + (k - 0xffbe) as i32;
    }
    if (0xffb0..=0xffb9).contains(&k) {
        return 256 + (k - 0xffb0) as i32;
    }
    match k {
        0xff08 => 8,
        0xff09 => 9,
        0xff0d => 13,
        0xff1b => 27,
        0xffff => 127,
        0xff50 => 278,
        0xff51 => 276,
        0xff52 => 273,
        0xff53 => 275,
        0xff54 => 274,
        0xff55 => 280,
        0xff56 => 281,
        0xff57 => 279,
        0xff63 => 277,
        0xff8d => 271,
        0xffaa => 268,
        0xffab => 270,
        0xffad => 269,
        0xffae => 266,
        0xffaf => 267,
        0xff7f => 300,
        0xffe5 => 301,
        0xff14 => 302,
        0xffe1 => 304,
        0xffe2 => 303,
        0xffe3 => 306,
        0xffe4 => 305,
        0xffe9 => 308,
        0xffea => 307,
        0xffeb => 311,
        0xffec => 312,
        0xff13 => 19,
        _ => 0,
    }
}

fn mods_from_state(state: c_uint) -> u32 {
    let mut m = 0;
    if state & SHIFT_MASK != 0 {
        m |= MOD_SHIFT;
    }
    if state & CONTROL_MASK != 0 {
        m |= MOD_CTRL;
    }
    if state & MOD1_MASK != 0 {
        m |= MOD_ALT;
    }
    if state & MOD4_MASK != 0 {
        m |= MOD_META;
    }
    m
}

impl X11Window {
    /// # Safety
    /// `owner` points to the `Window` that created this instance and outlives it.
    fn owner(&self) -> &Window {
        unsafe { &*self.owner }
    }
}

fn emit(
    p: &X11Window,
    ty: i32,
    state: c_uint,
    x: i32,
    y: i32,
    fx: f32,
    fy: f32,
    key: i32,
    button: i32,
    ch: u32,
) {
    let owner = p.owner();
    push_event(UWEvent {
        r#type: ty,
        window: owner.id(),
        x,
        y,
        fx,
        fy,
        key,
        button,
        mods: mods_from_state(state),
        character: ch,
    });
}

unsafe fn handle_event(
    p: &X11Window,
    dpy: Display,
    ev: *mut u64,
    wm_delete: Atom,
    quit_atom: Atom,
    a: &Atoms,
) -> bool {
    let ev_type = *(ev as *const c_int);
    match ev_type {
        CLIENT_MESSAGE => {
            let cm = &*(ev as *const XClientMessageEvent);
            if cm.data[0] as Atom == wm_delete {
                emit(p, EVENT_CLOSE, 0, 0, 0, 0.0, 0.0, 0, 0, 0);
            } else if cm.data[1] as Atom == quit_atom {
                return false;
            }
        }
        CONFIGURE_NOTIFY => {
            let c = &*(ev as *const XConfigureEvent);
            let (mut lx, mut ly) = (
                p.last_x.load(Ordering::SeqCst),
                p.last_y.load(Ordering::SeqCst),
            );
            if c.width != p.owner().width.load(Ordering::SeqCst)
                || c.height != p.owner().height.load(Ordering::SeqCst)
            {
                p.owner().width.store(c.width, Ordering::SeqCst);
                p.owner().height.store(c.height, Ordering::SeqCst);
                emit(p, EVENT_RESIZE, 0, c.width, c.height, 0.0, 0.0, 0, 0, 0);
            }
            let mut rx = 0;
            let mut ry = 0;
            let mut child: XWindow = 0;
            XTranslateCoordinates(
                dpy,
                c.window,
                XRootWindow(dpy, XDefaultScreen(dpy)),
                0,
                0,
                &mut rx,
                &mut ry,
                &mut child,
            );
            if rx != lx || ry != ly {
                lx = rx;
                ly = ry;
                p.last_x.store(lx, Ordering::SeqCst);
                p.last_y.store(ly, Ordering::SeqCst);
                emit(p, EVENT_MOVE, 0, rx, ry, 0.0, 0.0, 0, 0, 0);
            }
        }
        PROPERTY_NOTIFY => {
            let pe = &*(ev as *const XPropertyEvent);
            if pe.atom == a.net_wm_state || pe.atom == a.wm_state {
                sync_state(p, dpy, pe.window, a);
            }
        }
        FOCUS_IN => emit(p, EVENT_FOCUS, 0, 1, 0, 0.0, 0.0, 0, 0, 0),
        FOCUS_OUT => emit(p, EVENT_FOCUS, 0, 0, 0, 0.0, 0.0, 0, 0, 0),
        ENTER_NOTIFY => {
            let c = &*(ev as *const XCrossingEvent);
            emit(p, EVENT_MOUSE_ENTER, c.state, c.x, c.y, 0.0, 0.0, 0, 0, 0);
        }
        LEAVE_NOTIFY => {
            let c = &*(ev as *const XCrossingEvent);
            emit(p, EVENT_MOUSE_LEAVE, c.state, c.x, c.y, 0.0, 0.0, 0, 0, 0);
        }
        MOTION_NOTIFY => {
            let m = &*(ev as *const XMotionEvent);
            emit(p, EVENT_MOUSE_MOVE, m.state, m.x, m.y, 0.0, 0.0, 0, 0, 0);
        }
        BUTTON_PRESS | BUTTON_RELEASE => {
            let b = &*(ev as *const XButtonEvent);
            let down = ev_type == BUTTON_PRESS;
            let num = b.button;
            if (4..=7).contains(&num) {
                if down {
                    let fx = if num == 6 {
                        -1.0
                    } else if num == 7 {
                        1.0
                    } else {
                        0.0
                    };
                    let fy = if num == 4 {
                        1.0
                    } else if num == 5 {
                        -1.0
                    } else {
                        0.0
                    };
                    emit(p, EVENT_MOUSE_WHEEL, b.state, b.x, b.y, fx, fy, 0, 0, 0);
                }
            } else {
                let ub = match num {
                    1 => 0,
                    3 => 1,
                    2 => 2,
                    8 => 3,
                    9 => 4,
                    _ => -1,
                };
                if ub >= 0 {
                    emit(
                        p,
                        if down {
                            EVENT_MOUSE_DOWN
                        } else {
                            EVENT_MOUSE_UP
                        },
                        b.state,
                        b.x,
                        b.y,
                        0.0,
                        0.0,
                        0,
                        ub,
                        0,
                    );
                }
            }
        }
        KEY_PRESS | KEY_RELEASE => {
            let down = ev_type == KEY_PRESS;
            let ks = XLookupKeysym(ev as *mut c_void, 0);
            emit(
                p,
                if down { EVENT_KEY_DOWN } else { EVENT_KEY_UP },
                key_state(ev),
                0,
                0,
                0.0,
                0.0,
                map_keysym(ks),
                0,
                0,
            );
            if down {
                let mut buf = [0 as c_char; 64];
                let mut ignored: c_ulong = 0;
                let n = XLookupString(
                    ev as *mut c_void,
                    buf.as_mut_ptr(),
                    buf.len() as c_int,
                    &mut ignored,
                    ptr::null_mut(),
                );
                let mut i = 0;
                while i < n as usize {
                    let cp = buf[i] as u8 as u32;
                    if cp >= 32 && cp != 127 {
                        emit(p, EVENT_CHAR, 0, 0, 0, 0.0, 0.0, 0, 0, cp);
                    }
                    i += 1;
                }
            }
        }
        _ => {}
    }
    true
}

// XKeyEvent shares the XButtonEvent prefix: `state` sits at the same offset.
unsafe fn key_state(ev: *mut u64) -> u32 {
    (*(ev as *const XButtonEvent)).state
}

fn run_window_thread(
    pp: usize,
    title: String,
    x: i32,
    y: i32,
    cw: i32,
    ch: i32,
    flags: u32,
    tx: mpsc::Sender<bool>,
) {
    let p = pp as *mut X11Window;
    unsafe {
        let dpy = XOpenDisplay(ptr::null());
        if dpy.is_null() {
            return;
        }
        (*p).dpy.store(dpy, Ordering::SeqCst);
        let screen = XDefaultScreen(dpy);
        let root = XRootWindow(dpy, screen);
        let w = XCreateSimpleWindow(
            dpy,
            root,
            if x == i32::MIN { 0 } else { x },
            if y == i32::MIN { 0 } else { y },
            cw as c_uint,
            ch as c_uint,
            0,
            0,
            0,
        );
        if w == 0 {
            XCloseDisplay(dpy);
            (*p).dpy.store(ptr::null_mut(), Ordering::SeqCst);
            return;
        }
        (*p).win.store(w, Ordering::SeqCst);
        let mask = STRUCTURE_NOTIFY_MASK
            | FOCUS_CHANGE_MASK
            | ENTER_WINDOW_MASK
            | LEAVE_WINDOW_MASK
            | POINTER_MOTION_MASK
            | BUTTON_PRESS_MASK
            | BUTTON_RELEASE_MASK
            | KEY_PRESS_MASK
            | KEY_RELEASE_MASK
            | PROPERTY_CHANGE_MASK;
        XSelectInput(dpy, w, mask);
        let name = xstr(&title);
        XStoreName(dpy, w, name.as_ptr());
        let wm_delete = XInternAtom(dpy, b"WM_DELETE_WINDOW\0".as_ptr() as *const c_char, 0);
        let mut protos = [wm_delete];
        XSetWMProtocols(dpy, w, protos.as_mut_ptr(), 1);
        (*p).last_x.store(i32::MIN, Ordering::SeqCst);
        (*p).last_y.store(i32::MIN, Ordering::SeqCst);
        let atoms = intern_atoms(dpy);
        let _ = flags;
        XMapWindow(dpy, w);
        XFlush(dpy);
        let _ = tx.send(true);

        let quit_atom = XInternAtom(dpy, b"UWIN_QUIT\0".as_ptr() as *const c_char, 0);
        let mut ev = [0u64; 24];
        loop {
            XNextEvent(dpy, ev.as_mut_ptr() as *mut c_void);
            if !handle_event(&*p, dpy, ev.as_mut_ptr(), wm_delete, quit_atom, &atoms) {
                break;
            }
        }
        XDestroyWindow(dpy, w);
        XCloseDisplay(dpy);
        (*p).dpy.store(ptr::null_mut(), Ordering::SeqCst);
    }
}

pub fn platform_init() {
    INIT.call_once(|| unsafe {
        XInitThreads();
    });
}

pub fn platform_create(
    w: &Window,
    title: &str,
    x: i32,
    y: i32,
    cw: i32,
    ch: i32,
    flags: u32,
) -> bool {
    platform_init();
    let p = Box::into_raw(Box::new(X11Window {
        owner: w as *const Window,
        dpy: AtomicPtr::new(ptr::null_mut()),
        win: AtomicU64::new(0),
        quit: AtomicBool::new(false),
        last_x: AtomicI32::new(i32::MIN),
        last_y: AtomicI32::new(i32::MIN),
        last_state: AtomicI32::new(-1),
        thread: Mutex::new(None),
    }));
    w.platform.store(p as *mut c_void, Ordering::SeqCst);

    let (tx, rx) = mpsc::channel::<bool>();
    let pp = p as usize;
    let title = title.to_string();
    let handle = std::thread::spawn(move || run_window_thread(pp, title, x, y, cw, ch, flags, tx));
    unsafe {
        *(*p).thread.lock().unwrap() = Some(handle);
    }
    match rx.recv() {
        Ok(true) => true,
        _ => {
            unsafe {
                let handle = (*p).thread.lock().unwrap().take();
                if let Some(h) = handle {
                    let _ = h.join();
                }
                w.platform.store(ptr::null_mut(), Ordering::SeqCst);
                drop(Box::from_raw(p));
            }
            false
        }
    }
}

fn with_window(w: &Window, f: impl FnOnce(Display, XWindow)) {
    let p = w.platform.load(Ordering::SeqCst) as *mut X11Window;
    if p.is_null() {
        return;
    }
    unsafe {
        let dpy = (*p).dpy.load(Ordering::SeqCst);
        let win = (*p).win.load(Ordering::SeqCst);
        if dpy.is_null() || win == 0 {
            return;
        }
        f(dpy, win);
        XFlush(dpy);
    }
}

pub fn platform_destroy(w: &Window) {
    let p = w.platform.swap(ptr::null_mut(), Ordering::SeqCst) as *mut X11Window;
    if p.is_null() {
        return;
    }
    unsafe {
        let dpy = (*p).dpy.load(Ordering::SeqCst);
        let win = (*p).win.load(Ordering::SeqCst);
        if !dpy.is_null() && win != 0 {
            (*p).quit.store(true, Ordering::SeqCst);
            let quit_atom = XInternAtom(dpy, b"UWIN_QUIT\0".as_ptr() as *const c_char, 0);
            let mut cm = XClientMessageEvent {
                r#type: CLIENT_MESSAGE,
                serial: 0,
                send_event: 1,
                display: dpy,
                window: win,
                message_type: quit_atom,
                format: 32,
                data: [0; 5],
            };
            cm.data[1] = quit_atom as c_long;
            XSendEvent(dpy, win, 0, 0, &mut cm as *mut _ as *mut c_void);
            XFlush(dpy);
        }
        let handle = (*p).thread.lock().unwrap().take();
        if let Some(h) = handle {
            let _ = h.join();
        }
        drop(Box::from_raw(p));
    }
}

pub fn platform_set_title(w: &Window, title: &str) {
    let name = xstr(title);
    with_window(w, |dpy, win| unsafe {
        XStoreName(dpy, win, name.as_ptr());
    });
}

pub fn platform_set_size(w: &Window, cw: i32, ch: i32) {
    with_window(w, |dpy, win| unsafe {
        XResizeWindow(dpy, win, cw as c_uint, ch as c_uint);
    });
}

pub fn platform_set_position(w: &Window, x: i32, y: i32) {
    with_window(w, |dpy, win| unsafe {
        XMoveWindow(dpy, win, x, y);
    });
}

pub fn platform_set_visible(w: &Window, visible: bool) {
    with_window(w, |dpy, win| unsafe {
        if visible {
            XMapWindow(dpy, win);
        } else {
            XUnmapWindow(dpy, win);
        }
    });
}

pub fn platform_set_state(w: &Window, state: i32) {
    let p = w.platform.load(Ordering::SeqCst) as *mut X11Window;
    if p.is_null() {
        return;
    }
    unsafe {
        let dpy = (*p).dpy.load(Ordering::SeqCst);
        let win = (*p).win.load(Ordering::SeqCst);
        if dpy.is_null() || win == 0 {
            return;
        }
        let screen = XDefaultScreen(dpy);
        if state == 1 {
            XIconifyWindow(dpy, win, screen);
            XFlush(dpy);
            return;
        }
        let a = intern_atoms(dpy);
        let action: c_long = if state == 2 { 1 } else { 0 };
        let mut cm = XClientMessageEvent {
            r#type: CLIENT_MESSAGE,
            serial: 0,
            send_event: 1,
            display: dpy,
            window: win,
            message_type: a.net_wm_state,
            format: 32,
            data: [action, a.max_vert as c_long, a.max_horz as c_long, 1, 0],
        };
        XSendEvent(
            dpy,
            XRootWindow(dpy, screen),
            0,
            SUBSTRUCTURE_NOTIFY_MASK | SUBSTRUCTURE_REDIRECT_MASK,
            &mut cm as *mut _ as *mut c_void,
        );
        XFlush(dpy);
    }
}

pub fn platform_set_cursor(w: &Window, cursor: i32) {
    with_window(w, |dpy, win| unsafe {
        let shapes: [c_uint; 5] = [68, 152, 60, 108, 116];
        if cursor >= 0 && (cursor as usize) < shapes.len() {
            let c = XCreateFontCursor(dpy, shapes[cursor as usize]);
            XDefineCursor(dpy, win, c);
            XFreeCursor(dpy, c);
        }
    });
}

pub fn platform_get_native_handle(w: &Window) -> NativeHandle {
    let p = w.platform.load(Ordering::SeqCst) as *const X11Window;
    if p.is_null() {
        return NativeHandle {
            hwnd: ptr::null_mut(),
            display: ptr::null_mut(),
            xwindow: 0,
        };
    }
    unsafe {
        NativeHandle {
            hwnd: ptr::null_mut(),
            display: (*p).dpy.load(Ordering::SeqCst),
            xwindow: (*p).win.load(Ordering::SeqCst),
        }
    }
}

#[allow(dead_code)]
struct Unused(PollFd);
static _UNUSED: Lazy<usize> = Lazy::new(|| 0);
