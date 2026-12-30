; Copyright (C) 2026 Shawn Johnson
; SPDX-License-Identifier: GPL-3.0-only
;
; Installer for Timbrarian. Build with:
;   makensis -DVERSION=1.1.0 -DEXE=<path of timbrarian.exe> -DOUT=<path of the installer> timbrarian.nsi
;
; Backups are kept in the install folder. So nothing here ever deletes a folder that has something
; in it, and only the files that the installer put there are removed.

Unicode true
SetCompressor /SOLID lzma
!include MUI2.nsh
!include LogicLib.nsh
!include FileFunc.nsh
!include x64.nsh

!define FOLDER "_Timbrarian"
!define KEY "Software\Microsoft\Windows\CurrentVersion\Uninstall\Timbrarian"
; Only tells whether /D= was given: .onInit replaces it. Browse adds its last part to a chosen folder.
!define UNSET "C:\${FOLDER}"

Name "Timbrarian"
OutFile "${OUT}"
InstallDir "${UNSET}"
RequestExecutionLevel admin
ManifestDPIAware true
BrandingText "Timbrarian ${VERSION}"
VIProductVersion "${VERSION}.0"
VIAddVersionKey ProductName "Timbrarian"
VIAddVersionKey ProductVersion "${VERSION}"
VIAddVersionKey FileVersion "${VERSION}"
VIAddVersionKey FileDescription "Timbrarian installer"
VIAddVersionKey CompanyName "Shawn Johnson"
VIAddVersionKey LegalCopyright "Copyright © 2026 Shawn Johnson"

Var WindowsDrive ; such as C:
Var Best         ; root folder of the drive for the default folder
Var BestSpace

!define MUI_ICON "..\assets\icon.ico"
!define MUI_UNICON "..\assets\icon.ico"
!define MUI_WELCOMEFINISHPAGE_BITMAP "side.bmp"
!define MUI_ABORTWARNING

!insertmacro MUI_PAGE_WELCOME
!define MUI_PAGE_HEADER_TEXT "Before you install"
!define MUI_PAGE_HEADER_SUBTEXT "Please read these notices."
!define MUI_LICENSEPAGE_TEXT_TOP "Press Page Down to see the rest."
!define MUI_LICENSEPAGE_TEXT_BOTTOM "Timbrarian is free software under the GNU General Public License, version 3."
!define MUI_LICENSEPAGE_BUTTON "I &Understand"
!insertmacro MUI_PAGE_LICENSE "notice.txt"
!define MUI_PAGE_HEADER_TEXT "Choose the drive and folder"
!define MUI_PAGE_HEADER_SUBTEXT "Timbrarian and its backups are kept here."
!define MUI_DIRECTORYPAGE_TEXT_TOP "Timbrarian saves its backups in this folder too, unless you choose another one in the app.$\r$\n$\r$\nChoose a drive that a PC reset doesn't erase, so not the drive Windows is on ($WindowsDrive). To change the drive or folder, type it below or click Browse."
!define MUI_DIRECTORYPAGE_TEXT_DESTINATION "Folder for Timbrarian and its backups"
!define MUI_PAGE_CUSTOMFUNCTION_LEAVE CheckFolder
!insertmacro MUI_PAGE_DIRECTORY
!insertmacro MUI_PAGE_COMPONENTS
!insertmacro MUI_PAGE_INSTFILES
!define MUI_FINISHPAGE_RUN "$INSTDIR\timbrarian.exe"
!define MUI_FINISHPAGE_RUN_TEXT "Open Timbrarian"
!insertmacro MUI_PAGE_FINISH

!define MUI_UNCONFIRMPAGE_TEXT_TOP "This removes the Timbrarian app. Your backups, archives and libraries stay where they are."
!insertmacro MUI_UNPAGE_CONFIRM
!insertmacro MUI_UNPAGE_INSTFILES
!insertmacro MUI_LANGUAGE "English"

; Windows doesn't let a program be replaced or removed while it is open.
!macro WAIT_UNTIL_CLOSED UN
Function ${UN}WaitUntilClosed
  again:
  IfFileExists "$INSTDIR\timbrarian.exe" 0 done
  ClearErrors
  FileOpen $0 "$INSTDIR\timbrarian.exe" a
  ${IfNot} ${Errors}
    FileClose $0
    Goto done
  ${EndIf}
  MessageBox MB_RETRYCANCEL|MB_ICONEXCLAMATION "Timbrarian is open, or its file can't be changed. Close it, then click Retry." /SD IDCANCEL IDRETRY again
  SetErrorLevel 2
  Abort "Nothing was changed."
  done:
FunctionEnd
!macroend
!insertmacro WAIT_UNTIL_CLOSED ""
!insertmacro WAIT_UNTIL_CLOSED "un."

