//! Win32 platform layer: one OS window per instance, message loop on a dedicated thread,
//! events pushed to the global queue. Port of platform_win32.cpp.
//! Setters are callable from any thread and post a message to the window thread.

use std::ffi::c_void;
use std::ptr;
use std::sync::atomic::{AtomicIsize, Ordering};
use std::sync::{mpsc, Mutex, Once};
use std::thread::JoinHandle;

use once_cell::sync::Lazy;
use windows::core::PCWSTR;
use windows::Win32::Foundation::{HWND, HINSTANCE, LPARAM, LRESULT, POINT, RECT, WPARAM};
use windows::Win32::Graphics::Gdi::ScreenToClient;
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::HiDpi::*;
use windows::Win32::UI::Input::KeyboardAndMouse::*;
use windows::Win32::UI::WindowsAndMessaging::*;

use crate::event::*;
use crate::window::{NativeHandle, Window};

const FLAG_BORDERLESS: u32 = 1;
const FLAG_FIXED_SIZE: u32 = 2;
const FLAG_TOPMOST: u32 = 4;
const FLAG_HIDDEN: u32 = 8;

const WM_UW_TITLE: u32 = WM_APP + 1;
const WM_UW_SIZE: u32 = WM_APP + 2;
const WM_UW_POS: u32 = WM_APP + 3;
const WM_UW_VISIBLE: u32 = WM_APP + 4;
const WM_UW_QUIT: u32 = WM_APP + 5;
const WM_UW_STATE: u32 = WM_APP + 6;
const WM_MOUSELEAVE: u32 = 0x02A3;

static CLASS_NAME: Lazy<Vec<u16>> = Lazy::new(|| wide("NoxPanelWindowClass"));
static INIT: Once = Once::new();

struct Win32Window {
    owner: *const Window,
    hwnd: AtomicIsize,
    style: u32,
    ex_style: u32,
    want_w: i32,
    want_h: i32,
    tracking: bool,
    buttons_down: i32,
    high_surrogate: u16,
    thread: Mutex<Option<JoinHandle<()>>>,
}

fn wide(s: &str) -> Vec<u16> {
    let mut v: Vec<u16> = s.encode_utf16().collect();
    v.push(0);
    v
}

fn compute_style(flags: u32) -> u32 {
    let mut style = if flags & FLAG_BORDERLESS != 0 {
        WS_POPUP.0
    } else {
        WS_OVERLAPPEDWINDOW.0
    };
    if flags & FLAG_FIXED_SIZE != 0 && flags & FLAG_BORDERLESS == 0 {
        style &= !((WS_THICKFRAME | WS_MAXIMIZEBOX).0);
    }
    style
}

fn compute_ex_style(flags: u32) -> u32 {
    if flags & FLAG_TOPMOST != 0 {
        WS_EX_TOPMOST.0
    } else {
        0
    }
}

fn loword(v: usize) -> u16 {
    (v & 0xFFFF) as u16
}

fn hiword(v: usize) -> u16 {
    ((v >> 16) & 0xFFFF) as u16
}

unsafe fn apply_client_size(h: HWND, style: u32, ex_style: u32, cw: i32, ch: i32) {
    let mut r = RECT {
        left: 0,
        top: 0,
        right: cw,
        bottom: ch,
    };
    let dpi = GetDpiForWindow(h);
    if dpi != 0 {
        let _ = AdjustWindowRectExForDpi(&mut r, WINDOW_STYLE(style), false, WINDOW_EX_STYLE(ex_style), dpi);
    } else {
        let _ = AdjustWindowRectEx(&mut r, WINDOW_STYLE(style), false, WINDOW_EX_STYLE(ex_style));
    }
    let _ = SetWindowPos(
        h,
        None,
        0,
        0,
        r.right - r.left,
        r.bottom - r.top,
        SWP_NOMOVE | SWP_NOZORDER | SWP_NOACTIVATE,
    );
}

