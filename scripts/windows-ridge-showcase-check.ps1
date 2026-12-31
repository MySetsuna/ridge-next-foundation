#requires -Version 5.1
<#
组件展厅检查：源码布局不变式 + 真实窗口截图。

不变式（改坏任何一条就红）：
  * 头像菜单锚点是裸 button()，未登录小螃蟹
  * TabBar 不换行 + 标题省略 + 当前 tab 不收缩
  * 浮窗 absolute + layer，不占布局
  * 横滚带 wheel_across，双向滚动区 scroll 套 scroll_x
  * 设置 pane 用双向滚动区（窄了横滚不裁切）

截图：启动 --showcase 和 --showcase=avatar-open 各截一张，
断言窗口画出来了（暗底、非空白），且头像菜单展开后右上区域明显变化。
对照原型：02/03 主壳、05 Commune 浮窗、11 设置（docs/showcase/README.md）。

用法：
  powershell -File scripts\windows-ridge-showcase-check.ps1 [-SourceOnly] [-OutDir <dir>]
#>
param(
    [string]$Root = (Join-Path $PSScriptRoot '..'),
    [string]$App = '',
    [string]$OutDir = (Join-Path $PSScriptRoot '..\docs\showcase'),
    [switch]$SourceOnly
)
$ErrorActionPreference = 'Stop'
Set-StrictMode -Version Latest
$Root = (Resolve-Path -LiteralPath $Root).Path
if (-not $App) { $App = Join-Path $Root 'target\debug\ridge-desktop.exe' }

$failures = @()
function Check-Source([string]$Name, [string]$RelPath, [string]$Pattern) {
    $path = Join-Path $Root $RelPath
    if (-not (Test-Path -LiteralPath $path)) {
        $script:failures += "$Name (missing $RelPath)"; return
    }
    $text = [System.IO.File]::ReadAllText($path, [System.Text.Encoding]::UTF8)
    if ($text -match $Pattern) { Write-Host "OK   $Name" }
    else { $script:failures += $Name; Write-Host "FAIL $Name" }
}

$src = 'apps\ridge-desktop\src'
Check-Source 'avatar anchor is a bare button()' "$src\chrome.rs" 'let anchor = button\(\)'
$crab = [char]0xD83E + [char]0xDD80
Check-Source 'logged-out avatar is the little crab' "$src\chrome.rs" ([regex]::Escape($crab))
Check-Source 'tab strip never wraps' "$src\panes.rs" 'flex_nowrap\(\)'
Check-Source 'tab title truncates with min_w(0) chain' "$src\panes.rs" '\.truncate\(\)\s*\r?\n\s*\.min_w\(0\.\)'
Check-Source 'current tab never shrinks away' "$src\panes.rs" 'tab_shrink\(true\)|if selected \{ \(0\., 140\.\) \}'
Check-Source 'keyed tabs lay out as row items (no wrap stacking)' "$src\panes.rs" 'display_contents\(\)'
Check-Source 'avatar menu right-aligns at window edge' "$src\chrome.rs" 'align: PlacementEdge::End'
Check-Source 'floating panel is absolute + layer' "$src\components.rs" '\.absolute\(\)\s*\r?\n\s*\.layer\(\)'
Check-Source 'horizontal scroll takes the plain wheel' "$src\panes.rs" 'scroll_x\(offset\)\.wheel_across\(\)'
Check-Source 'scroll_both nests scroll_x inside scroll' "$src\components.rs" 'ridge_scroll\(offset_y\)[\s\S]{0,200}ridge_scroll_x\(offset_x\)'
Check-Source 'settings pane uses scroll_both' "$src\views.rs" 'components::scroll_both\('
Check-Source 'desktop uses floating_panel component' "$src\main.rs" 'components::floating_panel\('
Check-Source 'showcase entry exists' "$src\main.rs" '--showcase'

if ($failures.Count -gt 0) {
    Write-Host ("FAIL: source invariants: " + ($failures -join '; '))
    exit 1
}
if ($SourceOnly) { Write-Host 'PASS: showcase source invariants'; exit 0 }

if (-not (Test-Path -LiteralPath $App)) { throw "App binary not found: $App. Run: cargo build -p ridge-desktop" }
New-Item -ItemType Directory -Force -Path $OutDir | Out-Null
Add-Type -AssemblyName System.Drawing
Add-Type @'
using System;
using System.Runtime.InteropServices;
using System.Text;
public static class RidgeShowcaseWin32 {
    [StructLayout(LayoutKind.Sequential)] public struct RECT { public int Left, Top, Right, Bottom; }
    [DllImport("user32.dll")] public static extern bool IsWindowVisible(IntPtr hWnd);
    [DllImport("user32.dll")] public static extern bool SetForegroundWindow(IntPtr hWnd);
    [DllImport("user32.dll")] public static extern bool BringWindowToTop(IntPtr hWnd);
    [DllImport("user32.dll")] public static extern bool ShowWindow(IntPtr hWnd, int command);
    [DllImport("user32.dll", CharSet = CharSet.Unicode)] public static extern int GetWindowText(IntPtr hWnd, StringBuilder text, int maxCount);
    [DllImport("user32.dll")] public static extern bool GetWindowRect(IntPtr hWnd, out RECT rect);
    [DllImport("user32.dll")] public static extern bool EnumWindows(EnumWindowsProc callback, IntPtr lParam);
    [DllImport("user32.dll")] public static extern uint GetWindowThreadProcessId(IntPtr hWnd, out uint processId);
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
}
'@

