// MchoseNativeRs — Rust port of MchoseTrayLite. Same gauge, no runtime behind it:
// one Win32 window, one NOTIFYICON, GDI+ for the antialiased shape, std for file IO.
#![windows_subsystem = "windows"]
#![allow(non_snake_case, non_camel_case_types, clippy::missing_safety_doc)]

use std::ffi::c_void;
use std::fs::{self, OpenOptions};
use std::io::Write;
use std::ptr::{null, null_mut};
use std::sync::atomic::{AtomicBool, Ordering};
use std::thread;

type HWND = *mut c_void;
type HANDLE = *mut c_void;
type HICON = *mut c_void;
type HMENU = *mut c_void;
type HINSTANCE = *mut c_void;
type HDC = *mut c_void;
type HMONITOR = *mut c_void;
type BOOL = i32;

const WM_TRAY: u32 = 0x0400 + 1;
const WM_DONE: u32 = 0x0400 + 2;
const T_POLL: usize = 1;
const T_TOP: usize = 2;
const ID_REFRESH: usize = 100;
const ID_I5: usize = 110;
const ID_I10: usize = 111;
const ID_I30: usize = 112;
const ID_I60: usize = 113;
const ID_DOCK: usize = 120;
const ID_AUTO: usize = 121;
const ID_EXIT: usize = 122;
const OW: i32 = 26;
const OH: i32 = 34;

const WS_POPUP: u32 = 0x8000_0000;
const WS_EX_TOPMOST: u32 = 0x8;
const WS_EX_TOOLWINDOW: u32 = 0x80;
const WS_EX_NOACTIVATE: u32 = 0x0800_0000;
const SW_HIDE: i32 = 0;
const SWP_NOSIZE: u32 = 0x1;
const SWP_NOMOVE: u32 = 0x2;
const SWP_NOACTIVATE: u32 = 0x10;
const SWP_SHOWWINDOW: u32 = 0x40;
const HWND_TOPMOST: HWND = -1isize as HWND;
const GW_HWNDPREV: u32 = 3;
const MONITOR_DEFAULTTONEAREST: u32 = 2;
const MF_STRING: u32 = 0;
const MF_SEPARATOR: u32 = 0x800;
const MF_CHECKED: u32 = 0x8;
const MF_GRAYED: u32 = 0x1;
const TPM_RIGHTBUTTON: u32 = 2;
const WM_RBUTTONUP: u32 = 0x0205;
const WM_CONTEXTMENU: u32 = 0x007B;
const WM_LBUTTONDBLCLK: u32 = 0x0203;
const NIM_ADD: u32 = 0;
const NIM_MODIFY: u32 = 1;
const NIM_DELETE: u32 = 2;
const NIM_SETVERSION: u32 = 4;
const NIF_MESSAGE: u32 = 1;
const NIF_ICON: u32 = 2;
const NIF_TIP: u32 = 4;
const NOTIFYICON_VERSION_4: u32 = 4;
const FILE_SHARE_READ: u32 = 1;
const FILE_SHARE_WRITE: u32 = 2;
const OPEN_EXISTING: u32 = 3;
const INVALID_HANDLE_VALUE: HANDLE = -1isize as HANDLE;
const SPI_GETWORKAREA: u32 = 0x30;
const SM_CXSCREEN: i32 = 0;
const SM_CYSCREEN: i32 = 1;

#[repr(C)]
#[derive(Clone, Copy, Default)]
struct RECT { left: i32, top: i32, right: i32, bottom: i32 }
#[repr(C)]
#[derive(Clone, Copy, Default)]
struct POINT { x: i32, y: i32 }
#[repr(C)]
#[derive(Clone, Copy, Default)]
struct GUID { d1: u32, d2: u16, d3: u16, d4: [u8; 8] }
#[repr(C)]
#[derive(Default)]
struct HIDD_ATTRIBUTES { size: u32, vendor: u16, product: u16, version: u16 }
#[repr(C)]
#[derive(Default)]
struct HIDP_CAPS {
    usage: u16, page: u16, in_len: u16, out_len: u16, feat_len: u16,
    reserved: [u16; 17],
    n_link: u32, n_in_btn: u32, n_in_val: u32, n_in_idx: u32,
    n_out_btn: u32, n_out_val: u32, n_out_idx: u32,
    n_feat_btn: u32, n_feat_val: u32, n_feat_idx: u32,
}
#[repr(C)]
struct MONITORINFO { cb: u32, mon: RECT, work: RECT, flags: u32 }
#[repr(C)]
struct PAINTSTRUCT { hdc: HDC, erase: i32, paint: RECT, restore: i32, inc: i32, reserved: [u8; 32] }
#[repr(C)]
struct MSG { hwnd: HWND, message: u32, w: usize, l: isize, time: u32, pt: POINT }
#[repr(C)]
struct WNDCLASSEXW {
    cb: u32, style: u32, wndproc: usize, cls_extra: i32, wnd_extra: i32,
    inst: HINSTANCE, icon: HICON, cursor: isize, background: isize,
    menu: *const u16, class: *const u16, icon_sm: HICON,
}
// NOTIFYICONDATAW as of Vista: 976 bytes on x64.
#[repr(C)]
struct NID {
    cb: u32,
    hwnd: HWND,
    id: u32,
    flags: u32,
    callback: u32,
    icon: HICON,
    tip: [u16; 128],
    state: u32,
    state_mask: u32,
    info: [u16; 256],
    version: u32,
    info_title: [u16; 64],
    info_flags: u32,
    guid: GUID,
    balloon: HICON,
}
#[repr(C)]
struct TARGET { path: Vec<u16>, name: Vec<u16>, page: u16 }
struct READING {
    ok: bool, level: i32, low: bool, charging: bool,
    name: String, mode: String, state: String, error: String,
}

struct APP {
    hwnd: HWND,
    nid: NID,
    menu: HMENU,
    gp: usize,
    targets: Vec<TARGET>,
    got_targets: bool,
    dock: bool,
    have: bool,
    level: i32,
    low: bool,
    charging: bool,
    surface: u32,
    interval: u32,
    icon: HICON,
    icon_key: String,
    tip: String,
    last_log: String,
    menu_open: bool,
}

