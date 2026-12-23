#requires -Version 7
<#
M00.5 terminal performance comparison.

1. Engine comparison: runs bench/ridge-engine-bench (release), which feeds one
   deterministic VT byte stream through the old Ridge-term engine and the
   zgx/alacritty engine, and prints throughput/allocation evidence.
2. Runtime resources: launches apps/ridge-terminal-spike with a sustained
   output flood, samples CPU, working set and private bytes, and asserts the
   window stays responsive until the session exits 0.
3. -WithFramepace: captures frame pacing of the terminal spike (zgx
   scripts/windows_framepace.py + zgx-gpu framepace example) while a program
   keeps the terminal repainting.
4. -WithLatency: keystroke-to-screen latency of the terminal spike (zgx
   scripts/windows_latency_probe.py) with `cmd /k` echoing keystrokes.

Manual prerequisite: an unlocked interactive desktop for steps 2-4.
#>
param(
    [string]$RepoRoot = (Split-Path $PSScriptRoot -Parent),
    [string]$Spike = (Join-Path $PSScriptRoot '..\target\debug\ridge-terminal-spike.exe'),
    [string]$ZgxRoot = 'D:\Coding\zgx',
    [string]$Python = 'python',
    [switch]$WithFramepace,
    [switch]$WithLatency,
    [int]$TimeoutSeconds = 60
)

$ErrorActionPreference = 'Stop'
Set-StrictMode -Version Latest

$RepoRoot = (Resolve-Path -LiteralPath $RepoRoot).Path
if (-not (Test-Path -LiteralPath $Spike)) {
    throw "Spike binary not found: $Spike. Run: cargo build -p ridge-terminal-spike"
}
$Spike = (Resolve-Path -LiteralPath $Spike).Path
$benchManifest = Join-Path $RepoRoot 'bench\ridge-engine-bench\Cargo.toml'
$benchExe = Join-Path $RepoRoot 'bench\ridge-engine-bench\target\release\ridge-engine-bench.exe'
$zgxScripts = Join-Path $ZgxRoot 'scripts'
$framepaceExe = Join-Path $ZgxRoot 'target\release\examples\framepace.exe'
$outDir = Join-Path ([System.IO.Path]::GetTempPath()) 'ridge-term-benchmark'
New-Item -ItemType Directory -Force -Path $outDir | Out-Null

Add-Type @'
using System;
using System.Runtime.InteropServices;
using System.Text;

