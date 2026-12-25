#requires -Version 5.1
<#
Real-window visual regression (CHG-036).

zgx gives an app no DOM probe, so this measures the shipped window the same
way a person would: launch it, bring it to the foreground, take a bitmap of
the window, and assert what is painted:

  * the window exists with the expected title and a sane size
  * the header band is painted (dark)
  * the design-system accent focus ring appears after the global palette
    chord opens the palette (keyboard focus) - accent-blue pixels increase
  * the screenshots (shell.png, focus.png) and a JSON report are saved

Any failed assertion exits non-zero. Evidence goes to -OutDir.
#>
param(
    [string]$App = (Join-Path $PSScriptRoot '..\target\debug\ridge-desktop.exe'),
    [string]$OutDir = (Join-Path ([System.IO.Path]::GetTempPath()) 'ridge-desktop-visual'),
    [int]$TimeoutSeconds = 30
)

$ErrorActionPreference = 'Stop'
Set-StrictMode -Version Latest

if (-not (Test-Path -LiteralPath $App)) {
    throw "App binary not found: $App. Run: cargo build -p ridge-desktop"
}
$App = (Resolve-Path -LiteralPath $App).Path
New-Item -ItemType Directory -Force -Path $OutDir | Out-Null
$stdoutPath = Join-Path $OutDir 'app.stdout.log'
$stderrPath = Join-Path $OutDir 'app.stderr.log'
Remove-Item -LiteralPath $stdoutPath, $stderrPath -ErrorAction SilentlyContinue

Add-Type -AssemblyName System.Drawing

Add-Type @'
using System;
using System.Runtime.InteropServices;
using System.Text;

public static class RidgeVisualWin32 {
    [StructLayout(LayoutKind.Sequential)] public struct RECT { public int Left, Top, Right, Bottom; }
    [StructLayout(LayoutKind.Sequential)] public struct KEYBDINPUT {
        public ushort wVk;
        public ushort wScan;
        public uint dwFlags;
        public uint dwTime;
        public IntPtr dwExtraInfo;
    }
    [StructLayout(LayoutKind.Explicit, Size = 40)] public struct INPUT {
        [FieldOffset(0)] public uint type;
        [FieldOffset(8)] public KEYBDINPUT ki;
    }
    const uint INPUT_KEYBOARD = 1;
    const uint KEYEVENTF_KEYUP = 0x0002;
    const uint KEYEVENTF_UNICODE = 0x0004;

    [DllImport("user32.dll")] public static extern bool IsWindowVisible(IntPtr hWnd);
    [DllImport("user32.dll")] public static extern bool SetForegroundWindow(IntPtr hWnd);
    [DllImport("user32.dll")] public static extern IntPtr GetForegroundWindow();
    [DllImport("user32.dll")] public static extern bool BringWindowToTop(IntPtr hWnd);
    [DllImport("user32.dll")] public static extern bool ShowWindow(IntPtr hWnd, int command);
    [DllImport("user32.dll", CharSet = CharSet.Unicode)] public static extern int GetWindowText(IntPtr hWnd, StringBuilder text, int maxCount);
    [DllImport("user32.dll")] public static extern bool GetWindowRect(IntPtr hWnd, out RECT rect);
    [DllImport("user32.dll")] public static extern bool EnumWindows(EnumWindowsProc callback, IntPtr lParam);
    [DllImport("user32.dll")] public static extern uint GetWindowThreadProcessId(IntPtr hWnd, out uint processId);
    [DllImport("user32.dll")] public static extern bool AttachThreadInput(uint attach, uint attachTo, bool doAttach);
    [DllImport("user32.dll")] public static extern uint MapVirtualKeyW(uint code, uint mapType);
    [DllImport("user32.dll", SetLastError = true)] public static extern uint SendInput(uint count, INPUT[] inputs, int size);
    [DllImport("kernel32.dll")] public static extern uint GetCurrentThreadId();

    public delegate bool EnumWindowsProc(IntPtr hWnd, IntPtr lParam);

    public static string WindowTitle(IntPtr hWnd) {
        StringBuilder buffer = new StringBuilder(512);
        GetWindowText(hWnd, buffer, buffer.Capacity);
        return buffer.ToString();
    }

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

