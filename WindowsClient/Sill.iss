; Inno Setup installer for Sill for Windows (plan item #4, tickets W-40/W-42).
; Wraps the existing package output: scripts/package-windows.sh produces
; target/dist/Sill-windows-x64/ (Sill.exe + the four pinned FFmpeg LGPL DLLs +
; licenses\ + README.txt); this script installs that folder per-user and
; registers the sill:// URL protocol handler (pairing row P07 link confirmation).
; Build on Windows with Inno Setup 6, from this folder:  iscc Sill.iss
; VERIFIED on GitHub Actions windows-latest (2026-12-09, Blackphi6/sillfromwindows
; run 48278738858, CI package job): iscc build, silent install, installed-file and
; sill:// registry checks, launch smoke test, and silent uninstall all pass.
; The exe remains UNSIGNED until a certificate exists (W-41/D7): SmartScreen will
; warn. Do not claim a signed release.

[Setup]
AppId={{8E4B1D2A-6C3F-4A5E-9B7D-1F2A3B4C5D6E}
AppName=Sill for Windows
AppVersion=0.1.0
AppPublisher=Sill for Windows (community fork of Saffsanity/sill)
DefaultDirName={localappdata}\Programs\Sill
DisableProgramGroupPage=yes
PrivilegesRequired=lowest
OutputBaseFilename=Sill-windows-x64-setup
Compression=lzma2
SolidCompression=yes

[Files]
; Contents produced by package-windows.sh: Sill.exe, the four pinned FFmpeg LGPL
; shared DLLs (avcodec-62, avutil-60, swscale-9, swresample-6), licenses\, README.txt
Source: "target\dist\Sill-windows-x64\*"; DestDir: "{app}"; \
  Flags: recursesubdirs ignoreversion

[Icons]
Name: "{autoprograms}\Sill"; Filename: "{app}\Sill.exe"

[Registry]
; sill:// protocol handler (per-user; no admin needed)
Root: HKCU; Subkey: "Software\Classes\sill"; ValueType: string; ValueName: ""; \
  ValueData: "URL:Sill pairing link"; Flags: uninsdeletekey
Root: HKCU; Subkey: "Software\Classes\sill"; ValueType: string; ValueName: "URL Protocol"; \
  ValueData: ""
Root: HKCU; Subkey: "Software\Classes\sill\shell\open\command"; ValueType: string; \
  ValueName: ""; ValueData: """{app}\Sill.exe"" ""%1"""

[Run]
Filename: "{app}\Sill.exe"; Description: "Launch Sill"; Flags: nowait postinstall skipifsilent
