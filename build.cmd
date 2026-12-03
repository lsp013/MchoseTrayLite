@echo off
rem Build MchoseTrayLite.exe. Requires .NET Framework 4.x (csc ships with Windows).
setlocal
set CSC=%WINDIR%\Microsoft.NET\Framework64\v4.0.30319\csc.exe
if not exist "%CSC%" set CSC=%WINDIR%\Microsoft.NET\Framework\v4.0.30319\csc.exe
"%CSC%" /nologo /codepage:65001 /target:winexe /optimize+ ^
  /out:MchoseTrayLite.exe /r:System.Windows.Forms.dll /r:System.Drawing.dll MchoseLite.cs
if errorlevel 1 (
  echo Build failed.
  exit /b 1
)
echo Built MchoseTrayLite.exe
