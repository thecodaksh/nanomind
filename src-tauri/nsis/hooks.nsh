; Hook run by the NSIS uninstaller before it removes the files.
;
; "Start with Windows" writes
;   HKCU\Software\Microsoft\Windows\CurrentVersion\Run  NanoMind = "<exe>" --hidden
; from the app (src-tauri/src/autostart.rs). An uninstall must not leave a
; sign-in entry that launches a path that no longer exists.
;
; Tauri's own uninstall section deletes the same value, but skips it for an
; `/UPDATE`. Keep that rule: an update must not drop the user's preference
; before the new build has a chance to rewrite it at its next launch.
!macro NSIS_HOOK_PREUNINSTALL
  ${If} $UpdateMode <> 1
    DeleteRegValue HKCU "Software\Microsoft\Windows\CurrentVersion\Run" "NanoMind"
  ${EndIf}
!macroend
