#requires -Version 7
<#
M00.2 Windows zgx compatibility smoke.

Runs the Ridge compatibility probe against the local zgx main path dependencies
and drives it through real Win32 input, clipboard and window messages:
launch, DPI awareness, activation/focus, text entry, shortcut dispatch,
clipboard copy/paste (including Unicode), Tab navigation, resize and close.
It prints the captured evidence and fails on the first mismatch.

Manual prerequisite: an unlocked interactive desktop. The script temporarily
takes focus and replaces the clipboard, restoring it at the end.
#>
param(
    [string]$Probe = (Join-Path $PSScriptRoot '..\target\debug\ridge-compat-probe.exe'),
    [string]$OutDir = (Join-Path ([System.IO.Path]::GetTempPath()) 'ridge-zgx-compat'),
    [int]$TimeoutSeconds = 30,
    # Optional signed-in-user display scale (125, 150, 200...). The script
    # restores the original percent in its finally block.
    [ValidateSet(0, 125, 150, 175, 200, 225, 250, 300, 350, 400, 450, 500)]
    [int]$DpiPercent = 0
)

$ErrorActionPreference = 'Stop'
Set-StrictMode -Version Latest

if (-not (Test-Path -LiteralPath $Probe)) {
    throw "Probe binary not found: $Probe. Run: cargo build -p ridge-compat-probe"
}
$Probe = (Resolve-Path -LiteralPath $Probe).Path
New-Item -ItemType Directory -Force -Path $OutDir | Out-Null
$stdoutPath = Join-Path $OutDir 'probe.stdout.log'
$stderrPath = Join-Path $OutDir 'probe.stderr.log'
Remove-Item -LiteralPath $stdoutPath, $stderrPath -ErrorAction SilentlyContinue

Add-Type @'
using System;
using System.Runtime.InteropServices;
using System.Text;

public static class RidgeWin32 {
    [StructLayout(LayoutKind.Sequential)]
    public struct RECT { public int Left, Top, Right, Bottom; }

    [StructLayout(LayoutKind.Sequential)]
    public struct POINT { public int X, Y; }

    [StructLayout(LayoutKind.Sequential)]
    public struct KEYBDINPUT {
        public ushort wVk;
        public ushort wScan;
        public uint dwFlags;
        public uint time;
        public IntPtr dwExtraInfo;
    }

    // x64 INPUT is 40 bytes: 4-byte type + 4 padding + 32-byte union.
    [StructLayout(LayoutKind.Explicit, Size = 40)]
    public struct INPUT {
        [FieldOffset(0)] public uint type;
        [FieldOffset(8)] public KEYBDINPUT ki;
    }

    [DllImport("user32.dll")] public static extern bool IsWindowVisible(IntPtr hWnd);
    [DllImport("user32.dll", CharSet = CharSet.Unicode)] public static extern int GetWindowText(IntPtr hWnd, StringBuilder text, int maxCount);
    public static string WindowTitle(IntPtr hWnd) {
        StringBuilder buffer = new StringBuilder(512);
        GetWindowText(hWnd, buffer, buffer.Capacity);
        return buffer.ToString();
    }
    public delegate bool EnumWindowsProc(IntPtr hWnd, IntPtr lParam);
    [DllImport("user32.dll")] public static extern bool EnumWindows(EnumWindowsProc callback, IntPtr lParam);
    [DllImport("user32.dll")] public static extern uint GetWindowThreadProcessId(IntPtr hWnd, out uint processId);
    public static IntPtr FindVisibleWindow(int processId, string title) {
        IntPtr found = IntPtr.Zero;
        EnumWindows((hWnd, _) => {
            uint owner;
            GetWindowThreadProcessId(hWnd, out owner);
            if (owner == processId && IsWindowVisible(hWnd) && WindowTitle(hWnd) == title) {
                found = hWnd;
                return false;
            }
            return true;
        }, IntPtr.Zero);
        return found;
    }
    [DllImport("user32.dll")] public static extern bool ShowWindow(IntPtr hWnd, int nCmdShow);
    [DllImport("user32.dll")] public static extern bool SetForegroundWindow(IntPtr hWnd);
    [DllImport("user32.dll")] public static extern IntPtr GetForegroundWindow();
    [DllImport("user32.dll")] public static extern bool GetWindowRect(IntPtr hWnd, out RECT rect);
    [DllImport("user32.dll")] public static extern bool GetClientRect(IntPtr hWnd, out RECT rect);
    [DllImport("user32.dll")] public static extern bool ClientToScreen(IntPtr hWnd, ref POINT point);
    [DllImport("user32.dll")] public static extern bool SetCursorPos(int x, int y);
    [DllImport("user32.dll")] public static extern void mouse_event(uint flags, uint dx, uint dy, uint data, UIntPtr extraInfo);
    [DllImport("user32.dll")] public static extern bool SetWindowPos(IntPtr hWnd, IntPtr after, int x, int y, int cx, int cy, uint flags);
    [DllImport("user32.dll")] public static extern uint GetDpiForWindow(IntPtr hWnd);
    [DllImport("user32.dll")] public static extern IntPtr GetWindowDpiAwarenessContext(IntPtr hWnd);
    [DllImport("user32.dll")] public static extern int GetAwarenessFromDpiAwarenessContext(IntPtr context);
    [DllImport("user32.dll")] public static extern uint MapVirtualKeyW(uint code, uint mapType);
    [DllImport("user32.dll", SetLastError = true)]
    public static extern uint SendInput(uint count, INPUT[] inputs, int size);