fn get_x(lp: LPARAM) -> i32 {
    (lp.0 as u32 & 0xFFFF) as u16 as i16 as i32
}

fn get_y(lp: LPARAM) -> i32 {
    ((lp.0 as u32 >> 16) & 0xFFFF) as u16 as i16 as i32
}

fn mods() -> u32 {
    use crate::event::{MOD_ALT, MOD_CTRL, MOD_META, MOD_SHIFT};
    let mut m = 0u32;
    unsafe {
        if GetKeyState(VK_SHIFT.0 as i32) & -32768i16 != 0 {
            m |= MOD_SHIFT;
        }
        if GetKeyState(VK_CONTROL.0 as i32) & -32768i16 != 0 {
            m |= MOD_CTRL;
        }
        if GetKeyState(VK_MENU.0 as i32) & -32768i16 != 0 {
            m |= MOD_ALT;
        }
        if (GetKeyState(VK_LWIN.0 as i32) | GetKeyState(VK_RWIN.0 as i32)) & -32768i16 != 0 {
            m |= MOD_META;
        }
    }
    m
}

fn map_key(vk: u32, lp: isize) -> i32 {
    let ext = ((lp >> 24) & 1) != 0;
    if vk >= b'A' as u32 && vk <= b'Z' as u32 {
        return (vk + 32) as i32;
    }
    if vk >= b'0' as u32 && vk <= b'9' as u32 {
        return vk as i32;
    }
    if vk >= VK_F1.0 as u32 && vk <= VK_F12.0 as u32 {
        return 282 + (vk - VK_F1.0 as u32) as i32;
    }
    if vk >= VK_NUMPAD0.0 as u32 && vk <= VK_NUMPAD9.0 as u32 {
        return 256 + (vk - VK_NUMPAD0.0 as u32) as i32;
    }
    match vk {
        0x08 => 8,
        0x09 => 9,
        0x0D => {
            if ext {
                271
            } else {
                13
            }
        }
        0x1B => 27,
        0x20 => 32,
        0x2E => 127,
        0x26 => 273,
        0x28 => 274,
        0x27 => 275,
        0x25 => 276,
        0x2D => 277,
        0x24 => 278,
        0x23 => 279,
        0x21 => 280,
        0x22 => 281,
        0x6A => 268,
        0x6B => 270,
        0x6D => 269,
        0x6E => 266,
        0x6F => 267,
        0x90 => 300,
        0x14 => 301,
        0x91 => 302,
        0x13 => 19,
        0x5B => 311,
        0x5C => 312,
        0x10 => {
            let sc = ((lp >> 16) & 0xFF) as u32;
            if unsafe { MapVirtualKeyW(sc, MAPVK_VSC_TO_VK_EX) } == VK_RSHIFT.0 as u32 {
                303
            } else {
                304
            }
        }
        0x11 => {
            if ext {
                305
            } else {
                306
            }
        }
        0x12 => {
            if ext {
                307
            } else {
                308
            }
        }
        0xBA => 59,
        0xBB => 61,
        0xBC => 44,
        0xBD => 45,
        0xBE => 46,
        0xBF => 47,
        0xC0 => 96,
        0xDB => 91,
        0xDC => 92,
        0xDD => 93,
        0xDE => 39,
        _ => 0,
    }
}

unsafe fn emit(p: *mut Win32Window, ty: i32, x: i32, y: i32, fx: f32, fy: f32, key: i32, button: i32, ch: u32) {
    let owner = &*(*p).owner;
    push_event(UWEvent {
        r#type: ty,
        window: owner.id(),
        x,
        y,
        fx,
        fy,
        key,
        button,
        mods: mods(),
        character: ch,
    });
}

