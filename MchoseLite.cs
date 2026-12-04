using System;
using System.Drawing;
using System.Drawing.Text;
using System.Runtime.InteropServices;
using System.Text;
using System.Threading;
using System.Windows.Forms;
using Microsoft.Win32;

namespace MchoseLite {

    // Hand unused pages back to the OS. Nothing else here allocates much, so this is the difference
    // between "18 MB in Task Manager" and "1 MB", even though the commit charge stays the same.
    static class Mem {
        [DllImport("psapi.dll")] static extern bool EmptyWorkingSet(IntPtr h);
        [DllImport("kernel32.dll")] static extern IntPtr GetCurrentProcess();

        public static void Trim() {
            try { EmptyWorkingSet(GetCurrentProcess()); } catch { }
        }
    }
    static class Hid {
        [DllImport("hid.dll")] static extern void HidD_GetHidGuid(out Guid guid);
        [DllImport("setupapi.dll", SetLastError = true)] static extern IntPtr SetupDiGetClassDevs(ref Guid guid, IntPtr enumerator, IntPtr hwnd, uint flags);
        [DllImport("setupapi.dll", SetLastError = true)] static extern bool SetupDiEnumDeviceInterfaces(IntPtr set, IntPtr data, ref Guid guid, uint index, ref InterfaceData detail);
        [DllImport("setupapi.dll", CharSet = CharSet.Unicode, SetLastError = true)] static extern bool SetupDiGetDeviceInterfaceDetail(IntPtr set, ref InterfaceData data, IntPtr detail, int size, out int required, IntPtr info);
        [DllImport("setupapi.dll")] static extern bool SetupDiDestroyDeviceInfoList(IntPtr set);
        [DllImport("kernel32.dll", CharSet = CharSet.Unicode, SetLastError = true)] static extern IntPtr CreateFile(string path, uint access, uint share, IntPtr security, uint disposition, uint flags, IntPtr template);
        [DllImport("kernel32.dll")] static extern bool CloseHandle(IntPtr h);
        [DllImport("hid.dll")] static extern bool HidD_GetAttributes(IntPtr f, ref Attributes a);
        [DllImport("hid.dll")] static extern bool HidD_GetPreparsedData(IntPtr f, out IntPtr p);
        [DllImport("hid.dll")] static extern bool HidD_FreePreparsedData(IntPtr p);
        [DllImport("hid.dll")] static extern int HidP_GetCaps(IntPtr p, out Caps caps);
        [DllImport("hid.dll")] static extern bool HidD_GetProductString(IntPtr f, byte[] buffer, int length);
        [DllImport("hid.dll", SetLastError = true)] static extern bool HidD_SetFeature(IntPtr f, byte[] buffer, int length);
        [DllImport("hid.dll", SetLastError = true)] static extern bool HidD_GetFeature(IntPtr f, byte[] buffer, int length);

        [StructLayout(LayoutKind.Sequential)] struct InterfaceData { public int Size; public Guid ClassGuid; public int Flags; public IntPtr Reserved; }
        [StructLayout(LayoutKind.Sequential)] struct Attributes { public int Size; public ushort Vid, Pid, Version; }
        [StructLayout(LayoutKind.Explicit, Size = 64)] struct Caps {
            [FieldOffset(0)] public ushort Usage; [FieldOffset(2)] public ushort Page;
            [FieldOffset(4)] public ushort InputLength; [FieldOffset(6)] public ushort OutputLength;
            [FieldOffset(8)] public ushort FeatureLength;
        }

        public sealed class Target { public string Path, Name; public int Vid, Pid; public ushort Page; }
        static readonly IntPtr INVALID = new IntPtr(-1);

        // Only the classic mouse configuration collection: VID MCHOSE, usage page 0xFF01/0xFF0B.
        static bool Wanted(ushort page) { return page == 0xFF01 || page == 0xFF0B; }

