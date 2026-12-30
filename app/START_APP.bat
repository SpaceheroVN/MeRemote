@echo off
chcp 65001 >nul
setlocal EnableExtensions
cd /d "%~dp0"

set "LANG_UI=en"
for /f "tokens=3" %%L in ('reg query "HKCU\Control Panel\International" /v LocaleName 2^>nul ^| findstr /i "LocaleName"') do (
  echo %%L | findstr /b /i "vi" >nul && set "LANG_UI=vi"
)

if /i "%LANG_UI%"=="vi" (
  set "T_TITLE=MeRemote - Máy chủ Rust"
  set "T_BUILD=Không tìm thấy meremote-host.exe, đang biên dịch từ mã nguồn Rust..."
  set "T_ERR_BUILD=[LỖI] Biên dịch thất bại."
  set "T_RUN=Khởi động máy chủ MeRemote trên cổng "
  set "T_STOP=Đóng cửa sổ này hoặc nhấn Ctrl+C để dừng máy chủ."
) else (
  set "T_TITLE=MeRemote - Rust Host"
  set "T_BUILD=meremote-host.exe not found, building from Rust source..."
  set "T_ERR_BUILD=[ERROR] Build failed."
  set "T_RUN=Starting MeRemote host on port "
  set "T_STOP=Close this window or press Ctrl+C to stop the host."
)

echo ========================================
echo   %T_TITLE%
echo ========================================
echo.

set "EXE=%~dp0meremote-host.exe"
if not exist "%EXE%" (
  echo %T_BUILD%
  cargo build --manifest-path "%~dp0host\Cargo.toml" --release
  if errorlevel 1 (
    echo %T_ERR_BUILD%
    if not defined MR_NO_PAUSE pause
    exit /b 1
  )
  copy /y "%~dp0host\target\release\meremote-host.exe" "%EXE%" >nul
)

if not defined MEREMOTE_PORT set "MEREMOTE_PORT=8765"
echo %T_RUN%%MEREMOTE_PORT%...
echo %T_STOP%
echo.
"%EXE%"
if not defined MR_NO_PAUSE pause