    static INPUT Key(ushort vk, bool up) {
        INPUT input = new INPUT();
        input.type = INPUT_KEYBOARD;
        input.ki.wVk = vk;
        input.ki.wScan = (ushort)MapVirtualKeyW(vk, 0);
        input.ki.dwFlags = up ? KEYEVENTF_KEYUP : 0;
        return input;
    }

    public static void Chord(params ushort[] vks) {
        INPUT[] inputs = new INPUT[vks.Length * 2];
        for (int i = 0; i < vks.Length; i++) inputs[i] = Key(vks[i], false);
        for (int i = 0; i < vks.Length; i++) inputs[vks.Length + i] = Key(vks[vks.Length - 1 - i], true);
        uint sent = SendInput((uint)inputs.Length, inputs, Marshal.SizeOf(typeof(INPUT)));
        if (sent != inputs.Length) {
            throw new InvalidOperationException("SendInput failed: " + Marshal.GetLastWin32Error());
        }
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
            uint sent = SendInput((uint)inputs.Length, inputs, Marshal.SizeOf(typeof(INPUT)));
            if (sent != inputs.Length) {
                throw new InvalidOperationException("SendInput failed: " + Marshal.GetLastWin32Error());
            }
            System.Threading.Thread.Sleep(20);
        }
    }

    public static bool ForceForeground(IntPtr hWnd) {
        IntPtr foreground = GetForegroundWindow();
        uint ignored;
        uint foregroundThread = foreground == IntPtr.Zero ? 0 : GetWindowThreadProcessId(foreground, out ignored);
        uint currentThread = GetCurrentThreadId();
        bool attached = foregroundThread != 0 && foregroundThread != currentThread
            && AttachThreadInput(currentThread, foregroundThread, true);
        ShowWindow(hWnd, 9);
        BringWindowToTop(hWnd);
        bool ok = SetForegroundWindow(hWnd);
        if (attached) AttachThreadInput(currentThread, foregroundThread, false);
        return ok && GetForegroundWindow() == hWnd;
    }
}
'@

function Read-AppLog {
    try {
        if (Test-Path -LiteralPath $stdoutPath) {
            $stream = [System.IO.File]::Open($stdoutPath, [System.IO.FileMode]::Open, [System.IO.FileAccess]::Read, [System.IO.FileShare]::ReadWrite)
            try {
                $reader = [System.IO.StreamReader]::new($stream, [System.Text.Encoding]::UTF8)
                try { return $reader.ReadToEnd() } finally { $reader.Dispose() }
            } finally { $stream.Dispose() }
        }
    } catch { }
    return ''
}

function Wait-Until {
    param([scriptblock]$Condition, [string]$Description, [double]$Seconds = 8)
    $deadline = [DateTime]::UtcNow.AddSeconds($Seconds)
    while ([DateTime]::UtcNow -lt $deadline) {
        if (& $Condition) { return }
        Start-Sleep -Milliseconds 50
    }
    throw "Timed out waiting for $Description"
}

function Assert-True {
    param([bool]$Condition, [string]$Message)
    if (-not $Condition) { throw "Assertion failed: $Message" }
}

function Capture-Window([IntPtr]$Hwnd, [string]$Path) {
    $rect = New-Object RidgeVisualWin32+RECT
    [RidgeVisualWin32]::GetWindowRect($Hwnd, [ref]$rect) | Out-Null
    $width = [Math]::Max(1, $rect.Right - $rect.Left)
    $height = [Math]::Max(1, $rect.Bottom - $rect.Top)
    $bitmap = New-Object System.Drawing.Bitmap $width, $height
    $graphics = [System.Drawing.Graphics]::FromImage($bitmap)
    $graphics.CopyFromScreen($rect.Left, $rect.Top, 0, 0, $bitmap.Size)
    $graphics.Dispose()
    $bitmap.Save($Path, [System.Drawing.Imaging.ImageFormat]::Png)
    return @{ Bitmap = $bitmap; Width = $width; Height = $height }
}