static BUSY: AtomicBool = AtomicBool::new(false);
static DEMO: AtomicBool = AtomicBool::new(false);
static DEMO_LEVEL: std::sync::atomic::AtomicI32 = std::sync::atomic::AtomicI32::new(-1);
static mut APP: *mut APP = null_mut();

#[link(name = "user32")]
extern "system" {
    fn GetModuleHandleW(n: *const u16) -> HINSTANCE;
    fn RegisterClassExW(wc: *const WNDCLASSEXW) -> u16;
    fn CreateWindowExW(ex: u32, cls: *const u16, title: *const u16, style: u32, x: i32, y: i32, w: i32, h: i32, parent: HWND, menu: HMENU, inst: HINSTANCE, param: *mut c_void) -> HWND;
    fn DefWindowProcW(h: HWND, m: u32, w: usize, l: isize) -> isize;
    fn DestroyWindow(h: HWND) -> BOOL;
    fn ShowWindow(h: HWND, cmd: i32) -> BOOL;
    fn IsWindowVisible(h: HWND) -> BOOL;
    fn GetWindow(h: HWND, cmd: u32) -> HWND;
    fn GetWindowRect(h: HWND, r: *mut RECT) -> BOOL;
    fn SetWindowPos(h: HWND, after: HWND, x: i32, y: i32, cx: i32, cy: i32, flags: u32) -> BOOL;
    fn InvalidateRect(h: HWND, r: *const RECT, erase: BOOL) -> BOOL;
    fn BeginPaint(h: HWND, ps: *mut PAINTSTRUCT) -> HDC;
    fn EndPaint(h: HWND, ps: *const PAINTSTRUCT) -> BOOL;
    fn SetTimer(h: HWND, id: usize, ms: u32, cb: *const c_void) -> usize;
    fn KillTimer(h: HWND, id: usize) -> BOOL;
    fn GetMessageW(m: *mut MSG, h: HWND, min: u32, max: u32) -> i32;
    fn TranslateMessage(m: *const MSG) -> BOOL;
    fn DispatchMessageW(m: *const MSG) -> isize;
    fn PostMessageW(h: HWND, m: u32, w: usize, l: isize) -> BOOL;
    fn PostQuitMessage(code: i32);
    fn FindWindowW(cls: *const u16, title: *const u16) -> HWND;
    fn FindWindowExW(parent: HWND, after: HWND, cls: *const u16, title: *const u16) -> HWND;
    fn GetForegroundWindow() -> HWND;
    fn IsZoomed(h: HWND) -> BOOL;
    fn GetWindowLongW(h: HWND, idx: i32) -> i32;
    fn GetWindowThreadProcessId(h: HWND, pid: *mut u32) -> u32;
    fn GetClassNameW(h: HWND, buf: *mut u16, n: i32) -> i32;
    fn GetCursorPos(p: *mut POINT) -> BOOL;
    fn SetForegroundWindow(h: HWND) -> BOOL;
    fn TrackPopupMenu(m: HMENU, flags: u32, x: i32, y: i32, res: i32, h: HWND, r: *const RECT) -> BOOL;
    fn CreatePopupMenu() -> HMENU;
    fn AppendMenuW(m: HMENU, flags: u32, id: usize, text: *const u16) -> BOOL;
    fn DestroyMenu(m: HMENU) -> BOOL;
    fn GetSystemMetrics(i: i32) -> i32;
    fn MonitorFromWindow(h: HWND, flags: u32) -> HMONITOR;
    fn GetMonitorInfoW(h: HMONITOR, mi: *mut MONITORINFO) -> BOOL;
    fn DestroyIcon(i: HICON) -> BOOL;
    fn SetProcessDPIAware() -> BOOL;
    fn SystemParametersInfoW(action: u32, p: u32, v: *mut c_void, win_ini: u32) -> BOOL;
    fn GetDC(h: HWND) -> HDC;
    fn ReleaseDC(h: HWND, dc: HDC) -> i32;
}
#[link(name = "gdi32")]
extern "system" {
    fn CreateCompatibleDC(dc: HDC) -> HDC;
    fn CreateCompatibleBitmap(dc: HDC, w: i32, h: i32) -> HANDLE;
    fn SelectObject(dc: HDC, o: HANDLE) -> HANDLE;
    fn DeleteObject(o: HANDLE) -> BOOL;
    fn DeleteDC(dc: HDC) -> BOOL;
    fn BitBlt(dst: HDC, x: i32, y: i32, w: i32, h: i32, src: HDC, sx: i32, sy: i32, rop: u32) -> BOOL;
    fn GetPixel(dc: HDC, x: i32, y: i32) -> u32;
}
#[link(name = "shell32")]
extern "system" {
    fn Shell_NotifyIconW(msg: u32, nid: *mut NID) -> BOOL;
}
#[link(name = "kernel32")]
extern "system" {
    fn CreateFileW(p: *const u16, access: u32, share: u32, sa: *mut c_void, disp: u32, flags: u32, tmpl: HANDLE) -> HANDLE;
    fn CloseHandle(h: HANDLE) -> BOOL;
    fn GetCurrentProcessId() -> u32;
    fn GetCurrentProcess() -> HANDLE;
    fn GetModuleFileNameW(m: HINSTANCE, buf: *mut u16, n: u32) -> u32;
    fn Sleep(ms: u32);
}
#[link(name = "psapi")]
extern "system" {
    fn EmptyWorkingSet(h: HANDLE) -> BOOL;
}
#[link(name = "cfgmgr32")]
extern "system" {
    fn CM_Get_Device_Interface_List_SizeW(size: *mut u32, guid: *const GUID, dev: *const u16, flags: u32) -> u32;
    fn CM_Get_Device_Interface_ListW(guid: *const GUID, dev: *const u16, buf: *mut u16, len: u32, flags: u32) -> u32;
}
#[link(name = "hid")]
extern "system" {
    fn HidD_GetHidGuid(guid: *mut GUID);
    fn HidD_GetAttributes(h: HANDLE, a: *mut HIDD_ATTRIBUTES) -> BOOL;
    fn HidD_GetPreparsedData(h: HANDLE, pp: *mut *mut c_void) -> BOOL;
    fn HidP_GetCaps(pp: *mut c_void, caps: *mut HIDP_CAPS) -> i32;
    fn HidD_FreePreparsedData(pp: *mut c_void) -> BOOL;
    fn HidD_GetProductString(h: HANDLE, buf: *mut c_void, len: u32) -> BOOL;
    fn HidD_SetFeature(h: HANDLE, buf: *mut u8, len: u32) -> BOOL;
    fn HidD_GetFeature(h: HANDLE, buf: *mut u8, len: u32) -> BOOL;
}
#[link(name = "gdiplus")]
extern "system" {
    fn GdiplusStartup(token: *mut usize, input: *const GpStartupInput, out: *mut c_void) -> i32;
    fn GdiplusShutdown(token: usize);
    fn GdipCreateFromHDC(dc: HDC, g: *mut *mut c_void) -> i32;
    fn GdipDeleteGraphics(g: *mut c_void) -> i32;
    fn GdipSetSmoothingMode(g: *mut c_void, m: i32) -> i32;
    fn GdipSetPixelOffsetMode(g: *mut c_void, m: i32) -> i32;
    fn GdipCreateSolidFill(argb: u32, b: *mut *mut c_void) -> i32;
    fn GdipCreateLineBrush(p1: *const GPF, p2: *const GPF, c1: u32, c2: u32, wrap: i32, b: *mut *mut c_void) -> i32;
    fn GdipDeleteBrush(b: *mut c_void) -> i32;
    fn GdipFillRectangleI(g: *mut c_void, b: *mut c_void, x: i32, y: i32, w: i32, h: i32) -> i32;
    fn GdipFillRectangle(g: *mut c_void, b: *mut c_void, x: f32, y: f32, w: f32, h: f32) -> i32;
    fn GdipCreatePath(mode: i32, p: *mut *mut c_void) -> i32;
    fn GdipAddPathArc(p: *mut c_void, x: f32, y: f32, w: f32, h: f32, start: f32, sweep: f32) -> i32;
    fn GdipClosePathFigure(p: *mut c_void) -> i32;
    fn GdipDeletePath(p: *mut c_void) -> i32;
    fn GdipSetClipPath(g: *mut c_void, p: *mut c_void, mode: i32) -> i32;
    fn GdipResetClip(g: *mut c_void) -> i32;
    fn GdipDrawPath(g: *mut c_void, pen: *mut c_void, p: *mut c_void) -> i32;
    fn GdipDrawLine(g: *mut c_void, pen: *mut c_void, x1: f32, y1: f32, x2: f32, y2: f32) -> i32;
    fn GdipCreatePen1(argb: u32, width: f32, unit: i32, pen: *mut *mut c_void) -> i32;
    fn GdipDeletePen(pen: *mut c_void) -> i32;
    fn GdipCreateBitmapFromScan0(w: i32, h: i32, stride: i32, fmt: i32, scan0: *mut u8, bmp: *mut *mut c_void) -> i32;
    fn GdipGetImageGraphicsContext(img: *mut c_void, g: *mut *mut c_void) -> i32;
    fn GdipCreateHICONFromBitmap(bmp: *mut c_void, icon: *mut HICON) -> i32;
    fn GdipDisposeImage(img: *mut c_void) -> i32;
    fn GdipGraphicsClear(g: *mut c_void, argb: u32) -> i32;
}
#[repr(C)]
struct GpStartupInput { version: u32, callback: *const c_void, suppress_bg: BOOL, suppress_ext: BOOL }
#[repr(C)]
struct GPF { x: f32, y: f32 }