    [DllImport("user32.dll", SetLastError = true)] public static extern bool OpenClipboard(IntPtr hWnd);
    [DllImport("user32.dll")] public static extern bool CloseClipboard();
    [DllImport("user32.dll")] public static extern bool EmptyClipboard();
    [DllImport("user32.dll")] public static extern IntPtr GetClipboardData(uint format);
    [DllImport("user32.dll")] public static extern IntPtr SetClipboardData(uint format, IntPtr memory);
    [DllImport("kernel32.dll", SetLastError = true)] public static extern IntPtr GlobalAlloc(uint flags, UIntPtr bytes);
    [DllImport("kernel32.dll", SetLastError = true)] public static extern IntPtr GlobalLock(IntPtr memory);
    [DllImport("kernel32.dll", SetLastError = true)] public static extern bool GlobalUnlock(IntPtr memory);

    const uint CF_UNICODETEXT = 13;
    const uint KEYEVENTF_KEYUP = 0x0002;
    const uint KEYEVENTF_UNICODE = 0x0004;
    const uint INPUT_KEYBOARD = 1;

    static INPUT Key(ushort vk, bool up) {
        ushort scan = (ushort)MapVirtualKeyW(vk, 0);
        INPUT input = new INPUT();
        input.type = INPUT_KEYBOARD;
        input.ki.wVk = vk;
        input.ki.wScan = scan;
        input.ki.dwFlags = up ? KEYEVENTF_KEYUP : 0;
        return input;
    }

    public static void Chord(params ushort[] vks) {
        INPUT[] inputs = new INPUT[vks.Length * 2];
        for (int i = 0; i < vks.Length; i++) inputs[i] = Key(vks[i], false);
        for (int i = 0; i < vks.Length; i++) inputs[vks.Length + i] = Key(vks[vks.Length - 1 - i], true);
        Send(inputs);
    }

    public static void TypeText(string text) {
        foreach (char c in text) {
            INPUT[] inputs = new INPUT[2];
            inputs[0].type = INPUT_KEYBOARD;
            inputs[0].ki.wScan = c;
            inputs[0].ki.dwFlags = KEYEVENTF_UNICODE;
            inputs[1].type = INPUT_KEYBOARD;
            inputs[1].ki.wScan = c;
            inputs[1].ki.dwFlags = KEYEVENTF_UNICODE | KEYEVENTF_KEYUP;
            Send(inputs);
            System.Threading.Thread.Sleep(15);
        }
    }

    static void Send(INPUT[] inputs) {
        uint sent = SendInput((uint)inputs.Length, inputs, Marshal.SizeOf(typeof(INPUT)));
        if (sent != inputs.Length) {
            throw new InvalidOperationException("SendInput failed: sent " + sent + " of " + inputs.Length +
                ", Win32 error " + Marshal.GetLastWin32Error());
        }
    }

