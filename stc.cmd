@echo off
setlocal EnableExtensions
pushd "%~dp0"

rem ---------------------------------------------------------------------------
rem SpecTree launcher for the repository-local @mysetsuna/spectree CLI.
rem
rem The Node runtime is resolved at run time. This file hard-codes no absolute
rem path. Candidate order (L2-BASELINE-001 / CHG-038 R-004):
rem   1. STC_NODE - explicit override. Set but unusable is a hard failure: an
rem      override that silently falls back would let the wrong runtime run.
rem   2. node.exe found on PATH.
rem   3. the NVM installation root - NVM_HOME when it holds nvm.exe, else the
rem      directory containing nvm.exe, else NVM_SYMLINK (used directly, because
rem      it is a junction to the active version rather than a version folder).
rem      For a version root the highest numeric v*\node.exe is taken.
rem The chosen runtime must report a major version of at least 18. When nothing
rem resolves, every candidate that was tried is printed and the launcher exits
rem non-zero, so a broken launcher fails loudly instead of silently.
rem ---------------------------------------------------------------------------

set "NODE_EXE="
set "TRIED="
call :resolve_node
if errorlevel 1 (
    popd
    exit /b 1
)

call :node_major "%NODE_EXE%"
if not defined NODE_MAJOR (
    echo [stc] "%NODE_EXE%" did not answer --version with a number. 1>&2
    echo [stc] tried:%TRIED% 1>&2
    popd
    exit /b 1
)
if %NODE_MAJOR% LSS 18 (
    echo [stc] "%NODE_EXE%" is Node %NODE_MAJOR%.x; 18 or newer is required. 1>&2
    echo [stc] tried:%TRIED% 1>&2
    echo [stc] set STC_NODE=C:\path\to\node.exe and retry. 1>&2
    popd
    exit /b 1
)

set "CLI=node_modules\@mysetsuna\spectree\dist\src\cli.js"
if not exist "%CLI%" (
    echo [stc] missing %CLI%; run "npm install" in the repository root. 1>&2
    popd
    exit /b 1
)

"%NODE_EXE%" "%CLI%" %*
set "exit_code=%ERRORLEVEL%"
popd
exit /b %exit_code%

rem --- resolve_node: export NODE_EXE and TRIED; exit 1 when unusable --------
:resolve_node
setlocal EnableDelayedExpansion
set "NODE_EXE="
set "TRIED="
set "FAIL="

rem 1) explicit override
if defined STC_NODE (
    if exist "!STC_NODE!" (
        set "NODE_EXE=!STC_NODE!"
        set "TRIED=!TRIED! STC_NODE=!STC_NODE! [ok]"
    ) else (
        set "TRIED=!TRIED! STC_NODE=!STC_NODE! [missing]"
        set "FAIL=STC_NODE is set but does not exist: !STC_NODE!"
    )
)

rem 2) PATH
if not defined FAIL if not defined NODE_EXE (
    set "FOUND="
    for /f "delims=" %%N in ('where node.exe 2^>nul') do if not defined FOUND set "FOUND=%%N"
    if defined FOUND (
        set "NODE_EXE=!FOUND!"
        set "TRIED=!TRIED! PATH=!FOUND! [ok]"
    ) else (
        set "TRIED=!TRIED! PATH [no node.exe]"
    )
)

