!macro RegisterFileForgeVerb EXT
  WriteRegStr HKCU "Software\Classes\SystemFileAssociations\.${EXT}\shell\FileForge.Convert" "MUIVerb" "Добавить в FileForge"
  WriteRegStr HKCU "Software\Classes\SystemFileAssociations\.${EXT}\shell\FileForge.Convert" "MultiSelectModel" "Document"
  WriteRegStr HKCU "Software\Classes\SystemFileAssociations\.${EXT}\shell\FileForge.Convert\command" "" '"$INSTDIR\${MAINBINARYNAME}.exe" --open-in-fileforge "%1"'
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
