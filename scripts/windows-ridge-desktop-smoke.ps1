#requires -Version 5.1
<#
M01 terminal usability smoke (CHG-030).

Drives apps/ridge-desktop with real Win32 input: launch, wait for the READY
line and the ConPTY ProcessChanged event, type a PowerShell command that sets
the console title to RIDGE_PTY_OK into the focused terminal and require the
TitleChanged TERM event to carry the marker (the input reached the PTY and the
shell answered), press Ctrl+Shift+P and require the PALETTE open marker while
the terminal still has focus, then close through the normal window path with
exit code 0.

The Win32 keyboard helpers are recovered from the M00.3 workspace-spike smoke
(git history: 1ef403b), trimmed to what a keyboard-only round trip needs.

Manual prerequisite: an unlocked interactive desktop; the script briefly takes
the keyboard.
#>
param(
    [string]$App = (Join-Path $PSScriptRoot '..\target\debug\ridge-desktop.exe'),
    [string]$OutDir = (Join-Path ([System.IO.Path]::GetTempPath()) 'ridge-desktop-smoke'),
    [int]$TimeoutSeconds = 45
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

Add-Type @'
using System;
using System.Runtime.InteropServices;
using System.Text;

public static class RidgeSmokeWin32 {
    [StructLayout(LayoutKind.Sequential)]
    public struct KEYBDINPUT {
        public ushort wVk;
        public ushort wScan;
        public uint dwFlags;
        public uint dwTime;
        public IntPtr dwExtraInfo;
    }

    [StructLayout(LayoutKind.Explicit, Size = 40)]
    public struct INPUT {
        [FieldOffset(0)] public uint type;
        [FieldOffset(8)] public KEYBDINPUT ki;
    }

    [DllImport("user32.dll")] public static extern bool IsWindowVisible(IntPtr hWnd);
    [DllImport("user32.dll")] public static extern bool SetForegroundWindow(IntPtr hWnd);
    [DllImport("user32.dll")] public static extern IntPtr GetForegroundWindow();
    [DllImport("user32.dll", CharSet = CharSet.Unicode)] public static extern int GetWindowText(IntPtr hWnd, StringBuilder text, int maxCount);
    [DllImport("user32.dll")] public static extern uint MapVirtualKeyW(uint code, uint mapType);
    [DllImport("user32.dll", SetLastError = true)] public static extern uint SendInput(uint count, INPUT[] inputs, int size);
    [DllImport("user32.dll")] public static extern bool EnumWindows(EnumWindowsProc callback, IntPtr lParam);
    [DllImport("user32.dll")] public static extern uint GetWindowThreadProcessId(IntPtr hWnd, out uint processId);
    [DllImport("user32.dll")] public static extern bool AttachThreadInput(uint attach, uint attachTo, bool doAttach);
    [DllImport("user32.dll")] public static extern bool BringWindowToTop(IntPtr hWnd);
    [DllImport("user32.dll")] public static extern bool ShowWindow(IntPtr hWnd, int command);
    [DllImport("kernel32.dll")] public static extern uint GetCurrentThreadId();

    /// Take the foreground even when another app owns it: a plain
    /// SetForegroundWindow is refused unless the caller shares the current
    /// foreground window's input queue.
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

    public delegate bool EnumWindowsProc(IntPtr hWnd, IntPtr lParam);

    const uint INPUT_KEYBOARD = 1;
    const uint KEYEVENTF_KEYUP = 0x0002;
    const uint KEYEVENTF_UNICODE = 0x0004;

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
            System.Threading.Thread.Sleep(20);
        }
    }
}
'@

function Read-AppLog {
    try {
        if (Test-Path -LiteralPath $stdoutPath) {
            $stream = [System.IO.File]::Open(
                $stdoutPath,
                [System.IO.FileMode]::Open,
                [System.IO.FileAccess]::Read,
                [System.IO.FileShare]::ReadWrite)
            try {
                $reader = [System.IO.StreamReader]::new($stream, [System.Text.Encoding]::UTF8)
                try { return $reader.ReadToEnd() } finally { $reader.Dispose() }
            } finally { $stream.Dispose() }
        }
    } catch {
        # Between writes; retry on the next poll.
    }
    return ''
}

function Wait-Until {
    param([scriptblock]$Condition, [string]$Description, [double]$Seconds = 8)
    $deadline = [DateTime]::UtcNow.AddSeconds($Seconds)
    while ([DateTime]::UtcNow -lt $deadline) {
        if (& $Condition) { return }
        Start-Sleep -Milliseconds 50
    }
    $log = Read-AppLog
    throw "Timed out waiting for $Description.`n--- app log ---`n$log"
}

function Assert-True {
    param([bool]$Condition, [string]$Message)
    if (-not $Condition) { throw "Assertion failed: $Message" }
}