unsafe extern "system" fn wndproc(h: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    let p = GetWindowLongPtrW(h, GWLP_USERDATA) as *mut Win32Window;
    if p.is_null() {
        return DefWindowProcW(h, msg, wp, lp);
    }
    match msg {
        WM_CLOSE => {
            emit(p, EVENT_CLOSE, 0, 0, 0.0, 0.0, 0, 0, 0);
            LRESULT(0)
        }
        WM_ERASEBKGND => LRESULT(1),
        WM_SIZE => {
            let state = wp.0 as u32;
            if state != SIZE_MINIMIZED {
                let w = loword(lp.0 as usize) as i32;
                let hh = hiword(lp.0 as usize) as i32;
                (*(*p).owner).width.store(w, Ordering::SeqCst);
                (*(*p).owner).height.store(hh, Ordering::SeqCst);
                emit(p, EVENT_RESIZE, w, hh, 0.0, 0.0, 0, 0, 0);
            }
            let code = if state == SIZE_MINIMIZED {
                1
            } else if state == SIZE_MAXIMIZED {
                2
            } else {
                0
            };
            emit(p, EVENT_STATE, code, 0, 0.0, 0.0, 0, 0, 0);
            LRESULT(0)
        }
        WM_MOVE => {
            let l = lp.0 as i32;
            let x = (l & 0xFFFF) as i16 as i32;
            let y = ((l >> 16) & 0xFFFF) as i16 as i32;
            emit(p, EVENT_MOVE, x, y, 0.0, 0.0, 0, 0, 0);
            LRESULT(0)
        }
        WM_SETFOCUS => {
            emit(p, EVENT_FOCUS, 1, 0, 0.0, 0.0, 0, 0, 0);
            LRESULT(0)
        }
        WM_KILLFOCUS => {
            emit(p, EVENT_FOCUS, 0, 0, 0.0, 0.0, 0, 0, 0);
            LRESULT(0)
        }
        WM_SETCURSOR => {
            if loword(lp.0 as usize) as u32 == HTCLIENT {
                let c = (*(*p).owner).cursor.load(Ordering::SeqCst);
                let ids = [IDC_ARROW, IDC_IBEAM, IDC_HAND, IDC_SIZEWE, IDC_SIZENS];
                if c >= 0 && (c as usize) < ids.len() {
                    if let Ok(cur) = LoadCursorW(None, ids[c as usize]) {
                        SetCursor(Some(cur));
                    }
                } else {
                    SetCursor(None);
                }
                return LRESULT(1);
            }
            DefWindowProcW(h, msg, wp, lp)
        }
        WM_MOUSEMOVE => {
            if !(*p).tracking {
                let mut t = TRACKMOUSEEVENT {
                    cbSize: std::mem::size_of::<TRACKMOUSEEVENT>() as u32,
                    dwFlags: TME_LEAVE,
                    hwndTrack: h,
                    dwHoverTime: 0,
                };
                let _ = TrackMouseEvent(&mut t);
                (*p).tracking = true;
                emit(p, EVENT_MOUSE_ENTER, get_x(lp), get_y(lp), 0.0, 0.0, 0, 0, 0);
            }
            emit(p, EVENT_MOUSE_MOVE, get_x(lp), get_y(lp), 0.0, 0.0, 0, 0, 0);
            LRESULT(0)
        }
        WM_MOUSELEAVE => {
            (*p).tracking = false;
            emit(p, EVENT_MOUSE_LEAVE, 0, 0, 0.0, 0.0, 0, 0, 0);
            LRESULT(0)
        }
        WM_LBUTTONDOWN | WM_RBUTTONDOWN | WM_MBUTTONDOWN | WM_XBUTTONDOWN | WM_LBUTTONUP | WM_RBUTTONUP | WM_MBUTTONUP | WM_XBUTTONUP => {
            let down = matches!(msg, WM_LBUTTONDOWN | WM_RBUTTONDOWN | WM_MBUTTONDOWN | WM_XBUTTONDOWN);
            let b = match msg {
                WM_LBUTTONDOWN | WM_LBUTTONUP => 0,
                WM_RBUTTONDOWN | WM_RBUTTONUP => 1,
                WM_MBUTTONDOWN | WM_MBUTTONUP => 2,
                _ => {
                    if hiword(wp.0) == 1 {
                        3
                    } else {
                        4
                    }
                }
            };
            if down {
                if (*p).buttons_down == 0 {
                    let _ = SetCapture(h);
                }
                (*p).buttons_down |= 1 << b;
            } else {
                (*p).buttons_down &= !(1 << b);
                if (*p).buttons_down == 0 {
                    let _ = ReleaseCapture();
                }
            }
            emit(p, if down { EVENT_MOUSE_DOWN } else { EVENT_MOUSE_UP }, get_x(lp), get_y(lp), 0.0, 0.0, 0, b, 0);
            if matches!(msg, WM_XBUTTONDOWN | WM_XBUTTONUP) {
                LRESULT(1)
            } else {
                LRESULT(0)
            }
        }
        WM_MOUSEWHEEL | WM_MOUSEHWHEEL => {
            let mut pt = POINT {
                x: get_x(lp),
                y: get_y(lp),
            };
            let _ = ScreenToClient(h, &mut pt);
            let raw = ((wp.0 >> 16) & 0xFFFF) as u16 as i16;
            let delta = raw as f32 / 120.0;
            let fx = if msg == WM_MOUSEHWHEEL { delta } else { 0.0 };
            let fy = if msg == WM_MOUSEWHEEL { delta } else { 0.0 };
            emit(p, EVENT_MOUSE_WHEEL, pt.x, pt.y, fx, fy, 0, 0, 0);
            LRESULT(0)
        }
        WM_KEYDOWN | WM_SYSKEYDOWN | WM_KEYUP | WM_SYSKEYUP => {
            let down = matches!(msg, WM_KEYDOWN | WM_SYSKEYDOWN);
            let repeat = down && ((lp.0 >> 30) & 1) != 0;
            let key = map_key(wp.0 as u32, lp.0);
            emit(p, if down { EVENT_KEY_DOWN } else { EVENT_KEY_UP }, 0, 0, 0.0, 0.0, key, if repeat { 1 } else { 0 }, 0);
            if msg == WM_SYSKEYDOWN || msg == WM_SYSKEYUP {
                DefWindowProcW(h, msg, wp, lp)
            } else {
                LRESULT(0)
            }
        }
        WM_CHAR | WM_SYSCHAR => {
            let c = wp.0 as u16;
            let mut cp: u32 = c as u32;
            if (0xD800..=0xDBFF).contains(&c) {
                (*p).high_surrogate = c;
                return LRESULT(0);
            }
            if (0xDC00..=0xDFFF).contains(&c) {
                let hs = (*p).high_surrogate;
                if hs == 0 {
                    return LRESULT(0);
                }
                cp = 0x10000 + (((hs as u32 - 0xD800) << 10) | (c as u32 - 0xDC00));
                (*p).high_surrogate = 0;
            }
            if cp >= 32 && cp != 127 {
                emit(p, EVENT_CHAR, 0, 0, 0.0, 0.0, 0, 0, cp);
            }
            LRESULT(0)
        }
        WM_UW_TITLE => {
            let s = Box::from_raw(lp.0 as usize as *mut Vec<u16>);
            let _ = SetWindowTextW(h, PCWSTR(s.as_ptr()));
            LRESULT(0)
        }
        WM_UW_SIZE => {
            (*p).want_w = wp.0 as i32;
            (*p).want_h = lp.0 as i32;
            apply_client_size(h, (*p).style, (*p).ex_style, (*p).want_w, (*p).want_h);
            LRESULT(0)
        }
        WM_UW_POS => {
            let mut r = RECT {
                left: wp.0 as i32,
                top: lp.0 as i32,
                right: wp.0 as i32,
                bottom: lp.0 as i32,
            };
            let _ = AdjustWindowRectEx(&mut r, WINDOW_STYLE((*p).style), false, WINDOW_EX_STYLE((*p).ex_style));
            let _ = SetWindowPos(h, None, r.left, r.top, 0, 0, SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE);
            LRESULT(0)
        }
        WM_UW_VISIBLE => {
            let _ = ShowWindow(h, if wp.0 != 0 { SW_SHOW } else { SW_HIDE });
            LRESULT(0)
        }
        WM_UW_STATE => {
            match wp.0 as i32 {
                1 => { let _ = ShowWindow(h, SW_MINIMIZE); }
                2 => { let _ = ShowWindow(h, SW_MAXIMIZE); }
                _ => { let _ = ShowWindow(h, SW_RESTORE); }
            }
            LRESULT(0)
        }
        WM_DPICHANGED => {
            let suggested = &*(lp.0 as *const RECT);
            let _ = SetWindowPos(
                h,
                None,
                suggested.left,
                suggested.top,
                suggested.right - suggested.left,
                suggested.bottom - suggested.top,
                SWP_NOZORDER | SWP_NOACTIVATE,
            );
            apply_client_size(h, (*p).style, (*p).ex_style, (*p).want_w, (*p).want_h);
            LRESULT(0)
        }
        WM_UW_QUIT => {
            let _ = DestroyWindow(h);
            LRESULT(0)
        }
        WM_DESTROY => {
            PostQuitMessage(0);
            LRESULT(0)
        }
        _ => DefWindowProcW(h, msg, wp, lp),
    }
}

