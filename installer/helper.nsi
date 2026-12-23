; The installer: for the current Windows account only, so it never asks for an administrator.
; makensis -DVERSION=2.0.0 -DEXE=<path of vidyagaems-helper.exe> installer/helper.nsi
Unicode true
!include MUI2.nsh
!include FileFunc.nsh
!define NAME "Vidyagaems Helper"
!define UNINSTALL "Software\Microsoft\Windows\CurrentVersion\Uninstall\VidyagaemsHelper"
Name "${NAME}"
OutFile "..\Vidyagaems-Helper-${VERSION}-Setup.exe"
InstallDir "$LOCALAPPDATA\Programs\${NAME}"
RequestExecutionLevel user
SetCompressor /SOLID lzma
VIProductVersion "${VERSION}.0"
VIAddVersionKey ProductName "${NAME}"
VIAddVersionKey FileDescription "${NAME} setup"
VIAddVersionKey FileVersion "${VERSION}"
VIAddVersionKey LegalCopyright "MIT licence"
!define MUI_ICON "..\assets\icon.ico"
!define MUI_UNICON "..\assets\icon.ico"
!define MUI_FINISHPAGE_RUN "$INSTDIR\vidyagaems-helper.exe"
!define MUI_FINISHPAGE_RUN_TEXT "$(START)"
!insertmacro MUI_PAGE_INSTFILES
!insertmacro MUI_PAGE_FINISH
!insertmacro MUI_UNPAGE_CONFIRM
!insertmacro MUI_UNPAGE_INSTFILES
!insertmacro MUI_LANGUAGE "English"
!insertmacro MUI_LANGUAGE "French" ; Windows' own language is taken, English when it isn't here
LangString START ${LANG_ENGLISH} "Start it now"
LangString START ${LANG_FRENCH} "Le lancer maintenant"

Section
  nsExec::Exec 'taskkill /F /IM vidyagaems-helper.exe' ; the one that runs, when this is an update
  Pop $0
  Sleep 500
  SetOutPath "$INSTDIR"
  File "/oname=vidyagaems-helper.exe" "${EXE}"
  WriteUninstaller "$INSTDIR\uninstall.exe"
  CreateShortcut "$SMPROGRAMS\${NAME}.lnk" "$INSTDIR\vidyagaems-helper.exe"
  ; Starts with Windows. An update leaves it as it was
  ReadRegStr $0 HKCU "${UNINSTALL}" "DisplayVersion"
  StrCmp $0 "" 0 +2
  WriteRegStr HKCU "Software\Microsoft\Windows\CurrentVersion\Run" "${NAME}" '"$INSTDIR\vidyagaems-helper.exe" --quiet'
  WriteRegStr HKCU "${UNINSTALL}" "DisplayName" "${NAME}"
  WriteRegStr HKCU "${UNINSTALL}" "DisplayVersion" "${VERSION}"
  WriteRegStr HKCU "${UNINSTALL}" "DisplayIcon" "$INSTDIR\vidyagaems-helper.exe"
  WriteRegStr HKCU "${UNINSTALL}" "Publisher" "Vidyagaems"
  WriteRegStr HKCU "${UNINSTALL}" "URLInfoAbout" "https://github.com/DylanCa/vidyagaems-companion"
  WriteRegStr HKCU "${UNINSTALL}" "UninstallString" '"$INSTDIR\uninstall.exe"'
  WriteRegDWORD HKCU "${UNINSTALL}" "NoModify" 1
  WriteRegDWORD HKCU "${UNINSTALL}" "NoRepair" 1
SectionEnd

; With /update the helper started us (src/update.rs) and quit: it comes back, also when the update failed
!macro BACK
  ${GetParameters} $0
  ClearErrors
  ${GetOptions} $0 "/update" $1
  IfErrors end
  StrCpy $2 "--quiet"
  ${GetOptions} $0 "/window" $1
  IfErrors +2
  StrCpy $2 ""
  Exec '"$INSTDIR\vidyagaems-helper.exe" --updated $2'
  end:
!macroend
Function .onInstSuccess
  !insertmacro BACK
FunctionEnd
Function .onInstFailed
  !insertmacro BACK
FunctionEnd

Section Uninstall
  nsExec::Exec 'taskkill /F /IM vidyagaems-helper.exe'
  Pop $0
  Sleep 500
  nsExec::Exec /TIMEOUT=10000 '"$INSTDIR\vidyagaems-helper.exe" --leave' ; an update doesn't come here
  Pop $0
  Delete "$INSTDIR\vidyagaems-helper.exe"
  Delete "$INSTDIR\uninstall.exe"
  RMDir "$INSTDIR"
  Delete "$SMPROGRAMS\${NAME}.lnk"
  RMDir /r "$APPDATA\${NAME}" ; only what the helper keeps (src/keep.rs)
  DeleteRegValue HKCU "Software\Microsoft\Windows\CurrentVersion\Run" "${NAME}"
  DeleteRegKey HKCU "${UNINSTALL}"
SectionEnd
