<#
.SYNOPSIS
  Instala o RustBerth no Windows Server como duas tarefas agendadas:
    - "RustBerth Server": na INICIALIZAÇÃO, mesmo sem ninguém logado (API, builds, Docker no WSL).
    - "RustBerth Agent" : no LOGON do usuário de RPA (processos com GUI: Brave, Playwright, Office).

.DESCRIPTION
  Pré-requisitos:
    1. Usuário local dedicado (ex.: "rpa") com logon automático (Sysinternals Autologon).
    2. rustberth.exe instalado (MSI) e rustberth.toml criado (o `rustberth setup` cria).
    3. Para projetos "container": Windows Server 2022+ com WSL2 + Docker Engine instalado
       DENTRO da distro, com ESTE MESMO usuário (distros do WSL são por usuário).

  Normalmente é chamado pelo `rustberth setup`. Manualmente, como Administrador:
    .\install.ps1 -User rpa
#>
param(
    [Parameter(Mandatory)] [string] $User,
    [string] $Exe = "$env:ProgramFiles\RustBerth\rustberth.exe",
    [string] $Config = "$env:ProgramData\RustBerth\rustberth.toml"
)

$ErrorActionPreference = "Stop"
$exe = $Exe
$cfg = $Config
$InstallDir = Split-Path $cfg -Parent
if (-not (Test-Path $exe)) { throw "Não achei $exe" }
if (-not (Test-Path $cfg)) { throw "Não achei $cfg (rode: rustberth setup)" }

$fullUser = if ($User -like "*\*") { $User } else { "$env:COMPUTERNAME\$User" }
$cred = Get-Credential -UserName $fullUser -Message "Senha do usuário $fullUser (para a tarefa rodar sem logon)"

# Reinicia sozinho se cair, sem limite de tempo de execução.
$settings = New-ScheduledTaskSettingsSet `
    -AllowStartIfOnBatteries -DontStopIfGoingOnBatteries `
    -ExecutionTimeLimit ([TimeSpan]::Zero) `
    -RestartCount 999 -RestartInterval (New-TimeSpan -Minutes 1) `
    -MultipleInstances IgnoreNew

# ---- servidor: na inicialização, sem sessão interativa
$serverAction  = New-ScheduledTaskAction -Execute $exe -Argument "serve --config `"$cfg`"" -WorkingDirectory $InstallDir
$serverTrigger = New-ScheduledTaskTrigger -AtStartup
Register-ScheduledTask -TaskName "RustBerth Server" -Action $serverAction -Trigger $serverTrigger `
    -Settings $settings -User $cred.UserName -Password $cred.GetNetworkCredential().Password `
    -RunLevel Limited -Force | Out-Null

# ---- agente: no logon, DENTRO da sessão interativa (GUI)
# conhost --headless: o agente roda sem janela de console (que alguém poderia fechar sem querer).
# As janelas dos programas (Brave, Office) continuam aparecendo normalmente.
$agentAction    = New-ScheduledTaskAction -Execute "conhost.exe" `
    -Argument "--headless `"$exe`" agent --config `"$cfg`"" -WorkingDirectory $InstallDir
$agentTrigger   = New-ScheduledTaskTrigger -AtLogOn -User $fullUser
$agentPrincipal = New-ScheduledTaskPrincipal -UserId $fullUser -LogonType Interactive -RunLevel Limited
Register-ScheduledTask -TaskName "RustBerth Agent" -Action $agentAction -Trigger $agentTrigger `
    -Settings $settings -Principal $agentPrincipal -Force | Out-Null

Start-ScheduledTask -TaskName "RustBerth Server"
$listen = (Select-String -Path $cfg -Pattern '^listen\s*=\s*"(.+)"').Matches[0].Groups[1].Value
Write-Host "OK. Painel em http://$listen (token em $cfg)."
Write-Host "O agente sobe no próximo logon de $fullUser — ou rode agora: Start-ScheduledTask 'RustBerth Agent'"
Write-Host "Lembrete: ao sair do RDP use scripts\windows\desconectar-rdp.ps1 para não 'apagar' a tela do RPA."