        public static System.Collections.Generic.List<Target> FindAll() {
            var found = new System.Collections.Generic.List<Target>();
            Guid guid; HidD_GetHidGuid(out guid);
            IntPtr set = SetupDiGetClassDevs(ref guid, IntPtr.Zero, IntPtr.Zero, 18);
            if (set == INVALID) throw new InvalidOperationException("枚举 HID 失败");
            try {
                for (uint i = 0; ; i++) {
                    InterfaceData data = new InterfaceData();
                    data.Size = Marshal.SizeOf(typeof(InterfaceData));
                    if (!SetupDiEnumDeviceInterfaces(set, IntPtr.Zero, ref guid, i, ref data)) break;
                    int needed;
                    SetupDiGetDeviceInterfaceDetail(set, ref data, IntPtr.Zero, 0, out needed, IntPtr.Zero);
                    if (needed < 8) continue;
                    IntPtr detail = Marshal.AllocHGlobal(needed);
                    try {
                        Marshal.WriteInt32(detail, IntPtr.Size == 8 ? 8 : 6);
                        if (!SetupDiGetDeviceInterfaceDetail(set, ref data, detail, needed, out needed, IntPtr.Zero)) continue;
                        string path = Marshal.PtrToStringUni(IntPtr.Add(detail, 4));
                        IntPtr h = CreateFile(path, 0, 3, IntPtr.Zero, 3, 0, IntPtr.Zero);
                        if (h == INVALID) continue;
                        try {
                            Attributes a = new Attributes(); a.Size = Marshal.SizeOf(typeof(Attributes));
                            if (!HidD_GetAttributes(h, ref a) || (a.Vid != 0x3837 && a.Vid != 0x5253)) continue;
                            IntPtr pp;
                            if (!HidD_GetPreparsedData(h, out pp)) continue;
                            Caps caps;
                            int st;
                            try { st = HidP_GetCaps(pp, out caps); } finally { HidD_FreePreparsedData(pp); }
                            if (st != 0x110000 || !Wanted(caps.Page) || caps.FeatureLength < 21) continue;
                            byte[] nb = new byte[256];
                            string name = HidD_GetProductString(h, nb, nb.Length)
                                ? System.Text.Encoding.Unicode.GetString(nb).TrimEnd('\0') : "MCHOSE";
                            found.Add(new Target { Path = path, Name = name, Vid = a.Vid, Pid = a.Pid, Page = caps.Page });
                        } finally { CloseHandle(h); }
                    } finally { Marshal.FreeHGlobal(detail); }
                }
            } finally { SetupDiDestroyDeviceInfoList(set); }
            if (found.Count == 0) throw new InvalidOperationException("未找到 MCHOSE 接收器");
            // usage page 0xFF01 answers queries; 0xFF0B is listed first by SetupAPI but rejects them.
            found.Sort(delegate(Target x, Target y) {
                return x.Page == y.Page ? 0 : x.Page == 0xFF01 ? -1 : 1;
            });
            return found;
        }

        public static byte[] Request() {
            byte[] b = new byte[21];
            b[0] = 0x11; b[1] = 0xF9;
            for (int i = 2; i < b.Length; i++) b[i] = 0xFF;
            return b;
        }

        // Parses the classic reply: 0x11 0xF9 then inverted payload.
        public static string Query(Target t, out int battery, out string state, out string mode) {
            battery = -1; state = "未知"; mode = "";
            IntPtr h = CreateFile(t.Path, 0, 3, IntPtr.Zero, 3, 0, IntPtr.Zero);
            if (h == INVALID) throw new InvalidOperationException("打开设备失败 err=" + Marshal.GetLastWin32Error());
            try {
                string error = "未收到应答";
                // The dongle only answers while the mouse is awake: retry long enough to catch it.
                for (int attempt = 0; attempt < 7; attempt++) {
                    byte[] req = Request();
                    if (!HidD_SetFeature(h, req, req.Length)) { error = "发送失败 err=" + Marshal.GetLastWin32Error(); Thread.Sleep(160); continue; }
                    Thread.Sleep(90);
                    byte[] resp = new byte[21];
                    resp[0] = 0x11;
                    if (!HidD_GetFeature(h, resp, resp.Length)) { error = "读取失败 err=" + Marshal.GetLastWin32Error(); Thread.Sleep(160); continue; }
                    if (resp[1] != 0xF9) { error = "应答标识不符"; Thread.Sleep(120); continue; }
                    byte[] d = new byte[resp.Length - 2];
                    for (int i = 0; i < d.Length; i++) d[i] = (byte)(resp[i + 2] ^ 255);
                    int vid = d[0] | d[1] << 8;
                    if (vid != 0x3837 && vid != 0x5253) { error = "身份无效"; Thread.Sleep(120); continue; }
                    if (d[9] > 100) { error = "电量越界"; Thread.Sleep(120); continue; }
                    battery = d[9];
                    int m = d[8] & 7;
                    bool linked = (d[8] & 8) != 0;
                    int chg = d[10];
                    mode = m == 0 ? "USB" : m == 1 ? "2.4G" : m == 2 ? "蓝牙" : "模式" + m;
                    state = !linked ? "未连接" : chg == 1 ? "充电中" : chg == 2 ? "充满" : "电池供电";
                    return null;
                }
                return error;
            } finally { CloseHandle(h); }
        }
    }

// The readout itself: a mouse-shaped outline whose interior fills up like a battery. No digits.
// The readout: a mouse outline that fills up like a battery. Painted straight onto a plain opaque
// window coloured like the taskbar strip behind it (per-pixel-alpha layered windows never compose here).
    sealed class Overlay : Form {
        [StructLayout(LayoutKind.Sequential)] struct RECT { public int Left, Top, Right, Bottom; }
        [DllImport("user32.dll", CharSet = CharSet.Unicode)] static extern IntPtr FindWindow(string cls, string title);
        [DllImport("user32.dll", CharSet = CharSet.Unicode)] static extern IntPtr FindWindowEx(IntPtr parent, IntPtr after, string cls, string title);
        [DllImport("user32.dll")] static extern bool GetWindowRect(IntPtr hwnd, out RECT rect);
        [DllImport("user32.dll")] static extern bool SetProcessDPIAware();
        [DllImport("user32.dll")] static extern bool SetWindowPos(IntPtr h, IntPtr after, int x, int y, int cx, int cy, uint flags);
        [DllImport("user32.dll")] static extern IntPtr GetWindow(IntPtr h, uint cmd);
        [DllImport("user32.dll")] static extern bool IsWindowVisible(IntPtr h);
        public static void ConfigureDpi() { try { SetProcessDPIAware(); } catch { } }

