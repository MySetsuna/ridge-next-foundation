#requires -Version 5.1
<#
Windows 10 ConPTY provisioning (CHG-047).

Windows 10's inbox ConPTY strips the DECSET mouse-reporting sequences a
program sends, so terminal mouse reporting fails; Windows Terminal's
`conpty.dll` + `OpenConsole.exe` (loaded from the executable's directory or
PATH by zgx) fix it. Windows 11 needs nothing.

This script is idempotent and safe to call from both places:
  * the dev-mode app startup (debug builds, see apps/ridge-desktop/src/conpty.rs)
  * the future install / packaging step: -TargetDir <install dir>

Rules:
  * Windows 11 (build >= 22000)  -> print and exit 0 (nothing to do)
  * -TargetDir already has the pair -> exit 0 (never downloads)
  * cache already has the pair       -> copy to -TargetDir, no download
  * otherwise                        -> download once into the cache, then copy

Cache: %LOCALAPPDATA%\RidgeNext\conpty (kept across runs so a second start
or a second checkout does not download again).
#>
param(
    [Parameter(Mandatory = $true)][string]$TargetDir,
    [string]$CacheDir = (Join-Path $env:LOCALAPPDATA 'RidgeNext\conpty'),
    [switch]$Force
)

$ErrorActionPreference = 'Stop'
Set-StrictMode -Version Latest

$nupkgUrl = 'https://github.com/microsoft/terminal/releases/download/v1.25.3551.0/Microsoft.Windows.Console.ConPTY.1.25.261221001.nupkg'
$mirrorUrl = "https://gh-proxy.com/$nupkgUrl"

function Get-Build {
    try { return [System.Environment]::OSVersion.Version.Build } catch { return 0 }
}

function Test-Pair([string]$dir) {
    if (-not (Test-Path -LiteralPath $dir)) { return $false }
    return (Test-Path -LiteralPath (Join-Path $dir 'conpty.dll')) -and
           (Test-Path -LiteralPath (Join-Path $dir 'OpenConsole.exe'))
}

$build = Get-Build
if ($build -ge 22000) {
    Write-Host "CONPTY provision: Windows $build (Windows 11) - inbox ConPTY is fine, skip"
    exit 0
}

if ((Test-Pair $TargetDir) -and -not $Force) {
    Write-Host "CONPTY provision: pair already present in $TargetDir, skip"
    exit 0
}

New-Item -ItemType Directory -Force -Path $TargetDir | Out-Null
New-Item -ItemType Directory -Force -Path $CacheDir | Out-Null

if (-not (Test-Pair $CacheDir)) {
    $tmp = Join-Path ([System.IO.Path]::GetTempPath()) ("ridge-conpty-" + [System.Guid]::NewGuid().ToString('N'))
    New-Item -ItemType Directory -Force -Path $tmp | Out-Null
    try {
        $package = Join-Path $tmp 'conpty.nupkg'
        $downloaded = $false
        foreach ($url in @($nupkgUrl, $mirrorUrl)) {
            # Windows PowerShell turns curl's stderr into a terminating error
            # under ErrorActionPreference=Stop; let this one call fail softly.
            $ErrorActionPreference = 'Continue'
            & curl.exe -fsSL --connect-timeout 15 --max-time 120 -o $package $url 2>$null
            $curlCode = $LASTEXITCODE
            $ErrorActionPreference = 'Stop'
            if ($curlCode -eq 0 -and (Test-Path -LiteralPath $package) -and ((Get-Item -LiteralPath $package).Length -gt 1024)) {
                Write-Host "CONPTY provision: downloaded from $url"
                $downloaded = $true
                break
            }
        }
        if (-not $downloaded) { throw 'download failed from both GitHub and the mirror' }

        $unpacked = Join-Path $tmp 'x'
        # Expand-Archive in this PowerShell 5.1 fails on the package
        # (MethodCountCouldNotFindBest); the BCL zip API is reliable.
        Add-Type -AssemblyName System.IO.Compression.FileSystem
        [System.IO.Compression.ZipFile]::ExtractToDirectory($package, $unpacked)
        $dll = Join-Path $unpacked 'runtimes\win-x64\native\conpty.dll'
        $exe = Join-Path $unpacked 'build\native\runtimes\x64\OpenConsole.exe'
        if (-not (Test-Path -LiteralPath $dll) -or -not (Test-Path -LiteralPath $exe)) {
            throw "package layout changed: conpty.dll/OpenConsole.exe not found under $unpacked"
        }
        Copy-Item -LiteralPath $dll -Destination (Join-Path $CacheDir 'conpty.dll') -Force
        Copy-Item -LiteralPath $exe -Destination (Join-Path $CacheDir 'OpenConsole.exe') -Force
        Write-Host "CONPTY provision: cached in $CacheDir"
    }
    finally {
        Remove-Item -LiteralPath $tmp -Recurse -Force -ErrorAction SilentlyContinue
    }
}
else {
    Write-Host "CONPTY provision: cache hit in $CacheDir, no download"
}

Copy-Item -LiteralPath (Join-Path $CacheDir 'conpty.dll') -Destination (Join-Path $TargetDir 'conpty.dll') -Force
Copy-Item -LiteralPath (Join-Path $CacheDir 'OpenConsole.exe') -Destination (Join-Path $TargetDir 'OpenConsole.exe') -Force
Write-Host "CONPTY provision: ready in $TargetDir"
exit 0