fn run_window_thread(pp: usize, title: Vec<u16>, x: i32, y: i32, cw: i32, ch: i32, flags: u32, tx: mpsc::Sender<bool>) {
    let p = pp as *mut Win32Window;
    unsafe {
        let _ = SetThreadDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
        let style = compute_style(flags);
        let ex_style = compute_ex_style(flags);
        (*p).style = style;
        (*p).ex_style = ex_style;
        let mut r = RECT {
            left: 0,
            top: 0,
            right: cw,
            bottom: ch,
        };
        let _ = AdjustWindowRectEx(&mut r, WINDOW_STYLE(style), false, WINDOW_EX_STYLE(ex_style));
        let px = if x == i32::MIN { CW_USEDEFAULT } else { x + r.left };
        let py = if y == i32::MIN { CW_USEDEFAULT } else { y + r.top };
        let Ok(hinst) = GetModuleHandleW(None) else {
            return;
        };
        let hwnd = match CreateWindowExW(
            WINDOW_EX_STYLE(ex_style),
            PCWSTR(CLASS_NAME.as_ptr()),
            PCWSTR(title.as_ptr()),
            WINDOW_STYLE(style),
            px,
            py,
            r.right - r.left,
            r.bottom - r.top,
            None,
            None,
            Some(HINSTANCE(hinst.0)),
            None,
        ) {
            Ok(hwnd) => hwnd,
            Err(_) => return,
        };
        (*p).hwnd.store(hwnd.0 as isize, Ordering::SeqCst);
        SetWindowLongPtrW(hwnd, GWLP_USERDATA, pp as isize);
        apply_client_size(hwnd, style, ex_style, cw, ch);
        let mut cr = RECT::default();
        let _ = GetClientRect(hwnd, &mut cr);
        (*(*p).owner).width.store(cr.right, Ordering::SeqCst);
        (*(*p).owner).height.store(cr.bottom, Ordering::SeqCst);
        if flags & FLAG_HIDDEN == 0 {
            let _ = ShowWindow(hwnd, SW_SHOW);
        }
        let _ = tx.send(true);
        let mut msg = MSG::default();
        while GetMessageW(&mut msg, None, 0, 0).0 > 0 {
            let _ = TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }
    }
}

