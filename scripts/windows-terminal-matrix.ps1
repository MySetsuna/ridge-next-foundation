#requires -Version 7
<#
M00 minimum PTY matrix, end to end on Windows.

Part A - selection/copy: runs a real command that prints a known token, drags
a mouse selection over it in the terminal view and copies it out with Ctrl+C
(falling back to Ctrl+Shift+C), asserting the native clipboard holds the
token.

Part B - mouse reporting: runs a child that switches the terminal into X10
mouse reporting, blocks reading its stdin, and prints whatever bytes come back
through the PTY; a real click over the terminal must arrive as an
`ESC [ M` report.

Manual prerequisite: an unlocked interactive desktop; the script takes the
pointer/keyboard briefly and writes the clipboard.
#>
param(
    [string]$Spike = (Join-Path $PSScriptRoot '..\target\debug\ridge-terminal-spike.exe'),
    [string]$OutDir = (Join-Path ([System.IO.Path]::GetTempPath()) 'ridge-terminal-matrix'),
    # Directory holding Windows Terminal's conpty.dll + OpenConsole.exe (from
    # the Microsoft.Windows.Console.ConPTY package). Prepended to PATH for the
    # spike processes: without it Windows 10's inbox ConPTY strips the
    # program's mouse DECSETs and Part B can only report DEFERRED. Windows 11
    # does not need it (its inbox ConPTY forwards them).
    [string]$ConptyDir = '',
    [int]$TimeoutSeconds = 60
)

$ErrorActionPreference = 'Stop'
Set-StrictMode -Version Latest

$originalPath = $env:PATH
if ($ConptyDir) {
    if (-not (Test-Path -LiteralPath (Join-Path $ConptyDir 'conpty.dll'))) {
        throw "ConptyDir must contain conpty.dll: $ConptyDir"
    }
    $ConptyDir = (Resolve-Path -LiteralPath $ConptyDir).Path
    $env:PATH = "$ConptyDir;$env:PATH"
    Write-Host "RUNTIME conpty: Windows Terminal conpty.dll active from $ConptyDir"
}

if (-not (Test-Path -LiteralPath $Spike)) {
    throw "Spike binary not found: $Spike. Run: cargo build -p ridge-terminal-spike"
}
$Spike = (Resolve-Path -LiteralPath $Spike).Path
New-Item -ItemType Directory -Force -Path $OutDir | Out-Null

Add-Type @'
using System;
using System.Runtime.InteropServices;
using System.Text;

public static class MatrixWin32 {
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

    [StructLayout(LayoutKind.Explicit, Size = 40)]
    public struct INPUT {
        [FieldOffset(0)] public uint type;
        [FieldOffset(8)] public KEYBDINPUT ki;
    }

    [DllImport("user32.dll")] public static extern bool IsWindowVisible(IntPtr hWnd);
    [DllImport("user32.dll", CharSet = CharSet.Unicode)] public static extern int GetWindowText(IntPtr hWnd, StringBuilder text, int maxCount);
    [DllImport("user32.dll")] public static extern bool EnumWindows(EnumWindowsProc callback, IntPtr lParam);
    [DllImport("user32.dll")] public static extern uint GetWindowThreadProcessId(IntPtr hWnd, out uint processId);
    [DllImport("user32.dll")] public static extern bool ShowWindow(IntPtr hWnd, int nCmdShow);
    [DllImport("user32.dll")] public static extern bool SetForegroundWindow(IntPtr hWnd);
    [DllImport("user32.dll")] public static extern IntPtr GetForegroundWindow();
    [DllImport("user32.dll")] public static extern bool ClientToScreen(IntPtr hWnd, ref POINT point);
    [DllImport("user32.dll")] public static extern bool SetCursorPos(int x, int y);
    [DllImport("user32.dll")] public static extern void mouse_event(uint flags, uint dx, uint dy, uint data, UIntPtr extraInfo);
    [DllImport("user32.dll")] public static extern uint MapVirtualKeyW(uint code, uint mapType);
    [DllImport("user32.dll", SetLastError = true)] public static extern uint SendInput(uint count, INPUT[] inputs, int size);

    [DllImport("user32.dll", SetLastError = true)] public static extern bool OpenClipboard(IntPtr hWnd);
    [DllImport("user32.dll")] public static extern bool CloseClipboard();
    [DllImport("user32.dll")] public static extern IntPtr GetClipboardData(uint format);
    [DllImport("kernel32.dll", SetLastError = true)] public static extern IntPtr GlobalLock(IntPtr memory);
    [DllImport("kernel32.dll", SetLastError = true)] public static extern bool GlobalUnlock(IntPtr memory);