#[link(name = "advapi32")]
extern "system" {
    fn RegOpenKeyExW(key: usize, sub: *const u16, opts: u32, rights: u32, out: *mut HANDLE) -> i32;
    fn RegCreateKeyExW(key: usize, sub: *const u16, reserved: u32, cls: *mut u16, opts: u32, rights: u32, sa: *mut c_void, out: *mut HANDLE, disp: *mut u32) -> i32;
    fn RegSetValueExW(key: HANDLE, name: *const u16, reserved: u32, kind: u32, data: *const u8, bytes: u32) -> i32;
    fn RegQueryValueExW(key: HANDLE, name: *const u16, reserved: *mut u32, kind: *mut u32, data: *mut u8, bytes: *mut u32) -> i32;
    fn RegDeleteValueW(key: HANDLE, name: *const u16) -> i32;
    fn RegCloseKey(key: HANDLE) -> i32;
}
// ---------------------------------------------------------------- helpers

fn wide(s: &str) -> Vec<u16> { s.encode_utf16().chain(std::iter::once(0)).collect() }

unsafe fn exe_dir() -> String {
    let mut b = [0u16; 260];
    let n = GetModuleFileNameW(null_mut(), b.as_mut_ptr(), 260) as usize;
    let s = String::from_utf16_lossy(&b[..n]);
    match s.rfind('\\') { Some(i) => s[..i].to_string(), None => s }
}

unsafe fn log(a: &mut APP, line: &str) {
    if line == a.last_log { return; }
    a.last_log = line.to_string();
    let path = format!("{}\\diagnostic.log", exe_dir());
    if let Ok(mut f) = OpenOptions::new().create(true).append(true).open(path) {
        let _ = f.write_all(line.as_bytes());
        let _ = f.write_all(b"\r\n");
    }
}

unsafe fn save(a: &APP) {
    let path = format!("{}\\last.txt", exe_dir());
    let _ = fs::write(path, format!("{}|{}|{}", a.level, a.low as u8, a.charging as u8));
}

unsafe fn restore(a: &mut APP) {
    let path = format!("{}\\last.txt", exe_dir());
    let Ok(text) = fs::read_to_string(path) else { return };
    let f: Vec<&str> = text.trim().split('|').collect();
    if f.len() < 3 { return; }
    let Ok(lv) = f[0].parse::<i32>() else { return };
    if !(0..=100).contains(&lv) { return; }
    a.level = lv; a.low = f[1] == "1"; a.charging = f[2] == "1"; a.have = true;
}

// ---------------------------------------------------------------- HID