    public static void ClickClient(IntPtr hWnd, int logicalX, int logicalY, double scale) {
        POINT point = new POINT();
        point.X = (int)Math.Round(logicalX * scale);
        point.Y = (int)Math.Round(logicalY * scale);
        if (!ClientToScreen(hWnd, ref point)) throw new InvalidOperationException("ClientToScreen failed");
        if (!SetCursorPos(point.X, point.Y)) throw new InvalidOperationException("SetCursorPos failed");
        System.Threading.Thread.Sleep(80);
        mouse_event(0x0002, 0, 0, 0, UIntPtr.Zero);
        System.Threading.Thread.Sleep(60);
        mouse_event(0x0004, 0, 0, 0, UIntPtr.Zero);
    }

    public static bool TryGetClipboardText(out string text) {
        text = null;
        for (int attempt = 0; attempt < 10; attempt++) {
            if (OpenClipboard(IntPtr.Zero)) {
                try {
                    IntPtr handle = GetClipboardData(CF_UNICODETEXT);
                    if (handle == IntPtr.Zero) return true;
                    IntPtr pointer = GlobalLock(handle);
                    if (pointer == IntPtr.Zero) return false;
                    try { text = Marshal.PtrToStringUni(pointer); } finally { GlobalUnlock(handle); }
                    return true;
                } finally {
                    CloseClipboard();
                }
            }
            System.Threading.Thread.Sleep(50);
        }
        return false;
    }

    public static bool SetClipboardText(string text) {
        for (int attempt = 0; attempt < 10; attempt++) {
            if (OpenClipboard(IntPtr.Zero)) {
                try {
                    EmptyClipboard();
                    byte[] bytes = System.Text.Encoding.Unicode.GetBytes(text + "\0");
                    IntPtr memory = GlobalAlloc(0x0002, (UIntPtr)(uint)bytes.Length);
                    if (memory == IntPtr.Zero) return false;
                    IntPtr pointer = GlobalLock(memory);
                    if (pointer == IntPtr.Zero) return false;
                    try { Marshal.Copy(bytes, 0, pointer, bytes.Length); } finally { GlobalUnlock(memory); }
                    return SetClipboardData(CF_UNICODETEXT, memory) != IntPtr.Zero;
                } finally {
                    CloseClipboard();
                }
            }
            System.Threading.Thread.Sleep(50);
        }
        return false;
    }

    // Display scale changes use the same signed-in-user path as Windows
    // Settings; the script restores the original percent in its finally block.
    [StructLayout(LayoutKind.Sequential)]
    public struct DisplayConfigLUID { public uint LowPart; public int HighPart; }

    [StructLayout(LayoutKind.Sequential)]
    public struct DisplayConfigDeviceInfoHeader {
        public int type;
        public uint size;
        public DisplayConfigLUID adapterId;
        public uint id;
    }

    [StructLayout(LayoutKind.Sequential)]
    public struct DisplayConfigGetScale {
        public DisplayConfigDeviceInfoHeader header;
        public int min;
        public int cur;
        public int max;
    }

    [StructLayout(LayoutKind.Sequential)]
    public struct DisplayConfigSetScale {
        public DisplayConfigDeviceInfoHeader header;
        public int scale;
    }

    public struct DisplayConfigSource {
        public DisplayConfigLUID adapterId;
        public uint sourceId;
    }

    [DllImport("user32.dll")] private static extern int GetDisplayConfigBufferSizes(uint flags, out uint paths, out uint modes);
    [DllImport("user32.dll")] private static extern int QueryDisplayConfig(uint flags, ref uint paths, IntPtr pathBuffer, ref uint modes, IntPtr modeBuffer, IntPtr topology);
    [DllImport("user32.dll")] private static extern int DisplayConfigGetDeviceInfo(ref DisplayConfigGetScale request);
    [DllImport("user32.dll")] private static extern int DisplayConfigSetDeviceInfo(ref DisplayConfigSetScale request);

    const int DISPLAYCONFIG_DEVICE_INFO_TYPE_GET_DPI_SCALE = -3;
    const int DISPLAYCONFIG_DEVICE_INFO_TYPE_SET_DPI_SCALE = -4;
    static readonly int[] DPI_STEPS = { 100, 125, 150, 175, 200, 225, 250, 300, 350, 400, 450, 500 };

