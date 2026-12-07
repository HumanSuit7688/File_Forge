!macro RegisterFileForgeVerb EXT
  WriteRegStr HKCU "Software\Classes\SystemFileAssociations\.${EXT}\shell\FileForge.Convert" "MUIVerb" "Добавить в FileForge"
  WriteRegStr HKCU "Software\Classes\SystemFileAssociations\.${EXT}\shell\FileForge.Convert" "MultiSelectModel" "Document"
  WriteRegStr HKCU "Software\Classes\SystemFileAssociations\.${EXT}\shell\FileForge.Convert\command" "" '"$INSTDIR\${MAINBINARYNAME}.exe" --open-in-fileforge "%1"'
!macroend

!macro NSIS_HOOK_PREINSTALL
  ; Silent upgrades skip Tauri's page for removing the previous installation.
  ReadRegStr $0 SHCTX "${UNINSTKEY}" "DisplayVersion"
  ReadRegStr $1 SHCTX "${MANUPRODUCTKEY}" ""
  ReadRegStr $2 SHCTX "${UNINSTKEY}" "UninstallString"
  ${If} $1 == "$INSTDIR"
  ${AndIf} $2 == '$\"$INSTDIR\uninstall.exe$\"'
    ${If} $0 == "1.0.0-rc.2"
    ${OrIf} $0 == "1.0.0-rc.3"
    ${OrIf} $0 == "1.0.0-rc.4"
      ClearErrors
      ExecWait '"$INSTDIR\uninstall.exe" /S /UPDATE _?=$INSTDIR' $0
      ${If} ${Errors}
      ${OrIf} $0 != 0
        SetErrorLevel 1
        Abort "Не удалось удалить старые компоненты FileForge."
      ${EndIf}
    ${EndIf}
  ${EndIf}
!macroend

!macro NSIS_HOOK_POSTINSTALL
  !insertmacro RegisterFileForgeVerb "png"
  !insertmacro RegisterFileForgeVerb "jpg"
  !insertmacro RegisterFileForgeVerb "jpeg"
  !insertmacro RegisterFileForgeVerb "webp"
  System::Call "shell32::SHChangeNotify(i 0x08000000, i 0, p 0, p 0)"
!macroend

!macro NSIS_HOOK_POSTUNINSTALL
  DeleteRegKey HKCU "Software\Classes\SystemFileAssociations\.png\shell\FileForge.Convert"
  DeleteRegKey HKCU "Software\Classes\SystemFileAssociations\.jpg\shell\FileForge.Convert"
  DeleteRegKey HKCU "Software\Classes\SystemFileAssociations\.jpeg\shell\FileForge.Convert"
  DeleteRegKey HKCU "Software\Classes\SystemFileAssociations\.webp\shell\FileForge.Convert"
  System::Call "shell32::SHChangeNotify(i 0x08000000, i 0, p 0, p 0)"
!macroend
