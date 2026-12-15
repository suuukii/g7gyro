<#
.SYNOPSIS
  Prepara este PC para desenvolver o g7gyro: confere as ferramentas, oferece
  instalar as que faltam, traz o CLAUDE.md e confere se o projeto compila.
.PARAMETER ClaudeMd
  Caminho do CLAUDE.md copiado do outro computador. Sem ele, o script procura
  em Downloads e na Área de Trabalho.
.PARAMETER Yes
  Instala o que faltar sem perguntar.
#>
param([string] $ClaudeMd, [switch] $Yes)

# Compatível com o Windows PowerShell 5.1, que já vem no Windows.
$ErrorActionPreference = 'Stop'
[Console]::OutputEncoding = [System.Text.Encoding]::UTF8
$repo = Split-Path -Parent $PSScriptRoot
Set-Location $repo
$pending = New-Object System.Collections.ArrayList

function Test-Tool([string] $name) { [bool] (Get-Command $name -ErrorAction SilentlyContinue) }

function Update-Path {
    # Enxerga o que acabou de ser instalado, sem reabrir o terminal.
    $parts = @($env:Path, [Environment]::GetEnvironmentVariable('Path', 'Machine'),
        [Environment]::GetEnvironmentVariable('Path', 'User'),
        (Join-Path $env:USERPROFILE '.cargo\bin'), (Join-Path $env:USERPROFILE '.local\bin'))
    $env:Path = ($parts | Where-Object { $_ }) -join ';'
}

function Confirm-Tool([string] $title, [scriptblock] $test, [string] $command) {
    if (& $test) { Write-Host "ok     $title" -ForegroundColor Green; return }
    Write-Host "falta  $title" -ForegroundColor Yellow
    Write-Host "       $command"
    if ($Yes -or (Read-Host '       Instalar agora? [s/N]') -like 's*') {
        & cmd.exe /d /c $command
        Update-Path
        if (& $test) { Write-Host "ok     $title" -ForegroundColor Green; return }
        Write-Host '       Ainda não aparece; talvez seja preciso reabrir o terminal.' -ForegroundColor Yellow
    }
    [void] $pending.Add($title)
}

function Test-BuildTools {
    $vswhere = Join-Path ${env:ProgramFiles(x86)} 'Microsoft Visual Studio\Installer\vswhere.exe'
    if (-not (Test-Path $vswhere)) { return $false }
    return [bool] (& $vswhere -products '*' -latest -property installationPath `
        -requires Microsoft.VisualStudio.Component.VC.Tools.x86.x64)
}

Write-Host "`n== Ferramentas" -ForegroundColor Cyan
Update-Path
Confirm-Tool 'Git' { Test-Tool git } 'winget install --exact --id Git.Git'
Confirm-Tool 'Compilador C++ (Build Tools)' { Test-BuildTools } `
    'winget install --exact --id Microsoft.VisualStudio.2022.BuildTools --override "--wait --passive --add Microsoft.VisualStudio.Workload.VCTools --includeRecommended"'
Confirm-Tool 'Rust' { Test-Tool cargo } 'winget install --exact --id Rustlang.Rustup'
Confirm-Tool 'Claude Code' { Test-Tool claude } 'winget install --exact --id Anthropic.ClaudeCode'
if (Test-Tool cargo) {
    Confirm-Tool 'cargo-deny' { Test-Tool cargo-deny } 'cargo install --locked cargo-deny'
    Confirm-Tool 'cargo-audit' { Test-Tool cargo-audit } 'cargo install --locked cargo-audit'
}

Write-Host "`n== Git" -ForegroundColor Cyan
if (Test-Tool git) {
    & git config pull.ff only
    & git config push.autoSetupRemote true
    $branch = & git branch --show-current
    $color = if ($branch -eq 'dev') { 'Green' } else { 'Yellow' }
    Write-Host "branch: $branch (o trabalho do dia a dia fica em dev)" -ForegroundColor $color
    $email = & git config user.email
    if (-not $email) {
        Write-Host 'Falta o autor dos commits: git config --global user.name / user.email' -ForegroundColor Yellow
        [void] $pending.Add('autor dos commits no git')
    } elseif ($email -notlike '*@users.noreply.github.com') {
        Write-Host 'Aviso: o e-mail do git fica público nos commits. O GitHub oferece um endereço noreply.' -ForegroundColor Yellow
    }
}

Write-Host "`n== Instruções do agente" -ForegroundColor Cyan
$target = Join-Path $repo '.claude\CLAUDE.md'
$source = $null
if ($ClaudeMd) {
    $source = (Resolve-Path $ClaudeMd).Path
} elseif (-not (Test-Path $target)) {
    $folders = @((Join-Path $env:USERPROFILE 'Downloads'), [Environment]::GetFolderPath('Desktop'))
    foreach ($folder in ($folders | Where-Object { $_ })) {
        $file = Join-Path $folder 'CLAUDE.md'
        # Outro projeto também pode ter um CLAUDE.md.
        if (-not $source -and (Test-Path $file) -and
            (Select-String -Path $file -Pattern 'g7gyro' -SimpleMatch -Quiet)) { $source = $file }
    }
}
if ($source) {
    New-Item -ItemType Directory -Force -Path (Split-Path $target) | Out-Null
    if (Test-Path $target) { Copy-Item $target "$target.bak" -Force }
    Copy-Item $source $target -Force
    Write-Host "ok     copiado de $source" -ForegroundColor Green
} elseif (Test-Path $target) {
    Write-Host 'ok     .claude\CLAUDE.md' -ForegroundColor Green
} else {
    Write-Host 'falta  .claude\CLAUDE.md: copie do outro computador para Downloads e rode de novo' -ForegroundColor Yellow
    [void] $pending.Add('CLAUDE.md')
}

Write-Host "`n== Projeto" -ForegroundColor Cyan
if ((Test-Tool cargo) -and (Test-BuildTools)) {
    & cargo test --workspace
    if ($LASTEXITCODE -ne 0) { [void] $pending.Add('cargo test') }
} else {
    Write-Host 'Pulado: faltam ferramentas.' -ForegroundColor Yellow
    [void] $pending.Add('conferir a compilação')
}

if ($pending.Count) {
    Write-Host "`nFalta resolver: $($pending -join ', ')" -ForegroundColor Yellow
    exit 1
}
Write-Host "`nTudo pronto. Nesta pasta, rode: claude" -ForegroundColor Green
