#requires -Version 7
<#
M00.4 terminal spike smoke.

Launches apps/ridge-terminal-spike with a real ConPTY command that emits an
OSC 52 clipboard payload (ASCII + CJK), floods 20,000 lines and then exits 0.
Asserts the payload arrives on the native clipboard intact, the grid reports a
size, a native resize changes the grid, the window stays responsive during the
flood, and the session exits 0 before a normal window close.

Manual prerequisite: an unlocked interactive desktop (the window must be able
to lay out and draw).
#>
param(
    [string]$Spike = (Join-Path $PSScriptRoot '..\target\debug\ridge-terminal-spike.exe'),
    [string]$OutDir = (Join-Path ([System.IO.Path]::GetTempPath()) 'ridge-terminal-spike'),
    [int]$TimeoutSeconds = 60
)

$ErrorActionPreference = 'Stop'
Set-StrictMode -Version Latest

if (-not (Test-Path -LiteralPath $Spike)) {
    throw "Spike binary not found: $Spike. Run: cargo build -p ridge-terminal-spike"
}
$Spike = (Resolve-Path -LiteralPath $Spike).Path
New-Item -ItemType Directory -Force -Path $OutDir | Out-Null
$stdoutPath = Join-Path $OutDir 'spike.stdout.log'
$stderrPath = Join-Path $OutDir 'spike.stderr.log'
Remove-Item -LiteralPath $stdoutPath, $stderrPath -ErrorAction SilentlyContinue

