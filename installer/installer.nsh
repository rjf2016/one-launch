# The previous copy may sit in the folder named by the old product name; installing beside it keeps every copy at Programs\OneLaunch, and otherwise a hand-run install nests into One Launch\OneLaunch (electron-builder appends the app folder name to a path that lacks it).
!macro leaveOldProductFolder
  ${if} $perUserInstallationFolder != ""
  ${andIf} $INSTDIR == $perUserInstallationFolder
    Push $0
    StrCpy $0 $INSTDIR "" -11
    ${if} $0 == "\One Launch"
      StrCpy $INSTDIR $INSTDIR -11
      StrCpy $INSTDIR "$INSTDIR\OneLaunch"
    ${endIf}
    Pop $0
  ${endIf}
!macroend

# A silent update shows no pages, so .onInit decides the folder.
!macro customInit
  !insertmacro leaveOldProductFolder
!macroend

# The wizard's install mode page reads the folder from the registry again when it is left, so its leave function decides it there; customInstallMode is expanded inside that page, where the define lands on it.
!macro customHeader
  !ifndef BUILD_UNINSTALLER
    Function leaveOldProductFolderOnLeave
      !insertmacro leaveOldProductFolder
    FunctionEnd
  !endif
!macroend

!macro customInstallMode
  !ifndef BUILD_UNINSTALLER
    !define MUI_PAGE_CUSTOMFUNCTION_LEAVE leaveOldProductFolderOnLeave
  !endif
!macroend

!macro customInstall
  Push $0
  Push $1
  ReadRegStr $0 HKCU "Software\Microsoft\Windows\CurrentVersion\Run" "OneLaunch"
  ${if} $0 != ""
    StrLen $1 '"$appExe"'
    StrCpy $1 $0 $1
    ${if} $installMode == "all"
    ${orIf} $1 != '"$appExe"'
      DeleteRegValue HKCU "Software\Microsoft\Windows\CurrentVersion\Run" "OneLaunch"
      DeleteRegValue HKCU "Software\Microsoft\Windows\CurrentVersion\Explorer\StartupApproved\Run" "OneLaunch"
    ${endIf}
  ${endIf}
  Pop $1
  Pop $0
!macroend

!macro customUnInstall
  ${ifNot} ${isUpdated}
    DeleteRegValue HKCU "Software\Microsoft\Windows\CurrentVersion\Run" "OneLaunch"
    DeleteRegValue HKCU "Software\Microsoft\Windows\CurrentVersion\Explorer\StartupApproved\Run" "OneLaunch"
  ${endIf}
!macroend

# The stock check finds the app through WMI or tasklist, which this project does not use (triage X-03): this one reads image names from a Toolhelp snapshot and keeps those in the installer's own Windows session (all of them when its own session cannot be read; none whose session cannot be read) or, for an install for all users, those of every session, since a copy in another session then runs the files that are replaced, asks a Rust copy to quit through its message-only window, and ends by force only the processes it kept.
# WM_APP + 3: the app's "quit, asked by the installer" message; its message-only window ignores WM_CLOSE.
!define OL_QUIT_ASKED 0x8003

!macro olLookForAppBody
  Exch $1
  Exch
  Exch $R0
  Exch 2
  Exch $R1
  Push $R2
  Push $R3
  Push $R4
  Push $R5
  Push $R6
  Push $R7
  Push $R8
  Push $R9
  Push $0

  StrCpy $R8 0
  System::Call 'kernel32::GetCurrentProcessId() i.R7'
  StrCpy $0 ""
  System::Call 'kernel32::ProcessIdToSessionId(i R7, *i .r0) i.R4'
  IntCmp $R4 0 olLook_everySession
  StrCmp $1 "all" 0 olLook_snapshot

  olLook_everySession:
  StrCpy $0 ""

  olLook_snapshot:
  System::Call 'kernel32::CreateToolhelp32Snapshot(i 2, i 0) i.R2'
  IntCmp $R2 -1 olLook_done

  System::Alloc 1024
  Pop $R3
  System::Call "*$R3(i 556)"
  System::Call 'kernel32::Process32FirstW(i R2, i $R3) i.R4'
  IntCmp $R4 0 olLook_free

  olLook_entry:
    System::Call "*$R3(i,i,i.R5,i,i,i,i,i,i,&w260.R6)"
    IntCmp $R5 $R7 olLook_next
    StrCmp $R6 $R0 0 olLook_next
    StrCmp $0 "" olLook_count
    StrCpy $1 ""
    System::Call 'kernel32::ProcessIdToSessionId(i R5, *i .r1) i.R4'
    IntCmp $R4 0 olLook_next
    StrCmp $1 $0 0 olLook_next

  olLook_count:
    IntOp $R8 $R8 + 1
    IntCmp $R1 1 0 olLook_next olLook_next
    System::Call 'kernel32::OpenProcess(i 1, i 0, i R5) i.R9'
    IntCmp $R9 0 olLook_next
    System::Call 'kernel32::TerminateProcess(i R9, i 1) i.R4'
    System::Call 'kernel32::CloseHandle(i R9) i.R4'

  olLook_next:
    System::Call 'kernel32::Process32NextW(i R2, i $R3) i.R4'
    IntCmp $R4 0 olLook_free olLook_entry olLook_entry

  olLook_free:
    System::Free $R3
    System::Call 'kernel32::CloseHandle(i R2) i.R4'

  olLook_done:
    StrCpy $R0 $R8
    Pop $0
    Pop $R9
    Pop $R8
    Pop $R7
    Pop $R6
    Pop $R5
    Pop $R4
    Pop $R3
    Pop $R2
    Pop $R1
    Pop $1
    Exch $R0
