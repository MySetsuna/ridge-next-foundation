#requires -Version 7
<#
M00.3 workspace spike smoke.

Drives apps/ridge-workspace-spike with real Win32 input: launch, command
palette (Ctrl+K) commands, modal open/close with focus restoration, dock drag
reorder, tab close, and versioned layout persistence across a clean start and
a normal close.

Manual prerequisite: an unlocked interactive desktop; the script briefly takes
the keyboard and pointer.
#>
param(
    [string]$Spike = (Join-Path $PSScriptRoot '..\target\debug\ridge-workspace-spike.exe'),
    [string]$OutDir = (Join-Path ([System.IO.Path]::GetTempPath()) 'ridge-workspace-spike'),
    [int]$TimeoutSeconds = 30
)

$ErrorActionPreference = 'Stop'
Set-StrictMode -Version Latest

if (-not (Test-Path -LiteralPath $Spike)) {
    throw "Spike binary not found: $Spike. Run: cargo build -p ridge-workspace-spike"
}
$Spike = (Resolve-Path -LiteralPath $Spike).Path
New-Item -ItemType Directory -Force -Path $OutDir | Out-Null
$stdoutPath = Join-Path $OutDir 'spike.stdout.log'
$stderrPath = Join-Path $OutDir 'spike.stderr.log'
$layoutPath = Join-Path $OutDir 'layout.json'
Remove-Item -LiteralPath $stdoutPath, $stderrPath, $layoutPath -ErrorAction SilentlyContinue

Add-Type @'
using System;
using System.Runtime.InteropServices;
using System.Text;

public static class SpikeWin32 {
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
    [DllImport("user32.dll")] public static extern bool ShowWindow(IntPtr hWnd, int nCmdShow);
    [DllImport("user32.dll")] public static extern bool SetForegroundWindow(IntPtr hWnd);
    [DllImport("user32.dll")] public static extern IntPtr GetForegroundWindow();
    [DllImport("user32.dll", CharSet = CharSet.Unicode)] public static extern int GetWindowText(IntPtr hWnd, StringBuilder text, int maxCount);
    [DllImport("user32.dll")] public static extern bool ClientToScreen(IntPtr hWnd, ref POINT point);
    [DllImport("user32.dll")] public static extern bool SetCursorPos(int x, int y);
    [DllImport("user32.dll")] public static extern void mouse_event(uint flags, uint dx, uint dy, uint data, UIntPtr extraInfo);
    [DllImport("user32.dll")] public static extern uint MapVirtualKeyW(uint code, uint mapType);
    [DllImport("user32.dll", SetLastError = true)] public static extern uint SendInput(uint count, INPUT[] inputs, int size);
    [DllImport("user32.dll")] public static extern bool EnumWindows(EnumWindowsProc callback, IntPtr lParam);
    [DllImport("user32.dll")] public static extern uint GetWindowThreadProcessId(IntPtr hWnd, out uint processId);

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

    public static void MoveToClient(IntPtr hWnd, int x, int y, double scale) {
        POINT point = new POINT();
        point.X = (int)Math.Round(x * scale);
        point.Y = (int)Math.Round(y * scale);
        if (!ClientToScreen(hWnd, ref point)) throw new InvalidOperationException("ClientToScreen failed");
        if (!SetCursorPos(point.X, point.Y)) throw new InvalidOperationException("SetCursorPos failed");
    }

    public static void ClickClient(IntPtr hWnd, int x, int y, double scale) {
        MoveToClient(hWnd, x, y, scale);
        System.Threading.Thread.Sleep(80);
        mouse_event(0x0002, 0, 0, 0, UIntPtr.Zero);
        System.Threading.Thread.Sleep(60);
        mouse_event(0x0004, 0, 0, 0, UIntPtr.Zero);
    }

    public static void DragClient(IntPtr hWnd, int fromX, int fromY, int toX, int toY, double scale) {
        MoveToClient(hWnd, fromX, fromY, scale);
        System.Threading.Thread.Sleep(100);
        mouse_event(0x0002, 0, 0, 0, UIntPtr.Zero);
        System.Threading.Thread.Sleep(120);
        int steps = 8;
        for (int i = 1; i <= steps; i++) {
            int x = fromX + (toX - fromX) * i / steps;
            int y = fromY + (toY - fromY) * i / steps;
            MoveToClient(hWnd, x, y, scale);
            System.Threading.Thread.Sleep(30);
        }
        System.Threading.Thread.Sleep(120);
        mouse_event(0x0004, 0, 0, 0, UIntPtr.Zero);
    }
}
'@