unsafe fn enumerate() -> Result<Vec<TARGET>, String> {
    // cfgmgr32 instead of SetupAPI: same list, four fewer DLLs dragged in (DEVOBJ/WINTRUST/CRYPT32/MSASN1).
    let mut guid: GUID = std::mem::zeroed();
    HidD_GetHidGuid(&mut guid);
    let mut size = 0u32;
    if CM_Get_Device_Interface_List_SizeW(&mut size, &guid, null(), 0) != 0 || size == 0 {
        return Err("枚举 HID 失败".into());
    }
    let mut buf = vec![0u16; size as usize + 2];
    if CM_Get_Device_Interface_ListW(&guid, null(), buf.as_mut_ptr(), buf.len() as u32, 0) != 0 {
        return Err("枚举 HID 失败".into());
    }
    let mut out = Vec::new();
    let mut i = 0usize;
    while i < buf.len() && buf[i] != 0 {
        let begin = i;
        while i < buf.len() && buf[i] != 0 { i += 1; }
        let s = String::from_utf16_lossy(&buf[begin..i]);
        i += 1;
        if !(s.contains("VID_5253") || s.contains("VID_3837")) { continue; }
        let mut path: Vec<u16> = s.encode_utf16().collect();
        path.push(0);
        let h = CreateFileW(path.as_ptr(), 0, FILE_SHARE_READ | FILE_SHARE_WRITE, null_mut(), OPEN_EXISTING, 0, null_mut());
        if h == INVALID_HANDLE_VALUE { continue; }
        let mut at: HIDD_ATTRIBUTES = std::mem::zeroed();
        at.size = std::mem::size_of::<HIDD_ATTRIBUTES>() as u32;
        let mut caps: HIDP_CAPS = std::mem::zeroed();
        let mut valid = false;
        if HidD_GetAttributes(h, &mut at) != 0 && (at.vendor == 0x3837 || at.vendor == 0x5253) {
            let mut pp: *mut c_void = null_mut();
            if HidD_GetPreparsedData(h, &mut pp) != 0 {
                HidP_GetCaps(pp, &mut caps);
                HidD_FreePreparsedData(pp);
                valid = true;
            }
        }
        if valid && (caps.page == 0xFF01 || caps.page == 0xFF0B) && caps.feat_len >= 21 {
            let mut name = [0u16; 128];
            HidD_GetProductString(h, name.as_mut_ptr() as *mut c_void, (128 * 2) as u32);
            let n = name.iter().position(|&c| c == 0).unwrap_or(0);
            let name = if n > 0 { name[..=n].to_vec() } else { wide("MCHOSE") };
            out.push(TARGET { path, name, page: caps.page });
        }
        CloseHandle(h);
    }
    out.sort_by_key(|t| if t.page == 0xFF01 { 0 } else { 1 });
    if out.is_empty() { Err("未找到 MCHOSE 接收器".into()) } else { Ok(out) }
}
unsafe fn query(t: &TARGET) -> READING {
    let fail = |e: &str| READING { ok: false, level: -1, low: false, charging: false, name: String::new(), mode: String::new(), state: String::new(), error: e.into() };
    let h = CreateFileW(t.path.as_ptr(), 0, FILE_SHARE_READ | FILE_SHARE_WRITE, null_mut(), OPEN_EXISTING, 0, null_mut());
    if h == INVALID_HANDLE_VALUE { return fail("打开设备失败"); }
    let mut err = "未收到应答";
    for _ in 0..7 {
        let mut req = [0xFFu8; 21];
        req[0] = 0x11; req[1] = 0xF9;
        if HidD_SetFeature(h, req.as_mut_ptr(), 21) == 0 { err = "发送失败"; Sleep(160); continue; }
        Sleep(90);
        let mut resp = [0u8; 21];
        resp[0] = 0x11;
        if HidD_GetFeature(h, resp.as_mut_ptr(), 21) == 0 { err = "读取失败"; Sleep(160); continue; }
        if resp[1] != 0xF9 { err = "应答标识不符"; continue; }
        let mut d = [0u8; 19];
        for i in 0..19 { d[i] = resp[i + 2] ^ 0xFF; }
        let vid = d[0] as u16 | ((d[1] as u16) << 8);
        if (vid != 0x3837 && vid != 0x5253) || d[9] > 100 { err = "应答内容无效"; continue; }
        let mode = d[8] & 7;
        let chg = d[10];
        let linked = d[8] & 8 != 0;
        CloseHandle(h);
        return READING {
            ok: true, level: d[9] as i32, low: d[9] <= 20, charging: chg == 1 || chg == 2,
            name: String::from_utf16_lossy(&t.name[..t.name.len() - 1]),
            mode: match mode { 0 => "USB".into(), 1 => "2.4G".into(), 2 => "蓝牙".into(), m => format!("模式{}", m) },
            state: if !linked { "未连接".into() } else if chg == 1 { "充电中".into() } else if chg == 2 { "充满".into() } else { "电池供电".into() },
            error: String::new(),
        };
    }
    CloseHandle(h);
    fail(err)
}

unsafe fn poll(a: &mut APP) -> READING {
    if DEMO.load(Ordering::SeqCst) {
        let lv = DEMO_LEVEL.load(Ordering::SeqCst);
        return READING {
            ok: true, level: lv, low: lv <= 20, charging: false,
            name: "演示".into(), mode: "演示".into(), state: "电池供电".into(), error: String::new(),
        };
    }
    if !a.got_targets {
        match enumerate() {
            Ok(v) => { a.targets = v; a.got_targets = true; }
            Err(e) => return READING { ok: false, level: -1, low: false, charging: false, name: String::new(), mode: String::new(), state: String::new(), error: e },
        }
    }
    let mut last: Option<READING> = None;
    for t in &a.targets {
        let r = query(t);
        if r.ok { return r; }
        last = Some(r);
    }
    last.unwrap_or(READING { ok: false, level: -1, low: false, charging: false, name: String::new(), mode: String::new(), state: String::new(), error: "未找到设备".into() })
}

// ---------------------------------------------------------------- drawing

const SM_AA: i32 = 4;      // SmoothingModeAntiAlias
const POM_HQ: i32 = 2;     // PixelOffsetModeHighQuality
const FILL_WINDING: i32 = 1;
const COMBINE_INTERSECT: i32 = 1;
const UNIT_PIXEL: i32 = 2;
const FORMAT_32BPP_ARGB: i32 = 0x0026200A;

fn argb(r: u8, g: u8, b: u8) -> u32 { 0xFF00_0000 | ((r as u32) << 16) | ((g as u32) << 8) | b as u32 }
fn unpack(c: u32) -> (u8, u8, u8) { (((c >> 16) & 0xFF) as u8, ((c >> 8) & 0xFF) as u8, (c & 0xFF) as u8) }

