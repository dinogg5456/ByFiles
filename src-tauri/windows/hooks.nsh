; ByFiles was called ByPDF up to 0.2.0. Its installer takes the place of that version. The history and
; the settings live in the app data folder, which both versions share and nothing here touches.
!macro NSIS_HOOK_POSTINSTALL
  ReadRegStr $R8 HKCU "Software\Microsoft\Windows\CurrentVersion\Uninstall\ByPDF" "InstallLocation"
  ReadRegStr $R9 HKCU "Software\Microsoft\Windows\CurrentVersion\Uninstall\ByPDF" "MainBinaryName"
  ${If} $R9 == "bypdf.exe"
    ; The value is stored between quotes.
    StrCpy $R8 $R8 -1 1
    ${If} ${FileExists} "$R8\uninstall.exe"
      ExecWait '"$R8\uninstall.exe" /S _?=$R8'
      ${IfNot} ${FileExists} "$R8\bypdf.exe"
        Delete "$R8\uninstall.exe"
        RMDir "$R8"
      ${EndIf}
    ${EndIf}
  ${EndIf}
!macroend