rem 3) NVM installation root
if not defined FAIL if not defined NODE_EXE (
    set "NVM_ROOT="
    set "NVM_DIRECT="
    if defined NVM_HOME if exist "!NVM_HOME!\nvm.exe" set "NVM_ROOT=!NVM_HOME!"
    if not defined NVM_ROOT (
        set "FOUND="
        for /f "delims=" %%N in ('where nvm.exe 2^>nul') do if not defined FOUND set "FOUND=%%~dpN"
        if defined FOUND set "NVM_ROOT=!FOUND!"
    )
    if not defined NVM_ROOT set "TRIED=!TRIED! NVM_ROOT [not found]"
    if defined NVM_SYMLINK if exist "!NVM_SYMLINK!\node.exe" set "NVM_DIRECT=!NVM_SYMLINK!\node.exe"
    if defined NVM_DIRECT (
        set "NODE_EXE=!NVM_DIRECT!"
        set "TRIED=!TRIED! NVM_SYMLINK=!NVM_DIRECT! [ok]"
    )
    if not defined NODE_EXE if defined NVM_ROOT (
        set "BEST_SCORE=0"
        set "BEST_NODE="
        for /d %%D in ("!NVM_ROOT!\v*") do if exist "%%~fD\node.exe" (
            call :score_version "%%~nxD"
            if !SCORE! GTR !BEST_SCORE! (
                set "BEST_SCORE=!SCORE!"
                set "BEST_NODE=%%~fD\node.exe"
            )
        )
        if defined BEST_NODE (
            set "NODE_EXE=!BEST_NODE!"
            set "TRIED=!TRIED! NVM_ROOT=!NVM_ROOT! [ok: !BEST_NODE!]"
        ) else (
            set "TRIED=!TRIED! NVM_ROOT=!NVM_ROOT! [no usable v*\node.exe]"
        )
    )
)

if not defined NODE_EXE if not defined FAIL set "FAIL=could not locate a Node runtime"
if defined FAIL (
    echo [stc] !FAIL! 1>&2
    echo [stc] tried:!TRIED! 1>&2
    endlocal
    exit /b 1
)
endlocal & set "NODE_EXE=%NODE_EXE%" & set "TRIED=%TRIED%"
exit /b 0

rem --- node_major: export NODE_MAJOR ---------------------------------------
rem `for /f in ('...exe...')` cannot survive an arbitrary path with spaces in
rem cmd, so the version is captured through a scratch file instead.
:node_major
setlocal EnableDelayedExpansion
set "NODE_MAJOR="
set "RAW="
set "SCRATCH=%TEMP%\stc-nodever-%RANDOM%-%RANDOM%.tmp"
"%~1" --version >"!SCRATCH!" 2>nul
set /p RAW=<"!SCRATCH!"
del /q "!SCRATCH!" >nul 2>&1
for /f "tokens=1,2 delims=." %%a in ("!RAW!") do (
    set "MAJ=%%a"
    set "MAJ=!MAJ:v=!"
    rem reject anything that is not a pure run of digits
    for /f "delims=0123456789" %%x in ("!MAJ!") do set "MAJ="
    if defined MAJ set "NODE_MAJOR=!MAJ!"
)
endlocal & set "NODE_MAJOR=%NODE_MAJOR%"
exit /b 0

rem --- score_version: export SCORE = major*1000000 + minor*1000 + patch ---
rem `set /a` has no decimal-forcing prefix on this platform (a `10#` literal is
rem rejected and leaves a partial result), and it reads a leading zero as octal,
rem so leading zeros are trimmed first. An unparseable component leaves SCORE at
rem 0, which can never beat a well-formed version, so a malformed directory is
rem skipped rather than silently winning.
:score_version
setlocal EnableDelayedExpansion
set "SCORE=0"
set "NAME=%~1"
set "NAME=!NAME:v=!"
set "MAJ="
set "MIN="
set "PAT="
for /f "tokens=1,2,3 delims=." %%a in ("!NAME!") do (
    set "MAJ=%%a"
    set "MIN=%%b"
    set "PAT=%%c"
)
if not defined MIN set "MIN=0"
if not defined PAT set "PAT=0"
call :trim_zero MAJ
call :trim_zero MIN
call :trim_zero PAT
rem a component that is not a pure run of digits must not be scored at all
for /f "delims=0123456789" %%x in ("!MAJ!") do set "MAJ="
if not defined MAJ (
    endlocal
    exit /b 0
)
set /a "SCORE=MAJ*1000000+MIN*1000+PAT" 2>nul
endlocal & set "SCORE=%SCORE%"
exit /b 0

rem --- trim_zero: strip leading zeros from the variable named by %1 --------
:trim_zero
set "V=!%~1!"
:trim_zero_loop
if not defined V goto trim_zero_done
if "!V!"=="0" goto trim_zero_done
if not "!V:~0,1!"=="0" goto trim_zero_done
set "V=!V:~1!"
goto trim_zero_loop
:trim_zero_done
set "%~1=!V!"
exit /b 0