public static class BenchWin32 {
    [DllImport("user32.dll")] public static extern bool IsWindowVisible(IntPtr hWnd);
    [DllImport("user32.dll", CharSet = CharSet.Unicode)] public static extern int GetWindowText(IntPtr hWnd, StringBuilder text, int maxCount);
    [DllImport("user32.dll")] public static extern bool EnumWindows(EnumWindowsProc callback, IntPtr lParam);
    [DllImport("user32.dll")] public static extern uint GetWindowThreadProcessId(IntPtr hWnd, out uint processId);
    [DllImport("user32.dll")] public static extern bool ShowWindow(IntPtr hWnd, int nCmdShow);
    [DllImport("user32.dll")] public static extern bool SetForegroundWindow(IntPtr hWnd);
    [DllImport("user32.dll")] public static extern IntPtr GetForegroundWindow();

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

function Read-FileText {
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
    param([scriptblock]$Condition, [string]$Description, [double]$Seconds = 15)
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

Write-Host "== environment =="
Write-Host "host=$(Invoke-Expression '$PSVersionTable.PSVersion.ToString()') os=$((Get-CimInstance Win32_OperatingSystem).Caption) zgx=$((git -C $ZgxRoot rev-parse --short HEAD 2>$null)) ridge=$((git -C $RepoRoot rev-parse --short HEAD 2>$null))"

# ---------------------------------------------------------------------------
# 1. Engine comparison: identical VT bytes through both engines.
# ---------------------------------------------------------------------------
Write-Host "== engine comparison =="
if (-not (Test-Path -LiteralPath $benchExe)) {
    cargo build --release --manifest-path $benchManifest | Out-Null
    Assert-True ($LASTEXITCODE -eq 0) "bench build failed ($LASTEXITCODE)"
}
$benchLines = & $benchExe --mib 8 --runs 5
Assert-True ($LASTEXITCODE -eq 0) "bench failed ($LASTEXITCODE)"
$benchText = ($benchLines -join "`n")
foreach ($line in $benchLines) { Write-Host "ENGINE $line" }
Assert-True ($benchText -match 'BENCH_SUMMARY engine=ridge-term') 'ridge-term summary missing'
Assert-True ($benchText -match 'BENCH_SUMMARY engine=zgx-alacritty') 'zgx summary missing'
Assert-True ($benchText -match 'BENCH_COMPARE throughput_ratio_zgx_over_ridge=') 'comparison line missing'

# ---------------------------------------------------------------------------
# 2. Runtime resources of the terminal spike during sustained output.
# ---------------------------------------------------------------------------
Write-Host "== runtime resources =="
$stdoutPath = Join-Path $outDir 'resources.stdout.log'
$stderrPath = Join-Path $outDir 'resources.stderr.log'
Remove-Item -LiteralPath $stdoutPath, $stderrPath -ErrorAction SilentlyContinue
$inner = "for (`$i=1; `$i -le 50000; `$i++) { 'line ' + `$i }; Start-Sleep -Seconds 3; exit 0"
$env:ZGX_SECONDS = "$TimeoutSeconds"
$env:RIDGE_TERM_COMMAND = "powershell -NoProfile -Command `"$inner`""
$process = Start-Process -FilePath $Spike -PassThru -RedirectStandardOutput $stdoutPath -RedirectStandardError $stderrPath
$procId = $process.Id
$script:benchHwnd = [IntPtr]::Zero
try {
    Wait-Until {
        if ($script:benchHwnd -eq [IntPtr]::Zero) {
            $script:benchHwnd = [BenchWin32]::FindVisibleWindow($procId, 'Ridge terminal spike')
        }
        $script:benchHwnd -ne [IntPtr]::Zero -and (Read-FileText $stdoutPath) -match '(?m)^READY$'
    } 'spike READY' 15
    [BenchWin32]::ShowWindow($script:benchHwnd, 9) | Out-Null
    [BenchWin32]::SetForegroundWindow($script:benchHwnd) | Out-Null

    $startCpu = $process.TotalProcessorTime
    $start = [DateTime]::UtcNow
    $peakRss = 0L
    $peakPrivate = 0L
    $unresponsive = 0
    $deadline = [DateTime]::UtcNow.AddSeconds($TimeoutSeconds)
    while ([DateTime]::UtcNow -lt $deadline) {
        $process.Refresh()
        if ($process.HasExited) { break }
        if ($process.WorkingSet64 -gt $peakRss) { $peakRss = $process.WorkingSet64 }
        if ($process.PrivateMemorySize64 -gt $peakPrivate) { $peakPrivate = $process.PrivateMemorySize64 }
        if (-not $process.Responding) { $unresponsive++ }
        if ((Read-FileText $stdoutPath) -match 'TERM event Exited \{ code: 0 \}') { break }
        Start-Sleep -Milliseconds 200
    }
    $wall = ([DateTime]::UtcNow - $start).TotalSeconds
    $process.Refresh()
    $cpuSeconds = ($process.TotalProcessorTime - $startCpu).TotalSeconds
    Wait-Until { (Read-FileText $stdoutPath) -match 'TERM event Exited \{ code: 0 \}' } 'clean session exit' 30
    Assert-True ($unresponsive -eq 0) "window was unresponsive in $unresponsive samples"
    $cpuPct = if ($wall -gt 0) { [Math]::Round($cpuSeconds / $wall * 100, 1) } else { 0 }
    Write-Host ("RESOURCES wall_seconds={0:N1} cpu_seconds={1:N2} cpu_pct_one_core={2} peak_rss_mb={3:N1} peak_private_mb={4:N1} unresponsive_samples=0" -f $wall, $cpuSeconds, $cpuPct, ($peakRss / 1MB), ($peakPrivate / 1MB))

    # Close through the normal path.
    if (-not $process.HasExited) {
        Assert-True ($process.CloseMainWindow()) 'CloseMainWindow failed'
        Wait-Until { $process.HasExited } 'process exit after WM_CLOSE' 10
    }
    Assert-True ($process.ExitCode -eq 0) "spike exited with code $($process.ExitCode)"
    Write-Host 'RESOURCES close: normal window close, exit code 0'
}
finally {
    if ($process -and -not $process.HasExited) {
        $process.Kill($true)
        $process.WaitForExit()
    }
    Remove-Item Env:\ZGX_SECONDS, Env:\RIDGE_TERM_COMMAND -ErrorAction SilentlyContinue
}

# ---------------------------------------------------------------------------
# 3. Frame pacing (optional): changed-frame intervals of the terminal window.
# ---------------------------------------------------------------------------
if ($WithFramepace) {
    Write-Host "== frame pacing =="
    Assert-True (Test-Path -LiteralPath $framepaceExe) "framepace example missing: $framepaceExe (cargo build --release -p zgx-gpu --example framepace)"
    Assert-True (Test-Path -LiteralPath (Join-Path $zgxScripts 'windows_framepace.py')) 'zgx framepace script missing'
    $stdoutPath = Join-Path $outDir 'framepace.stdout.log'
    $stderrPath = Join-Path $outDir 'framepace.stderr.log'
    Remove-Item -LiteralPath $stdoutPath, $stderrPath -ErrorAction SilentlyContinue
    $inner = "while (`$true) { 'frame ' + (Get-Random); Start-Sleep -Milliseconds 33 }"
    $env:ZGX_SECONDS = '60'
    $env:RIDGE_TERM_COMMAND = "powershell -NoProfile -Command `"$inner`""
    $process = Start-Process -FilePath $Spike -PassThru -RedirectStandardOutput $stdoutPath -RedirectStandardError $stderrPath
    try {
        $script:paceHwnd = [IntPtr]::Zero
        Wait-Until {
            if ($script:paceHwnd -eq [IntPtr]::Zero) {
                $script:paceHwnd = [BenchWin32]::FindVisibleWindow($process.Id, 'Ridge terminal spike')
            }
            $script:paceHwnd -ne [IntPtr]::Zero -and (Read-FileText $stdoutPath) -match '(?m)^READY$'
        } 'framepace spike READY' 15
        [BenchWin32]::ShowWindow($script:paceHwnd, 9) | Out-Null
        [BenchWin32]::SetForegroundWindow($script:paceHwnd) | Out-Null
        $json = & $Python (Join-Path $zgxScripts 'windows_framepace.py') $framepaceExe "$($script:paceHwnd)" --settle 3 --seconds 8 2>&1
        Assert-True ($LASTEXITCODE -eq 0) "framepace failed: $json"
        $pace = ($json -join "`n") | ConvertFrom-Json
        Assert-True ($pace.frames -gt 0) 'no frames captured'
        Write-Host ("FRAMEPACE display_hz={0} frames={1} fps={2:N1} p50_ms={3:N1} p95_ms={4:N1} p99_ms={5:N1} max_ms={6:N1} long_intervals={7} long_fraction={8:N3} merged_frames={9}" -f $pace.display_hz, $pace.frames, $pace.frames_per_second, $pace.interval_p50_ms, $pace.interval_p95_ms, $pace.interval_p99_ms, $pace.interval_max_ms, $pace.long_intervals, $pace.long_interval_fraction, $pace.merged_frames)
    }
    finally {
        if ($process -and -not $process.HasExited) {
            $process.Kill($true)
            $process.WaitForExit()
        }
        Remove-Item Env:\ZGX_SECONDS, Env:\RIDGE_TERM_COMMAND -ErrorAction SilentlyContinue
    }
}