    public delegate bool EnumWindowsProc(IntPtr hWnd, IntPtr lParam);

    const uint INPUT_KEYBOARD = 1;
    const uint KEYEVENTF_KEYUP = 0x0002;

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

    static void Send(INPUT[] inputs) {
        uint sent = SendInput((uint)inputs.Length, inputs, Marshal.SizeOf(typeof(INPUT)));
        if (sent != inputs.Length) {
            throw new InvalidOperationException("SendInput failed: " + Marshal.GetLastWin32Error());
        }
    }

    public static void Chord(params ushort[] vks) {
        INPUT[] inputs = new INPUT[vks.Length * 2];
        for (int i = 0; i < vks.Length; i++) inputs[i] = Key(vks[i], false);
        for (int i = 0; i < vks.Length; i++) inputs[vks.Length + i] = Key(vks[vks.Length - 1 - i], true);
        Send(inputs);
    }

    public static void MoveToClient(IntPtr hWnd, int x, int y) {
        POINT point = new POINT();
        point.X = x;
        point.Y = y;
        if (!ClientToScreen(hWnd, ref point)) throw new InvalidOperationException("ClientToScreen failed");
        if (!SetCursorPos(point.X, point.Y)) throw new InvalidOperationException("SetCursorPos failed");
    }

    public static void ClickClient(IntPtr hWnd, int x, int y) {
        MoveToClient(hWnd, x, y);
        System.Threading.Thread.Sleep(80);
        mouse_event(0x0002, 0, 0, 0, UIntPtr.Zero);
        System.Threading.Thread.Sleep(60);
        mouse_event(0x0004, 0, 0, 0, UIntPtr.Zero);
    }

    public static void DragClient(IntPtr hWnd, int fromX, int fromY, int toX, int toY) {
        MoveToClient(hWnd, fromX, fromY);
        System.Threading.Thread.Sleep(100);
        mouse_event(0x0002, 0, 0, 0, UIntPtr.Zero);
        System.Threading.Thread.Sleep(120);
        int steps = 8;
        for (int i = 1; i <= steps; i++) {
            MoveToClient(hWnd, fromX + (toX - fromX) * i / steps, fromY + (toY - fromY) * i / steps);
            System.Threading.Thread.Sleep(30);
        }
        System.Threading.Thread.Sleep(120);
        mouse_event(0x0004, 0, 0, 0, UIntPtr.Zero);
    }

    public static string ClipboardText() {
        for (int attempt = 0; attempt < 10; attempt++) {
            if (OpenClipboard(IntPtr.Zero)) {
                try {
                    IntPtr handle = GetClipboardData(13);
                    if (handle == IntPtr.Zero) return string.Empty;
                    IntPtr pointer = GlobalLock(handle);
                    if (pointer == IntPtr.Zero) return string.Empty;
                    try { return Marshal.PtrToStringUni(pointer) ?? string.Empty; } finally { GlobalUnlock(handle); }
                } finally {
                    CloseClipboard();
                }
            }
            System.Threading.Thread.Sleep(50);
        }
        return string.Empty;
    }
}
'@

function Read-MatrixLog {
    param([string]$Path)
    try {
        if (Test-Path -LiteralPath $Path) {
            $stream = [System.IO.File]::Open($Path, [System.IO.FileMode]::Open, [System.IO.FileAccess]::Read, [System.IO.FileShare]::ReadWrite)
            try {
                $reader = [System.IO.StreamReader]::new($stream, [System.Text.Encoding]::UTF8)
                try { return $reader.ReadToEnd() } finally { $reader.Dispose() }
            } finally { $stream.Dispose() }
        }
    } catch { }
    return ''
}

function Wait-Until {
    param([scriptblock]$Condition, [string]$Description, [double]$Seconds = 10)
    $deadline = [DateTime]::UtcNow.AddSeconds($Seconds)
    while ([DateTime]::UtcNow -lt $deadline) {
        if (& $Condition) { return }
        Start-Sleep -Milliseconds 100
    }
    throw "Timed out waiting for $Description"
}

function Assert-True {
    param([bool]$Condition, [string]$Message)
    if (-not $Condition) { throw "Assertion failed: $Message" }
}

