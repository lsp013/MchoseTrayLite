# MchoseTrayLite

MCHOSE（迈从）无线鼠标电量，常驻显示在 Windows 11 任务栏通知区左侧，形状是一只白色描边的鼠标（26×34）：

- 内部填充高度 = 电量百分比，像液面一样从底部往上满，填充与描边齐平（不是嵌在里面的进度条）
- 低于 20% 时填充变红，即使只剩个位数也保留一小截红色，避免看起来是空的
- 充电中填充为浅绿并画满
- 读不到数据时只画空轮廓，不会假装满电；上次成功读数会存进 `last.txt`，重启后先显示它
- **全屏游戏 / 全屏视频时自动隐藏**，退出全屏自动回来
- 右键菜单：立即刷新 / 刷新间隔 5·10·30·60 秒 / 贴到任务栏 / 开机启动 / 退出
- 托盘图标是同一只鼠标的 16×16 版本，鼠标悬停显示 `MCHOSE A7 · 78% · 2.4G · 电池供电`

视觉细节（向 Apple 的系统图标靠）：
描边 1.15 px 近白色（`#F8F8F8`）的圆角「穹顶」轮廓（圆角 = 短边 36%，比胶囊更像鼠标），顶端一条 1.25 px 的缝隙从颅顶往下穿透三分之一，这就是鼠标按键的分界；内部填充是 90° 线性渐变（正常 `#FFFFFF → #CECECE`，低电量 `#FF635C → #E02C2A`，充电 `#6CE0A0 → #2CC456`），无高光、无双描边、无阴影。

