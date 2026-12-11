; Install the bundled OpenVPN if the PC doesn't have it yet. Asks for admin.
; If that is declined, the app offers it again on the first OpenVPN connect.
; Only the program and its drivers: no tray app and no service.
; Uninstalling Leonida leaves OpenVPN in place, as other apps may use it.
!macro NSIS_HOOK_POSTINSTALL
  ; Not during a silent update, where a prompt would come out of nowhere.
  ${If} $UpdateMode <> 1
  ${AndIfNot} ${FileExists} "$PROGRAMFILES64\OpenVPN\bin\openvpn.exe"
    DetailPrint "Installing OpenVPN..."
    ExecShellWait "runas" "msiexec.exe" '/i "$INSTDIR\openvpn\openvpn.msi" /qn /norestart ADDLOCAL=OpenVPN,Drivers,Drivers.OvpnDco,Drivers.TAPWindows6' SW_HIDE
    ${IfNot} ${FileExists} "$PROGRAMFILES64\OpenVPN\bin\openvpn.exe"
      DetailPrint "OpenVPN was not installed. Leonida will offer it again when you connect."
    ${EndIf}
  ${EndIf}
!macroend

; Don't leave the entry that starts Leonida with Windows.
!macro NSIS_HOOK_PREUNINSTALL
  ${If} $UpdateMode <> 1
    DeleteRegValue HKCU "Software\Microsoft\Windows\CurrentVersion\Run" "Leonida"
  ${EndIf}
!macroend