        int level = -1;
        bool low, charging;
        Color surface = Color.FromArgb(32, 32, 32);
        public bool OnTaskbar = true;

        public Overlay() {
            FormBorderStyle = FormBorderStyle.None;
            ShowInTaskbar = false;
            TopMost = true;
            StartPosition = FormStartPosition.Manual;
            ClientSize = new Size(26, 34);
        }

        protected override bool ShowWithoutActivation { get { return true; } }

        protected override CreateParams CreateParams {
            get {
                CreateParams cp = base.CreateParams;
                cp.ExStyle |= 0x08000000; // WS_EX_NOACTIVATE
                cp.ExStyle |= 0x00000080; // WS_EX_TOOLWINDOW
                return cp;
            }
        }

        // Explorer raises the taskbar into the topmost band whenever it is clicked, which buries this
        // window. Re-assert the topmost slot once a second so the glyph survives taskbar interaction.
        public void KeepTop() {
            if (!Visible) return;
            // GW_HWNDPREV = the window just above us in z-order. Zero means nobody is above us.
            IntPtr above = GetWindow(Handle, 3);
            if (above == IntPtr.Zero) return;
            if (!IsWindowVisible(above)) return;
            RECT r;
            if (!GetWindowRect(above, out r)) return;
            if (r.Right <= Left || r.Left >= Right || r.Bottom <= Top || r.Top >= Bottom) return;
            SetWindowPos(Handle, new IntPtr(-1), 0, 0, 0, 0, 0x0001 | 0x0002 | 0x0010);
        }
        public void Set(int level, bool low, bool charging) {
            bool changed = this.level != level || this.low != low || this.charging != charging;
            this.level = level; this.low = low; this.charging = charging;
            if (changed) Redraw();
            if (!Visible) { Show(); Update(); }
        }

        // Painted as the form's own background image: a child control is not reliably composited here.
        string faceKey;

        void Redraw() {
            // A poll that reports the same level must not allocate a new bitmap ten times a minute.
            string key = level + "|" + (low ? 1 : 0) + "|" + (charging ? 1 : 0) + "|" + surface.ToArgb()
                       + "|" + ClientSize.Width + "x" + ClientSize.Height;
            if (key == faceKey && BackgroundImage != null) return;
            faceKey = key;
            Image old = BackgroundImage;
            BackColor = surface;
            BackgroundImageLayout = ImageLayout.None;
            BackgroundImage = Glyph.Render(ClientSize.Width, ClientSize.Height, level, low, charging, surface);
            if (old != null) old.Dispose();
            try { Tray.Log("face " + ClientSize.Width + "x" + ClientSize.Height + " level=" + level + " surface=" + surface.R); }
            catch { }
        }

        // Match the strip behind us: sample a patch of it, then paint ourselves that colour.
        public void Place(bool resample) {
            Rectangle wa = Screen.PrimaryScreen.WorkingArea;
            Point next = Point.Empty;
            bool found = false;

            IntPtr bar = FindWindow("Shell_TrayWnd", null);
            if (bar != IntPtr.Zero) {
                IntPtr notify = FindWindowEx(bar, IntPtr.Zero, "TrayNotifyWnd", null);
                RECT nr;
                if (notify != IntPtr.Zero && GetWindowRect(notify, out nr) && nr.Right > nr.Left && OnTaskbar) {
                    int height = Math.Max(nr.Bottom - nr.Top, 40);
                    next = new Point(nr.Left - Width - 10, nr.Top + (height - Height) / 2);
                    found = true;
                }
                if (!found && OnTaskbar) {
                    RECT br;
                    if (GetWindowRect(bar, out br) && br.Bottom > br.Top && br.Right > br.Left) {
                        int height = br.Bottom - br.Top;
                        next = new Point(br.Right - Width - 24, br.Top + (height - Height) / 2);
                        found = true;
                    }
                }
            }
            if (!found) next = new Point(wa.Right - Width - 10, wa.Bottom - Height - 2);

            bool moved = Location != next;
            if (moved) Location = next;
            // the sample strip sits far to the left of the window, so no hide/show dance is needed
            if (resample || moved) {
                surface = Sample(next);
                // a capture coming back blank-white means we cannot read the strip: fall back to the theme
                if (surface.R > 200 && surface.G > 200 && surface.B > 200)
                    surface = Tray.DarkTaskbar() ? Color.FromArgb(16, 16, 16) : Color.FromArgb(243, 243, 243);
                Tray.Log("surface " + surface.R + "," + surface.G + "," + surface.B + " at " + next.X + "," + next.Y);
            }
            if (moved || resample) SetWindowPos(Handle, new IntPtr(-1), 0, 0, 0, 0, 0x0003 | 0x0010);
            if (!Visible) Show();
            Redraw();
            if (moved || resample) Update();
            Tray.Log("shown=" + Visible + " bounds=" + Bounds);
        }