function Capture-Showcase([string]$Arg, [string]$Path) {
    $proc = Start-Process -FilePath $App -ArgumentList $Arg -PassThru
    try {
        $hwnd = [IntPtr]::Zero
        $deadline = [DateTime]::UtcNow.AddSeconds(20)
        while ([DateTime]::UtcNow -lt $deadline -and $hwnd -eq [IntPtr]::Zero) {
            Start-Sleep -Milliseconds 200
            $hwnd = [RidgeShowcaseWin32]::FindVisibleWindow($proc.Id, 'Ridge Next Showcase')
        }
        if ($hwnd -eq [IntPtr]::Zero) { throw "showcase window did not appear ($Arg)" }
        [RidgeShowcaseWin32]::ShowWindow($hwnd, 9) | Out-Null
        [RidgeShowcaseWin32]::BringWindowToTop($hwnd) | Out-Null
        [RidgeShowcaseWin32]::SetForegroundWindow($hwnd) | Out-Null
        Start-Sleep -Milliseconds 1500
        $rect = New-Object RidgeShowcaseWin32+RECT
        [RidgeShowcaseWin32]::GetWindowRect($hwnd, [ref]$rect) | Out-Null
        $w = $rect.Right - $rect.Left; $h = $rect.Bottom - $rect.Top
        $bitmap = New-Object System.Drawing.Bitmap $w, $h
        $graphics = [System.Drawing.Graphics]::FromImage($bitmap)
        $graphics.CopyFromScreen($rect.Left, $rect.Top, 0, 0, $bitmap.Size)
        $graphics.Dispose()
        $bitmap.Save($Path, [System.Drawing.Imaging.ImageFormat]::Png)
        return @{ Bitmap = $bitmap; Width = $w; Height = $h }
    } finally {
        if (-not $proc.HasExited) { $proc.Kill(); $proc.WaitForExit(5000) | Out-Null }
    }
}

function Measure-DarkRatio($Bitmap) {
    $dark = 0; $total = 0
    for ($y = 0; $y -lt $Bitmap.Height; $y += 4) {
        for ($x = 0; $x -lt $Bitmap.Width; $x += 4) {
            $p = $Bitmap.GetPixel($x, $y)
            $total++
            if ((0.2126 * $p.R + 0.7152 * $p.G + 0.0722 * $p.B) -lt 60) { $dark++ }
        }
    }
    return $dark / $total
}

$shotMain = Join-Path $OutDir 'showcase.png'
$shotAvatar = Join-Path $OutDir 'showcase-avatar-open.png'
$main = Capture-Showcase '--showcase' $shotMain
$avatar = Capture-Showcase '--showcase=avatar-open' $shotAvatar
try {
    if ($main.Width -lt 900 -or $main.Height -lt 600) { throw "showcase window too small ($($main.Width)x$($main.Height))" }
    $dark = Measure-DarkRatio $main.Bitmap
    if ($dark -lt 0.5) { throw "showcase is not painted dark (dark ratio $([Math]::Round($dark,2)))" }
    # 头像菜单展开后，右上区域（菜单落点）应与未展开明显不同。
    $changed = 0
    $x0 = [Math]::Max(0, $main.Width - 420)
    for ($y = 0; $y -lt [Math]::Min(460, $main.Height); $y += 2) {
        for ($x = $x0; $x -lt $main.Width; $x += 2) {
            $a = $main.Bitmap.GetPixel($x, $y); $b = $avatar.Bitmap.GetPixel($x, $y)
            if ([Math]::Abs($a.R - $b.R) + [Math]::Abs($a.G - $b.G) + [Math]::Abs($a.B - $b.B) -gt 60) { $changed++ }
        }
    }
    if ($changed -lt 200) { throw "avatar menu did not visibly open (changed samples $changed)" }
    Write-Host "SHOT showcase: $($main.Width)x$($main.Height) darkRatio=$([Math]::Round($dark,2)) avatarMenuChangedSamples=$changed"
    Write-Host "SHOT saved: $shotMain ; $shotAvatar"
    Write-Host 'PASS: showcase invariants + screenshots'
} finally {
    $main.Bitmap.Dispose(); $avatar.Bitmap.Dispose()
}
