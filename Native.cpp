// MchoseNative — native Win32 build of MchoseTrayLite.
// Draws the same mouse gauge as the C# version but with no CLR behind it.
#define WIN32_LEAN_AND_MEAN
#define NOMINMAX
#include <windows.h>
#include <objidl.h>
#include <setupapi.h>
#include <hidsdi.h>
#include <hidpi.h>
#include <psapi.h>
#include <shellapi.h>
#include <gdiplus.h>
#include <shlwapi.h>
#include <algorithm>
#include <atomic>
#include <cstdio>
#include <memory>
#include <string>
#include <thread>
#include <vector>
#pragma comment(lib, "setupapi.lib")
#pragma comment(lib, "hid.lib")
#pragma comment(lib, "gdiplus.lib")
#pragma comment(lib, "shlwapi.lib")
#pragma comment(lib, "user32.lib")
#pragma comment(lib, "gdi32.lib")
#pragma comment(lib, "advapi32.lib")
#pragma comment(lib, "psapi.lib")

namespace {

constexpr UINT WM_TRAY = WM_APP + 1;
constexpr UINT WM_DONE = WM_APP + 2;
constexpr UINT_PTR T_POLL = 1, T_TOP = 2;
constexpr UINT ID_REFRESH = 100, ID_I5 = 110, ID_I10 = 111, ID_I30 = 112, ID_I60 = 113,
                ID_DOCK = 120, ID_AUTO = 121, ID_EXIT = 122;
constexpr int OW = 26, OH = 34;

struct Target { std::wstring path, name; USHORT page = 0; };

struct Reading {
    bool ok = false;
    int level = -1;
    bool low = false, charging = false;
    std::wstring name, mode, state, error;
};

struct App {
    HWND hwnd = nullptr;
    NOTIFYICONDATAW nid{};
    HMENU menu = nullptr;
    ULONG_PTR gdip = 0;
    std::vector<Target> targets;
    bool gotTargets = false, dock = true, have = false, low = false, charging = false, menuOpen = false;
    int level = -1, interval = 10;
    COLORREF surface = RGB(16, 16, 16);
    std::wstring lastTip, lastLog;
    HICON trayIcon = nullptr;
    std::wstring iconKey;
    HANDLE wake = nullptr;
    std::atomic<bool> busy{false};
};

App g;

// ---------------------------------------------------------------- helpers

std::wstring ExeDir() {
    wchar_t b[MAX_PATH]{};
    GetModuleFileNameW(nullptr, b, MAX_PATH);
    PathRemoveFileSpecW(b);
    return b;
}

std::string Narrow(const std::wstring& s) {
    if (s.empty()) return {};
    int n = WideCharToMultiByte(CP_UTF8, 0, s.c_str(), (int)s.size(), nullptr, 0, nullptr, nullptr);
    std::string out((size_t)n, '\0');
    WideCharToMultiByte(CP_UTF8, 0, s.c_str(), (int)s.size(), &out[0], n, nullptr, nullptr);
    return out;
}

// One line per distinct event; UTF-8 so any editor reads it.
void Log(const std::wstring& s) {
    if (s == g.lastLog) return;
    g.lastLog = s;
    std::wstring p = ExeDir() + L"\\diagnostic.log";
    HANDLE h = CreateFileW(p.c_str(), FILE_APPEND_DATA, FILE_SHARE_READ | FILE_SHARE_WRITE,
                           nullptr, OPEN_ALWAYS, FILE_ATTRIBUTE_NORMAL, nullptr);
    if (h == INVALID_HANDLE_VALUE) return;
    SYSTEMTIME t{};
    GetLocalTime(&t);
    char head[32];
    int n = wsprintfA(head, "%02u:%02u:%02u ", t.wHour, t.wMinute, t.wSecond);
    std::string line = std::string(head, n) + Narrow(s) + "\r\n";
    DWORD wrote = 0;
    WriteFile(h, line.data(), (DWORD)line.size(), &wrote, nullptr);
    CloseHandle(h);
}

std::wstring LastPath() { return ExeDir() + L"\\last.txt"; }

void SaveLast() {
    std::string s = std::to_string(g.level) + "|" + (g.low ? "1" : "0") + "|" + (g.charging ? "1" : "0");
    HANDLE h = CreateFileW(LastPath().c_str(), GENERIC_WRITE, FILE_SHARE_READ, nullptr,
                           CREATE_ALWAYS, FILE_ATTRIBUTE_NORMAL, nullptr);
    if (h == INVALID_HANDLE_VALUE) return;
    DWORD wrote = 0;
    WriteFile(h, s.data(), (DWORD)s.size(), &wrote, nullptr);
    CloseHandle(h);
}

void RestoreLast() {
    HANDLE h = CreateFileW(LastPath().c_str(), GENERIC_READ, FILE_SHARE_READ, nullptr,
                           OPEN_EXISTING, FILE_ATTRIBUTE_NORMAL, nullptr);
    if (h == INVALID_HANDLE_VALUE) return;
    char buf[64]{};
    DWORD read = 0;
    ReadFile(h, buf, sizeof(buf) - 1, &read, nullptr);
    CloseHandle(h);
    int lv = -1, lo = 0, ch = 0;
    if (sscanf_s(buf, "%d|%d|%d", &lv, &lo, &ch) != 3) return;
    if (lv < 0 || lv > 100) return;
    g.level = lv;
    g.low = lo != 0;
    g.charging = ch != 0;
    g.have = true;
}

// ---------------------------------------------------------------- HID

std::vector<Target> Enumerate() {
    GUID guid{};
    HidD_GetHidGuid(&guid);
    HDEVINFO set = SetupDiGetClassDevsW(&guid, nullptr, nullptr, DIGCF_PRESENT | DIGCF_DEVICEINTERFACE);
    if (set == INVALID_HANDLE_VALUE) throw std::wstring(L"枚举 HID 失败");
    std::vector<Target> out;
    for (DWORD i = 0;; ++i) {
        SP_DEVICE_INTERFACE_DATA di{};
        di.cbSize = sizeof(di);
        if (!SetupDiEnumDeviceInterfaces(set, nullptr, &guid, i, &di)) break;
        DWORD need = 0;
        SetupDiGetDeviceInterfaceDetailW(set, &di, nullptr, 0, &need, nullptr);
        if (!need) continue;
        std::vector<BYTE> buf(need);
        auto det = reinterpret_cast<SP_DEVICE_INTERFACE_DETAIL_DATA_W*>(buf.data());
        det->cbSize = sizeof(*det);
        if (!SetupDiGetDeviceInterfaceDetailW(set, &di, det, need, nullptr, nullptr)) continue;
        HANDLE h = CreateFileW(det->DevicePath, 0, FILE_SHARE_READ | FILE_SHARE_WRITE, nullptr,
                               OPEN_EXISTING, 0, nullptr);
        if (h == INVALID_HANDLE_VALUE) continue;
        bool valid = false;
        HIDD_ATTRIBUTES at{};
        at.Size = sizeof(at);
        HIDP_CAPS caps{};
        if (HidD_GetAttributes(h, &at) && (at.VendorID == 0x3837 || at.VendorID == 0x5253)) {
            PHIDP_PREPARSED_DATA pp = nullptr;
            if (HidD_GetPreparsedData(h, &pp)) {
                HidP_GetCaps(pp, &caps);
                HidD_FreePreparsedData(pp);
                valid = true;
            }
        }
        if (valid && (caps.UsagePage == 0xFF01 || caps.UsagePage == 0xFF0B) &&
            caps.FeatureReportByteLength >= 21) {
            wchar_t name[128]{};
            HidD_GetProductString(h, name, sizeof(name));
            out.push_back({det->DevicePath, name[0] ? std::wstring(name) : std::wstring(L"MCHOSE"),
                           caps.UsagePage});
        }
        CloseHandle(h);
    }
    SetupDiDestroyDeviceInfoList(set);
    // 0xFF01 answers the query; 0xFF0B is enumerated first but rejects it.
    std::stable_sort(out.begin(), out.end(), [](const Target& a, const Target& b) {
        return a.page == 0xFF01 && b.page != 0xFF01;
    });
    if (out.empty()) throw std::wstring(L"未找到 MCHOSE 接收器");
    return out;
}

Reading Query(const Target& t) {
    Reading r;
    HANDLE h = CreateFileW(t.path.c_str(), 0, FILE_SHARE_READ | FILE_SHARE_WRITE, nullptr,
                           OPEN_EXISTING, 0, nullptr);
    if (h == INVALID_HANDLE_VALUE) { r.error = L"打开设备失败"; return r; }
    const wchar_t* err = L"未收到应答";
    for (int n = 0; n < 7; ++n) {
        BYTE req[21];
        req[0] = 0x11; req[1] = 0xF9;
        memset(req + 2, 0xFF, 19);
        if (!HidD_SetFeature(h, req, sizeof(req))) { err = L"发送失败"; Sleep(160); continue; }
        Sleep(90);
        BYTE resp[21]{};
        resp[0] = 0x11;
        if (!HidD_GetFeature(h, resp, sizeof(resp))) { err = L"读取失败"; Sleep(160); continue; }
        if (resp[1] != 0xF9) { err = L"应答标识不符"; continue; }
        BYTE d[19];
        for (int i = 0; i < 19; ++i) d[i] = resp[i + 2] ^ 0xFF;
        int vid = d[0] | (d[1] << 8);
        if ((vid != 0x3837 && vid != 0x5253) || d[9] > 100) { err = L"应答内容无效"; continue; }
        int mode = d[8] & 7, chg = d[10];
        bool linked = (d[8] & 8) != 0;
        r.ok = true;
        r.level = d[9];
        r.low = r.level <= 20;
        r.charging = chg == 1 || chg == 2;
        r.name = t.name;
        r.mode = mode == 0 ? L"USB" : mode == 1 ? L"2.4G" : mode == 2 ? L"蓝牙" : L"模式" + std::to_wstring(mode);
        r.state = !linked ? L"未连接" : chg == 1 ? L"充电中" : chg == 2 ? L"充满" : L"电池供电";
        CloseHandle(h);
        return r;
    }
    CloseHandle(h);
    r.error = err;
    return r;
}

Reading Poll() {
    Reading last;
    try {
        if (!g.gotTargets) { g.targets = Enumerate(); g.gotTargets = true; }
        for (const auto& t : g.targets) {
            last = Query(t);
            if (last.ok) return last;
        }
        if (last.error.empty()) last.error = L"未找到设备";
    } catch (const std::wstring& e) {
        g.gotTargets = false;
        last = Reading{};
        last.error = e;
    }
    return last;
}

// ---------------------------------------------------------------- drawing

using namespace Gdiplus;

void DrawMouse(Graphics& gr, int w, int h, int level, bool low, bool charging, COLORREF surface) {
    gr.SetSmoothingMode(SmoothingModeAntiAlias);
    gr.SetPixelOffsetMode(PixelOffsetModeHighQuality);
    SolidBrush backdrop(Color(255, GetRValue(surface), GetGValue(surface), GetBValue(surface)));
    gr.FillRectangle(&backdrop, 0, 0, w, h);

    const float fw = (float)w, fh = (float)h;
    const float pad = std::max(2.2f, std::min(fw, fh) * 0.14f);
    const float stroke = std::max(1.0f, std::min(fw, fh) / 22.0f);
    const float bw = fw - 2 * pad, bh = fh - 2 * pad;
    if (bw < 7 || bh < 13) return;
    const float radius = std::min(bw, bh) * 0.36f;

    GraphicsPath body;
    body.AddArc(pad, pad, 2 * radius, 2 * radius, 180, 90);
    body.AddArc(pad + bw - 2 * radius, pad, 2 * radius, 2 * radius, 270, 90);
    body.AddArc(pad + bw - 2 * radius, pad + bh - 2 * radius, 2 * radius, 2 * radius, 0, 90);
    body.AddArc(pad, pad + bh - 2 * radius, 2 * radius, 2 * radius, 90, 90);
    body.CloseFigure();

    if (level >= 0) {
        const float inset = 1.0f;
        const float ix = pad + inset, iw = bw - 2 * inset;
        const float it = pad + inset, ih = bh - 2 * inset;
        int lv = level > 100 ? 100 : level;
        float fillH = charging ? ih : ih * lv / 100.0f;
        if (low && fillH < ih * 0.26f) fillH = ih * 0.26f;
        if (fillH > 0.5f && iw > 1) {
            Color top = low ? Color(255, 255, 99, 92) : charging ? Color(255, 108, 224, 160) : Color(255, 255, 255);
            Color bot = low ? Color(255, 224, 44, 42) : charging ? Color(255, 44, 196, 86) : Color(255, 206, 206, 206);
            const float y0 = it + ih - fillH;
            LinearGradientBrush grad(PointF(0, y0), PointF(0, y0 + std::max(fillH, 2.0f)), top, bot);
            Region prev;
            gr.GetClip(&prev);
            gr.SetClip(&body, CombineModeIntersect);
            gr.FillRectangle(&grad, ix, y0, iw, fillH);
            gr.SetClip(&prev);
        }
    }

    // The crown seam is what makes the silhouette read as a mouse instead of a battery.
    Pen seam(Color(255, GetRValue(surface), GetGValue(surface), GetBValue(surface)), 1.25f);
    gr.DrawLine(&seam, fw / 2, pad + 0.3f, fw / 2, pad + 9.2f);
    Pen outline(Color(248, 248, 248), stroke);
    gr.DrawPath(&outline, &body);
}

// Same gauge at tray size, as a real HICON.
HICON RenderIcon(int level, bool low, bool charging) {
    Bitmap bmp(16, 16, PixelFormat32bppARGB);
    {
        Graphics g(&bmp);
        g.SetSmoothingMode(SmoothingModeAntiAlias);
        g.Clear(Color(0, 0, 0, 0));
        const float pad = 1.6f, r = (16.0f - 2 * pad) / 2;
        GraphicsPath body;
        body.AddArc(pad, pad, 2 * r, 2 * r, 180, 180);
        body.AddLine(16 - pad, pad + r, 16 - pad, 16 - pad - r);
        body.AddArc(pad, 16 - pad - 2 * r, 2 * r, 2 * r, 0, 180);
        body.AddLine(pad, 16 - pad - r, pad, pad + r);
        body.CloseFigure();
        int lv = level < 0 ? 0 : (level > 100 ? 100 : level);
        const float inner = 16 - 2 * pad - 3.2f;
        float fillH = charging ? inner : inner * lv / 100.0f;
        if (low && fillH < inner * 0.2f) fillH = inner * 0.2f;
        Color ink = low ? Color(255, 235, 72, 72) : charging ? Color(255, 150, 215, 255) : Color(255, 255, 255, 255);
        Region prev;
        g.GetClip(&prev);
        g.SetClip(&body, CombineModeIntersect);
        if (level >= 0 && fillH > 0) {
            SolidBrush br(ink);
            g.FillRectangle(&br, pad + 1.2f, 16 - pad - 1.2f - fillH, 16 - 2 * pad - 2.4f, fillH);
        }
        g.SetClip(&prev);
        g.SetCompositingMode(CompositingModeSourceCopy);
        Pen cut(Color(0, 0, 0, 0), 1.0f);
        float split = pad + (16 - 2 * pad) * 0.34f;
        g.DrawLine(&cut, pad + 0.6f, split, 16 - pad - 0.6f, split);
        g.DrawLine(&cut, 8.0f, pad + 0.4f, 8.0f, split);
        g.SetCompositingMode(CompositingModeSourceOver);
        Pen outline(Color(255, 255, 255, 255), 1.1f);
        g.DrawPath(&outline, &body);
    }
    HICON out = nullptr;
    bmp.GetHICON(&out);
    return out;
}

// Match the strip behind the window instead of guessing the theme.
COLORREF SampleSurface(int x, int y) {
    HDC screen = GetDC(nullptr);
    if (!screen) return g.surface;
    COLORREF sum = g.surface;
    HDC mem = CreateCompatibleDC(screen);
    HBITMAP bmp = CreateCompatibleBitmap(screen, 160, 12);
    HGDIOBJ old = SelectObject(mem, bmp);
    int sx = x - 190 < 40 ? 40 : x - 190;
    COLORREF total = 0;
    if (BitBlt(mem, 0, 0, 160, 12, screen, sx, y + 11, SRCCOPY)) {
        long r = 0, gr = 0, b = 0;
        for (int yy = 0; yy < 12; ++yy)
            for (int xx = 0; xx < 160; ++xx) {
                COLORREF c = GetPixel(mem, xx, yy);
                b += GetBValue(c); gr += GetGValue(c); r += GetRValue(c);
            }
        const long n = 160 * 12;
        sum = RGB(r / n, gr / n, b / n);
        total = sum;
    }
    SelectObject(mem, old);
    DeleteObject(bmp);
    DeleteDC(mem);
    ReleaseDC(nullptr, screen);
    if (total && GetRValue(total) > 200 && GetGValue(total) > 200 && GetBValue(total) > 200) {
        HKEY k{};
        bool light = false;
        if (RegOpenKeyExW(HKEY_CURRENT_USER, L"Software\\Microsoft\\Windows\\CurrentVersion\\Themes\\Personalize",
                          0, KEY_QUERY_VALUE, &k) == ERROR_SUCCESS) {
            DWORD v = 0, n = sizeof(v), type = 0;
            if (RegQueryValueExW(k, L"SystemUsesLightTheme", nullptr, &type, (BYTE*)&v, &n) == ERROR_SUCCESS)
                light = v != 0;
            RegCloseKey(k);
        }
        return light ? RGB(243, 243, 243) : RGB(16, 16, 16);
    }
    return sum;
}

void Position() {
    if (!g.hwnd) return;
    int x = 0, y = 0;
    bool found = false;
    HWND bar = FindWindowW(L"Shell_TrayWnd", nullptr);
    if (bar && g.dock) {
        HWND notify = FindWindowExW(bar, nullptr, L"TrayNotifyWnd", nullptr);
        RECT nr{};
        if (notify && GetWindowRect(notify, &nr) && nr.right > nr.left) {
            int h = std::max<int>(nr.bottom - nr.top, 40);
            x = nr.left - OW - 10;
            y = nr.top + (h - OH) / 2;
            found = true;
        }
        RECT br{};
        if (!found && GetWindowRect(bar, &br) && br.bottom > br.top) {
            x = br.right - OW - 24;
            y = br.top + (std::max<int>(br.bottom - br.top, 40) - OH) / 2;
            found = true;
        }
    }
    COLORREF old = g.surface;
    if (found) g.surface = SampleSurface(x, y);
    else {
        RECT wa{};
        SystemParametersInfoW(SPI_GETWORKAREA, 0, &wa, 0);
        x = wa.right - OW - 10;
        y = wa.bottom - OH - 2;
        g.surface = SampleSurface(x, y);
    }
    if (g.level < 0 && !g.have) g.surface = old == 0 ? RGB(16, 16, 16) : g.surface;
    SetWindowPos(g.hwnd, HWND_TOPMOST, x, y, OW, OH, SWP_NOACTIVATE | SWP_SHOWWINDOW);
}

void Paint(HWND hwnd) {
    PAINTSTRUCT ps{};
    HDC dc = BeginPaint(hwnd, &ps);
    {
        Graphics gr(dc);
        DrawMouse(gr, OW, OH, g.have ? g.level : -1, g.low, g.charging, g.surface);
    }
    EndPaint(hwnd, &ps);
}

void SetTrayIcon() {
    std::wstring key = std::to_wstring(g.have ? g.level : -1) + L"|" + (g.low ? L"1" : L"0") +
                       L"|" + (g.charging ? L"1" : L"0");
    if (key == g.iconKey && g.trayIcon) return;
    g.iconKey = key;
    HICON fresh = RenderIcon(g.have ? g.level : -1, g.low, g.charging);
    HICON old = g.trayIcon;
    g.trayIcon = fresh;
    if (g.nid.hWnd) {
        g.nid.hIcon = fresh;
        Shell_NotifyIconW(NIM_MODIFY, &g.nid);
    }
    if (old) DestroyIcon(old);
}

void Apply(const Reading& r) {
    if (r.ok) {
        bool changed = !g.have || g.level != r.level || g.low != r.low || g.charging != r.charging;
        g.have = true;
        g.level = r.level;
        g.low = r.low;
        g.charging = r.charging;
        if (changed) SaveLast();
        SetTrayIcon();
        std::wstring tip = r.name + L" · " + std::to_wstring(r.level) + L"% · " + r.mode + L" · " + r.state;
        wcsncpy_s(g.nid.szTip, tip.c_str(), _TRUNCATE);
        Shell_NotifyIconW(NIM_MODIFY, &g.nid);
        Log(tip);
    } else {
        Log(L"ERR " + r.error);
    }
    InvalidateRect(g.hwnd, nullptr, FALSE);
}

void StartPoll(HWND hwnd);

void Worker(HWND hwnd) {
    for (;;) {
        WaitForSingleObject(g.wake, INFINITE);
        Reading r = Poll();
        auto box = new Reading(r);
        if (!PostMessageW(hwnd, WM_DONE, 0, (LPARAM)box)) delete box;
    }
}

void StartPoll(HWND hwnd) {
    bool expected = false;
    if (!g.busy.compare_exchange_strong(expected, true)) return;
    SetEvent(g.wake);
}

bool Fullscreen() {
    HWND fg = GetForegroundWindow();
    if (!fg) return false;
    DWORD pid = 0;
    GetWindowThreadProcessId(fg, &pid);
    if (pid == GetCurrentProcessId()) return false;
    wchar_t cls[96]{};
    GetClassNameW(fg, cls, 96);
    if (!_wcsicmp(cls, L"Progman") || !_wcsicmp(cls, L"WorkerW") ||
        !_wcsicmp(cls, L"Shell_TrayWnd") || !_wcsicmp(cls, L"Windows.UI.Core.CoreWindow"))
        return false;
    if (IsZoomed(fg)) return false;                              // maximized != fullscreen
    if (GetWindowLongW(fg, GWL_STYLE) & WS_CAPTION) return false; // keep the gauge for bordered windows
    RECT r{};
    if (!GetWindowRect(fg, &r)) return false;
    HMONITOR mon = MonitorFromWindow(fg, MONITOR_DEFAULTTONEAREST);
    MONITORINFO mi{};
    mi.cbSize = sizeof(mi);
    if (!GetMonitorInfoW(mon, &mi)) return false;
    return r.left <= mi.rcMonitor.left && r.top <= mi.rcMonitor.top &&
           r.right >= mi.rcMonitor.right && r.bottom >= mi.rcMonitor.bottom;
}

void ToggleAutoStart() {
    HKEY k{};
    if (RegOpenKeyExW(HKEY_CURRENT_USER, L"Software\\Microsoft\\Windows\\CurrentVersion\\Run", 0,
                      KEY_QUERY_VALUE | KEY_SET_VALUE, &k) != ERROR_SUCCESS)
        return;
    if (RegQueryValueExW(k, L"MchoseTrayLite", nullptr, nullptr, nullptr, nullptr) == ERROR_SUCCESS) {
        RegDeleteValueW(k, L"MchoseTrayLite");
    } else {
        wchar_t p[MAX_PATH]{};
        GetModuleFileNameW(nullptr, p, MAX_PATH);
        RegSetValueExW(k, L"MchoseTrayLite", 0, REG_SZ, (const BYTE*)p,
                       (DWORD)((wcslen(p) + 1) * sizeof(wchar_t)));
    }
    RegCloseKey(k);
}

void BuildMenu() {
    if (g.menu) DestroyMenu(g.menu);
    g.menu = CreatePopupMenu();
    AppendMenuW(g.menu, MF_STRING | MF_GRAYED, 0, g.lastTip.empty() ? L"读取中…" : g.lastTip.c_str());
    AppendMenuW(g.menu, MF_SEPARATOR, 0, nullptr);
    AppendMenuW(g.menu, MF_STRING, ID_REFRESH, L"立即刷新");
    AppendMenuW(g.menu, MF_STRING | (g.interval == 5 ? MF_CHECKED : 0), ID_I5, L"刷新间隔 5 秒");
    AppendMenuW(g.menu, MF_STRING | (g.interval == 10 ? MF_CHECKED : 0), ID_I10, L"刷新间隔 10 秒");
    AppendMenuW(g.menu, MF_STRING | (g.interval == 30 ? MF_CHECKED : 0), ID_I30, L"刷新间隔 30 秒");
    AppendMenuW(g.menu, MF_STRING | (g.interval == 60 ? MF_CHECKED : 0), ID_I60, L"刷新间隔 60 秒");
    AppendMenuW(g.menu, MF_SEPARATOR, 0, nullptr);
    AppendMenuW(g.menu, MF_STRING | (g.dock ? MF_CHECKED : 0), ID_DOCK, L"贴到任务栏");
    AppendMenuW(g.menu, MF_STRING, ID_AUTO, L"开机启动");
    AppendMenuW(g.menu, MF_SEPARATOR, 0, nullptr);
    AppendMenuW(g.menu, MF_STRING, ID_EXIT, L"退出");
}

void ShowMenu(POINT p) {
    SetForegroundWindow(g.hwnd);
    g.menuOpen = true;   // TrackPopupMenu runs its own loop, so a poll can land inside it
    TrackPopupMenu(g.menu, TPM_RIGHTBUTTON, p.x, p.y, 0, g.hwnd, nullptr);
    g.menuOpen = false;
    PostMessageW(g.hwnd, WM_NULL, 0, 0);
}

void KeepTop() {
    if (!IsWindowVisible(g.hwnd)) { Position(); return; }
    HWND above = GetWindow(g.hwnd, GW_HWNDPREV);
    if (!above || !IsWindowVisible(above)) return;
    RECT a{}, b{};
    if (!GetWindowRect(above, &a) || !GetWindowRect(g.hwnd, &b)) return;
    if (a.right <= b.left || a.left >= b.right || a.bottom <= b.top || a.top >= b.bottom) return;
    SetWindowPos(g.hwnd, HWND_TOPMOST, 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE);
}

LRESULT CALLBACK WndProc(HWND hwnd, UINT msg, WPARAM wp, LPARAM lp) {
    switch (msg) {
    case WM_PAINT:
        Paint(hwnd);
        return 0;
    case WM_ERASEBKGND:
        return 1;
    case WM_TIMER:
        if (wp == T_POLL) {
            StartPoll(hwnd);
            return 0;
        }
        if (wp == T_TOP) {
            if (Fullscreen()) ShowWindow(hwnd, SW_HIDE);
            else KeepTop();
            return 0;
        }
        return 0;
    case WM_DONE: {
        std::unique_ptr<Reading> r((Reading*)lp);
        g.busy = false;
        Apply(*r);
        // The first poll fires 50 ms after start; from then on honour the interval.
        KillTimer(hwnd, T_POLL);
        SetTimer(hwnd, T_POLL, (UINT)g.interval * 1000, nullptr);
        bool menuOpen = g.menuOpen;
        if (!menuOpen && !Fullscreen()) EmptyWorkingSet(GetCurrentProcess());
        return 0;
    }
    case WM_TRAY:
        if (LOWORD(lp) == WM_RBUTTONUP || LOWORD(lp) == WM_CONTEXTMENU) {
            BuildMenu();
            POINT p{};
            GetCursorPos(&p);
            ShowMenu(p);
        } else if (LOWORD(lp) == WM_LBUTTONDBLCLK) {
            StartPoll(hwnd);
        }
        return 0;
    case WM_COMMAND: {
        UINT id = LOWORD(wp);
        switch (id) {
        case ID_REFRESH: StartPoll(hwnd); break;
        case ID_I5: case ID_I10: case ID_I30: case ID_I60: {
            g.interval = id == ID_I5 ? 5 : id == ID_I10 ? 10 : id == ID_I30 ? 30 : 60;
            KillTimer(hwnd, T_POLL);
            SetTimer(hwnd, T_POLL, (UINT)g.interval * 1000, nullptr);
            break;
        }
        case ID_DOCK: g.dock = !g.dock; Position(); break;
        case ID_AUTO: ToggleAutoStart(); break;
        case ID_EXIT: DestroyWindow(hwnd); break;
        default: break;
        }
        return 0;
    }
    case WM_DESTROY:
        KillTimer(hwnd, T_POLL);
        KillTimer(hwnd, T_TOP);
        Shell_NotifyIconW(NIM_DELETE, &g.nid);
        PostQuitMessage(0);
        return 0;
    }
    return DefWindowProcW(hwnd, msg, wp, lp);
}

}  // namespace