需要看各电量的样子可以跑 `MchoseTrayLite.exe --preview`，会在 `preview\` 生成放大 6 倍的 PNG；`glyph_preview.png` 是并把 8/45/78/100/充电 五种状态拼在一起的对照图。

## 用法

```
MchoseTrayLite.exe              # 常驻
MchoseTrayLite.exe --demo 8     # 强制显示 8%（红色）用于看效果，可同时存在多份
MchoseTrayLite.exe --preview    # 导出图标/面板放大图到 preview\，不常驻
```

单文件 exe，27 KB，无依赖（.NET Framework 4.x 自带），10 秒读一次设备。

## 内存占用

任务管理器里看到的那一列（工作集）稳定在 **1.2–1.7 MB**，私有提交约 17 MB。这 17 MB 是 .NET Framework 的运行时底子（JIT + WinForms + GDI+），改了也降不下去，想再小只能重写成原生 C++ 或 Rust。做到 1.2 MB 的几个动作：

- 每次刷新后（且右键菜单没打开时）调一次 `EmptyWorkingSet`，把刚用过的页面还给系统；不调的话页面会被留在工作集里，一路爬到 18 MB
- 电量没变就不重画窗口、不重设托盘图标——之前每 10 秒都新建一张 `Bitmap` 再丢掉
- 250 ms 的保顶检查先用 `GetWindow(GW_HWNDPREV)` 看自己是不是已经被压住，绝大多数时候直接返回，不再无条件 `SetWindowPos`
- 底色采样从 1920 次 `GetPixel` 换成一次 `LockBits` + `Marshal.Copy`
- 轮询用一条常驻后台线程 + `AutoResetEvent`，不再每隔 10 秒往线程池塞一个工作项（线程池会把线程反复起停）
- 上一次读数只在变化时才写 `last.txt`
开机启动写到 `HKCU\Software\Microsoft\Windows\CurrentVersion\Run` 的值 `MchoseTrayLite`。

## 为什么不用现成的

GitHub 上同类项目：

- `HifumiDaisuki01/MchoseBatteryTray`：VID 覆盖 0x5253，但在这台机器上启动即退出（不建配置目录、无崩溃记录），没法用。
- `Tensyd/mchose-battery`：只认 A7 V2 Ultra+（0x3837:0x100B），不支持本机的 0x5253:0x1021。
- `Fan4Metal/mouse_tray`：通用架构但有 Python 37 MB 依赖，且需要为每个型号加驱动。
- `setupercent` / `Joule` / `LGSTrayBattery` 等：要么只支持罗技/雷蛇，要么走 BLE GATT（本机用 2.4G 接收器，没有 BLE 电量服务）。

所以直接按协议自己读，最小实现。

## 读取协议（MCHOSE 经典 HID）

设备：`VID_5253&PID_1021`（接收器），HID collection 必须挑 **usage page 0xFF01**（interface 2 的 Col02，`FeatureReportByteLength = 65`）；
同设备的 `0xFF0B/0104` collection 打不开，忽略。

1. `CreateFile(path, access=0, share=3, OPEN_EXISTING)` —— access=0 也能发 feature 报文，且不打断鼠标正常使用
2. 发 21 字节 feature report：`11 F9 FF…FF`（首字节 0x11 报文号，第二字节 0xF9 命令）
3. 收 21 字节 feature report，`raw[0]` 应为 `0x11`、`raw[1]` 为 `0xF9`
4. 去掉前两个字节，其余每字节 `^ 0xFF` 还原：
   - `d[0..1]` VID 小端，`d[2..3]` PID 小端
   - `d[8]` 低 3 位连接模式（0=USB，1=2.4G，2=蓝牙），bit3 = 已连接
   - `d[9]` 电量百分比
   - `d[10]` 充电状态（0=放电，1=充电中，2=充满）
5. 发送后立刻读常返回 `err=31`（刚写入还没准备好），重试即可；鼠标休眠时 `err=1`，程序会重试 7 次 × 160 ms，仍失败就保留上次读数（存在 `last.txt`）

## 实现要点（踩过的坑）

- **必须 DPI 感知**（`SetProcessDPIAware`）：否则按 1707×1067 逻辑坐标摆窗口，在 2560×1600@150% 上位置和采样全错
- 位置取 `TrayNotifyWnd` 左边界 − 36，垂直居中；托盘图标数量变化时窗口会跟着移动
- **保顶**：点一下任务栏，explorer 会把任务栏提到 topmost 带最上层，把图标压住（底色同是 `#101010`，看起来就是「消失了」）。所以 250 ms 一次 `SetWindowPos(HWND_TOPMOST)` 重新占位
- 全屏检测：`GetForegroundWindow` + 类名过滤（`Progman`/`WorkerW`/`Shell_TrayWnd`/`Windows.UI.Core.CoreWindow`）+ 窗口矩形是否覆盖该显示器工作区，覆盖即判定全屏并隐藏
- 这台机器**不合成逐像素 alpha 的分层窗口**（`UpdateLayeredWindow` 返回成功但屏幕无内容），所以底色是采样任务栏那一块的平均色（约 `#101010`），窗口本身不透明，靠「同色隐形」伪装成图标
- 绘制走窗体自身的 `BackgroundImage`（`ImageLayout.None`）；子控件与 `OnPaint` 自绘在这台机器上都不可靠
- HID 读取放到后台线程：在 UI 线程里同步等设备会把消息循环堵住，任务栏那块会一直显示旧画面
- **截图验证要小心**：本机 `BitBlt/CopyFromScreen` 抓这块可能返回白色方块或空色（和真实显示无关）。要看真实内容用 DPI 感知进程 `PrintWindow(hwnd, hdc, 2)`；另外从不感知的 PowerShell 里 `GetWindowRect` 会把 26×34 报成 17×23（DPI 虚拟化），别误判成窗口缩小了
- 启动 GUI 子进程要用 `Win32_Process::Create` 或计划任务，从 PowerShell 里 `Start-Process` 起的进程会随父进程/作业结束被杀

## 编译

```
C:\Windows\Microsoft.NET\Framework64\v4.0.30319\csc.exe /nologo /codepage:65001 /target:winexe /optimize+ ^
  /out:MchoseTrayLite.exe /r:System.Windows.Forms.dll /r:System.Drawing.dll MchoseLite.cs
```

（编译前先退出正在运行的实例，否则报 CS0016 文件被占用。）