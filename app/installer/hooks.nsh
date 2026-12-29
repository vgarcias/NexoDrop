; La regla del firewall la crea el instalador, que ya se ejecuta como
; administrador, con la herramienta de Windows. El programa no la toca nunca.
; Solo redes privadas y de dominio, y solo equipos de la red local.
!define FIREWALL_RULE "NexoDrop (red local)"

!macro NSIS_HOOK_POSTINSTALL
  ; Si ya existe se respeta: la persona puede haberla ajustado.
  nsExec::Exec '"$SYSDIR\netsh.exe" advfirewall firewall show rule name="${FIREWALL_RULE}"'
  Pop $0
  ${If} $0 != 0
    DetailPrint "Allowing NexoDrop in Windows Firewall (private networks)"
    nsExec::Exec '"$SYSDIR\netsh.exe" advfirewall firewall add rule name="${FIREWALL_RULE}" description="Lets NexoDrop receive files from computers on the same local network." dir=in action=allow program="$INSTDIR\${MAINBINARYNAME}.exe" remoteip=localsubnet profile=private,domain'
    Pop $0
  ${EndIf}
!macroend

!macro NSIS_HOOK_PREUNINSTALL
  DetailPrint "Removing the Windows Firewall rule"
  nsExec::Exec '"$SYSDIR\netsh.exe" advfirewall firewall delete rule name="${FIREWALL_RULE}"'
  Pop $0
!macroend