unsafe fn body_path(w: f32, h: f32, pad: f32) -> *mut c_void {
    let mut p: *mut c_void = null_mut();
    GdipCreatePath(FILL_WINDING, &mut p);
    let bw = w - 2.0 * pad;
    let bh = h - 2.0 * pad;
    let r = bw.min(bh) * 0.36;
    GdipAddPathArc(p, pad, pad, 2.0 * r, 2.0 * r, 180.0, 90.0);
    GdipAddPathArc(p, pad + bw - 2.0 * r, pad, 2.0 * r, 2.0 * r, 270.0, 90.0);
    GdipAddPathArc(p, pad + bw - 2.0 * r, pad + bh - 2.0 * r, 2.0 * r, 2.0 * r, 0.0, 90.0);
    GdipAddPathArc(p, pad, pad + bh - 2.0 * r, 2.0 * r, 2.0 * r, 90.0, 90.0);
    GdipClosePathFigure(p);
    p
}

unsafe fn draw_mouse(g: *mut c_void, w: i32, h: i32, level: i32, low: bool, charging: bool, surface: u32) {
    let (sr, sg, sb) = unpack(surface);
    GdipSetSmoothingMode(g, SM_AA);
    GdipSetPixelOffsetMode(g, POM_HQ);
    let mut bg: *mut c_void = null_mut();
    GdipCreateSolidFill(argb(sr, sg, sb), &mut bg);
    GdipFillRectangleI(g, bg, 0, 0, w, h);
    GdipDeleteBrush(bg);

    let fw = w as f32;
    let fh = h as f32;
    let pad = (fw.min(fh) * 0.14).max(2.2);
    let stroke = (fw.min(fh) / 22.0).max(1.0);
    let bw = fw - 2.0 * pad;
    let bh = fh - 2.0 * pad;
    if bw < 7.0 || bh < 13.0 { return; }
    let body = body_path(fw, fh, pad);

    if level >= 0 {
        let iw = bw - 2.0;
        let ih = bh - 2.0;
        let it = pad + 1.0;
        let mut fill = if charging { ih } else { ih * level.clamp(0, 100) as f32 / 100.0 };
        if low && fill < ih * 0.26 { fill = ih * 0.26; }
        if fill > 0.5 && iw > 1.0 {
            let (t, b) = if low { (argb(255, 99, 92), argb(224, 44, 42)) }
                else if charging { (argb(108, 224, 160), argb(44, 196, 86)) }
                else { (argb(255, 255, 255), argb(206, 206, 206)) };
            let y0 = it + ih - fill;
            let mut grad: *mut c_void = null_mut();
            GdipCreateLineBrush(&GPF { x: 0.0, y: y0 }, &GPF { x: 0.0, y: y0 + fill.max(2.0) }, t, b, 0, &mut grad);
            GdipSetClipPath(g, body, COMBINE_INTERSECT);
            GdipFillRectangle(g, grad, pad + 1.0, y0, iw, fill);
            GdipResetClip(g);
            GdipDeleteBrush(grad);
        }
    }

    // The crown seam is what makes the silhouette read as a mouse, not a battery.
    let mut seam: *mut c_void = null_mut();
    GdipCreatePen1(argb(sr, sg, sb), 1.25, UNIT_PIXEL, &mut seam);
    GdipDrawLine(g, seam, fw / 2.0, pad + 0.3, fw / 2.0, pad + 9.2);
    GdipDeletePen(seam);

    let mut outline: *mut c_void = null_mut();
    GdipCreatePen1(argb(248, 248, 248), stroke, UNIT_PIXEL, &mut outline);
    GdipDrawPath(g, outline, body);
    GdipDeletePen(outline);
    GdipDeletePath(body);
}

unsafe fn render_icon(level: i32, low: bool, charging: bool) -> HICON {
    let mut bmp: *mut c_void = null_mut();
    if GdipCreateBitmapFromScan0(16, 16, 0, FORMAT_32BPP_ARGB, null_mut(), &mut bmp) != 0 { return null_mut(); }
    let mut g: *mut c_void = null_mut();
    GdipGetImageGraphicsContext(bmp, &mut g);
    GdipSetSmoothingMode(g, SM_AA);
    GdipGraphicsClear(g, 0);
    let pad = 1.6f32;
    let r = (16.0 - 2.0 * pad) / 2.0;
    let mut body: *mut c_void = null_mut();
    GdipCreatePath(FILL_WINDING, &mut body);
    GdipAddPathArc(body, pad, pad, 2.0 * r, 2.0 * r, 180.0, 180.0);
    GdipClosePathFigure(body);
    GdipAddPathArc(body, pad, 16.0 - pad - 2.0 * r, 2.0 * r, 2.0 * r, 0.0, 180.0);
    GdipClosePathFigure(body);

    let lv = level.clamp(0, 100) as f32;
    let inner = 16.0 - 2.0 * pad - 3.2;
    let mut fill = if charging { inner } else { inner * lv / 100.0 };
    if low && fill < inner * 0.2 { fill = inner * 0.2; }
    let ink = if low { argb(235, 72, 72) } else if charging { argb(150, 215, 255) } else { argb(255, 255, 255) };
    if level >= 0 && fill > 0.0 {
        let mut b: *mut c_void = null_mut();
        GdipCreateSolidFill(ink, &mut b);
        GdipSetClipPath(g, body, COMBINE_INTERSECT);
        GdipFillRectangle(g, b, pad + 1.2, 16.0 - pad - 1.2 - fill, 16.0 - 2.0 * pad - 2.4, fill);
        GdipResetClip(g);
        GdipDeleteBrush(b);
    }
    let mut outline: *mut c_void = null_mut();
    GdipCreatePen1(argb(255, 255, 255), 1.1, UNIT_PIXEL, &mut outline);
    GdipDrawPath(g, outline, body);
    GdipDeletePen(outline);
    GdipDeletePath(body);
    GdipDeleteGraphics(g);
    let mut icon: HICON = null_mut();
    GdipCreateHICONFromBitmap(bmp, &mut icon);
    GdipDisposeImage(bmp);
    icon
}