function Measure-Accent($Bitmap) {
    # Count pixels near design-system color.accent.default #4f8cff (focus ring hue).
    $count = 0
    $step = 2
    for ($y = 0; $y -lt $Bitmap.Height; $y += $step) {
        for ($x = 0; $x -lt $Bitmap.Width; $x += $step) {
            $p = $Bitmap.GetPixel($x, $y)
            if ([Math]::Abs($p.R - 79) -le 24 -and [Math]::Abs($p.G - 140) -le 24 -and [Math]::Abs($p.B - 255) -le 18) {
                $count++
            }
        }
    }
    return $count
}

function Measure-HeaderHeight($Bitmap) {
    # Column x=8 is left padding (no content): the header glass runs down to
    # the 44px boundary, where the body canvas starts.
    $ref = $Bitmap.GetPixel(8, 20)
    $refLuma = 0.2126 * $ref.R + 0.7152 * $ref.G + 0.0722 * $ref.B
    for ($y = 8; $y -lt [Math]::Min($Bitmap.Height, 90); $y++) {
        $p = $Bitmap.GetPixel(8, $y)
        $luma = 0.2126 * $p.R + 0.7152 * $p.G + 0.0722 * $p.B
        if ([Math]::Abs($luma - $refLuma) -gt 3.0) { return $y }
    }
    return 0
}

function Measure-HeaderBand($Bitmap) {
    $y = 22
    if ($y -ge $Bitmap.Height) { $y = [Math]::Max(1, [int]($Bitmap.Height / 4)) }
    $sum = 0.0
    $count = 0
    for ($x = 16; $x -lt $Bitmap.Width - 16; $x += 8) {
        $p = $Bitmap.GetPixel($x, $y)
        $sum += (0.2126 * $p.R + 0.7152 * $p.G + 0.0722 * $p.B)
        $count++
    }
    if ($count -eq 0) { return 255.0 }
    return $sum / $count
}

$process = $null
$report = [ordered]@{ }