        // Average a wide empty strip to the left of our rectangle: that colour is what the box must
        // be painted with so that only the outline shows.
        static Color Sample(Point at) {
            var point = new Point(Math.Max(at.X - 190, 40), at.Y + 11);
            try {
                using (var bmp = new Bitmap(160, 12)) {
                    using (Graphics g = Graphics.FromImage(bmp))
                        g.CopyFromScreen(point.X, point.Y, 0, 0, new Size(160, 12));
                    // Read the pixels in one shot: GetPixel would cost 1920 marshalled GDI+ calls here.
                    var data = bmp.LockBits(new Rectangle(0, 0, 160, 12),
                        System.Drawing.Imaging.ImageLockMode.ReadOnly,
                        System.Drawing.Imaging.PixelFormat.Format32bppArgb);
                    long r = 0, gr = 0, b = 0;
                    try {
                        int stride = data.Stride;
                        IntPtr start = data.Scan0;
                        if (stride < 0) start = new IntPtr(start.ToInt64() + (long)stride * 11);
                        var row = new byte[Math.Abs(stride)];
                        for (int y = 0; y < 12; y++) {
                            Marshal.Copy(new IntPtr(start.ToInt64() + (long)y * stride), row, 0, row.Length);
                            for (int x = 0; x < 160; x++) {
                                int i = x * 4;
                                b += row[i]; gr += row[i + 1]; r += row[i + 2];
                            }
                        }
                    } finally { bmp.UnlockBits(data); }
                    int n = 160 * 12;
                    return Color.FromArgb((int)(r / n), (int)(gr / n), (int)(b / n));
                }
            } catch { return Color.FromArgb(32, 32, 32); }
        }
    }

    static class Glyph {
        public static Bitmap Render(int w, int h, int level, bool low, bool charging, Color surface) {
            var bmp = new Bitmap(Math.Max(w, 1), Math.Max(h, 1));
            using (Graphics g = Graphics.FromImage(bmp))
                Draw(g, w, h, level, low, charging, surface);
            return bmp;
        }

        // A Magic-Mouse-like dome: a rounded rectangle whose crown is much flatter than a pill's,
        // which is the shape that still reads as a mouse at 26x34 without any inner detail.
        public static System.Drawing.Drawing2D.GraphicsPath Body(float w, float h, float pad) {
            float bw = w - 2 * pad, bh = h - 2 * pad;
            float r = Math.Min(bw, bh) * 0.36f;
            return Rounded(pad, pad, bw, bh, r);
        }

        // level < 0 means "no reading": the outline alone is drawn, nothing filled in.
        // Apple-ish visual language: one hairline stroke, a quiet interior, a single soft notch at the
        // top, and a fill that reads as a level instead of a progress bar. No glow, no double border.
        public static void Draw(Graphics g, int w, int h, int level, bool low, bool charging, Color surface) {
            g.SmoothingMode = System.Drawing.Drawing2D.SmoothingMode.AntiAlias;
            g.PixelOffsetMode = System.Drawing.Drawing2D.PixelOffsetMode.HighQuality;
            g.Clear(surface);
            float fw = w, fh = h;
            float pad = Math.Max(2.2f, Math.Min(w, h) * 0.14f);
            float stroke = Math.Max(1f, Math.Min(w, h) / 22f);
            float bw = fw - 2 * pad, bh = fh - 2 * pad;
            if (bw < 7 || bh < 13) return;

            using (var body = Body(fw, fh, pad)) {
                int lv = Math.Max(0, Math.Min(100, level < 0 ? 0 : level));
                if (level >= 0) {
                    // The fill sits flush with the shell, the way a liquid level reads: no gap, no bar.
                    float inset = 1.0f;
                    float ix = pad + inset, iw = bw - 2 * inset;
                    float it = pad + inset, ih = bh - 2 * inset;
                    float fillH = charging ? ih : ih * lv / 100f;
                    // Apple never shows an empty shell for a critical charge: keep a red core.
                    if (low && fillH < ih * 0.26f) fillH = ih * 0.26f;
                    if (fillH > 0.5f && iw > 1) {
                        Color top = low ? Color.FromArgb(255, 99, 92)
                                   : charging ? Color.FromArgb(108, 224, 160)
                                   : Color.FromArgb(255, 255, 255);
                        Color bottom = low ? Color.FromArgb(224, 44, 42)
                                      : charging ? Color.FromArgb(44, 196, 86)
                                      : Color.FromArgb(206, 206, 206);
                        float y0 = it + ih - fillH;
                        Region prev = g.Clip;
                        g.SetClip(body, System.Drawing.Drawing2D.CombineMode.Intersect);
                        using (var rrect = Rounded(ix, y0, iw, fillH, 2.6f))
                        using (var grad = new System.Drawing.Drawing2D.LinearGradientBrush(
                                   new RectangleF(ix, y0, iw, Math.Max(fillH, 2f)), top, bottom, 90f))
                            g.FillPath(grad, rrect);
                        g.Clip = prev;
                    }
                }
                // One hairline seam from the crown down through the top third: that is what makes the
                // silhouette read as a mouse rather than a battery, at every charge level.
                using (var notch = new Pen(surface, 1.25f))
                    g.DrawLine(notch, fw / 2f, pad + 0.3f, fw / 2f, pad + 9.2f);
                using (var outline = new Pen(Color.FromArgb(248, 248, 248), stroke))
                    g.DrawPath(outline, body);
            }
        }
        static System.Drawing.Drawing2D.GraphicsPath Rounded(float x, float y, float w, float h, float r) {
            float d = Math.Min(r, Math.Min(w, h) / 2f);
            var p = new System.Drawing.Drawing2D.GraphicsPath();
            p.AddArc(x, y, d * 2, d * 2, 180, 90);
            p.AddArc(x + w - d * 2, y, d * 2, d * 2, 270, 90);
            p.AddArc(x + w - d * 2, y + h - d * 2, d * 2, d * 2, 0, 90);
            p.AddArc(x, y + h - d * 2, d * 2, d * 2, 90, 90);
            p.CloseFigure();
            return p;
        }
    }
    // Preview-only wrapper so a bitmap of the glyph can be rendered off screen.
    sealed class Gauge : Control {
        public int Level = -1;
        public bool Low, Charging;
        public Color Surface = Color.FromArgb(32, 32, 32);