unsafe fn sample_surface(x: i32, y: i32, fallback: u32) -> u32 {
    let screen = GetDC(null_mut());
    if screen.is_null() { return fallback; }
    let mem = CreateCompatibleDC(screen);
    let bmp = CreateCompatibleBitmap(screen, 160, 12);
    let old = SelectObject(mem, bmp);
    let sx = (x - 190).max(40);
    let mut out = fallback;
    if BitBlt(mem, 0, 0, 160, 12, screen, sx, y + 11, 0x00CC_0020) != 0 {
        let (mut r, mut g, mut b) = (0u64, 0u64, 0u64);
        for yy in 0..12 {
            for xx in 0..160 {
                let c = GetPixel(mem, xx, yy);   // 0x00BBGGRR
                r += (c & 0xFF) as u64;
                g += ((c >> 8) & 0xFF) as u64;
                b += ((c >> 16) & 0xFF) as u64;
            }
        }
        let n = 160 * 12;
        out = argb((r / n) as u8, (g / n) as u8, (b / n) as u8);
        let (rr, gg, bb) = unpack(out);
        if rr > 200 && gg > 200 && bb > 200 { out = argb(16, 16, 16); }
    }
    SelectObject(mem, old);
    DeleteObject(bmp);
    DeleteDC(mem);
    ReleaseDC(null_mut(), screen);
    out
}

unsafe fn position(a: &mut APP) {
    if a.hwnd.is_null() { return; }
    let mut x = GetSystemMetrics(SM_CXSCREEN) - OW - 10;
    let mut y = GetSystemMetrics(SM_CYSCREEN) - OH - 2;
    let mut found = false;
    let bar = FindWindowW(wide("Shell_TrayWnd").as_ptr(), null());
    if !bar.is_null() && a.dock {
        let notify = FindWindowExW(bar, null_mut(), wide("TrayNotifyWnd").as_ptr(), null());
        let mut nr: RECT = std::mem::zeroed();
        if !notify.is_null() && GetWindowRect(notify, &mut nr) != 0 && nr.right > nr.left {
            let h = (nr.bottom - nr.top).max(40);
            x = nr.left - OW - 10;
            y = nr.top + (h - OH) / 2;
            found = true;
        }
        if !found {
            let mut br: RECT = std::mem::zeroed();
            if GetWindowRect(bar, &mut br) != 0 && br.bottom > br.top {
                x = br.right - OW - 24;
                y = br.top + ((br.bottom - br.top).max(40) - OH) / 2;
                found = true;
            }
        }
    }
    if !found {
        let mut wa: RECT = std::mem::zeroed();
        SystemParametersInfoW(SPI_GETWORKAREA, 0, &mut wa as *mut RECT as *mut c_void, 0);
        x = wa.right - OW - 10;
        y = wa.bottom - OH - 2;
    }
    a.surface = sample_surface(x, y, a.surface);
    SetWindowPos(a.hwnd, HWND_TOPMOST, x, y, OW, OH, SWP_NOACTIVATE | SWP_SHOWWINDOW);
    InvalidateRect(a.hwnd, null(), 0);
}

// GDI+ antialiasing is the expensive part of a repaint; keep the finished 26x34 frame in a DIB
// and blit it on WM_PAINT. It is rebuilt only when the reading or the sampled surface changes.
static mut CACHE_KEY: u64 = u64::MAX;
static mut CACHE_BITS: *mut c_void = null_mut();
static mut CACHE_DC: *mut c_void = null_mut();
static mut CACHE_OLD: *mut c_void = null_mut();

fn cache_key(a: &APP) -> u64 {
    let level = if a.have { a.level as u32 } else { 0xFFFF_FFFF };
    (level as u64) << 32
        | (a.low as u64) << 24
        | (a.charging as u64) << 16
        | (a.surface as u64 & 0x00FF_FFFF)
}

unsafe fn ensure_cache(a: &APP) {
    let key = cache_key(a);
    if !CACHE_DC.is_null() && CACHE_KEY == key { return; }
    if CACHE_DC.is_null() {
        let screen = GetDC(null_mut());
        CACHE_DC = CreateCompatibleDC(screen);
        CACHE_BITS = CreateCompatibleBitmap(screen, OW, OH);
        CACHE_OLD = SelectObject(CACHE_DC, CACHE_BITS);
        ReleaseDC(null_mut(), screen);
    }
    let mut g: *mut c_void = null_mut();
    GdipCreateFromHDC(CACHE_DC, &mut g);
    draw_mouse(g, OW, OH, if a.have { a.level } else { -1 }, a.low, a.charging, a.surface);
    GdipDeleteGraphics(g);
    CACHE_KEY = key;
}

unsafe fn paint(a: &APP) {
    let mut ps: PAINTSTRUCT = std::mem::zeroed();
    let dc = BeginPaint(a.hwnd, &mut ps);
    ensure_cache(a);
    if !CACHE_DC.is_null() { BitBlt(dc, 0, 0, OW, OH, CACHE_DC, 0, 0, 0x00CC_0020); }
    EndPaint(a.hwnd, &ps);
}

// ---------------------------------------------------------------- state changes

unsafe fn refresh_icon(a: &mut APP) {
    let key = format!("{}|{}|{}", if a.have { a.level } else { -1 }, a.low as u8, a.charging as u8);
    if key == a.icon_key && !a.icon.is_null() { return; }
    a.icon_key = key;
    let fresh = render_icon(if a.have { a.level } else { -1 }, a.low, a.charging);
    let old = a.icon;
    a.icon = fresh;
    a.nid.icon = fresh;
    Shell_NotifyIconW(NIM_MODIFY, &mut a.nid);
    if !old.is_null() { DestroyIcon(old); }
}

unsafe fn apply(a: &mut APP, r: READING) {
    if r.ok {
        let changed = !a.have || a.level != r.level || a.low != r.low || a.charging != r.charging;
        a.have = true;
        a.level = r.level;
        a.low = r.low;
        a.charging = r.charging;
        if changed { save(a); }
        refresh_icon(a);
        let tip = format!("{} · {}% · {} · {}", r.name, r.level, r.mode, r.state);
        a.tip = tip.clone();
        let t = wide(&tip);
        let n = t.len().min(128);
        a.nid.tip = [0u16; 128];
        a.nid.tip[..n].copy_from_slice(&t[..n]);
        Shell_NotifyIconW(NIM_MODIFY, &mut a.nid);
        log(a, &tip);
    } else {
        log(a, &format!("ERR {}", r.error));
    }
    InvalidateRect(a.hwnd, null(), 0);
}

