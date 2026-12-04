<#
.SYNOPSIS
  Sai do RDP SEM matar o desktop da sessão.

.DESCRIPTION
  Quando você só fecha/desconecta o RDP, a sessão fica sem "tela": Playwright em modo
  visível, automação de janelas e Office podem travar ou falhar.
  Este script devolve a sessão atual ao console físico (tscon), mantendo o desktop
  ativo para o agente do RustBerth. A conexão RDP cai logo em seguida, é normal.

  Rode DE DENTRO da sessão RDP, como Administrador.
#>
$ErrorActionPreference = "Stop"
$sessionId = (Get-Process -Id $PID).SessionId
Write-Host "Transferindo a sessão $sessionId para o console..."
& tscon.exe $sessionId /dest:console