        public Gauge() {
        }

        public void Update(int level, bool low, bool charging, Color surface) {
            Level = level; Low = low; Charging = charging; Surface = surface; BackColor = surface;
            Invalidate();
            if (IsHandleCreated) Refresh();
        }

        protected override void OnPaint(PaintEventArgs e) {
            Glyph.Draw(e.Graphics, Width, Height, Level, Low, Charging, Surface);
        }
    }
    sealed class Tray : ApplicationContext {
        [DllImport("user32.dll")] static extern bool DestroyIcon(IntPtr icon);
        [DllImport("user32.dll")] static extern IntPtr GetForegroundWindow();
        [DllImport("user32.dll")] static extern uint GetWindowThreadProcessId(IntPtr h, out uint pid);
        [DllImport("user32.dll", CharSet = CharSet.Unicode)] static extern int GetClassName(IntPtr h, StringBuilder sb, int max);
        [DllImport("user32.dll")] static extern bool GetWindowRect(IntPtr h, out FSRECT r);
        [StructLayout(LayoutKind.Sequential)] struct FSRECT { public int Left, Top, Right, Bottom; }

        // A fullscreen app (game, video, presentation) owns the whole monitor: stay out of its way.
        static bool FullscreenActive() {
            IntPtr fg = GetForegroundWindow();
            if (fg == IntPtr.Zero) return false;
            uint pid; GetWindowThreadProcessId(fg, out pid);
            if (pid == (uint)System.Diagnostics.Process.GetCurrentProcess().Id) return false;
            var sb = new StringBuilder(96);
            GetClassName(fg, sb, 96);
            string cls = sb.ToString();
            if (cls == "Progman" || cls == "WorkerW" || cls == "Shell_TrayWnd" || cls == "Windows.UI.Core.CoreWindow")
                return false;
            FSRECT r;
            if (!GetWindowRect(fg, out r)) return false;
            Screen s = Screen.FromHandle(fg);
            return r.Left <= s.Bounds.Left && r.Top <= s.Bounds.Top
                && r.Right >= s.Bounds.Right && r.Bottom >= s.Bounds.Bottom;
        }

        readonly NotifyIcon icon = new NotifyIcon();
        readonly Overlay overlay = new Overlay();
        readonly System.Windows.Forms.Timer timer = new System.Windows.Forms.Timer();
        readonly System.Windows.Forms.Timer topTimer = new System.Windows.Forms.Timer();
        readonly ToolStripMenuItem status = new ToolStripMenuItem("读取中…") { Enabled = false };
        int intervalSeconds = 10;
        public static int DemoLevel = -1;

        public Tray() {
            var menu = BuildMenu();
            icon.ContextMenuStrip = menu;
            icon.Visible = true;
            icon.DoubleClick += delegate { Refresh(null); };
            overlay.ContextMenuStrip = menu;
            overlay.DoubleClick += delegate { Refresh(null); };
            overlay.Show();
            overlay.Place(true);
            Log("overlay at " + overlay.Location.X + "," + overlay.Location.Y + " hwnd=0x" + overlay.Handle.ToString("X") + " hc=" + overlay.IsHandleCreated);
            RestoreLast();
            worker = new Thread(WorkerLoop);
            worker.IsBackground = true;
            worker.Name = "mchose-poll";
            worker.Start();
            timer.Interval = 50;   // first poll almost immediately
            timer.Tick += OnTick;
            topTimer.Interval = 250;
            bool lastFullscreen = false;
            topTimer.Tick += delegate {
                bool fs = FullscreenActive();
                if (fs != lastFullscreen) {
                    lastFullscreen = fs;
                    Log("fullscreen=" + fs);
                }
                if (fs) {
                    if (overlay.Visible) overlay.Hide();
                } else if (!overlay.Visible) {
                    overlay.Place(false);
                } else {
                    overlay.KeepTop();
                }
            };
            topTimer.Start();
            timer.Start();
        }

        bool firstTick = true;

