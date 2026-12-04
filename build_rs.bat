@echo off
set TMP=%~dp0tmpbuild
set TEMP=%~dp0tmpbuild
if not exist "%TMP%" mkdir "%TMP%"
call "C:\Program Files\Microsoft Visual Studio\2022\Community\VC\Auxiliary\Build\vcvars64.bat" >nul
"F:\code\dsh\.toolchains\rustup\toolchains\stable-x86_64-pc-windows-msvc\bin\rustc.exe" --edition 2021 ^
  -C opt-level=z -C lto=fat -C codegen-units=1 -C panic=abort -C strip=symbols ^
  "%~dp0rust\src\main.rs" -o "%~dp0MchoseNativeRs.exe"
echo exit=%errorlevel%
