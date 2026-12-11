; Over an installed Leonida, ask once whether to replace it, then close it,
; replace it and open the new one. The same as an update, but with a window.
Var Replacing
!define MUI_CUSTOMFUNCTION_GUIINIT ReplaceInstalled

; Here because the installer's own variables don't exist any earlier.
!macro NSIS_HOOK_PREFINISHPAGE
  Function ReplaceInstalled
    ${If} $PassiveMode <> 1
    ${AndIf} $UpdateMode <> 1
      ReadRegStr $0 SHCTX "${UNINSTKEY}" "UninstallString"
      ${If} $0 != ""
      ${AndIf} ${FileExists} "$INSTDIR\${MAINBINARYNAME}.exe"
        ReadRegStr $0 SHCTX "${UNINSTKEY}" "DisplayVersion"
        MessageBox MB_OKCANCEL|MB_ICONQUESTION "${PRODUCTNAME} $0 is installed. Replace it with ${VERSION}?$\n$\nYour profiles and settings stay." IDOK +2
        Quit
        StrCpy $Replacing 1
        StrCpy $PassiveMode 1
        StrCpy $UpdateMode 1
      ${EndIf}
    ${EndIf}
  FunctionEnd

  ; Wait for Leonida and its admin helper to end. $1 is 0 if they're still there.
  Function WaitForLeonida
    StrCpy $2 0
    ${Do}
      nsis_tauri_utils::FindProcess "${MAINBINARYNAME}.exe"
      Pop $1
      ${If} $1 <> 0
      ${OrIf} $2 >= 60
        ${ExitDo}
      ${EndIf}
      IntOp $2 $2 + 1
      Sleep 250
    ${Loop}
  FunctionEnd
!macroend

!macro NSIS_HOOK_PREINSTALL
  ; Killed, it would leave the VPN's settings behind, so ask it to quit first.
  nsis_tauri_utils::FindProcess "${MAINBINARYNAME}.exe"
  Pop $1
  ${If} $1 = 0
  ${AndIf} ${FileExists} "$INSTDIR\${MAINBINARYNAME}.exe"
    ${If} $PassiveMode = 1
    ${OrIf} ${Silent}
      DetailPrint "Closing Leonida..."
      ; From 0.2 on it knows how to.
      ReadRegStr $0 SHCTX "${UNINSTKEY}" "DisplayVersion"
      nsis_tauri_utils::SemverCompare "0.2.0" $0
      Pop $0
      ${If} $0 <> 1
        Exec '"$INSTDIR\${MAINBINARYNAME}.exe" --quit'
        Call WaitForLeonida
      ${EndIf}
      nsis_tauri_utils::KillProcessCurrentUser "${MAINBINARYNAME}.exe"
      Pop $1
      ; The admin helper ends by itself once Leonida is gone.
      Call WaitForLeonida
    ${EndIf}
  ${EndIf}
!macroend

; Install the bundled OpenVPN if the PC doesn't have it yet. Asks for admin.
; If that is declined, the app offers it again on the first OpenVPN connect.
; Only the program and its drivers: no tray app and no service.
; Uninstalling Leonida leaves OpenVPN in place, as other apps may use it.
!macro NSIS_HOOK_POSTINSTALL
  ; Not during a silent update, where a prompt would come out of nowhere.
  ${If} $UpdateMode <> 1
  ${OrIf} $Replacing = 1
    ${IfNot} ${FileExists} "$PROGRAMFILES64\OpenVPN\bin\openvpn.exe"
      DetailPrint "Installing OpenVPN..."
      ExecShellWait "runas" "msiexec.exe" '/i "$INSTDIR\openvpn\openvpn.msi" /qn /norestart ADDLOCAL=OpenVPN,Drivers,Drivers.OvpnDco,Drivers.TAPWindows6' SW_HIDE
      ${IfNot} ${FileExists} "$PROGRAMFILES64\OpenVPN\bin\openvpn.exe"
        DetailPrint "OpenVPN was not installed. Leonida will offer it again when you connect."
      ${EndIf}
    ${EndIf}
  ${EndIf}
  ${If} $Replacing = 1
    nsis_tauri_utils::RunAsUser "$INSTDIR\${MAINBINARYNAME}.exe" ""
  ${EndIf}
!macroend