        void OnTick(object s, EventArgs e) {
            if (firstTick) { firstTick = false; timer.Interval = intervalSeconds * 1000; }
            Refresh(null);
        }

        ContextMenuStrip BuildMenu() {
            var menu = new ContextMenuStrip();
            status.Font = new Font(status.Font, FontStyle.Bold);
            menu.Items.Add(status);
            menu.Items.Add(new ToolStripSeparator());
            menu.Items.Add(new ToolStripMenuItem("立即刷新", null, delegate { Refresh(null); }));
            var iv = new ToolStripMenuItem("刷新间隔");
            foreach (int s in new[] { 5, 10, 30, 60 }) {
                int sec = s;
                var item = new ToolStripMenuItem(sec + " 秒") { Checked = sec == intervalSeconds };
                item.Click += delegate {
                    intervalSeconds = sec;
                    foreach (ToolStripItem o in iv.DropDownItems) ((ToolStripMenuItem)o).Checked = false;
                    item.Checked = true;
                    timer.Interval = intervalSeconds * 1000;
                };
                iv.DropDownItems.Add(item);
            }
            menu.Items.Add(iv);
            var dock = new ToolStripMenuItem("贴到任务栏");
            dock.Checked = overlay.OnTaskbar;
            dock.Click += delegate {
                overlay.OnTaskbar = !overlay.OnTaskbar;
                dock.Checked = overlay.OnTaskbar;
                overlay.Place(true);
            };
            menu.Items.Add(dock);
            menu.Items.Add(new ToolStripMenuItem("开机启动", null, ToggleStartup) { Checked = AutoStart() });
            menu.Items.Add(new ToolStripSeparator());
            menu.Items.Add(new ToolStripMenuItem("退出", null, delegate { ExitThread(); }));
            return menu;
        }

        static bool AutoStart() {
            using (RegistryKey k = Registry.CurrentUser.OpenSubKey(@"Software\Microsoft\Windows\CurrentVersion\Run"))
                return k != null && k.GetValue("MchoseTrayLite") != null;
        }

        void ToggleStartup(object s, EventArgs e) {
            using (RegistryKey k = Registry.CurrentUser.OpenSubKey(@"Software\Microsoft\Windows\CurrentVersion\Run", true)) {
                if (AutoStart()) k.DeleteValue("MchoseTrayLite", false);
                else k.SetValue("MchoseTrayLite", "\"" + Application.ExecutablePath + "\"");
            }
            ((ToolStripMenuItem)s).Checked = AutoStart();
        }

        static readonly string LogFile = System.IO.Path.Combine(
            Environment.GetFolderPath(Environment.SpecialFolder.LocalApplicationData), "MchoseTrayLite", "diagnostic.log");

        static string lastLogged;

        // One line per state change only; falls back next to the exe when AppData is not writable.
        public static void Log(string line) {
            if (line == lastLogged) return;
            lastLogged = line;
            string text = DateTime.Now.ToString("HH:mm:ss ") + line + "\r\n";
            string[] targets = new string[] {
                LogFile,
                System.IO.Path.Combine(AppDomain.CurrentDomain.BaseDirectory, "diagnostic.log")
            };
            foreach (string target in targets) {
                try {
                    System.IO.Directory.CreateDirectory(System.IO.Path.GetDirectoryName(target));
                    System.IO.File.AppendAllText(target, text);
                    return;
                } catch { }
            }
        }

        public static bool DarkTaskbar() {
            using (RegistryKey k = Registry.CurrentUser.OpenSubKey(@"Software\Microsoft\Windows\CurrentVersion\Themes\Personalize"))
                return k == null || !object.Equals(k.GetValue("SystemUsesLightTheme"), 0);
        }

        // Same mouse gauge at tray size: a 16x16 icon, fill level carried by ink colour and height.
        public static Icon Render(int level, bool low, bool charging) {
            using (var bmp = new Bitmap(16, 16)) {
                using (var g = Graphics.FromImage(bmp)) {
                    g.Clear(Color.Transparent);
                    g.SmoothingMode = System.Drawing.Drawing2D.SmoothingMode.AntiAlias;
                    float w = 16f, h = 16f, pad = 1.6f, r = (16f - 2 * 1.6f) / 2f;
                    var body = new System.Drawing.Drawing2D.GraphicsPath();
                    body.AddArc(pad, pad, 2 * r, 2 * r, 180, 180);
                    body.AddLine(w - pad, pad + r, w - pad, h - pad - r);
                    body.AddArc(pad, h - pad - 2 * r, 2 * r, 2 * r, 0, 180);
                    body.AddLine(pad, h - pad - r, pad, pad + r);
                    body.CloseFigure();

                    int lv = Level(level);
                    float inner = h - 2 * pad - 3.2f;
                    float fillH = charging ? inner : inner * lv / 100f;
                    if (low && fillH < inner * 0.2f) fillH = inner * 0.2f;
                    Color ink = low ? Color.FromArgb(235, 72, 72)
                              : charging ? Color.FromArgb(150, 215, 255)
                              : Color.White;
                    Region old = g.Clip;
                    g.SetClip(body, System.Drawing.Drawing2D.CombineMode.Intersect);
                    if (fillH > 0)
                        using (var br = new SolidBrush(ink))
                            g.FillRectangle(br, pad + 1.2f, h - pad - 1.2f - fillH, w - 2 * pad - 2.4f, fillH);
                    g.Clip = old;

                    g.CompositingMode = System.Drawing.Drawing2D.CompositingMode.SourceCopy;
                    using (var cut = new Pen(Color.Transparent, 1f)) {
                        float split = pad + (h - 2 * pad) * 0.34f;
                        g.DrawLine(cut, pad + 0.6f, split, w - pad - 0.6f, split);
                        g.DrawLine(cut, w / 2f, pad + 0.4f, w / 2f, split);
                    }
                    g.CompositingMode = System.Drawing.Drawing2D.CompositingMode.SourceOver;
                    using (var outline = new Pen(Color.White, 1.1f)) g.DrawPath(outline, body);
                    body.Dispose();
                }
                IntPtr hi = bmp.GetHicon();
                try { return (Icon)Icon.FromHandle(hi).Clone(); } finally { DestroyIcon(hi); }
            }
        }