    public static DisplayConfigSource GetPrimarySource() {
        uint paths, modes;
        if (GetDisplayConfigBufferSizes(2, out paths, out modes) != 0 || paths == 0) {
            throw new InvalidOperationException("GetDisplayConfigBufferSizes failed");
        }
        IntPtr pathBuffer = Marshal.AllocHGlobal((int)(72 * paths));
        IntPtr modeBuffer = Marshal.AllocHGlobal((int)(64 * modes));
        try {
            for (int i = 0; i < (int)(72 * paths); i++) Marshal.WriteByte(pathBuffer, i, 0);
            for (int i = 0; i < (int)(64 * modes); i++) Marshal.WriteByte(modeBuffer, i, 0);
            uint pathCount = paths, modeCount = modes;
            if (QueryDisplayConfig(2, ref pathCount, pathBuffer, ref modeCount, modeBuffer, IntPtr.Zero) != 0) {
                throw new InvalidOperationException("QueryDisplayConfig failed");
            }
            byte[] sourceInfo = new byte[12];
            Marshal.Copy(pathBuffer, sourceInfo, 0, 12);
            DisplayConfigSource source = new DisplayConfigSource();
            source.adapterId.LowPart = BitConverter.ToUInt32(sourceInfo, 0);
            source.adapterId.HighPart = BitConverter.ToInt32(sourceInfo, 4);
            source.sourceId = BitConverter.ToUInt32(sourceInfo, 8);
            return source;
        } finally {
            Marshal.FreeHGlobal(pathBuffer);
            Marshal.FreeHGlobal(modeBuffer);
        }
    }

    public static int GetScalePercent(DisplayConfigSource source) {
        DisplayConfigGetScale request = new DisplayConfigGetScale();
        request.header.type = DISPLAYCONFIG_DEVICE_INFO_TYPE_GET_DPI_SCALE;
        request.header.size = (uint)Marshal.SizeOf(typeof(DisplayConfigGetScale));
        request.header.adapterId = source.adapterId;
        request.header.id = source.sourceId;
        if (DisplayConfigGetDeviceInfo(ref request) != 0) throw new InvalidOperationException("cannot read display scale");
        int recommended = -request.min;
        return DPI_STEPS[recommended + request.cur];
    }

    public static void SetScalePercent(DisplayConfigSource source, int percent) {
        int index = Array.IndexOf(DPI_STEPS, percent);
        if (index < 0) throw new ArgumentOutOfRangeException("percent", "unsupported display scale");
        DisplayConfigGetScale get = new DisplayConfigGetScale();
        get.header.type = DISPLAYCONFIG_DEVICE_INFO_TYPE_GET_DPI_SCALE;
        get.header.size = (uint)Marshal.SizeOf(typeof(DisplayConfigGetScale));
        get.header.adapterId = source.adapterId;
        get.header.id = source.sourceId;
        if (DisplayConfigGetDeviceInfo(ref get) != 0) throw new InvalidOperationException("cannot read display scale");
        int recommended = -get.min;
        DisplayConfigSetScale set = new DisplayConfigSetScale();
        set.header.type = DISPLAYCONFIG_DEVICE_INFO_TYPE_SET_DPI_SCALE;
        set.header.size = (uint)Marshal.SizeOf(typeof(DisplayConfigSetScale));
        set.header.adapterId = source.adapterId;
        set.header.id = source.sourceId;
        set.scale = index - recommended;
        if (DisplayConfigSetDeviceInfo(ref set) != 0) throw new InvalidOperationException("cannot set display scale");
    }
}
'@

function Read-ProbeLog {
    try {
        if (Test-Path -LiteralPath $stdoutPath) {
            $stream = [System.IO.File]::Open(
                $stdoutPath,
                [System.IO.FileMode]::Open,
                [System.IO.FileAccess]::Read,
                [System.IO.FileShare]::ReadWrite)
            try {
                $reader = [System.IO.StreamReader]::new($stream, [System.Text.Encoding]::UTF8)
                try {
                    return $reader.ReadToEnd()
                } finally {
                    $reader.Dispose()
                }
            } finally {
                $stream.Dispose()
            }
        }
    } catch {
        # The probe may be between writes; retry on the next poll.
    }
    return ''
}

function Wait-Until {
    param(
        [scriptblock]$Condition,
        [string]$Description,
        [double]$Seconds = 8
    )
    $deadline = [DateTime]::UtcNow.AddSeconds($Seconds)
    while ([DateTime]::UtcNow -lt $deadline) {
        if (& $Condition) { return }
        Start-Sleep -Milliseconds 50
    }
    $log = Read-ProbeLog
    throw "Timed out waiting for $Description.`n--- probe log ---`n$log"
}

