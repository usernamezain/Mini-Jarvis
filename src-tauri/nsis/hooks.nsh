!macro NSIS_HOOK_PREINSTALL
  nsExec::ExecToLog 'taskkill /F /IM mini-jarvis.exe'
  Sleep 500
!macroend

!macro NSIS_HOOK_POSTUNINSTALL
  nsExec::ExecToLog 'taskkill /F /IM mini-jarvis.exe'
  Sleep 300
  RMDir /r "$LOCALAPPDATA\com.minijarvis.app"
  Delete "$APPDATA\MiniJarvis\config.json"
  Delete "$APPDATA\MiniJarvis\crash.log"
  RMDir /r "$APPDATA\MiniJarvis\notes"
  RMDir /r "$APPDATA\MiniJarvis\update"
  IfSilent keep_models
  IfFileExists "$APPDATA\MiniJarvis\models\*.*" 0 remove_appdata
  MessageBox MB_YESNO|MB_ICONQUESTION "Delete downloaded local AI models in $APPDATA\MiniJarvis\models?$\r$\n$\r$\nChoose Yes to delete everything, or No to keep your downloaded models for future installs." IDYES remove_appdata IDNO keep_models
  remove_appdata:
    RMDir /r "$APPDATA\MiniJarvis"
  keep_models:
    RMDir "$APPDATA\MiniJarvis"
!macroend