# Foreground rights are flaky while another app is active; activate through
# SetForegroundWindow, falling back to a click on the spike's own header.
function Ensure-Activation {
    param([IntPtr]$Window)
    for ($attempt = 0; $attempt -lt 8; $attempt++) {
        [MatrixWin32]::ShowWindow($Window, 9) | Out-Null
        [MatrixWin32]::SetForegroundWindow($Window) | Out-Null
        Start-Sleep -Milliseconds 150
        if ([MatrixWin32]::GetForegroundWindow() -eq $Window) { return }
        [MatrixWin32]::ClickClient($Window, 200, 24)
        Start-Sleep -Milliseconds 250
        if ([MatrixWin32]::GetForegroundWindow() -eq $Window) { return }
    }
    throw "spike window could not take the foreground (close or move whatever is covering it)"
}

function Start-Spike {
    param([string]$Command, [string]$Tag)
    $stdoutPath = Join-Path $OutDir "$Tag.stdout.log"
    $stderrPath = Join-Path $OutDir "$Tag.stderr.log"
    Remove-Item -LiteralPath $stdoutPath, $stderrPath -ErrorAction SilentlyContinue
    $env:ZGX_SECONDS = "$TimeoutSeconds"
    $env:RIDGE_TERM_COMMAND = $Command
    $process = Start-Process -FilePath $Spike -PassThru -RedirectStandardOutput $stdoutPath -RedirectStandardError $stderrPath
    $script:spikeHwnd = [IntPtr]::Zero
    Wait-Until {
        if ($script:spikeHwnd -eq [IntPtr]::Zero) {
            $script:spikeHwnd = [MatrixWin32]::FindVisibleWindow($process.Id, 'Ridge terminal spike')
        }
        $script:spikeHwnd -ne [IntPtr]::Zero -and (Read-MatrixLog $stdoutPath) -match '(?m)^READY$'
    } "spike READY ($Tag)" 15
    [MatrixWin32]::ShowWindow($script:spikeHwnd, 9) | Out-Null
    [MatrixWin32]::SetForegroundWindow($script:spikeHwnd) | Out-Null
    Ensure-Activation $script:spikeHwnd
    return [pscustomobject]@{ Process = $process; Hwnd = $script:spikeHwnd; Log = $stdoutPath }
}

function Stop-Spike {
    param($Session)
    if ($Session.Process -and -not $Session.Process.HasExited) {
        Assert-True ($Session.Process.CloseMainWindow()) 'CloseMainWindow failed'
        $deadline = [DateTime]::UtcNow.AddSeconds(10)
        while (-not $Session.Process.HasExited -and [DateTime]::UtcNow -lt $deadline) {
            Start-Sleep -Milliseconds 100
        }
        if (-not $Session.Process.HasExited) {
            $Session.Process.Kill($true)
            $Session.Process.WaitForExit()
        }
    }
    Remove-Item Env:\ZGX_SECONDS, Env:\RIDGE_TERM_COMMAND -ErrorAction SilentlyContinue
    return $Session.Process.ExitCode
}

