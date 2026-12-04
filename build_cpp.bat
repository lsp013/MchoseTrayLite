@echo off
set TMP=%~dp0tmpbuild
set TEMP=%~dp0tmpbuild
call "C:\Program Files\Microsoft Visual Studio\2022\Community\VC\Auxiliary\Build\vcvars64.bat" >nul
cl /nologo /utf-8 /std:c++17 /O1 /MT /EHsc /Fo:"%~dp0native.obj" "%~dp0Native.cpp" /link /SUBSYSTEM:WINDOWS /OUT:"%~dp0MchoseNative.exe" /OPT:REF /OPT:ICF /INCREMENTAL:NO setupapi.lib hid.lib shell32.lib gdiplus.lib shlwapi.lib advapi32.lib psapi.lib
echo exit=%errorlevel%