# Another application taking the foreground makes SendInput go elsewhere;
# retry the activation briefly instead of typing into the wrong window.
function Ensure-Foreground {
    param([IntPtr]$Window, [double]$Seconds = 5)
    $deadline = [DateTime]::UtcNow.AddSeconds($Seconds)
    while ([DateTime]::UtcNow -lt $deadline) {
        if ([RidgeSmokeWin32]::ForceForeground($Window)) { return }
        Start-Sleep -Milliseconds 150
    }
    $title = [RidgeSmokeWin32]::WindowTitle([RidgeSmokeWin32]::GetForegroundWindow())
    throw "app window could not take the foreground (now: '$title')"
}

$process = $null

try {
    # Failsafe: if the interactive close path never runs, the app still exits
    # 0 through its own ZGX_SECONDS timer (a normal window close).
    $env:ZGX_SECONDS = "$TimeoutSeconds"
    $process = Start-Process -FilePath $App -PassThru -RedirectStandardOutput $stdoutPath -RedirectStandardError $stderrPath
    # Cache the process handle so ExitCode is readable after exit (Start-Process
    # with redirected streams leaves it empty until the handle is opened).
    $null = $process.Handle
    $procId = $process.Id
    $script:appHwnd = [IntPtr]::Zero

    Wait-Until {
        if ($script:appHwnd -eq [IntPtr]::Zero) {
            $script:appHwnd = [RidgeSmokeWin32]::FindVisibleWindow($procId, 'Ridge Next')
        }
        $script:appHwnd -ne [IntPtr]::Zero -and (Read-AppLog) -match '(?m)^READY\r?$'
    } 'window and READY line' 20

    $hwnd = $script:appHwnd
    Assert-True ([RidgeSmokeWin32]::WindowTitle($hwnd) -eq 'Ridge Next') 'unexpected window title'
    Write-Host "RUNTIME launch: pid=$procId hwnd=$hwnd"

    # The active terminal subscribes its session events; ProcessChanged means
    # ConPTY came up and the session is ready for input.
    Wait-Until { (Read-AppLog) -match 'TERM event .*ProcessChanged' } 'ConPTY ProcessChanged event' 20
    Write-Host 'RUNTIME pty: ProcessChanged observed (session events retained)'

    Ensure-Foreground $hwnd
    $before = Read-AppLog
    Assert-True ($before -notmatch '(?m)^PALETTE open\r?$') 'palette marker present before any key press'

    # Round trip: typed input reaches the PTY and the shell's response comes
    # back as a TERM event (never asserted from the UI side only). zgx's
    # TerminalEvent carries title/pwd/process/exit, not output bytes, so the
    # shell is asked to set its console title to the marker: the TitleChanged
    # event only happens if the keystrokes reached ConPTY and ran there.
    [RidgeSmokeWin32]::TypeText("`$Host.UI.RawUI.WindowTitle='RIDGE_PTY_OK'")
    Start-Sleep -Milliseconds 250
    [RidgeSmokeWin32]::Chord(0x0D)
    Wait-Until { (Read-AppLog) -match 'TERM event TitleChanged \{ title: "[^"]*RIDGE_PTY_OK' } 'RIDGE_PTY_OK title change in TERM events' 20
    Write-Host 'RUNTIME roundtrip: typed input reached ConPTY and the shell reported RIDGE_PTY_OK back as a TERM event'

    # Ctrl+Shift+P while the terminal has focus: the palette marker must
    # appear (the terminal did not swallow the chord).
    Ensure-Foreground $hwnd
    [RidgeSmokeWin32]::Chord(0x11, 0x10, 0x50)
    Wait-Until { (Read-AppLog) -match '(?m)^PALETTE open\r?$' } 'palette marker from Ctrl+Shift+P' 8
    Write-Host 'RUNTIME palette: Ctrl+Shift+P opened the palette while the terminal had focus'

    # Normal close path (WM_CLOSE): layout/settings save runs, exit code 0.
    Start-Sleep -Milliseconds 400
    Assert-True ($process.CloseMainWindow()) 'CloseMainWindow failed'
    Wait-Until { $process.HasExited } 'process exit after WM_CLOSE' 15
    # Refresh the cached Start-Process view so ExitCode is populated.
    $process.WaitForExit()
    Assert-True ($process.ExitCode -eq 0) "app exited with code $($process.ExitCode)"

    $log = Read-AppLog
    Assert-True ($log -match '(?m)^READY\r?$') 'READY line missing'
    Assert-True ($log -match 'TERM event .*ProcessChanged') 'ProcessChanged evidence missing'
    Assert-True ($log -match 'TERM event TitleChanged \{ title: "[^"]*RIDGE_PTY_OK') 'round-trip evidence missing'
    Assert-True ($log -match '(?m)^PALETTE open\r?$') 'palette marker missing'
    Write-Host "RUNTIME close: normal window close, exit code 0"
    Write-Host "RUNTIME evidence log: $stdoutPath"
    Write-Host 'PASS: ridge-desktop terminal usability (launch, READY, ConPTY ProcessChanged, PTY echo round trip, Ctrl+Shift+P palette, normal close)'
}
finally {
    if ($process -and -not $process.HasExited) {
        $process.Kill()
        $process.WaitForExit()
    }
    Remove-Item Env:\ZGX_SECONDS -ErrorAction SilentlyContinue
}
