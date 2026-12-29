; What the Sluice installer does besides copying files. The work itself is in
; "sluice.exe service …", where it can be tested.

!define MUI_CUSTOMFUNCTION_GUIINIT SluiceKeepOldVersion

; This macro is placed outside of any section, so it can hold a function.
!macro NSIS_HOOK_PREFINISHPAGE
  Function SluiceKeepOldVersion
    ; Without this, the installer offers to remove the old version first. Then
    ; there would be nothing to go back to if the new one does not start.
    ${If} ${FileExists} "$INSTDIR\sluice-service.exe"
      StrCpy $UpdateMode 1
    ${EndIf}
  FunctionEnd
!macroend

!macro SluiceRun ARGUMENTS
  nsExec::ExecToLog '"$INSTDIR\sluice.exe" ${ARGUMENTS}'
  Pop $0
!macroend

!macro NSIS_HOOK_PREINSTALL
  ${If} ${FileExists} "$INSTDIR\sluice.exe"
    DetailPrint "Stopping the service. All programs can connect until it runs again."
    !insertmacro SluiceRun "service before-update"
    ${If} $0 <> 0
      MessageBox MB_OK|MB_ICONEXCLAMATION "The Sluice service could not be stopped, so nothing was changed. Restart Windows and run the installer again." /SD IDOK
      Abort
    ${EndIf}
  ${EndIf}
!macroend

!macro NSIS_HOOK_POSTINSTALL
  DetailPrint "Starting the service."
  !insertmacro SluiceRun "service after-update"
  ${If} $0 <> 0
    MessageBox MB_OK|MB_ICONEXCLAMATION "The new version of the Sluice service did not start. If there was an older version, it is back and works as before. The details of this installation show the reason." /SD IDOK
  ${EndIf}
  ; The tray icon, for every user of this PC.
  WriteRegStr HKLM "Software\Microsoft\Windows\CurrentVersion\Run" "Sluice" '"$INSTDIR\sluice-app.exe" --tray'
!macroend

!macro NSIS_HOOK_PREUNINSTALL
  ${If} $UpdateMode <> 1
    DetailPrint "Removing the service and its filters."
    ${If} $DeleteAppDataCheckboxState = 1
      !insertmacro SluiceRun "service uninstall"
    ${Else}
      !insertmacro SluiceRun "service uninstall --keep-data"
    ${EndIf}
    ${If} $0 <> 0
      MessageBox MB_OK|MB_ICONEXCLAMATION "The Sluice service could not be removed, so nothing was deleted. Restart Windows and try again." /SD IDOK
      Abort
    ${EndIf}
    DeleteRegValue HKLM "Software\Microsoft\Windows\CurrentVersion\Run" "Sluice"
  ${EndIf}
!macroend
