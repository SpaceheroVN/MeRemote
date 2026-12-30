@echo off
chcp 65001 >nul
setlocal EnableExtensions

set "LANG_UI=en"
for /f "tokens=3" %%L in ('reg query "HKCU\Control Panel\International" /v LocaleName 2^>nul ^| findstr /i "LocaleName"') do (
  echo %%L | findstr /b /i "vi" >nul && set "LANG_UI=vi"
)

reg delete "HKCU\Software\Microsoft\Edge\NativeMessagingHosts\com.meremote.host" /f >nul 2>&1
reg delete "HKCU\Software\Google\Chrome\NativeMessagingHosts\com.meremote.host" /f >nul 2>&1
if exist "%~dp0native" rmdir /s /q "%~dp0native" >nul 2>&1

if /i "%LANG_UI%"=="vi" (
  echo Đã gỡ trình khởi động nhanh một chạm của MeRemote.
) else (
  echo MeRemote One-Click launcher has been uninstalled.
)
if not defined MR_NO_PAUSE pause
exit /b 0
