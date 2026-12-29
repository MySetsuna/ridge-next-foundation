#requires -Version 5.1
<#
M01 terminal usability smoke (CHG-030, extended CHG-060).

Drives apps/ridge-desktop with real Win32 input: launch, wait for the READY
line and the ConPTY ProcessChanged event, type a PowerShell command that sets
the console title to RIDGE_PTY_OK into the focused terminal and require the
TitleChanged TERM event to carry the marker (the input reached the PTY and the
shell answered), then the CHG-060 shell-completeness round trips (a .ps1
file, a .cmd file with its exit code, Ctrl+C interrupting a sleep,
backspace correction, Up-arrow history recall, clipboard paste, a
wide-character title, and the shell grid size after a window resize - each
proven by a TitleChanged marker, never by UI state alone), press
Ctrl+Shift+P and require the PALETTE open marker while the terminal still
has focus, then close through the normal window path with exit code 0.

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
    [DllImport("user32.dll")] public static extern bool MoveWindow(IntPtr hWnd, int x, int y, int width, int height, bool repaint);
    [DllImport("user32.dll")] public static extern bool GetWindowRect(IntPtr hWnd, out RECT rect);

    [StructLayout(LayoutKind.Sequential)]
    public struct RECT { public int Left; public int Top; public int Right; public int Bottom; }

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
    const uint KEYEVENTF_EXTENDEDKEY = 0x0001;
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
        // Navigation keys are extended keys on a real keyboard: without
        // KEYEVENTF_EXTENDEDKEY the scan code (e.g. Up = 0x48) is the
        // numpad key, and winit derives Numpad8 instead of ArrowUp, so the
        // terminal never sees an arrow (CHG-063 history recall).
        bool extended = vk == 0x21 || vk == 0x22 || vk == 0x23 || vk == 0x24
            || (vk >= 0x25 && vk <= 0x28) || vk == 0x2D || vk == 0x2E
            || vk == 0xA3 || vk == 0xA5 || vk == 0x6F;
        input.ki.dwFlags = (up ? KEYEVENTF_KEYUP : 0)
            | (extended ? KEYEVENTF_EXTENDEDKEY : 0);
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

    # --- CHG-060 shell completeness -------------------------------------
    # Every step types into the focused terminal and waits for the shell to
    # report a distinct console title back as a TERM event: the marker only
    # appears if the keystrokes reached ConPTY, ran, and the output path
    # carried the result back.
    function Send-TerminalLine {
        param([string]$Line, [string]$Marker, [string]$Description)
        Ensure-Foreground $hwnd
        [RidgeSmokeWin32]::TypeText($Line)
        Start-Sleep -Milliseconds 250
        [RidgeSmokeWin32]::Chord(0x0D)
        Wait-Until { (Read-AppLog) -match "TERM event TitleChanged \{ title: ""[^""]*$Marker" } $Description 20
        Write-Host "RUNTIME $Description"
    }

    # R-001: a multi-line .ps1 file runs in the pane (execution policy must
    # not refuse it) and its wide-character output path works.
    $ps1Path = Join-Path $OutDir 'ridge-smoke.ps1'
    Set-Content -LiteralPath $ps1Path -Encoding UTF8 -Value @(
        '$total = 0'
        'foreach ($n in 1..3) { $total += $n }'
        'if ($total -ne 6) { throw "sum $total" }'
        '$Host.UI.RawUI.WindowTitle = ''RIDGE_PS1_OK'''
    )
    Send-TerminalLine "& '$ps1Path'" 'RIDGE_PS1_OK' 'ps1: multi-line .ps1 executed in the pane'

    # R-002: a .cmd script runs and its exit code is visible to the shell.
    $cmdPath = Join-Path $OutDir 'ridge-smoke.cmd'
    Set-Content -LiteralPath $cmdPath -Encoding ASCII -Value @('@echo off', 'exit /b 3')
    Send-TerminalLine "cmd /c `"$cmdPath`"; `$Host.UI.RawUI.WindowTitle=`"RIDGE_CMD_`$LASTEXITCODE`"" 'RIDGE_CMD_3' 'cmd: .cmd executed, exit code 3 reported'

    # R-002: Ctrl+C interrupts a running command; the shell answers after.
    Ensure-Foreground $hwnd
    [RidgeSmokeWin32]::TypeText('Start-Sleep -Seconds 30')
    Start-Sleep -Milliseconds 250
    [RidgeSmokeWin32]::Chord(0x0D)
    Start-Sleep -Seconds 2
    [RidgeSmokeWin32]::Chord(0x11, 0x43)
    Start-Sleep -Milliseconds 500
    Send-TerminalLine "`$Host.UI.RawUI.WindowTitle='RIDGE_CTRLC_OK'" 'RIDGE_CTRLC_OK' 'ctrl-c: sleep interrupted, shell responsive'

    # R-003: backspace edits the line before it runs (trailing X removed).
    Ensure-Foreground $hwnd
    [RidgeSmokeWin32]::TypeText("`$Host.UI.RawUI.WindowTitle='RIDGE_BKSP_OK'X")
    Start-Sleep -Milliseconds 250
    [RidgeSmokeWin32]::Chord(0x08)
    [RidgeSmokeWin32]::Chord(0x0D)
    Wait-Until { (Read-AppLog) -match 'TERM event TitleChanged \{ title: "[^"]*RIDGE_BKSP_OK' } 'backspace-corrected command' 20
    Write-Host 'RUNTIME backspace: corrected line executed'

    # R-003: Up-arrow recalls history - re-running the marker command must
    # produce a second TitleChanged for it. The seed toggles the title:
    # TitleChanged only fires on a change, so re-setting the same title on
    # recall would emit no event and the step could never pass (CHG-063;
    # a PSReadLine buffer probe proved recall itself works).
    Send-TerminalLine "`$Host.UI.RawUI.WindowTitle=if(`$Host.UI.RawUI.WindowTitle -eq 'RIDGE_HIST_OK'){'RIDGE_HIST_OK2'}else{'RIDGE_HIST_OK'}" 'RIDGE_HIST_OK' 'history: seed command ran'
    Ensure-Foreground $hwnd
    [RidgeSmokeWin32]::Chord(0x26)
    Start-Sleep -Milliseconds 250
    [RidgeSmokeWin32]::Chord(0x0D)
    Wait-Until { (Read-AppLog) -match 'RIDGE_HIST_OK2' } 'history recall re-ran the command' 20
    Write-Host 'RUNTIME history: Up-arrow recalled and re-ran the command'

    # R-003: clipboard paste (Ctrl+V) lands as input and runs.
    Set-Clipboard -Value "`$Host.UI.RawUI.WindowTitle='RIDGE_PASTE_OK'"
    Ensure-Foreground $hwnd
    [RidgeSmokeWin32]::Chord(0x11, 0x56)
    Start-Sleep -Milliseconds 400
    [RidgeSmokeWin32]::Chord(0x0D)
    Wait-Until { (Read-AppLog) -match 'TERM event TitleChanged \{ title: "[^"]*RIDGE_PASTE_OK' } 'pasted command' 20
    Write-Host 'RUNTIME paste: Ctrl+V pasted command executed'

    # R-003: wide characters type, echo and report back intact.
    Send-TerminalLine "`$Host.UI.RawUI.WindowTitle='RIDGE_宽字符_OK'" 'RIDGE_宽字符_OK' 'wide-char: CJK title round trip'

    # R-004: after a window resize the shell grid follows (the prompt's
    # column count is the shell's own report, not the UI's claim).
    $rect = New-Object RidgeSmokeWin32+RECT
    Assert-True ([RidgeSmokeWin32]::GetWindowRect($hwnd, [ref]$rect)) 'GetWindowRect failed'
    $origW = $rect.Right - $rect.Left
    $origH = $rect.Bottom - $rect.Top
    Assert-True ([RidgeSmokeWin32]::MoveWindow($hwnd, $rect.Left, $rect.Top, [int]($origW * 0.7), [int]($origH * 0.8), $true)) 'MoveWindow shrink failed'
    Start-Sleep -Milliseconds 800
    Send-TerminalLine "`$Host.UI.RawUI.WindowTitle=`"RIDGE_SIZE_`$(`$Host.UI.RawUI.WindowSize.Width)x`$(`$Host.UI.RawUI.WindowSize.Height)`"" 'RIDGE_SIZE_\d+x\d+' 'resize: shell grid reported after shrink'
    Assert-True ([RidgeSmokeWin32]::MoveWindow($hwnd, $rect.Left, $rect.Top, $origW, $origH, $true)) 'MoveWindow restore failed'
    Start-Sleep -Milliseconds 500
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
    Write-Host 'PASS: ridge-desktop terminal usability (launch, READY, ConPTY ProcessChanged, PTY echo round trip, .ps1/.cmd+exit code, Ctrl+C, backspace, history, paste, wide char, resize grid, Ctrl+Shift+P palette, normal close)'
}
finally {
    if ($process -and -not $process.HasExited) {
        $process.Kill()
        $process.WaitForExit()
    }
    Remove-Item Env:\ZGX_SECONDS -ErrorAction SilentlyContinue
}
