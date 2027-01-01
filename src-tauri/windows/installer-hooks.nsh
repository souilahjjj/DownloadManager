!macro NSIS_HOOK_POSTINSTALL
  CreateShortCut "$DESKTOP\DownloadManager.lnk" "$INSTDIR\download-manager.exe"
!macroend

!macro NSIS_HOOK_PREUNINSTALL
  Delete "$DESKTOP\DownloadManager.lnk"
!macroend