unsafe fn fullscreen() -> bool {
    let fg = GetForegroundWindow();
    if fg.is_null() { return false; }
    let mut pid = 0u32;
    GetWindowThreadProcessId(fg, &mut pid);
    if pid == GetCurrentProcessId() { return false; }
    let mut cls = [0u16; 96];
    GetClassNameW(fg, cls.as_mut_ptr(), 96);
    let c = String::from_utf16_lossy(&cls[..cls.iter().position(|&x| x == 0).unwrap_or(0)]);
    if ["Progman", "WorkerW", "Shell_TrayWnd", "Windows.UI.Core.CoreWindow"].contains(&c.as_str()) { return false; }
    // A maximized window has a rect that spills past the monitor too, so it is not fullscreen.
    if IsZoomed(fg) != 0 { return false; }
    // Games and F11-style fullscreen drop the caption; a bordered window that merely covers the
    // screen (some launchers) keeps it and should not hide the gauge.
    let style = GetWindowLongW(fg, -16) as u32;   // GWL_STYLE
    let borderless = style & 0x00C0_0000 == 0;    // WS_CAPTION
    if !borderless { return false; }
    let mut r: RECT = std::mem::zeroed();
    if GetWindowRect(fg, &mut r) == 0 { return false; }
    let mon = MonitorFromWindow(fg, MONITOR_DEFAULTTONEAREST);
    let mut mi: MONITORINFO = std::mem::zeroed();
    mi.cb = std::mem::size_of::<MONITORINFO>() as u32;
    if GetMonitorInfoW(mon, &mut mi) == 0 { return false; }
    r.left <= mi.mon.left && r.top <= mi.mon.top && r.right >= mi.mon.right && r.bottom >= mi.mon.bottom
}

unsafe fn keep_top(a: &APP) {
    if IsWindowVisible(a.hwnd) == 0 { return; }
    let above = GetWindow(a.hwnd, GW_HWNDPREV);
    if above.is_null() || IsWindowVisible(above) == 0 { return; }
    let mut x: RECT = std::mem::zeroed();
    let mut y: RECT = std::mem::zeroed();
    if GetWindowRect(above, &mut x) == 0 || GetWindowRect(a.hwnd, &mut y) == 0 { return; }
    if x.right <= y.left || x.left >= y.right || x.bottom <= y.top || x.top >= y.bottom { return; }
    SetWindowPos(a.hwnd, HWND_TOPMOST, 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE);
}

unsafe fn build_menu(a: &mut APP) {
    if !a.menu.is_null() { DestroyMenu(a.menu); }
    a.menu = CreatePopupMenu();
    let status = if a.tip.is_empty() { wide("读取中…") } else { wide(&a.tip) };
    AppendMenuW(a.menu, MF_STRING | MF_GRAYED, 0, status.as_ptr());
    AppendMenuW(a.menu, MF_SEPARATOR, 0, null());
    AppendMenuW(a.menu, MF_STRING, ID_REFRESH, wide("立即刷新").as_ptr());
    for (id, sec) in [(ID_I5, 5u32), (ID_I10, 10), (ID_I30, 30), (ID_I60, 60)] {
        let flags = MF_STRING | if a.interval == sec { MF_CHECKED } else { 0 };
        AppendMenuW(a.menu, flags, id, wide(&format!("刷新间隔 {} 秒", sec)).as_ptr());
    }
    AppendMenuW(a.menu, MF_SEPARATOR, 0, null());
    AppendMenuW(a.menu, MF_STRING | if a.dock { MF_CHECKED } else { 0 }, ID_DOCK, wide("贴到任务栏").as_ptr());
    AppendMenuW(a.menu, MF_STRING, ID_AUTO, wide("开机启动").as_ptr());
    AppendMenuW(a.menu, MF_SEPARATOR, 0, null());
    AppendMenuW(a.menu, MF_STRING, ID_EXIT, wide("退出").as_ptr());
}

unsafe fn start_poll(hwnd: HWND) {
    if BUSY.swap(true, Ordering::SeqCst) { return; }
    let target = hwnd as usize;   // raw pointers are not Send; the handle is only used for PostMessage
    // The HID round trip can block for a second; never do it on the message thread.
    thread::spawn(move || unsafe {
        let r = poll(&mut *APP);
        let boxed = Box::new(r);
        let raw = Box::into_raw(boxed);
        if PostMessageW(target as HWND, WM_DONE, 0, raw as isize) == 0 {
            drop(Box::from_raw(raw));
        }
    });
}

unsafe extern "system" fn wndproc(hwnd: HWND, msg: u32, wp: usize, lp: isize) -> isize {
    let a = &mut *APP;
    match msg {
        0x000F => { paint(a); 0 }                       // WM_PAINT
        0x0014 => 1,                                    // WM_ERASEBKGND
        0x0113 => {                                     // WM_TIMER
            if wp == T_POLL { start_poll(hwnd); }
            else if wp == T_TOP {
                if fullscreen() { ShowWindow(hwnd, SW_HIDE); }
                else if IsWindowVisible(hwnd) == 0 { position(a); }
                else { keep_top(a); }
            }
            0
        }
        WM_DONE => {
            BUSY.store(false, Ordering::SeqCst);
            let r = *Box::from_raw(lp as *mut READING);
            apply(a, r);
            // The first poll fires 50 ms after start; afterwards honour the chosen interval.
            KillTimer(hwnd, T_POLL);
            SetTimer(hwnd, T_POLL, a.interval * 1000, null());
            if !a.menu_open && !fullscreen() { EmptyWorkingSet(GetCurrentProcess()); }
            0
        }
        WM_TRAY => {
            let e = lp as u32 & 0xFFFF;
            if e == WM_RBUTTONUP || e == WM_CONTEXTMENU {
                build_menu(a);
                let mut p: POINT = std::mem::zeroed();
                GetCursorPos(&mut p);
                SetForegroundWindow(hwnd);
                a.menu_open = true;
                TrackPopupMenu(a.menu, TPM_RIGHTBUTTON, p.x, p.y, 0, hwnd, null());
                a.menu_open = false;
                PostMessageW(hwnd, 0, 0, 0);
            } else if e == WM_LBUTTONDBLCLK {
                start_poll(hwnd);
            }
            0
        }
        0x0111 => {                                     // WM_COMMAND
            match wp & 0xFFFF {
                ID_REFRESH => start_poll(hwnd),
                ID_I5 | ID_I10 | ID_I30 | ID_I60 => {
                    a.interval = match wp & 0xFFFF { ID_I5 => 5, ID_I10 => 10, ID_I30 => 30, _ => 60 };
                    KillTimer(hwnd, T_POLL);
                    SetTimer(hwnd, T_POLL, a.interval * 1000, null());
                }
                ID_DOCK => { a.dock = !a.dock; position(a); }
                ID_AUTO => toggle_autostart(),
                ID_EXIT => { DestroyWindow(hwnd); }
                _ => {}
            }
            0
        }
        0x0002 => {                                     // WM_DESTROY
            KillTimer(hwnd, T_POLL);
            KillTimer(hwnd, T_TOP);
            Shell_NotifyIconW(NIM_DELETE, &mut a.nid);
            PostQuitMessage(0);
            0
        }
        _ => DefWindowProcW(hwnd, msg, wp, lp),
    }
}