# ---------------------------------------------------------------------------
# Part A: mouse selection + copy to the native clipboard.
# ---------------------------------------------------------------------------
Write-Host "== selection / copy =="
$sessionA = Start-Spike -Command "powershell -NoProfile -Command `"Write-Output 'RIDGE_SELECT_OK'; Start-Sleep -Seconds 60`"" -Tag 'select'
try {
    # The terminal view starts below the32pt header with8pt padding; the echo
    # sits on the first grid row. Drag across it, then copy the selection.
    Start-Sleep -Seconds 2
    [MatrixWin32]::DragClient($sessionA.Hwnd, 12, 57, 180, 57)
    Start-Sleep -Milliseconds 400
    [MatrixWin32]::Chord(0x11, 0x43)
    Start-Sleep -Milliseconds 600
    $copied = [MatrixWin32]::ClipboardText()
    if ($copied -notmatch 'RIDGE_SELECT_OK') {
        [MatrixWin32]::Chord(0x11, 0x10, 0x43)
        Start-Sleep -Milliseconds 600
        $copied = [MatrixWin32]::ClipboardText()
    }
    Assert-True ($copied -match 'RIDGE_SELECT_OK') "selection copy failed; clipboard='$copied'"
    Write-Host "RUNTIME selection: drag + copy put '$copied' on the native clipboard"
}
finally {
    $exitA = Stop-Spike $sessionA
}
Assert-True ($exitA -eq 0) "spike A exited with $exitA"
Write-Host 'RUNTIME selection: normal close, exit code 0'

# ---------------------------------------------------------------------------
# Part B: X10 mouse reporting through the real PTY.
# ---------------------------------------------------------------------------
Write-Host "== mouse reporting =="
$mouseFailed = $false
# The child needs raw console input (no line buffering) before it can read a
# mouse report as it arrives; -EncodedCommand keeps the quoting honest.
$childScript = @'
$ErrorActionPreference = "Stop"
Add-Type @"
using System;
using System.Runtime.InteropServices;
public static class RawConsole {
    [DllImport("kernel32.dll")] public static extern IntPtr GetStdHandle(int n);
    [DllImport("kernel32.dll")] public static extern bool GetConsoleMode(IntPtr h, out uint m);
    [DllImport("kernel32.dll")] public static extern bool SetConsoleMode(IntPtr h, uint m);
}
"@
[Console]::Out.Write([char]27 + "[?1000h")
[Console]::Out.Flush()
$h = [RawConsole]::GetStdHandle(-10)
$m = [uint32]0
[RawConsole]::GetConsoleMode($h, [ref]$m) | Out-Null
$m = ($m -band (-bnot [uint32]0x7)) -bor 0x200
[RawConsole]::SetConsoleMode($h, $m) | Out-Null
$in = [Console]::OpenStandardInput()
$buf = New-Object byte[] 128
$n = $in.Read($buf, 0, 128)
$hex = if ($n -gt 0) { ($buf[0..($n - 1)] | ForEach-Object { $_.ToString("x2") }) -join " " } else { "" }
$report = "MOUSE " + $hex
[Console]::Out.WriteLine($report)
# The child's stdout is the terminal screen; the smoke reads this file.
[System.IO.File]::WriteAllText([System.IO.Path]::Combine([System.IO.Path]::GetTempPath(), "ridge-mouse-report.txt"), $report)
[Console]::Out.Write([char]27 + "[?1000l")
while ($true) { Start-Sleep -Milliseconds 500 }
'@
$encoded = [Convert]::ToBase64String([Text.Encoding]::Unicode.GetBytes($childScript))
$reportPath = Join-Path ([System.IO.Path]::GetTempPath()) 'ridge-mouse-report.txt'
Remove-Item -LiteralPath $reportPath -ErrorAction SilentlyContinue
$sessionB = $null
try {
    $sessionB = Start-Spike -Command "powershell -NoProfile -EncodedCommand $encoded" -Tag 'mouse'
    # Let the child enable mouse reporting and block on its stdin, then make
    # sure the click can land on our window (foreground rights are flaky while
    # another application is active).
    Start-Sleep -Seconds 2
    Ensure-Activation $sessionB.Hwnd
    [MatrixWin32]::ClickClient($sessionB.Hwnd, 300, 300)
    Assert-True ([MatrixWin32]::GetForegroundWindow() -eq $sessionB.Hwnd) 'spike lost the foreground at click time'
    Wait-Until { Test-Path -LiteralPath $reportPath } 'mouse bytes back through the PTY' 10
    $line = (Get-Content -LiteralPath $reportPath -Raw).Trim()
    $isReport = ($line -match '1b 5b 4d') -or ($line -match '1b 5b 3c')
    Assert-True $isReport "expected an X10 (ESC [ M) or SGR (ESC [ <) mouse report, got: '$line'"
    Write-Host "RUNTIME mouse: click returned through ConPTY as '$line'"
}
catch {
    # Recorded as a matrix FAIL, not hidden: attribution in
    # docs/development/terminal-spike.md (the view's pointer path emits no
    # report; programmatic ESC [ M bytes do reach the child).
    $mouseFailed = $true
    Write-Host "FAIL: mouse reporting end-to-end: $($_.Exception.Message)"
}
finally {
    if ($sessionB) { $exitB = Stop-Spike $sessionB } else { $exitB = 0 }
    Remove-Item -LiteralPath $reportPath -ErrorAction SilentlyContinue
}
if ($exitB -ne 0) { throw "spike B exited with $exitB" }
Write-Host 'RUNTIME mouse: normal close, exit code 0'

$env:PATH = $originalPath
if ($mouseFailed) {
    if ($ConptyDir) {
        Write-Host "FAIL: mouse reporting still failing with Windows Terminal conpty.dll from $ConptyDir - selection/copy PASS; see docs/development/terminal-spike.md"
    } else {
        Write-Host 'DEFERRED: mouse reporting blocked by Windows 10 inbox ConPTY (it strips the program ESC[?1000h/?1006h; zeronsh/zgx#3633) - rerun with -ConptyDir <dir holding conpty.dll+OpenConsole.exe from Microsoft.Windows.Console.ConPTY>; selection/copy PASS'
    }
    exit 1
}
Write-Host 'PASS: PTY minimum matrix end to end (selection/copy, mouse reporting)'