        static int Level(int level) { return Math.Max(0, Math.Min(100, level)); }

        Hid.Target target;
        System.Collections.Generic.List<Hid.Target> candidates;
        int busy;
        int lastLevel = -1;
        bool lastLow, lastCharging, haveReading;
        bool quitting;
        string lastSaved, iconKey;
        readonly AutoResetEvent wake = new AutoResetEvent(false);
        Thread worker;

        // The hid round-trip costs up to a second per candidate, so it must never run on the UI thread:
        // a blocked message pump on this machine leaves the compositor showing an old frame.
        void Refresh(object s) {
            if (Interlocked.Exchange(ref busy, 1) == 1) return;
            wake.Set();
        }

        // One long-lived thread: queueing a work item every poll made the pool spin threads up and down.
        void WorkerLoop() {
            while (true) {
                wake.WaitOne();
                if (quitting) return;
                Report r = Poll();
                try {
                    overlay.BeginInvoke(new MethodInvoker(delegate {
                        try { Apply(r); } finally { Interlocked.Exchange(ref busy, 0); }
                    }));
                } catch {
                    Interlocked.Exchange(ref busy, 0);
                }
            }
        }

        sealed class Report {
            public string Error;
            public int Battery = -1;
            public string State = "", Mode = "", Name = "";
            public bool Ok { get { return Error == null; } }
        }

        Report Poll() {
            var r = new Report();
            if (DemoLevel >= 0) {
                r.Battery = DemoLevel; r.Name = "演示"; r.Mode = "演示"; r.State = "电池供电";
                return r;
            }
            try {
                if (candidates == null) candidates = Hid.FindAll();
                foreach (Hid.Target t in candidates) {
                    int battery; string state, mode;
                    string error = Hid.Query(t, out battery, out state, out mode);
                    if (error == null) {
                        r.Battery = battery; r.State = state; r.Mode = mode; r.Name = t.Name;
                        target = t;
                        return r;
                    }
                    r.Error = error;
                }
                if (r.Error == null) r.Error = "未找到设备";
            } catch (Exception ex) {
                candidates = null;
                r.Error = ex.Message;
            }
            return r;
        }

        void Apply(Report r) {
            if (!r.Ok) {
                status.Text = "读取失败：" + r.Error;
                // keep the last real reading on screen instead of blanking the gauge
                if (!haveReading) { overlay.Set(-1, false, false); SetIcon(-1, false, false); }
                Log("ERR " + r.Error);
                return;
            }
            haveReading = true;
            lastLevel = r.Battery;
            lastLow = r.Battery <= 20;
            lastCharging = r.State == "充电中" || r.State == "充满";
            SetIcon(lastLevel, lastLow, lastCharging);
            overlay.Set(lastLevel, lastLow, lastCharging);
            if (FullscreenActive()) overlay.Hide();
            else overlay.Place(false);
            string tip = r.Name + " · " + r.Battery + "% · " + r.Mode + " · " + r.State;
            icon.Text = tip.Length > 62 ? tip.Substring(0, 62) : tip;
            status.Text = tip;
            Log(tip);
            string stamp = lastLevel + "|" + (lastLow ? 1 : 0) + "|" + (lastCharging ? 1 : 0);
            if (stamp != lastSaved) { lastSaved = stamp; SaveLast(); }
            bool menuOpen = icon.ContextMenuStrip != null && icon.ContextMenuStrip.Visible;
            if (!menuOpen && !FullscreenActive()) Mem.Trim();
        }

        static string LastPath { get { return System.IO.Path.Combine(AppDomain.CurrentDomain.BaseDirectory, "last.txt"); } }

        void SaveLast() {
            try { System.IO.File.WriteAllText(LastPath, lastLevel + "|" + (lastLow ? 1 : 0) + "|" + (lastCharging ? 1 : 0)); }
            catch { }
        }