; Prefers a drive that already has backups, or else the one with the most free space.
Function LookAtDrive
  StrCpy $0 $9 2
  ${If} $0 != $WindowsDrive
    ${If} ${FileExists} "$9${FOLDER}\*.*"
    ${OrIf} ${FileExists} "$9Timbrarian\*.*"
    ${OrIf} ${FileExists} "$9Timbrary\*.*"
    ${OrIf} ${FileExists} "$9NI Library Keeper\*.*"
      StrCpy $Best $9
      StrCpy $0 StopGetDrives
      Push $0
      Return
    ${EndIf}
    ClearErrors
    ${DriveSpace} "$9" "/D=F /S=M" $1
    ${IfNot} ${Errors}
    ${AndIf} $1 > $BestSpace
      StrCpy $Best $9
      StrCpy $BestSpace $1
    ${EndIf}
  ${EndIf}
  Push ""
FunctionEnd

Function .onInit
  ${IfNot} ${RunningX64}
    MessageBox MB_OK|MB_ICONSTOP "Timbrarian needs a 64-bit version of Windows." /SD IDOK
    Abort
  ${EndIf}
  SetRegView 64
  SetShellVarContext all
  StrCpy $WindowsDrive $WINDIR 2
  ${If} $INSTDIR == "${UNSET}"
    ReadRegStr $0 HKLM "${KEY}" "InstallLocation"
    ${If} $0 != ""
    ${AndIf} ${FileExists} "$0\timbrarian.exe"
      StrCpy $INSTDIR $0
    ${Else}
      StrCpy $BestSpace 0
      StrCpy $Best "$WindowsDrive\"
      ${GetDrives} "HDD" LookAtDrive
      StrCpy $INSTDIR "$Best${FOLDER}"
    ${EndIf}
  ${EndIf}
FunctionEnd

Function CheckFolder
  StrCpy $0 $INSTDIR 2
  ${If} $0 == $WindowsDrive
    MessageBox MB_YESNO|MB_ICONEXCLAMATION|MB_DEFBUTTON2 "This folder is on drive $WindowsDrive, the drive Windows is on.$\r$\n$\r$\nA PC reset can erase this drive, and Timbrarian and your backups with it. You would then have no backup to restore from.$\r$\n$\r$\nUse this folder anyway?" IDYES accepted
    Abort
    accepted:
  ${EndIf}
FunctionEnd

Section "Timbrarian" SecApp
  SectionIn RO
  Call WaitUntilClosed
  SetOutPath "$INSTDIR"
  SetOverwrite on
  File "/oname=timbrarian.exe" "${EXE}"
  File "..\README.md"
  File "/oname=LICENSE.txt" "..\LICENSE"
  File "..\THIRD-PARTY-NOTICES.txt"
  WriteUninstaller "$INSTDIR\uninstall.exe"
  CreateShortcut "$SMPROGRAMS\Timbrarian.lnk" "$INSTDIR\timbrarian.exe"
  WriteRegStr HKLM "${KEY}" "DisplayName" "Timbrarian"
  WriteRegStr HKLM "${KEY}" "DisplayVersion" "${VERSION}"
  WriteRegStr HKLM "${KEY}" "DisplayIcon" "$INSTDIR\timbrarian.exe"
  WriteRegStr HKLM "${KEY}" "Publisher" "Shawn Johnson"
  WriteRegStr HKLM "${KEY}" "InstallLocation" "$INSTDIR"
  WriteRegStr HKLM "${KEY}" "UninstallString" '"$INSTDIR\uninstall.exe"'
  WriteRegStr HKLM "${KEY}" "QuietUninstallString" '"$INSTDIR\uninstall.exe" /S'
  WriteRegDWORD HKLM "${KEY}" "NoModify" 1
  WriteRegDWORD HKLM "${KEY}" "NoRepair" 1
  SectionGetSize ${SecApp} $0
  WriteRegDWORD HKLM "${KEY}" "EstimatedSize" $0
SectionEnd

Section "Desktop shortcut" SecDesktop
  CreateShortcut "$DESKTOP\Timbrarian.lnk" "$INSTDIR\timbrarian.exe"
SectionEnd

!insertmacro MUI_FUNCTION_DESCRIPTION_BEGIN
  !insertmacro MUI_DESCRIPTION_TEXT ${SecApp} "The app, with its manual inside, and a Start menu shortcut."
  !insertmacro MUI_DESCRIPTION_TEXT ${SecDesktop} "A shortcut to Timbrarian on the desktop."
!insertmacro MUI_FUNCTION_DESCRIPTION_END

Function un.onInit
  SetRegView 64
  SetShellVarContext all
FunctionEnd

Section "Uninstall"
  Call un.WaitUntilClosed
  Delete "$INSTDIR\timbrarian.exe"
  Delete "$INSTDIR\README.md"
  Delete "$INSTDIR\LICENSE.txt"
  Delete "$INSTDIR\THIRD-PARTY-NOTICES.txt"
  Delete "$INSTDIR\uninstall.exe"
  ; Another copy of the app may be installed since this one, in another folder.
  ReadRegStr $0 HKLM "${KEY}" "InstallLocation"
  ${If} $0 == $INSTDIR
    Delete "$SMPROGRAMS\Timbrarian.lnk"
    Delete "$DESKTOP\Timbrarian.lnk"
    DeleteRegKey HKLM "${KEY}"
  ${EndIf}
  ; Only works when the folder is empty, so backups in it stay.
  RMDir "$INSTDIR"
SectionEnd
