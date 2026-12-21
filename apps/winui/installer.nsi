; Kopuz WinUI: a per-user installer for the WinUI 3 frontend, with kopuzd and kopuzctl beside it as the app expects.
; Build with scripts/winui-setup.ps1, which publishes the app and passes the folders below.

Unicode true
SetCompressor /SOLID lzma
RequestExecutionLevel user

!ifndef ARCH
  !define ARCH "x64"
!endif
!ifndef VERSION
  !define VERSION "0.0.0"
!endif
!ifndef VI_VERSION
  !define VI_VERSION "${VERSION}.0"
!endif
!ifndef PUBLISH
  !error "PUBLISH must name the published app folder"
!endif
!ifndef DAEMON
  !error "DAEMON must name the folder holding kopuzd.exe and kopuzctl.exe"
!endif
!ifndef OUTFILE
  !define OUTFILE "Kopuz-WinUI-${VERSION}-${ARCH}-setup.exe"
!endif

; Nightly installs beside stable, under its own name, folder, shortcuts and uninstall entry.
!ifdef NIGHTLY
  !define NAME "Kopuz WinUI Nightly"
  !define UNINSTALL_KEY "Software\Microsoft\Windows\CurrentVersion\Uninstall\KopuzWinUINightly"
!else
  !define NAME "Kopuz WinUI"
  !define UNINSTALL_KEY "Software\Microsoft\Windows\CurrentVersion\Uninstall\KopuzWinUI"
!endif

!include "MUI2.nsh"
!include "x64.nsh"
!include "StrFunc.nsh"
${Using:StrFunc} StrStr
${Using:StrFunc} UnStrStr

!ifdef NIGHTLY
  !define OTHER_UNINSTALL_KEY "Software\Microsoft\Windows\CurrentVersion\Uninstall\KopuzWinUI"
!else
  !define OTHER_UNINSTALL_KEY "Software\Microsoft\Windows\CurrentVersion\Uninstall\KopuzWinUINightly"
!endif

Name "${NAME}"
OutFile "${OUTFILE}"
InstallDir "$LOCALAPPDATA\Programs\${NAME}"
InstallDirRegKey HKCU "${UNINSTALL_KEY}" "InstallLocation"
BrandingText "${NAME} ${VERSION}"

!define MUI_ICON "${PUBLISH}\Kopuz.ico"
!define MUI_UNICON "${PUBLISH}\Kopuz.ico"
!define MUI_ABORTWARNING
!define MUI_FINISHPAGE_RUN "$INSTDIR\Kopuz.exe"
!define MUI_FINISHPAGE_RUN_TEXT "Open ${NAME}"

!insertmacro MUI_PAGE_WELCOME
!insertmacro MUI_PAGE_DIRECTORY
!insertmacro MUI_PAGE_INSTFILES
!insertmacro MUI_PAGE_FINISH
!insertmacro MUI_UNPAGE_CONFIRM
!insertmacro MUI_UNPAGE_INSTFILES
!insertmacro MUI_LANGUAGE "English"

VIProductVersion "${VI_VERSION}"
VIAddVersionKey "ProductName" "${NAME}"
VIAddVersionKey "FileDescription" "${NAME} setup"
VIAddVersionKey "FileVersion" "${VERSION}"
VIAddVersionKey "ProductVersion" "${VERSION}"
VIAddVersionKey "CompanyName" "temidaradev"
VIAddVersionKey "LegalCopyright" "temidaradev"

; A running copy holds its files open, so close this install's app and daemon first. Only processes started from
; this folder are stopped; the main Kopuz app and its kopuzd elsewhere are left alone. The folder reaches PowerShell
; through the environment, not its source, so a path with a quote in it cannot break the command.
!macro StopRunning
  System::Call 'Kernel32::SetEnvironmentVariable(t "KOPUZ_INSTDIR", t "$INSTDIR") i'
  retry_stop:
  nsExec::Exec `powershell.exe -NoProfile -ExecutionPolicy Bypass -Command "$$d = [IO.Path]::GetFullPath($$env:KOPUZ_INSTDIR).TrimEnd('\') + '\'; $$p = @(Get-Process -Name Kopuz, kopuzd -ErrorAction SilentlyContinue | Where-Object { $$_.Path -and $$_.Path.StartsWith($$d, 'OrdinalIgnoreCase') }); if ($$p.Count -gt 0) { $$p | Stop-Process -Force -ErrorAction Stop }; exit 0"`
  Pop $0
  ${If} $0 != 0
    MessageBox MB_RETRYCANCEL|MB_ICONEXCLAMATION "${NAME} is still running and could not be closed. Close it, then retry." IDRETRY retry_stop
    Abort
  ${EndIf}
  Sleep 500
!macroend

; Uninstall removes exactly what install put down, listed from the published folder when this script compiles.
!tempfile UNINSTALL_LIST
!system 'powershell.exe -NoProfile -ExecutionPolicy Bypass -File "${__FILEDIR__}\installer-files.ps1" -Publish "${PUBLISH}" -Out "${UNINSTALL_LIST}"' = 0

