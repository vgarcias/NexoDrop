; El instalador ya se ejecuta como administrador: aprovecha para permitir
; NexoDrop en redes privadas y de dominio, solo desde la red local.
!macro NSIS_HOOK_POSTINSTALL
  DetailPrint "Allowing NexoDrop in Windows Firewall (private networks)"
  ExecWait '"$INSTDIR\${MAINBINARYNAME}.exe" --firewall-allow'
!macroend

!macro NSIS_HOOK_PREUNINSTALL
  DetailPrint "Removing the Windows Firewall rule"
  ExecWait '"$INSTDIR\${MAINBINARYNAME}.exe" --firewall-remove'
!macroend