const HKEY_CURRENT_USER_VAL: usize = 0x8000_0001;
const KEY_SET_VALUE: u32 = 0x0002;
const KEY_QUERY_VALUE: u32 = 0x0001;
const REG_SZ: u32 = 1;

unsafe fn autostart_enabled() -> bool {
    let mut k: HANDLE = null_mut();
    let path = wide("Software\\Microsoft\\Windows\\CurrentVersion\\Run");
    if RegOpenKeyExW(HKEY_CURRENT_USER_VAL, path.as_ptr(), 0, KEY_QUERY_VALUE, &mut k) != 0 { return false; }
    let mut size = 0u32;
    let rc = RegQueryValueExW(k, wide("MchoseTrayLite").as_ptr(), null_mut(), null_mut(), null_mut(), &mut size);
    RegCloseKey(k);
    rc == 0 && size > 0
}

unsafe fn toggle_autostart() {
    // Straight to HKCU\...\Run, same value name as the C# build so the two can take turns.
    let mut k: HANDLE = null_mut();
    let path = wide("Software\\Microsoft\\Windows\\CurrentVersion\\Run");
    if RegCreateKeyExW(HKEY_CURRENT_USER_VAL, path.as_ptr(), 0, null_mut(), 0, KEY_SET_VALUE | KEY_QUERY_VALUE, null_mut(), &mut k, null_mut()) != 0 { return; }
    let name = wide("MchoseTrayLite");
    if autostart_enabled() {
        RegDeleteValueW(k, name.as_ptr());
    } else {
        let exe = wide(&format!("{}\\MchoseNativeRs.exe", exe_dir()));
        let bytes = (exe.len() * 2) as u32;
        RegSetValueExW(k, name.as_ptr(), 0, REG_SZ, exe.as_ptr() as *const u8, bytes);
    }
    RegCloseKey(k);
}

fn main() {
    unsafe {
        SetProcessDPIAware();
        let argv: Vec<String> = std::env::args().collect();
        for i in 0..argv.len() {
            if argv[i] == "--demo" {
                if let Some(v) = argv.get(i + 1).and_then(|s| s.parse::<i32>().ok()) {
                    DEMO_LEVEL.store(v.clamp(0, 100), Ordering::SeqCst);
                    DEMO.store(true, Ordering::SeqCst);
                }
            } else if argv[i] == "--autostart" {
                toggle_autostart();
                std::process::exit(0);
            }
        }
        let mut app = Box::new(APP {
            hwnd: null_mut(),
            nid: std::mem::zeroed(),
            menu: null_mut(),
            gp: 0,
            targets: Vec::new(),
            got_targets: false,
            dock: true,
            have: false,
            level: -1,
            low: false,
            charging: false,
            surface: argb(16, 16, 16),
            interval: 10,
            icon: null_mut(),
            icon_key: String::new(),
            tip: String::new(),
            last_log: String::new(),
            menu_open: false,
        });
        let gi = GpStartupInput { version: 1, callback: null(), suppress_bg: 0, suppress_ext: 0 };
        if GdiplusStartup(&mut app.gp, &gi, null_mut()) != 0 { std::process::exit(1); }
        APP = &mut *app;

        restore(&mut app);
        let inst = GetModuleHandleW(null());
        let cls = wide("MchoseNativeRust");
        let wc = WNDCLASSEXW {
            cb: std::mem::size_of::<WNDCLASSEXW>() as u32,
            style: 0,
            wndproc: wndproc as *const () as usize,
            cls_extra: 0,
            wnd_extra: 0,
            inst,
            icon: null_mut(),
            cursor: 0,
            background: 0,
            menu: null(),
            class: cls.as_ptr(),
            icon_sm: null_mut(),
        };
        RegisterClassExW(&wc);
        let hwnd = CreateWindowExW(
            WS_EX_TOPMOST | WS_EX_NOACTIVATE | WS_EX_TOOLWINDOW,
            cls.as_ptr(), wide("").as_ptr(), WS_POPUP, 0, 0, OW, OH,
            null_mut(), null_mut(), inst, null_mut(),
        );
        if hwnd.is_null() { std::process::exit(2); }
        app.hwnd = hwnd;

        app.nid.cb = std::mem::size_of::<NID>() as u32;
        app.nid.hwnd = hwnd;
        app.nid.id = 1;
        app.nid.flags = NIF_MESSAGE | NIF_ICON | NIF_TIP;
        app.nid.callback = WM_TRAY;
        app.icon = render_icon(if app.have { app.level } else { -1 }, app.low, app.charging);
        app.nid.icon = app.icon;
        let tip = wide("MCHOSE 电量读取中");
        app.nid.tip[..tip.len()].copy_from_slice(&tip);
        Shell_NotifyIconW(NIM_ADD, &mut app.nid);
        app.nid.version = NOTIFYICON_VERSION_4;
        Shell_NotifyIconW(NIM_SETVERSION, &mut app.nid);

        position(&mut app);
        build_menu(&mut app);
        SetTimer(hwnd, T_POLL, 50, null());
        SetTimer(hwnd, T_TOP, 250, null());

        let mut msg: MSG = std::mem::zeroed();
        while GetMessageW(&mut msg, null_mut(), 0, 0) > 0 {
            TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }
        if !app.menu.is_null() { DestroyMenu(app.menu); }
        if !app.icon.is_null() { DestroyIcon(app.icon); }
        GdiplusShutdown(app.gp);
    }
}


















