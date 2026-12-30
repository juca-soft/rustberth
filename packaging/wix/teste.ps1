<#
.SYNOPSIS
  Testa o .msi numa máquina descartável: atualiza a última versão publicada com o serviço no ar,
  usa a CLI e o aplicativo, e remove. Instala programas, cria um usuário e mexe no PATH.
.EXAMPLE
  .\packaging\wix\teste.ps1 -Msi rustberth-0.4.1-x64.msi -Version 0.4.1
#>
param(
    [Parameter(Mandatory)] [string] $Msi,
    [Parameter(Mandatory)] [string] $Version,
    # a última que funcionava no Windows antes desta
    [string] $From = "0.3.1"
)
$ErrorActionPreference = "Stop"
if (-not $env:CI) { throw "Só para máquina descartável (CI). Para rodar assim mesmo: `$env:CI = 1" }
$PSNativeCommandUseErrorActionPreference = $false

$exe = "$env:ProgramFiles\RustBerth\rustberth.exe"
$app = "$env:ProgramFiles\RustBerth\rustberth-app.exe"
$dir = "$env:ProgramData\RustBerth"
$health = "http://127.0.0.1:29100/api/health"

function Msi($op, $file) {
    $p = Start-Process msiexec -ArgumentList $op, "`"$file`"", "/qn", "/norestart", "/l*v", "msi.log" -Wait -PassThru
    if ($p.ExitCode -ne 0) { Get-Content msi.log -Tail 80; throw "msiexec $op saiu com $($p.ExitCode)" }
}
function Rb([int[]] $Expect) {
    Write-Host "> rustberth $args"
    $out = & $exe @args 2>&1 | ForEach-Object { "$_" }
    $code = $LASTEXITCODE
    $out | Out-Host
    if ($code -notin $Expect) { throw "rustberth $args saiu com $code" }
    $out
}
function Wait-Panel($want) {
    for ($i = 0; $i -lt 60; $i++) {
        try { $got = (Invoke-RestMethod $health -TimeoutSec 2).version } catch { $got = $null }
        if ($got -eq $want) { Write-Host "painel $want no ar"; return }
        Start-Sleep 1
    }
    Get-Service RustBerth -ErrorAction SilentlyContinue | Out-Host
    Get-Content "$dir\data\logs\rustberth.log" -Tail 40 -ErrorAction SilentlyContinue | Out-Host
    & $exe status | Out-Host
    throw "o painel não respondeu com a versão $want (última resposta: $got)"
}
# o mesmo script que o setup usa para criar o serviço e a tarefa do agente
function Register-Rb {
    $password | powershell.exe -NoProfile -ExecutionPolicy Bypass -File "$PSScriptRoot\..\..\scripts\windows\install.ps1" -User $user -PasswordFromStdin
    if ($LASTEXITCODE -ne 0) { throw "install.ps1 saiu com $LASTEXITCODE" }
}
function Stays-Open($file, [string[]] $with) {
    $p = if ($with) { Start-Process $file -ArgumentList $with -PassThru } else { Start-Process $file -PassThru }
    Start-Sleep 8
    if ($p.HasExited) { throw "$file $with fechou sozinho, com $($p.ExitCode)" }
    Stop-Process -Id $p.Id -Force
    Write-Host "$(Split-Path $file -Leaf) $with abre e continua aberto"
}

# todo Windows real tem %SystemRoot% no PATH: garante que esta máquina também tenha
$key = "HKLM:\SYSTEM\CurrentControlSet\Control\Session Manager\Environment"
$raw = (Get-Item $key).GetValue("Path", "", "DoNotExpandEnvironmentNames")
if ($raw -notmatch "%SystemRoot%") {
    Set-ItemProperty $key -Name Path -Type ExpandString -Value "%SystemRoot%\system32;%SystemRoot%;$raw"
}

Write-Host "::group::Versão $From, com o serviço no ar"
$old = "rustberth-$From-x64.msi"
$url = "https://github.com/juca-soft/rustberth/releases/download/v$From"
Invoke-WebRequest "$url/$old" -OutFile $old
$sums = [Text.Encoding]::UTF8.GetString((Invoke-WebRequest "$url/SHA256SUMS").Content)
if ($sums -notmatch (Get-FileHash $old).Hash) { throw "a soma de $old não confere" }
Msi "/i" (Resolve-Path $old)
Rb 0 --config "$dir\rustberth.toml" init --data-dir "$dir\data" | Out-Null
$user = "rbteste"
$password = "Rb1!" + [Guid]::NewGuid().ToString("N").Substring(0, 12)
New-LocalUser $user -Password (ConvertTo-SecureString $password -AsPlainText -Force) | Out-Null
Add-LocalGroupMember -SID S-1-5-32-544 -Member $user
Register-Rb
Wait-Panel $From
Write-Host "::endgroup::"

Write-Host "::group::Atualização para a $Version"
Msi "/i" (Resolve-Path $Msi)
Wait-Panel $Version
if ((Get-Service RustBerth).Status -ne "Running") { throw "o serviço não voltou" }
# o setup desta versão recria o serviço
Register-Rb
Wait-Panel $Version
Write-Host "::endgroup::"

Write-Host "::group::CLI"
# sem Docker nesta máquina: 0 com avisos no status, 3 no doctor
Rb 0 status | Out-Null
$s = (Rb 0 status --json | Select-Object -Last 1) | ConvertFrom-Json
if (-not ($s.service.active -and $s.panel.ok -and $s.proxy.ok)) { throw "o status não vê o serviço, o painel ou o proxy" }
Rb 0, 3 doctor --json | Out-Null
Rb 0 link | Out-Null
Rb 0 config list | Out-Null
Rb 0 config set keep_releases 4 --yes --restart | Out-Null
if ((Rb 0 config get keep_releases | Select-Object -Last 1).Trim() -ne "4") { throw "a configuração não mudou" }
Rb 0 config set server_name antes --yes | Out-Null
$backup = ((Rb 0 backup --json | Select-Object -Last 1) | ConvertFrom-Json).file
Rb 0 config set server_name depois --yes | Out-Null
# troca o banco com o serviço parando de verdade
Rb 0 backup restore $backup --yes | Out-Null
Wait-Panel $Version
if ((Rb 0 config get server_name | Select-Object -Last 1).Trim() -ne "antes") { throw "o backup não voltou" }
Rb 0 logs --server -n 5 | Out-Null
Rb 0 service stop --yes | Out-Null
Rb 3 status | Out-Null
Rb 0 service start | Out-Null
Wait-Panel $Version
Write-Host "::endgroup::"

Write-Host "::group::Aplicativo e setup"
Stays-Open $app
Stays-Open $app "--setup"
Stays-Open $app "--remove"
Write-Host "::endgroup::"

Write-Host "::group::Remoção"
Msi "/x" (Resolve-Path $Msi)
if (Test-Path $exe) { throw "a remoção deixou o executável" }
if (Get-Service RustBerth -ErrorAction SilentlyContinue) { throw "a remoção deixou o serviço" }
if (-not (Test-Path "$dir\data\rustberth.db")) { throw "a remoção pelo Windows apagou os dados" }
Remove-LocalUser $user
Write-Host "::endgroup::"
Write-Host "Tudo certo com o .msi da $Version"