int WINAPI wWinMain(HINSTANCE inst, HINSTANCE, LPWSTR, int) {
    SetProcessDPIAware();
    GdiplusStartupInput gi;
    if (GdiplusStartup(&g.gdip, &gi, nullptr) != Ok) return 1;
    g.wake = CreateEventW(nullptr, FALSE, FALSE, nullptr);

    const wchar_t* cls = L"MchoseNativeOverlay";
    WNDCLASSEXW wc{};
    wc.cbSize = sizeof(wc);
    wc.hInstance = inst;
    wc.lpfnWndProc = WndProc;
    wc.lpszClassName = cls;
    wc.hCursor = LoadCursorW(nullptr, MAKEINTRESOURCEW(32512));
    RegisterClassExW(&wc);

    // WS_POPUP + NOACTIVATE + TOOLWINDOW: a passive readout, not a window the user can focus.
    g.hwnd = CreateWindowExW(WS_EX_TOPMOST | WS_EX_NOACTIVATE | WS_EX_TOOLWINDOW, cls, L"",
                             WS_POPUP, 0, 0, OW, OH, nullptr, nullptr, inst, nullptr);
    if (!g.hwnd) return 2;

    RestoreLast();
    g.nid.cbSize = sizeof(g.nid);
    g.nid.hWnd = g.hwnd;
    g.nid.uID = 1;
    g.nid.uFlags = NIF_MESSAGE | NIF_ICON | NIF_TIP;
    g.nid.uCallbackMessage = WM_TRAY;
    g.trayIcon = RenderIcon(g.have ? g.level : -1, g.low, g.charging);
    g.nid.hIcon = g.trayIcon;
    wcscpy_s(g.nid.szTip, L"MCHOSE 电量读取中");
    Shell_NotifyIconW(NIM_ADD, &g.nid);
    g.nid.uVersion = NOTIFYICON_VERSION_4;
    Shell_NotifyIconW(NIM_SETVERSION, &g.nid);

    Position();
    BuildMenu();
    std::thread worker(Worker, g.hwnd);
    worker.detach();
    SetTimer(g.hwnd, T_POLL, 50, nullptr);
    SetTimer(g.hwnd, T_TOP, 250, nullptr);

    MSG msg{};
    while (GetMessageW(&msg, nullptr, 0, 0) > 0) {
        TranslateMessage(&msg);
        DispatchMessageW(&msg);
    }
    if (g.menu) DestroyMenu(g.menu);
    if (g.trayIcon) DestroyIcon(g.trayIcon);
    GdiplusShutdown(g.gdip);
    return 0;
}