        void RestoreLast() {
            try {
                if (!System.IO.File.Exists(LastPath)) return;
                string[] f = System.IO.File.ReadAllText(LastPath).Trim().Split('|');
                int lv;
                if (f.Length < 1 || !int.TryParse(f[0], out lv) || lv < 0 || lv > 100) return;
                haveReading = true;
                lastLevel = lv;
                lastLow = f.Length > 1 && f[1] == "1";
                lastCharging = f.Length > 2 && f[2] == "1";
                lastSaved = lastLevel + "|" + (lastLow ? 1 : 0) + "|" + (lastCharging ? 1 : 0);
                SetIcon(lastLevel, lastLow, lastCharging);
                overlay.Set(lastLevel, lastLow, lastCharging);
            } catch { }
        }
        void SetIcon(int level, bool low, bool charging) {
            string key = level + "|" + (low ? 1 : 0) + "|" + (charging ? 1 : 0);
            if (key == iconKey && icon.Icon != null) return;
            iconKey = key;
            Icon old = icon.Icon;
            icon.Icon = Render(level, low, charging);
            if (old != null) old.Dispose();
        }

        protected override void ExitThreadCore() {
            quitting = true;
            wake.Set();
            timer.Stop();
            topTimer.Stop();
            icon.Visible = false;
            icon.Dispose();
            overlay.Close();
            base.ExitThreadCore();
        }
    }

    static class Program {
        static void Preview() {
            string dir = System.IO.Path.Combine(AppDomain.CurrentDomain.BaseDirectory, "preview");
            System.IO.Directory.CreateDirectory(dir);
            foreach (int level in new[] { 8, 45, 78, 100 }) {
                using (Icon ic = Tray.Render(level, level <= 20, false))
                using (Bitmap b = ic.ToBitmap())
                    Save(b, System.IO.Path.Combine(dir, "icon_" + level + ".png"));
            }
            using (Icon ic = Tray.Render(80, false, true))
            using (Bitmap b = ic.ToBitmap())
                Save(b, System.IO.Path.Combine(dir, "icon_charging.png"));
            foreach (int lv in new[] { 8, 45, 78, 100 }) {
                using (Bitmap b = Glyph.Render(26, 34, lv, lv <= 20, false, Color.FromArgb(16, 16, 16)))
                    Save(b, System.IO.Path.Combine(dir, "native_" + lv + ".png"));
            }
            using (Bitmap b = Glyph.Render(26, 34, 80, false, true, Color.FromArgb(16, 16, 16)))
                Save(b, System.IO.Path.Combine(dir, "native_charging.png"));
            using (Bitmap b = Glyph.Render(26, 34, -1, false, false, Color.FromArgb(16, 16, 16)))
                Save(b, System.IO.Path.Combine(dir, "native_unknown.png"));
            using (Icon ic = Tray.Render(-1, false, false))
            using (Bitmap b = ic.ToBitmap())
                Save(b, System.IO.Path.Combine(dir, "icon_unknown.png"));

            using (var host = new Form()) {
                host.FormBorderStyle = FormBorderStyle.None;
                host.ShowInTaskbar = false;
                host.StartPosition = FormStartPosition.Manual;
                host.Location = new Point(-3000, -3000);
                host.Size = new Size(26, 34);
                var gauge = new Gauge();
                gauge.Dock = DockStyle.Fill;
                gauge.Surface = Color.FromArgb(16, 16, 16);
                host.Controls.Add(gauge);
                host.Show();
                foreach (int level in new[] { 8, 45, 78, 100 }) {
                    gauge.Update(level, level <= 20, false, Color.FromArgb(16, 16, 16));
                    using (var bmp = new Bitmap(26, 34)) {
                        gauge.DrawToBitmap(bmp, new Rectangle(0, 0, 26, 34));
                        Save(bmp, System.IO.Path.Combine(dir, "panel_" + level + ".png"));
                    }
                }
                host.Close();
            }
        }

        static void Save(Bitmap b, string path) {
            const int scale = 6;
            using (var big = new Bitmap(b.Width * scale, b.Height * scale)) {
                using (Graphics g = Graphics.FromImage(big)) {
                    g.Clear(Color.FromArgb(16, 16, 16));
                    g.InterpolationMode = System.Drawing.Drawing2D.InterpolationMode.NearestNeighbor;
                    g.PixelOffsetMode = System.Drawing.Drawing2D.PixelOffsetMode.Half;
                    g.DrawImage(b, 0, 0, big.Width, big.Height);
                }
                big.Save(path, System.Drawing.Imaging.ImageFormat.Png);
            }
        }
        [STAThread]
        static void Main(string[] args) {
            Overlay.ConfigureDpi();
            if (args.Length > 0 && args[0] == "--preview") { Preview(); return; }

            // --demo 8 shows the gauge at a forced level (red below 20) without touching the real mouse
            int demo = -1;
            if (args.Length > 1 && args[0] == "--demo") {
                int v;
                if (int.TryParse(args[1], out v)) demo = Math.Max(0, Math.Min(100, v));
            }
            Tray.DemoLevel = demo;
            if (demo >= 0) { Application.EnableVisualStyles(); Application.Run(new Tray()); return; }
            bool created;
            using (new Mutex(true, "Local\\MchoseTrayLite-1", out created)) {
                if (!created) return;
                Application.EnableVisualStyles();
                Application.Run(new Tray());
            }
        }
    }
}