pub fn platform_init() {
    INIT.call_once(|| unsafe {
        let class = WNDCLASSEXW {
            cbSize: std::mem::size_of::<WNDCLASSEXW>() as u32,
            style: CS_HREDRAW | CS_VREDRAW | CS_DBLCLKS,
            lpfnWndProc: Some(wndproc),
            hInstance: HINSTANCE(GetModuleHandleW(None).map(|h| h.0).unwrap_or(ptr::null_mut())),
            hCursor: LoadCursorW(None, IDC_ARROW).unwrap_or_default(),
            lpszClassName: PCWSTR(CLASS_NAME.as_ptr()),
            ..Default::default()
        };
        RegisterClassExW(&class);
    });
}

pub fn platform_create(w: &Window, title: &str, x: i32, y: i32, cw: i32, ch: i32, flags: u32) -> bool {
    platform_init();
    let p = Box::into_raw(Box::new(Win32Window {
        owner: w as *const Window,
        hwnd: AtomicIsize::new(0),
        style: 0,
        ex_style: 0,
        want_w: cw,
        want_h: ch,
        tracking: false,
        buttons_down: 0,
        high_surrogate: 0,
        thread: Mutex::new(None),
    }));
    w.platform.store(p as *mut c_void, Ordering::SeqCst);

    let wide_title = wide(title);
    let (tx, rx) = mpsc::channel::<bool>();
    let pp = p as usize;
    let handle = std::thread::spawn(move || run_window_thread(pp, wide_title, x, y, cw, ch, flags, tx));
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

fn post(w: &Window, msg: u32, wp: WPARAM, lp: LPARAM) {
    let p = w.platform.load(Ordering::SeqCst) as *mut Win32Window;
    if p.is_null() {
        return;
    }
    unsafe {
        let hwnd = HWND((*p).hwnd.load(Ordering::SeqCst) as *mut c_void);
        if !hwnd.is_invalid() {
            let _ = PostMessageW(Some(hwnd), msg, wp, lp);
        }
    }
}

pub fn platform_destroy(w: &Window) {
    let p = w.platform.swap(ptr::null_mut(), Ordering::SeqCst) as *mut Win32Window;
    if p.is_null() {
        return;
    }
    unsafe {
        let hwnd = HWND((*p).hwnd.load(Ordering::SeqCst) as *mut c_void);
        if !hwnd.is_invalid() {
            let _ = PostMessageW(Some(hwnd), WM_UW_QUIT, WPARAM(0), LPARAM(0));
        }
        let handle = (*p).thread.lock().unwrap().take();
        if let Some(h) = handle {
            let _ = h.join();
        }
        drop(Box::from_raw(p));
    }
}

pub fn platform_set_title(w: &Window, title: &str) {
    let b = Box::new(wide(title));
    post(w, WM_UW_TITLE, WPARAM(0), LPARAM(Box::into_raw(b) as isize));
}

pub fn platform_set_size(w: &Window, cw: i32, ch: i32) {
    post(w, WM_UW_SIZE, WPARAM(cw as usize), LPARAM(ch as isize));
}

pub fn platform_set_position(w: &Window, x: i32, y: i32) {
    post(w, WM_UW_POS, WPARAM(x as usize), LPARAM(y as isize));
}

pub fn platform_set_visible(w: &Window, visible: bool) {
    post(w, WM_UW_VISIBLE, WPARAM(if visible { 1 } else { 0 }), LPARAM(0));
}

pub fn platform_set_state(w: &Window, state: i32) {
    post(w, WM_UW_STATE, WPARAM(state as usize), LPARAM(0));
}

pub fn platform_set_cursor(_w: &Window, _cursor: i32) {}

pub fn platform_get_native_handle(w: &Window) -> NativeHandle {
    let p = w.platform.load(Ordering::SeqCst) as *const Win32Window;
    let hwnd = if p.is_null() {
        ptr::null_mut()
    } else {
        unsafe { (*p).hwnd.load(Ordering::SeqCst) as *mut c_void }
    };
    NativeHandle {
        hwnd,
        display: ptr::null_mut(),
        xwindow: 0,
    }
}