Function .onInit
!if "${ARCH}" == "arm64"
  ${IfNot} ${IsNativeARM64}
    MessageBox MB_ICONSTOP "${NAME} needs Windows on ARM64. Use the x64 installer on Intel or AMD PCs." /SD IDOK
!else
  ${IfNot} ${RunningX64}
    MessageBox MB_ICONSTOP "${NAME} needs 64-bit Windows 10 (1809) or later." /SD IDOK
!endif
    Abort
  ${EndIf}
FunctionEnd

Section "Install"
  !insertmacro StopRunning
  SetOutPath "$INSTDIR"
  File /r "${PUBLISH}\*.*"
  File "${DAEMON}\kopuzd.exe"
  File "${DAEMON}\kopuzctl.exe"

  WriteUninstaller "$INSTDIR\Uninstall.exe"
  CreateShortcut "$SMPROGRAMS\${NAME}.lnk" "$INSTDIR\Kopuz.exe" "" "$INSTDIR\Kopuz.ico"
  CreateShortcut "$DESKTOP\${NAME}.lnk" "$INSTDIR\Kopuz.exe" "" "$INSTDIR\Kopuz.ico"

  WriteRegStr HKCU "${UNINSTALL_KEY}" "DisplayName" "${NAME}"
  WriteRegStr HKCU "${UNINSTALL_KEY}" "DisplayVersion" "${VERSION}"
  WriteRegStr HKCU "${UNINSTALL_KEY}" "Publisher" "temidaradev"
  WriteRegStr HKCU "${UNINSTALL_KEY}" "DisplayIcon" "$INSTDIR\Kopuz.ico"
  ReadRegStr $1 HKCU "${UNINSTALL_KEY}" "InstallLocation"
  WriteRegStr HKCU "${UNINSTALL_KEY}" "InstallLocation" "$INSTDIR"
  WriteRegStr HKCU "${UNINSTALL_KEY}" "UninstallString" '"$INSTDIR\Uninstall.exe"'
  WriteRegDWORD HKCU "${UNINSTALL_KEY}" "NoModify" 1
  WriteRegDWORD HKCU "${UNINSTALL_KEY}" "NoRepair" 1

  ; kopuz:// listen links open here only when nothing else, such as the main Kopuz app, already handles them.
  ReadRegStr $0 HKCR "kopuz\shell\open\command" ""
  ${If} $0 == ""
    Goto register_protocol
  ${EndIf}
  ${If} $1 != ""
    ${StrStr} $2 $0 '$1\Kopuz.exe'
    ${If} $2 != ""
      Goto register_protocol
    ${EndIf}
  ${EndIf}
  Goto protocol_done
  register_protocol:
  WriteRegStr HKCU "Software\Classes\kopuz" "" "URL:Kopuz link"
  WriteRegStr HKCU "Software\Classes\kopuz" "URL Protocol" ""
  WriteRegStr HKCU "Software\Classes\kopuz\DefaultIcon" "" "$INSTDIR\Kopuz.exe,0"
  WriteRegStr HKCU "Software\Classes\kopuz\shell\open\command" "" '"$INSTDIR\Kopuz.exe" "%1"'
  WriteRegDWORD HKCU "${UNINSTALL_KEY}" "OwnsProtocol" 1
  protocol_done:
SectionEnd

Section "Uninstall"
  !insertmacro StopRunning
  Delete "$SMPROGRAMS\${NAME}.lnk"
  Delete "$DESKTOP\${NAME}.lnk"
  !include "${UNINSTALL_LIST}"
  ReadRegDWORD $0 HKCU "${UNINSTALL_KEY}" "OwnsProtocol"
  ${If} $0 == 1
    ReadRegStr $1 HKCR "kopuz\shell\open\command" ""
    ${UnStrStr} $2 $1 '$INSTDIR\Kopuz.exe'
    ${If} $2 != ""
      ReadRegStr $3 HKCU "${OTHER_UNINSTALL_KEY}" "InstallLocation"
      ${If} $3 != ""
        IfFileExists "$3\Kopuz.exe" 0 delete_protocol
        WriteRegStr HKCU "Software\Classes\kopuz\DefaultIcon" "" "$3\Kopuz.exe,0"
        WriteRegStr HKCU "Software\Classes\kopuz\shell\open\command" "" '"$3\Kopuz.exe" "%1"'
        WriteRegDWORD HKCU "${OTHER_UNINSTALL_KEY}" "OwnsProtocol" 1
        Goto uninstall_protocol_done
      ${EndIf}
      delete_protocol:
      DeleteRegKey HKCU "Software\Classes\kopuz"
      uninstall_protocol_done:
    ${EndIf}
  ${EndIf}
  DeleteRegKey HKCU "${UNINSTALL_KEY}"
SectionEnd
