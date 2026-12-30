<#
.SYNOPSIS
  Instala o RustBerth no Windows Server:
    - serviço "RustBerth": sobe com o Windows, mesmo sem ninguém logado (API, builds, Docker no WSL).
    - tarefa "RustBerth Agent": no LOGON do usuário de RPA (processos com GUI: Brave, Playwright, Office).
  Pode ser rodado de novo: recria os dois e mantém a configuração e os dados.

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
    [string] $Config = "$env:ProgramData\RustBerth\rustberth.toml",
    # O setup com janela manda a senha pela entrada padrão, em UTF-8.
    [switch] $PasswordFromStdin
)

$ErrorActionPreference = "Stop"
$exe = $Exe
$cfg = $Config
$InstallDir = Split-Path $cfg -Parent
if (-not (Test-Path $exe)) { throw "Não achei $exe" }
if (-not (Test-Path $cfg)) { throw "Não achei $cfg (rode: rustberth setup)" }

$fullUser = if ($User -like "*\*") { $User } else { "$env:COMPUTERNAME\$User" }
# acentos na senha: sem isto o PowerShell 5.1 os troca por "?"
$OutputEncoding = New-Object System.Text.UTF8Encoding $false
# com o console em UTF-8, o PowerShell 5.1 poria uma marca (BOM) antes da senha
try { [Console]::InputEncoding = $OutputEncoding } catch { Write-Verbose "sem console: $_" }
if ($PasswordFromStdin) {
    $reader = New-Object IO.StreamReader([Console]::OpenStandardInput(), $OutputEncoding)
    $typed = $reader.ReadLine()
    if (-not $typed) { throw "A senha está vazia. O Windows não roda serviço com usuário sem senha." }
    $cred = New-Object PSCredential($fullUser, (ConvertTo-SecureString $typed -AsPlainText -Force))
} else {
    $cred = Get-Credential -UserName $fullUser -Message "Senha do usuário $fullUser (para o serviço rodar sem logon)"
}

# Reinicia sozinho se cair, sem limite de tempo de execução.
$settings = New-ScheduledTaskSettingsSet `
    -AllowStartIfOnBatteries -DontStopIfGoingOnBatteries `
    -ExecutionTimeLimit ([TimeSpan]::Zero) `
    -RestartCount 999 -RestartInterval (New-TimeSpan -Minutes 1) `
    -MultipleInstances IgnoreNew

# ---- servidor: serviço do Windows, com este usuário (as distros do WSL são por usuário)
# Versões antigas usavam uma tarefa agendada, que ocuparia a porta do serviço.
$oldTask = Get-ScheduledTask -TaskName "RustBerth Server" -ErrorAction SilentlyContinue
if ($oldTask) { Stop-ScheduledTask -TaskName "RustBerth Server" -ErrorAction SilentlyContinue }
# A senha vai pela entrada padrão para não aparecer na lista de processos.
$cred.GetNetworkCredential().Password | & $exe --config "$cfg" service install --user $fullUser
if ($LASTEXITCODE -ne 0) {
    if ($oldTask) { Start-ScheduledTask -TaskName "RustBerth Server" }   # volta ao que funcionava
    throw "Não consegui criar o serviço (veja a mensagem acima)."
}
if ($oldTask) { Unregister-ScheduledTask -TaskName "RustBerth Server" -Confirm:$false }

# ---- agente: no logon, DENTRO da sessão interativa (GUI)
# conhost --headless: o agente roda sem janela de console (que alguém poderia fechar sem querer).
# As janelas dos programas (Brave, Office) continuam aparecendo normalmente.
$agentAction    = New-ScheduledTaskAction -Execute "conhost.exe" `
    -Argument "--headless `"$exe`" agent --config `"$cfg`"" -WorkingDirectory $InstallDir
$agentTrigger   = New-ScheduledTaskTrigger -AtLogOn -User $fullUser
$agentPrincipal = New-ScheduledTaskPrincipal -UserId $fullUser -LogonType Interactive -RunLevel Limited
Register-ScheduledTask -TaskName "RustBerth Agent" -Action $agentAction -Trigger $agentTrigger `
    -Settings $settings -Principal $agentPrincipal -Force | Out-Null

$listen = (Select-String -Path $cfg -Pattern '^listen\s*=\s*"(.+)"').Matches[0].Groups[1].Value
Write-Host "OK. Painel em http://$listen (token em $cfg)."
Write-Host "O agente sobe no próximo logon de $fullUser — ou rode agora: Start-ScheduledTask 'RustBerth Agent'"
Write-Host "Lembrete: ao sair do RDP use scripts\windows\desconectar-rdp.ps1 para não 'apagar' a tela do RPA."