function Read-SpikeLog {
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
    $log = Read-SpikeLog
    throw "Timed out waiting for $Description.`n--- spike log ---`n$log"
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
        [SpikeWin32]::SetForegroundWindow($Window) | Out-Null
        if ([SpikeWin32]::GetForegroundWindow() -eq $Window) { return }
        Start-Sleep -Milliseconds 150
    }
    $title = [SpikeWin32]::WindowTitle([SpikeWin32]::GetForegroundWindow())
    throw "spike window could not take the foreground (now: '$title')"
}

$process = $null

try {
    $env:ZGX_SECONDS = "$TimeoutSeconds"
    $env:RIDGE_LAYOUT_PATH = $layoutPath
    $process = Start-Process -FilePath $Spike -PassThru -RedirectStandardOutput $stdoutPath -RedirectStandardError $stderrPath
    $procId = $process.Id
    $script:spikeHwnd = [IntPtr]::Zero

    Wait-Until {
        if ($script:spikeHwnd -eq [IntPtr]::Zero) {
            $script:spikeHwnd = [SpikeWin32]::FindVisibleWindow($procId, 'Ridge workspace spike')
        }
        $script:spikeHwnd -ne [IntPtr]::Zero -and (Read-SpikeLog) -match '(?m)^READY$'
    } 'spike window and READY line' 15

    $hwnd = $script:spikeHwnd
    Assert-True ([SpikeWin32]::WindowTitle($hwnd) -eq 'Ridge workspace spike') 'unexpected window title'
    Write-Host "RUNTIME launch: pid=$procId hwnd=$hwnd"

    Wait-Until { (Read-SpikeLog) -match '(?m)^LAYOUT default reason=missing' } 'fresh layout default'
    Wait-Until { (Read-SpikeLog) -match '(?m)^STATE split=false sidebar_visible=true' } 'initial state report'
    Write-Host 'RUNTIME layout: fresh start reported default state'

    [SpikeWin32]::ShowWindow($hwnd, 9) | Out-Null
    Ensure-Foreground $hwnd

    # Activate and focus through the palette button (its bounds are printed by
    # the spike), then close the palette so focus is back on the button.
    Wait-Until { (Read-SpikeLog) -match 'BOUNDS palette-button Rect' } 'palette button bounds' 5
    $boundsMatch = [regex]::Match((Read-SpikeLog), 'BOUNDS palette-button Rect \{ x: ([\d.]+), y: ([\d.]+), width: ([\d.]+), height: ([\d.]+)')
    Assert-True $boundsMatch.Success 'palette button bounds parse failed'
    $buttonX = [int]([double]$boundsMatch.Groups[1].Value + [double]$boundsMatch.Groups[3].Value / 2)
    $buttonY = [int]([double]$boundsMatch.Groups[2].Value + [double]$boundsMatch.Groups[4].Value / 2)
    [SpikeWin32]::ClickClient($hwnd, $buttonX, $buttonY, 1.0)
    Wait-Until { (Read-SpikeLog) -match '(?m)^PALETTE open$' } 'palette open by button click'
    Start-Sleep -Milliseconds 300
    [SpikeWin32]::Chord(0x1B)
    Start-Sleep -Milliseconds 300
    Ensure-Foreground $hwnd
    Write-Host "RUNTIME activation: clicked palette button at ($buttonX,$buttonY), Escape closed palette"

    # Ctrl+K opens the palette; "split" filters to the split command; Enter runs it.
    Ensure-Foreground $hwnd
    [SpikeWin32]::Chord(0x11, 0x4B)
    Wait-Until { (Read-SpikeLog) -match '(?m)^PALETTE open key$' } 'palette open with Ctrl+K'
    [SpikeWin32]::TypeText('split')
    Start-Sleep -Milliseconds 300
    [SpikeWin32]::Chord(0x0D)
    Wait-Until { (Read-SpikeLog) -match '(?m)^COMMAND toggle-split$' } 'palette runs toggle-split'
    Wait-Until { (Read-SpikeLog) -match '(?m)^STATE split=true' } 'split state after command'
    Write-Host 'RUNTIME palette: Ctrl+K opened palette, Enter ran toggle-split, split=true'

    # Ctrl+K -> "settings" opens the modal; Escape closes it and focus returns.
    Ensure-Foreground $hwnd
    [SpikeWin32]::Chord(0x11, 0x4B)
    Wait-Until { (Read-SpikeLog) -match '(?m)^PALETTE open key$' } 'palette reopen' 3
    [SpikeWin32]::TypeText('settings')
    Start-Sleep -Milliseconds 300
    [SpikeWin32]::Chord(0x0D)
    Wait-Until { (Read-SpikeLog) -match '(?m)^MODAL open command$' } 'palette opens settings modal'
    Start-Sleep -Milliseconds 400
    Ensure-Foreground $hwnd
    [SpikeWin32]::Chord(0x1B)
    Wait-Until { (Read-SpikeLog) -match '(?m)^FOCUS after modal Some\(' } 'focus restored after modal close' 5
    Write-Host 'RUNTIME modal: opened from palette, Escape closed it, focus restored'

    # Dock drag: drag the second row (Search) onto the first (Files).
    Ensure-Foreground $hwnd
    [SpikeWin32]::DragClient($hwnd, 136, 205, 136, 165, 1.0)
    Wait-Until { (Read-SpikeLog) -match '(?m)^DOCK reorder Search -> Files$' } 'dock drag reorder'
    Wait-Until { (Read-SpikeLog) -match '(?m)^STATE split=true sidebar_visible=true sidebar=\[Search,Files,' } 'dock order after reorder'
    Write-Host 'RUNTIME dock: Search dragged onto Files, order updated'

    # Tabs: click the first tab, Right selects the next, Delete closes it.
    Ensure-Foreground $hwnd
    [SpikeWin32]::ClickClient($hwnd, 320, 133, 1.0)
    Start-Sleep -Milliseconds 250
    [SpikeWin32]::Chord(0x27)
    Start-Sleep -Milliseconds 250
    [SpikeWin32]::Chord(0x2E)
    Wait-Until { (Read-SpikeLog) -match '(?m)^TAB_CLOSE main\.rs$' } 'tab close with Delete' 5
    Wait-Until { (Read-SpikeLog) -match '(?m)^STATE split=true .*pane1=\[readme\.md,Cargo\.toml\]' } 'tab removed from state'
    Write-Host 'RUNTIME tabs: Right moved selection, Delete closed main.rs'

    # Close through the normal path; the saved layout must reflect the session.
    Assert-True ($process.CloseMainWindow()) 'CloseMainWindow failed'
    Wait-Until { $process.HasExited } 'process exit after WM_CLOSE' 10
    Assert-True ($process.ExitCode -eq 0) "spike exited with code $($process.ExitCode)"

    $log = Read-SpikeLog
    Assert-True ($log -match '(?m)^LAYOUT saved path=') 'layout save line missing'
    Assert-True (Test-Path -LiteralPath $layoutPath) 'layout file missing'
    $saved = Get-Content -LiteralPath $layoutPath -Raw | ConvertFrom-Json
    Assert-True ($saved.version -eq 1) 'saved layout version mismatch'
    Assert-True ($saved.split -eq $true) 'saved split flag mismatch'
    Assert-True (($saved.sidebar_order -join ',') -eq 'Search,Files,Source Control,Terminal,Settings') 'saved sidebar order mismatch'
    Assert-True (($saved.pane1_tabs -join ',') -eq 'readme.md,Cargo.toml') 'saved pane1 tabs mismatch'
    Assert-True (($saved.pane2_tabs -join ',') -eq 'notes.txt') 'saved pane2 tabs mismatch'
    Write-Host "RUNTIME persistence: saved version=1 split=true sidebar=[$($saved.sidebar_order -join ',')] pane1=[$($saved.pane1_tabs -join ',')] pane2=[$($saved.pane2_tabs -join ',')]"
    Write-Host 'RUNTIME close: normal window close, exit code 0'
    Write-Host "RUNTIME evidence log: $stdoutPath"
    Write-Host 'PASS: workspace spike (launch, palette, split, modal focus restore, dock drag reorder, tab close, persistence, close)'
}
finally {
    if ($process -and -not $process.HasExited) {
        $process.Kill($true)
        $process.WaitForExit()
    }
    Remove-Item Env:\ZGX_SECONDS, Env:\RIDGE_LAYOUT_PATH -ErrorAction SilentlyContinue
}
