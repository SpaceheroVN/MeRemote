@echo off
chcp 65001 >nul
setlocal EnableExtensions
cd /d "%~dp0"

set "LANG_UI=en"
for /f "tokens=3" %%L in ('reg query "HKCU\Control Panel\International" /v LocaleName 2^>nul ^| findstr /i "LocaleName"') do (
  echo %%L | findstr /b /i "vi" >nul && set "LANG_UI=vi"
)

if /i "%LANG_UI%"=="vi" (
  set "T_TITLE=MeRemote - Cài đặt khởi động nhanh một chạm"
  set "T_PROMPT=Nhập mã Extension ID từ edge://extensions hoặc chrome://extensions: "
  set "T_ERR_EMPTY=[LỖI] Bạn chưa nhập Extension ID. Hủy cài đặt."
  set "T_ERR_EXE=[LỖI] Không tìm thấy meremote-host.exe. Hãy chạy START_APP.bat để biên dịch trước."
  set "T_ERR_ID=[LỖI] Extension ID không hợp lệ (cần đúng 32 chữ cái thường a-p)."
  set "T_OK_MANIFEST=[OK] Đã tạo manifest cho Extension ID: "
  set "T_WARN_EDGE=[CẢNH BÁO] Không thể ghi registry cho Microsoft Edge."
  set "T_WARN_CHROME=[CẢNH BÁO] Không thể ghi registry cho Google Chrome."
  set "T_DONE=Hoàn tất! Từ giờ bạn có thể nhấn nút Bật máy chủ ngay trong tiện ích."
) else (
  set "T_TITLE=MeRemote - One-Click Host Setup"
  set "T_PROMPT=Enter Extension ID from edge://extensions or chrome://extensions: "
  set "T_ERR_EMPTY=[ERROR] Extension ID is required. Setup cancelled."
  set "T_ERR_EXE=[ERROR] meremote-host.exe not found. Please run START_APP.bat to build it first."
  set "T_ERR_ID=[ERROR] Invalid Extension ID (must be 32 lowercase letters a-p)."
  set "T_OK_MANIFEST=[OK] Manifest created for Extension ID: "
  set "T_WARN_EDGE=[WARN] Failed to register Native Messaging host for Microsoft Edge."
  set "T_WARN_CHROME=[WARN] Failed to register Native Messaging host for Google Chrome."
  set "T_DONE=Done! You can now click Start Host directly inside the extension."
)

echo ====================================================
echo   %T_TITLE%
echo ====================================================
echo.

set "EXT_ID=%~1"
if "%EXT_ID%"=="" (
  set /p "EXT_ID=%T_PROMPT%"
)
if "%EXT_ID%"=="" (
  echo %T_ERR_EMPTY%
  if not defined MR_NO_PAUSE pause
  exit /b 1
)

set "EXE=%~dp0meremote-host.exe"
if not exist "%EXE%" (
  if exist "%~dp0host\target\release\meremote-host.exe" (
    copy /y "%~dp0host\target\release\meremote-host.exe" "%EXE%" >nul
  ) else (
    echo %T_ERR_EXE%
    if not defined MR_NO_PAUSE pause
    exit /b 1
  )
)

set "NATIVE_DIR=%~dp0native"
if not exist "%NATIVE_DIR%" mkdir "%NATIVE_DIR%"
if exist "%NATIVE_DIR%\native_host.bat" del /f /q "%NATIVE_DIR%\native_host.bat" >nul 2>&1

set "MANIFEST=%NATIVE_DIR%\com.meremote.host.json"
set "MR_EXT_ID=%EXT_ID%"
set "MR_EXE=%EXE%"
set "MR_MANIFEST=%MANIFEST%"
set "MR_ERR_ID=%T_ERR_ID%"
set "MR_OK_MANIFEST=%T_OK_MANIFEST%"

powershell -NoProfile -ExecutionPolicy Bypass -Command "$id = ($env:MR_EXT_ID -replace '[\s\x22\x27]', '').ToLower() -replace '^(chrome-extension|extension)://', '' -replace '/.*$', ''; if ($id -notmatch '^[a-p]{32}$') { Write-Host $env:MR_ERR_ID; exit 2 }; $m = [ordered]@{ name = 'com.meremote.host'; description = 'MeRemote Native Host Launcher'; path = $env:MR_EXE; type = 'stdio'; allowed_origins = @('chrome-extension://' + $id + '/') }; [IO.File]::WriteAllText($env:MR_MANIFEST, ($m | ConvertTo-Json -Depth 4), [Text.UTF8Encoding]::new($false)); Write-Host ($env:MR_OK_MANIFEST + $id)"
if errorlevel 1 (
  if not defined MR_NO_PAUSE pause
  exit /b 1
)

reg add "HKCU\Software\Microsoft\Edge\NativeMessagingHosts\com.meremote.host" /ve /t REG_SZ /d "%MANIFEST%" /f >nul
if errorlevel 1 echo %T_WARN_EDGE%

reg add "HKCU\Software\Google\Chrome\NativeMessagingHosts\com.meremote.host" /ve /t REG_SZ /d "%MANIFEST%" /f >nul
if errorlevel 1 echo %T_WARN_CHROME%

echo.
echo %T_DONE%
if not defined MR_NO_PAUSE pause
exit /b 0