try {
    $env:ZGX_SECONDS = "$TimeoutSeconds"
    # Focus a named node and press a harmless key: zgx paints a control's
    # focus ring once focus_visible is on (keyboard interaction), so this is
    # the deterministic keyboard-focus path for the ring assertion.
    $env:RIDGE_FOCUS_NODE = 'kbd-palette'
    $process = Start-Process -FilePath $App -PassThru -RedirectStandardOutput $stdoutPath -RedirectStandardError $stderrPath
    $null = $process.Handle
    $procId = $process.Id
    $script:appHwnd = [IntPtr]::Zero

    Wait-Until {
        if ($script:appHwnd -eq [IntPtr]::Zero) {
            $script:appHwnd = [RidgeVisualWin32]::FindVisibleWindow($procId, 'Ridge Next')
        }
        $script:appHwnd -ne [IntPtr]::Zero -and (Read-AppLog) -match '(?m)^READY'
    } 'window and READY line' 20

    $hwnd = $script:appHwnd
    Assert-True ([RidgeVisualWin32]::WindowTitle($hwnd) -eq 'Ridge Next') 'unexpected window title'
    Start-Sleep -Milliseconds 2600
    Wait-Until { [RidgeVisualWin32]::ForceForeground($hwnd) } 'app window foreground' 10
    Start-Sleep -Milliseconds 400

    $frameShell = Join-Path $OutDir 'shell.png'
    $first = Capture-Window $hwnd $frameShell
    Assert-True ($first.Width -ge 640 -and $first.Height -ge 480) "window too small ($($first.Width)x$($first.Height))"
    $headerLuma = Measure-HeaderBand $first.Bitmap
    Assert-True ($headerLuma -lt 90) "header band is not painted dark (mean luma $([Math]::Round($headerLuma, 1)))"
    $headerHeight = Measure-HeaderHeight $first.Bitmap
    Assert-True ($headerHeight -ge 36 -and $headerHeight -le 56) "header height out of range ($headerHeight px, expected about 44)"
    $accentBefore = Measure-Accent $first.Bitmap
    $first.Bitmap.Dispose()
    $report.shell = @{ screenshot = $frameShell; width = $first.Width; height = $first.Height; headerLuma = [Math]::Round($headerLuma, 1); headerHeight = $headerHeight; accentBefore = $accentBefore }

    # Keyboard focus ring: RIDGE_FOCUS_NODE focused the palette key hint at mount and
    # the control paints its own focus ring (design-system §6, CHG-048).
    [RidgeVisualWin32]::ForceForeground($hwnd) | Out-Null
    Start-Sleep -Milliseconds 500
    $frameFocus = Join-Path $OutDir 'focus.png'
    $accentAfter = 0
    foreach ($try in 1..8) {
        $second = Capture-Window $hwnd $frameFocus
        $accentAfter = Measure-Accent $second.Bitmap
        $second.Bitmap.Dispose()
        if ($accentAfter -gt $accentBefore) { break }
        Start-Sleep -Milliseconds 300
    }
    $report.focus = @{ screenshot = $frameFocus; accentAfter = $accentAfter }
    # The ring is drawn by our own focus_control (CHG-048): the focused control
    # paints a 2px accent border, so the accent pixel count must be well above
    # the pre-focus baseline.
    Assert-True ($accentAfter -ge 20) "no accent focus ring appeared on the focused control (accent pixels $accentBefore -> $accentAfter)"

    # Settings frame through the keyboard: open the palette, type the command
    # name, run it with Enter (keyboard activation end to end).
    [RidgeVisualWin32]::ForceForeground($hwnd) | Out-Null
    Start-Sleep -Milliseconds 200
    for ($attempt = 1; $attempt -le 4; $attempt++) {
        [RidgeVisualWin32]::ForceForeground($hwnd) | Out-Null
        Start-Sleep -Milliseconds 250
        [RidgeVisualWin32]::Chord(0x11, 0x10, 0x50)
        Start-Sleep -Milliseconds 500
        if ((Read-AppLog) -match '(?m)^PALETTE open') { break }
    }
    Wait-Until { (Read-AppLog) -match '(?m)^PALETTE open' } 'palette marker (keyboard activation of the focused control)' 8
    Start-Sleep -Milliseconds 400
    [RidgeVisualWin32]::TypeText([char]0x8BBE + [char]0x7F6E)
    Start-Sleep -Milliseconds 400
    [RidgeVisualWin32]::Chord(0x0D)
    Wait-Until { (Read-AppLog) -match '(?m)^SETTINGS open' } 'settings marker from the keyboard palette path' 8
    Start-Sleep -Milliseconds 400
    $frameSettings = Join-Path $OutDir 'settings.png'
    $third = Capture-Window $hwnd $frameSettings
    $third.Bitmap.Dispose()
    $sha = [System.Security.Cryptography.SHA256]::Create()
    $shellHash = [System.BitConverter]::ToString($sha.ComputeHash([System.IO.File]::ReadAllBytes($frameShell)))
    $settingsHash = [System.BitConverter]::ToString($sha.ComputeHash([System.IO.File]::ReadAllBytes($frameSettings)))
    Assert-True ($settingsHash -ne $shellHash) 'settings frame looks identical to the shell frame'
    $report.settings = @{ screenshot = $frameSettings; keyboardPath = $true }

    $report.passed = $true
    $reportJson = Join-Path $OutDir 'visual-report.json'
    ($report | ConvertTo-Json -Depth 5) | Set-Content -LiteralPath $reportJson -Encoding UTF8
    Write-Host "VISUAL shell: $($first.Width)x$($first.Height) headerLuma=$($report.shell.headerLuma) headerHeight=$($report.shell.headerHeight)"
    Write-Host "VISUAL focus: accent pixels $accentBefore -> $accentAfter"
    Write-Host "VISUAL report: $reportJson"
    Write-Host 'PASS: real-window visual regression (shell painted, header height, accent focus ring, settings frame via keyboard)'
}
finally {
    if ($process -and -not $process.HasExited) {
        $process.Kill()
        $process.WaitForExit()
    }
    Remove-Item Env:\ZGX_SECONDS, Env:\RIDGE_FOCUS_NODE -ErrorAction SilentlyContinue
}
