; El instalador ya se ejecuta como administrador: aprovecha para permitir
; NexoDrop en redes privadas y de dominio, solo desde la red local.
!macro NSIS_HOOK_POSTINSTALL
  DetailPrint "Permitiendo NexoDrop en el Firewall de Windows (redes privadas)"
  ExecWait '"$INSTDIR\${MAINBINARYNAME}.exe" --firewall-allow'
!macroend

!macro NSIS_HOOK_PREUNINSTALL
  DetailPrint "Quitando la regla del Firewall de Windows"
  ExecWait '"$INSTDIR\${MAINBINARYNAME}.exe" --firewall-remove'
!macroend
