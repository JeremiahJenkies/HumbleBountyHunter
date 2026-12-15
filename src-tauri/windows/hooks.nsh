; HumbleBountyHunter installer hooks.
;
; The app used to be called SONORA. Windows keys an installed app by its product name, so the old
; "SONORA" entry would otherwise stay installed next to the new one. It is removed quietly before
; installing. The library is not touched: it lives under the unchanged app identifier
; (%APPDATA%\app.sonora.player), and the old uninstaller only deletes app data when asked to.

Var HbhOldAutostart

!macro NSIS_HOOK_PREINSTALL
  StrCpy $HbhOldAutostart ""
  ReadRegStr $R0 HKCU "Software\Microsoft\Windows\CurrentVersion\Uninstall\SONORA" "UninstallString"
  ${If} $R0 != ""
    ReadRegStr $R1 HKCU "Software\Microsoft\Windows\CurrentVersion\Uninstall\SONORA" "InstallLocation"
    ReadRegStr $R2 HKCU "Software\Microsoft\Windows\CurrentVersion\Uninstall\SONORA" "MainBinaryName"
    ; Started with Windows before? Keep that after the rename.
    ReadRegStr $HbhOldAutostart HKCU "Software\Microsoft\Windows\CurrentVersion\Run" "SONORA"
    ; Close the old app if it is still running (SQLite recovers its journal safely).
    ${If} $R2 != ""
      nsExec::Exec 'taskkill /IM "$R2" /T'
      Pop $R3
      Sleep 1500
      nsExec::Exec 'taskkill /IM "$R2" /T /F'
      Pop $R3
    ${EndIf}
    ; InstallLocation is stored in quotes; _?= needs the bare path.
    StrCpy $R3 $R1 1
    ${If} $R3 == '"'
      StrCpy $R1 $R1 "" 1
      StrCpy $R1 $R1 -1
    ${EndIf}
    DetailPrint "Removing the previous version (SONORA). Your library is kept."
    ${If} $R1 != ""
      ExecWait '$R0 /S _?=$R1'
      Delete "$R1\uninstall.exe"
      RMDir "$R1"
    ${Else}
      ExecWait '$R0 /S'
    ${EndIf}
  ${EndIf}
!macroend

!macro NSIS_HOOK_POSTINSTALL
  ${If} $HbhOldAutostart != ""
    WriteRegStr HKCU "Software\Microsoft\Windows\CurrentVersion\Run" "${PRODUCTNAME}" '"$INSTDIR\${MAINBINARYNAME}.exe" --minimized'
  ${EndIf}
!macroend