!macroend

!macro olAskAppToQuitBody
  Push $R0
  Push $R1
  StrCpy $R0 0

  olQuit_find:
    System::Call 'user32::FindWindowExW(i -3, i R0, w "OneLaunch.Instance", i 0) i.R1'
    IntCmp $R1 0 olQuit_done
    System::Call 'user32::PostMessageW(i R1, i ${OL_QUIT_ASKED}, i 0, i 0) i.R0'
    StrCpy $R0 $R1
    Goto olQuit_find

  olQuit_done:
    Pop $R1
    Pop $R0
!macroend

!ifdef BUILD_UNINSTALLER
  Function un.olLookForApp
    !insertmacro olLookForAppBody
  FunctionEnd

  Function un.olAskAppToQuit
    !insertmacro olAskAppToQuitBody
  FunctionEnd
!else
  Function olLookForApp
    !insertmacro olLookForAppBody
  FunctionEnd

  Function olAskAppToQuit
    !insertmacro olAskAppToQuitBody
  FunctionEnd
!endif

!macro olLookForApp MODE OUT
  Push ${MODE}
  Push "${APP_EXECUTABLE_FILENAME}"
  Push $installMode
  !ifdef BUILD_UNINSTALLER
    Call un.olLookForApp
  !else
    Call olLookForApp
  !endif
  Pop ${OUT}
!macroend

!macro olAskAppToQuit
  !ifdef BUILD_UNINSTALLER
    Call un.olAskAppToQuit
  !else
    Call olAskAppToQuit
  !endif
!macroend

!macro customCheckAppRunning
  Push $R0
  Push $R1

  StrCmp $EXEFILE "${APP_EXECUTABLE_FILENAME}" olCheck_end

  ${if} ${isUpdated}
    Sleep 300
  ${endIf}

  !insertmacro olLookForApp 0 $R0
  IntCmp $R0 0 olCheck_end

  ${if} ${isUpdated}
    Sleep 1000
    Goto olCheck_stop
  ${endIf}
  MessageBox MB_OKCANCEL|MB_ICONEXCLAMATION "$(appRunning)" /SD IDOK IDOK olCheck_stop
  Quit

  olCheck_stop:
    DetailPrint "$(appClosing)"
    !insertmacro olAskAppToQuit
    Sleep 300
    StrCpy $R1 0

  olCheck_loop:
    IntOp $R1 $R1 + 1
    !insertmacro olLookForApp 0 $R0
    IntCmp $R0 0 olCheck_end
    Sleep 1000
    !insertmacro olLookForApp 1 $R0
    !insertmacro olLookForApp 0 $R0
    IntCmp $R0 0 olCheck_end
    DetailPrint `Waiting for "${PRODUCT_NAME}" to close.`
    Sleep 2000
    IntCmp $R1 1 olCheck_loop olCheck_loop
    MessageBox MB_RETRYCANCEL|MB_ICONEXCLAMATION "$(appCannotBeClosed)" /SD IDCANCEL IDRETRY olCheck_loop
    Quit

  olCheck_end:
    Pop $R1
    Pop $R0
!macroend

# The Electron updater starts the installer in the old install folder, and Windows keeps a folder that is a running program's working folder: without this the old uninstaller would leave that folder behind, empty.
!macro preInit
  SetOutPath $TEMP
!macroend