$payload = 'RIDGE_TERM_OK ' + [char]0x4F60 + [char]0x597D
$payload64 = [Convert]::ToBase64String([Text.Encoding]::UTF8.GetBytes($payload))
# The inner PowerShell writes the OSC 52 sequence from characters (no raw
# control bytes in the command line), floods, sleeps so the smoke can resize,
# and exits 0.
$inner = "[Console]::Out.Write([char]27 + ']52;c;' + [Convert]::ToBase64String([Text.Encoding]::UTF8.GetBytes('$payload')) + [char]7); for (`$i=1; `$i -le 20000; `$i++) { 'line ' + `$i }; 'flood-end'; Start-Sleep -Seconds 8; exit 0"
$command = "powershell -NoProfile -Command `"$inner`""

Add-Type @'
using System;
using System.Runtime.InteropServices;
using System.Text;

public static class TermWin32 {
    [StructLayout(LayoutKind.Sequential)]
    public struct RECT { public int Left, Top, Right, Bottom; }

    [DllImport("user32.dll")] public static extern bool IsWindowVisible(IntPtr hWnd);
    [DllImport("user32.dll", CharSet = CharSet.Unicode)] public static extern int GetWindowText(IntPtr hWnd, StringBuilder text, int maxCount);
    [DllImport("user32.dll")] public static extern bool EnumWindows(EnumWindowsProc callback, IntPtr lParam);
    [DllImport("user32.dll")] public static extern uint GetWindowThreadProcessId(IntPtr hWnd, out uint processId);
    [DllImport("user32.dll")] public static extern bool GetWindowRect(IntPtr hWnd, out RECT rect);
    [DllImport("user32.dll")] public static extern bool GetClientRect(IntPtr hWnd, out RECT rect);
    [DllImport("user32.dll")] public static extern bool SetWindowPos(IntPtr hWnd, IntPtr after, int x, int y, int cx, int cy, uint flags);

    [DllImport("user32.dll", SetLastError = true)] public static extern bool OpenClipboard(IntPtr hWnd);
    [DllImport("user32.dll")] public static extern bool CloseClipboard();
    [DllImport("user32.dll")] public static extern IntPtr GetClipboardData(uint format);
    [DllImport("kernel32.dll", SetLastError = true)] public static extern IntPtr GlobalLock(IntPtr memory);
    [DllImport("kernel32.dll", SetLastError = true)] public static extern bool GlobalUnlock(IntPtr memory);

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

    public static string ClientSize(IntPtr hWnd) {
        RECT rect;
        GetClientRect(hWnd, out rect);
        return (rect.Right - rect.Left) + "x" + (rect.Bottom - rect.Top);
    }
}
'@

function Read-TermLog {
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
    param([scriptblock]$Condition, [string]$Description, [double]$Seconds = 10)
    $deadline = [DateTime]::UtcNow.AddSeconds($Seconds)
    while ([DateTime]::UtcNow -lt $deadline) {
        if (& $Condition) { return }
        Start-Sleep -Milliseconds 100
    }
    $log = Read-TermLog
    throw "Timed out waiting for $Description.`n--- spike log ---`n$log"
}

function Assert-True {
    param([bool]$Condition, [string]$Message)
    if (-not $Condition) { throw "Assertion failed: $Message" }
}

function Get-GridSizes {
    $log = Read-TermLog
    $matches = [regex]::Matches($log, 'TERM state columns=(\d+) rows=(\d+)')
    $sizes = @()
    foreach ($m in $matches) {
        $sizes += ,@([int]$m.Groups[1].Value, [int]$m.Groups[2].Value)
    }
    return $sizes
}

$process = $null

try {
    $env:ZGX_SECONDS = "$TimeoutSeconds"
    $env:RIDGE_TERM_COMMAND = $command
    $process = Start-Process -FilePath $Spike -PassThru -RedirectStandardOutput $stdoutPath -RedirectStandardError $stderrPath
    $procId = $process.Id
    $script:termHwnd = [IntPtr]::Zero

    Wait-Until {
        if ($script:termHwnd -eq [IntPtr]::Zero) {
            $script:termHwnd = [TermWin32]::FindVisibleWindow($procId, 'Ridge terminal spike')
        }
        $script:termHwnd -ne [IntPtr]::Zero -and (Read-TermLog) -match '(?m)^READY$'
    } 'spike window and READY line' 15

    $hwnd = $script:termHwnd
    Write-Host "RUNTIME launch: pid=$procId hwnd=$hwnd"
    Assert-True ((Read-TermLog) -match '(?m)^TERM options command=Some\("powershell') 'command option not recorded'

    # The session starts: a foreground process is reported.
    Wait-Until { (Read-TermLog) -match 'TERM event ProcessChanged' } 'ConPTY session start' 15
    Write-Host 'RUNTIME pty: ConPTY session started (ProcessChanged)'

    # OSC 52 through the real byte path: ConPTY -> parser -> clipboard, CJK intact.
    $expected = $payload
    Wait-Until { [TermWin32]::ClipboardText() -eq $expected } 'OSC 52 clipboard payload (ASCII + CJK)' 20
    Write-Host "RUNTIME osc52: clipboard holds payload ($payload)"

    # The grid reports a size while the session is alive.
    Wait-Until {
        $sizes = @(Get-GridSizes | Where-Object { $_[0] -gt 0 -and $_[1] -gt 0 })
        $sizes.Count -gt 0
    } 'grid size report' 15
    $before = @(Get-GridSizes | Where-Object { $_[0] -gt 0 -and $_[1] -gt 0 })[-1]
    $beforeText = "$($before[0])x$($before[1])"
    Write-Host "RUNTIME grid: initial ${beforeText}"

    # Sustained output keeps the window responsive.
    Assert-True $process.Responding 'window stopped responding during flood'
    Write-Host 'RUNTIME soak: window responding during 20k-line flood'

    # A native resize must change the grid.
    $windowRect = New-Object TermWin32+RECT
    Assert-True ([TermWin32]::GetWindowRect($hwnd, [ref]$windowRect)) 'GetWindowRect failed'
    $clientRect = New-Object TermWin32+RECT
    Assert-True ([TermWin32]::GetClientRect($hwnd, [ref]$clientRect)) 'GetClientRect failed'
    $outerWidth = $windowRect.Right - $windowRect.Left
    $outerHeight = $windowRect.Bottom - $windowRect.Top
    $frameWidth = $outerWidth - ($clientRect.Right - $clientRect.Left)
    $frameHeight = $outerHeight - ($clientRect.Bottom - $clientRect.Top)
    $targetWidth = 1100 + $frameWidth
    $targetHeight = 640 + $frameHeight
    Assert-True ([TermWin32]::SetWindowPos($hwnd, [IntPtr]::Zero, 0, 0, $targetWidth, $targetHeight, 0x0002 -bor 0x0004)) 'SetWindowPos failed'
    Wait-Until {
        $sizes = @(Get-GridSizes | Where-Object { $_[0] -gt 0 -and $_[1] -gt 0 -and "$($_[0])x$($_[1])" -ne $beforeText })
        $sizes.Count -gt 0
    } 'grid resize' 10
    $after = @(Get-GridSizes | Where-Object { $_[0] -gt 0 })[-1]
    Write-Host "RUNTIME resize: grid ${beforeText} -> $($after[0])x$($after[1]) (client $([TermWin32]::ClientSize($hwnd)))"

    # The flood finishes and the session exits 0.
    Wait-Until { (Read-TermLog) -match 'TERM event Exited \{ code: 0 \}' } 'clean session exit' 30
    Assert-True $process.Responding 'window not responding after flood'
    Write-Host 'RUNTIME exit: session exited with code 0 after sustained output'

    # Close through the normal path.
    Assert-True ($process.CloseMainWindow()) 'CloseMainWindow failed'
    Wait-Until { $process.HasExited } 'process exit after WM_CLOSE' 10
    Assert-True ($process.ExitCode -eq 0) "spike exited with code $($process.ExitCode)"

    $log = Read-TermLog
    Assert-True ($log -match 'TERM closed columns=\d+ rows=\d+ exited=Some\(0\)') 'final terminal report missing'
    Write-Host 'RUNTIME close: normal window close, exit code 0'
    Write-Host "RUNTIME evidence log: $stdoutPath"
    Write-Host 'PASS: terminal spike (launch, ConPTY, OSC 52 ASCII+CJK clipboard, grid size, responsiveness, resize, clean exit, close)'
}
finally {
    if ($process -and -not $process.HasExited) {
        $process.Kill($true)
        $process.WaitForExit()
    }
    Remove-Item Env:\ZGX_SECONDS, Env:\RIDGE_TERM_COMMAND -ErrorAction SilentlyContinue
}
