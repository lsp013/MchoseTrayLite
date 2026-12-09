@echo off
setlocal
set "TMP=%~dp0tmpbuild"
set "TEMP=%TMP%"
if not exist "%TMP%" mkdir "%TMP%"
set "OUTPUT=%~dp0MchoseNativeRs.exe"
if not "%~1"=="" set "OUTPUT=%~f1"

where rc.exe >nul 2>&1
if errorlevel 1 (
  for /f "usebackq delims=" %%I in (`"%ProgramFiles(x86)%\Microsoft Visual Studio\Installer\vswhere.exe" -latest -products * -requires Microsoft.VisualStudio.Component.VC.Tools.x86.x64 -property installationPath`) do call "%%I\VC\Auxiliary\Build\vcvars64.bat" >nul
)
where rc.exe >nul 2>&1 || exit /b 1
set "RUSTC=rustc.exe"
where rustc.exe >nul 2>&1 || set "RUSTC=F:\code\dsh\.toolchains\rustup\toolchains\stable-x86_64-pc-windows-msvc\bin\rustc.exe"

pushd "%~dp0rust" || exit /b 1
rc.exe /nologo /fo "%TMP%\app.res" app.rc
set "RC_STATUS=%errorlevel%"
popd
if not "%RC_STATUS%"=="0" exit /b %RC_STATUS%
"%RUSTC%" --edition 2021 ^
  -C opt-level=z -C lto=fat -C codegen-units=1 -C panic=abort -C strip=symbols ^
  "-Clink-arg=%TMP%\app.res" "%~dp0rust\src\main.rs" -o "%OUTPUT%"
exit /b %errorlevel%
