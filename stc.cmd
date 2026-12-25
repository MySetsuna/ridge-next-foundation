@echo off
setlocal
pushd "%~dp0"
"D:\nvm\v24.24.0\node.exe" "node_modules\@mysetsuna\spectree\dist\src\cli.js" %*
set "exit_code=%ERRORLEVEL%"
popd
exit /b %exit_code%