function Assert-True {
    param([bool]$Condition, [string]$Message)
    if (-not $Condition) { throw "Assertion failed: $Message" }
}

function Get-ClientSize([IntPtr]$Hwnd) {
    $rect = New-Object RidgeWin32+RECT
    Assert-True ([RidgeWin32]::GetClientRect($Hwnd, [ref]$rect)) 'GetClientRect failed'
    return [pscustomobject]@{ Width = $rect.Right - $rect.Left; Height = $rect.Bottom - $rect.Top }
}

$savedClipboard = ''
$hasSavedClipboard = [RidgeWin32]::TryGetClipboardText([ref]$savedClipboard)
$process = $null
$displaySource = $null
$originalPercent = 0

try {
    $env:ZGX_SECONDS = "$TimeoutSeconds"
    $process = Start-Process -FilePath $Probe -PassThru -RedirectStandardOutput $stdoutPath -RedirectStandardError $stderrPath
    $procId = $process.Id

    $script:probeHwnd = [IntPtr]::Zero
    Wait-Until {
        if ($script:probeHwnd -eq [IntPtr]::Zero) {
            $script:probeHwnd = [RidgeWin32]::FindVisibleWindow($procId, 'Ridge compatibility probe')
        }
        $script:probeHwnd -ne [IntPtr]::Zero -and (Read-ProbeLog) -match '(?m)^READY$'
    } 'probe window and READY line' 10

    $hwnd = $script:probeHwnd
    Assert-True ([RidgeWin32]::IsWindowVisible($hwnd)) 'probe window is not visible'
    $title = [RidgeWin32]::WindowTitle($hwnd)
    Assert-True ($title -eq 'Ridge compatibility probe') "unexpected window title: $title"
    Write-Host "RUNTIME launch: pid=$procId hwnd=$hwnd title='$title'"

    $dpi = [RidgeWin32]::GetDpiForWindow($hwnd)
    $scale = [double]$dpi / 96.0
    $awarenessContext = [RidgeWin32]::GetWindowDpiAwarenessContext($hwnd)
    $awareness = [RidgeWin32]::GetAwarenessFromDpiAwarenessContext($awarenessContext)
    $awarenessName = switch ($awareness) {
        0 { 'UNAWARE' }
        1 { 'SYSTEM_AWARE' }
        2 { 'PER_MONITOR_AWARE' }
        default { "UNKNOWN($awareness)" }
    }
    $dpiText = "dpi=$dpi scale=$($scale.ToString('0.###',[System.Globalization.CultureInfo]::InvariantCulture)) awareness=$awarenessName"
    Write-Host "RUNTIME dpi: $dpiText"
    Assert-True ($dpi -ge 96) "invalid window DPI: $dpi"
    Assert-True ($awareness -eq 2) "expected per-monitor DPI awareness, got $awarenessName"

    $client = Get-ClientSize $hwnd
    $expectedWidth = [int][Math]::Round(640 * $scale)
    $expectedHeight = [int][Math]::Round(340 * $scale)
    Assert-True ($client.Width -eq $expectedWidth -and $client.Height -eq $expectedHeight) `
        "initial client expected ${expectedWidth}x${expectedHeight}, got $($client.Width)x$($client.Height)"
    Write-Host "RUNTIME initial client: $($client.Width)x$($client.Height) physical, viewport (640.0, 340.0) logical"

    [RidgeWin32]::ShowWindow($hwnd, 9) | Out-Null
    [RidgeWin32]::SetForegroundWindow($hwnd) | Out-Null
    Wait-Until { [RidgeWin32]::GetForegroundWindow() -eq $hwnd } 'probe window foreground activation' 3

    # Click the first editor at its logical position (scaled to physical pixels).
    [RidgeWin32]::ClickClient($hwnd, 100, 85, $scale)
    Wait-Until { (Read-ProbeLog) -match '(?m)^FOCUS first$' } 'first editor focus'
    Assert-True ([RidgeWin32]::GetForegroundWindow() -eq $hwnd) 'probe window lost foreground after click'
    Write-Host 'RUNTIME focus: pointer click focused first editor and activated the window'

    [RidgeWin32]::TypeText('ridge zgx smoke')
    Wait-Until { (Read-ProbeLog) -match '(?m)^MODEL \d+ first="ridge zgx smoke"' } 'text entry into first editor'
    Write-Host 'RUNTIME text entry: first="ridge zgx smoke"'

    # Ctrl+K is logged by the probe's Target event handler on the focused editor.
    [RidgeWin32]::Chord(0x11, 0x4B)
    Wait-Until { (Read-ProbeLog) -match '(?m)^SHORTCUT first after "ridge zgx smoke"$' } 'Ctrl+K shortcut dispatch'
    Write-Host 'RUNTIME shortcut: Ctrl+K dispatched to first editor'

    $expectedFirst = 'ridge zgx smoke'

    # Optional live DPI transition: the window must take the new per-monitor
    # DPI, scale its physical client area and keep its logical viewport.
    if ($DpiPercent -gt 0) {
        $displaySource = [RidgeWin32]::GetPrimarySource()
        $originalPercent = [RidgeWin32]::GetScalePercent($displaySource)
        if ($originalPercent -ne $DpiPercent) {
            [RidgeWin32]::SetScalePercent($displaySource, $DpiPercent)
            Start-Sleep -Milliseconds 500
            Write-Host "RUNTIME display scale: $originalPercent% -> $DpiPercent% (restored at end)"
        }
        $targetDpi = [int][Math]::Round(96 * $DpiPercent / 100)
        Wait-Until { [RidgeWin32]::GetDpiForWindow($hwnd) -eq $targetDpi } 'window DPI transition' 8
        $scale = [double]$DpiPercent / 100.0
        $transitionWidth = [int][Math]::Round(640 * $scale)
        $transitionHeight = [int][Math]::Round(340 * $scale)
        Wait-Until {
            $size = Get-ClientSize $hwnd
            $size.Width -eq $transitionWidth -and $size.Height -eq $transitionHeight
        } "physical client at $DpiPercent%" 8
        Wait-Until { (Read-ProbeLog) -match '(?m)viewport=\(640\.0, 340\.0\)' } 'logical viewport after DPI transition' 8
        Write-Host "RUNTIME DPI transition: dpi=$targetDpi client=${transitionWidth}x${transitionHeight} physical, viewport (640.0, 340.0) logical"

        # Type at the editor's scaled position to prove pointer/IME coordinates track DPI.
        [RidgeWin32]::ClickClient($hwnd, 100, 85, $scale)
        Wait-Until { [RidgeWin32]::GetForegroundWindow() -eq $hwnd } 'probe foreground after DPI transition' 3
        [RidgeWin32]::TypeText(' dpi')
        $expectedFirst = 'ridge zgx smoke dpi'
        Wait-Until { (Read-ProbeLog) -match "(?m)^MODEL \d+ first=`"$([regex]::Escape($expectedFirst))`"" } 'typing after DPI transition'
        Write-Host "RUNTIME DPI typing: first=`"$expectedFirst`""
    }

    # Copy from the first editor using real key events, then verify the native clipboard.
    [RidgeWin32]::Chord(0x11, 0x41)
    [RidgeWin32]::Chord(0x11, 0x43)
    Wait-Until {
        $text = ''
        [RidgeWin32]::TryGetClipboardText([ref]$text) -and $text -eq $expectedFirst
    } 'native clipboard copy' 5
    Write-Host "RUNTIME clipboard copy: $expectedFirst"

    # Tab moves focus to the second editor, then paste the copied ASCII text.
    [RidgeWin32]::Chord(0x09)
    Wait-Until {
        $log = Read-ProbeLog
        $log -match '(?m)^BLUR first$' -and $log -match '(?m)^FOCUS second$'
    } 'Tab navigation to second editor'
    [RidgeWin32]::Chord(0x11, 0x56)
    Wait-Until { (Read-ProbeLog) -match "(?m)^MODEL \d+ first=`"$([regex]::Escape($expectedFirst))`" second=`"$([regex]::Escape($expectedFirst))`"" } 'clipboard paste into second editor'
    Write-Host "RUNTIME clipboard paste: Tab focus second editor, second=`"$expectedFirst`""

    # Unicode clipboard round-trip: set non-ASCII text natively, select all and paste.
    $unicodeText = 'Ridge ' + [char]0x4F60 + [char]0x597D
    Assert-True ([RidgeWin32]::SetClipboardText($unicodeText)) 'SetClipboardText failed'
    [RidgeWin32]::Chord(0x11, 0x41)
    [RidgeWin32]::Chord(0x11, 0x56)
    Wait-Until { (Read-ProbeLog) -match '(?m)^MODEL \d+ first=".*" second="Ridge \u4f60\u597d"' } 'Unicode clipboard paste'
    Write-Host "RUNTIME clipboard Unicode paste: second='$unicodeText'"

    # Resize the native window, preserving the logical client target at this DPI.
    $windowRect = New-Object RidgeWin32+RECT
    Assert-True ([RidgeWin32]::GetWindowRect($hwnd, [ref]$windowRect)) 'GetWindowRect failed'
    $outerWidth = $windowRect.Right - $windowRect.Left
    $outerHeight = $windowRect.Bottom - $windowRect.Top
    $before = Get-ClientSize $hwnd
    $frameWidth = $outerWidth - $before.Width
    $frameHeight = $outerHeight - $before.Height
    $targetWidth = [int][Math]::Round(760 * $scale)
    $targetHeight = [int][Math]::Round(420 * $scale)
    $set = [RidgeWin32]::SetWindowPos($hwnd, [IntPtr]::Zero, 0, 0, $targetWidth + $frameWidth, $targetHeight + $frameHeight, 0x0002 -bor 0x0004)
    Assert-True $set 'SetWindowPos failed'
    Wait-Until {
        $size = Get-ClientSize $hwnd
        $size.Width -eq $targetWidth -and $size.Height -eq $targetHeight
    } 'native client resize' 5
    Wait-Until { (Read-ProbeLog) -match '(?m)viewport=\(760\.0, 420\.0\)' } 'logical viewport resize'
    Write-Host "RUNTIME resize: client $($before.Width)x$($before.Height) -> ${targetWidth}x${targetHeight} physical, viewport -> (760.0, 420.0) logical"

    # Close through the normal window close path and check the final report.
    Assert-True ($process.CloseMainWindow()) 'CloseMainWindow failed'
    Wait-Until { $process.HasExited } 'process exit after WM_CLOSE' 10
    Assert-True ($process.ExitCode -eq 0) "probe exited with code $($process.ExitCode)"

    $log = Read-ProbeLog
    Assert-True ($log -match '(?m)^VIEWPORT \(760\.0, 420\.0\)$') 'final viewport report mismatch'
    $firstPattern = [regex]::Escape($expectedFirst)
    Assert-True ($log -match "(?m)^SEMANTIC `"first`" Some\(`"$firstPattern`"\)$") 'first editor semantics missing'
    Assert-True ($log -match '(?m)^SEMANTIC "second" Some\("Ridge \u4f60\u597d"\)$') 'second editor semantics missing'
    Assert-True ($log -match '(?m)^SEMANTIC "Ridge compatibility probe" None$') 'probe label semantics missing'
    Assert-True ($log -match "(?m)^FINAL first=`"$firstPattern`" second=`"Ridge \u4f60\u597d`"$") 'final model report mismatch'
    Write-Host 'RUNTIME accessibility metadata: SEMANTIC labels and editor values emitted on close'
    Write-Host 'RUNTIME close: normal window close, exit code 0'
    Write-Host "RUNTIME evidence log: $stdoutPath"
    Write-Host "PASS: Windows zgx compatibility ($dpiText, launch, focus, text, shortcut, clipboard ASCII/Unicode, Tab, resize, close, semantics)"
}
finally {
    if ($process -and -not $process.HasExited) {
        $process.Kill($true)
        $process.WaitForExit()
    }
    if ($hasSavedClipboard -and $savedClipboard -ne $null) {
        [RidgeWin32]::SetClipboardText($savedClipboard) | Out-Null
    }
    if ($displaySource -and $originalPercent -gt 0) {
        $currentPercent = [RidgeWin32]::GetScalePercent($displaySource)
        if ($currentPercent -ne $originalPercent) {
            [RidgeWin32]::SetScalePercent($displaySource, $originalPercent)
            Start-Sleep -Seconds 1.5
            Write-Host "RUNTIME display scale restored: $originalPercent%"
        }
    }
}