# ---------------------------------------------------------------------------
# 4. Input latency (optional): keystroke to composed screen pixels.
# ---------------------------------------------------------------------------
if ($WithLatency) {
    Write-Host "== input latency =="
    Assert-True (Test-Path -LiteralPath (Join-Path $zgxScripts 'windows_latency_probe.py')) 'zgx latency script missing'
    $env:RIDGE_TERM_COMMAND = 'cmd /k'
    $env:ZGX_SECONDS = '90'
    $latency = & $Python (Join-Path $zgxScripts 'windows_latency_probe.py') $Spike --samples 30 --click 450,300 --region 16,52,500,90 --env 'RIDGE_TERM_COMMAND=cmd /k' --env 'ZGX_SECONDS=90' 2>&1
    $code = $LASTEXITCODE
    Remove-Item Env:\RIDGE_TERM_COMMAND, Env:\ZGX_SECONDS -ErrorAction SilentlyContinue
    Assert-True ($code -eq 0) "latency probe failed ($code): $latency"
    foreach ($line in $latency) { Write-Host "LATENCY $line" }
    Assert-True (($latency -join "`n") -match 'median') 'latency summary missing'
}

$extras = @()
if ($WithFramepace) { $extras += 'frame pacing' }
if ($WithLatency) { $extras += 'input latency' }
$extraText = if ($extras.Count -gt 0) { ', ' + ($extras -join ', ') } else { '' }
Write-Host "PASS: terminal performance comparison (engine throughput/memory, runtime CPU/RSS$extraText)"
