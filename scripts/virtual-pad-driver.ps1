<#
.SYNOPSIS
  Instala, mostra ou remove o driver libvirtualgamepad, usado pelo controle
  virtual do g7gyro. Instalar e remover exigem administrador.
.DESCRIPTION
  O pacote oficial vem sem assinatura. Este script assina o catálogo com um
  certificado criado neste PC, apaga a chave privada e só então passa a confiar
  nele. Sem a chave, ninguém consegue assinar mais nada com esse certificado.
  O driver de mouse que vem no mesmo pacote não é instalado.
.PARAMETER Action
  Install, Status ou Remove.
.PARAMETER Zip
  Pacote já baixado. Sem ele, o script baixa a versão fixada abaixo.
#>
param(
    [Parameter(Mandatory = $true)] [ValidateSet('Install', 'Status', 'Remove')] [string] $Action,
    [string] $Zip
)

# Compatível com o Windows PowerShell 5.1, que já vem no Windows.
$ErrorActionPreference = 'Stop'
[Console]::OutputEncoding = [System.Text.Encoding]::UTF8

$version = '0.1.0-beta.11'
$url = "https://github.com/Nonary/libvirtualgamepad/releases/download/v$version/libvirtualgamepad-$version-windows-x64.zip"
$zipHash = 'A23716E933753B9EEF8E87675C388CC326FF61C0EF943E1C1D99BA6E7E28992C'
$hardwareId = 'ROOT\VIBESHINEVIRTUALGAMEPAD'
$subject = 'CN=g7gyro driver local'
# Só administradores escrevem aqui, então nada muda entre a conferência e o uso.
$folder = Join-Path $env:ProgramFiles 'g7gyro-driver'
$setup = Join-Path $folder 'VibeshineVhfGamepadDeviceSetup.exe'
$inf = Join-Path $folder 'VibeshineVhfGamepad.inf'
$cat = Join-Path $folder 'VibeshineVhfGamepad.cat'
$trusted = 'Cert:\LocalMachine\Root', 'Cert:\LocalMachine\TrustedPublisher'

function Assert-Administrator {
    $principal = [Security.Principal.WindowsPrincipal] [Security.Principal.WindowsIdentity]::GetCurrent()
    if (-not $principal.IsInRole([Security.Principal.WindowsBuiltInRole]::Administrator)) {
        throw 'Execute este script como administrador.'
    }
}

function Get-PublishedInf {
    Get-ChildItem (Join-Path $env:windir 'INF') -Filter 'oem*.inf' | Where-Object {
        (Get-Content -LiteralPath $_.FullName -Raw) -match [regex]::Escape($hardwareId)
    }
}

function Remove-Driver {
    if (Test-Path -LiteralPath $setup) {
        & $setup remove | Out-Host
        if ($LASTEXITCODE -notin 0, 3010) { throw "A remoção do dispositivo falhou ($LASTEXITCODE)." }
    }
    foreach ($published in @(Get-PublishedInf)) {
        & pnputil.exe /delete-driver $published.Name /uninstall /force | Out-Host
    }
    foreach ($store in $trusted + 'Cert:\LocalMachine\My') {
        Get-ChildItem $store | Where-Object Subject -eq $subject | Remove-Item -Force
    }
    if (Test-Path -LiteralPath $folder) { Remove-Item -LiteralPath $folder -Recurse -Force }
}

function Expand-Package([string] $package) {
    New-Item -ItemType Directory -Path $folder | Out-Null
    $copy = Join-Path $folder 'package.zip'
    Copy-Item -LiteralPath $package -Destination $copy
    if ((Get-FileHash -LiteralPath $copy -Algorithm SHA256).Hash -ne $zipHash) {
        throw 'O pacote não é o esperado (SHA-256 diferente).'
    }
    Add-Type -AssemblyName System.IO.Compression.FileSystem
    $archive = [IO.Compression.ZipFile]::OpenRead($copy)
    try {
        foreach ($entry in $archive.Entries) {
            if ($entry.FullName -notmatch '^(driver|tools)[\\/][^\\/]+$') { continue }
            [IO.Compression.ZipFileExtensions]::ExtractToFile($entry, (Join-Path $folder $entry.Name))
        }
    } finally {
        $archive.Dispose()
    }
    Remove-Item -LiteralPath $copy
}

function Add-Signature {
    $certificate = New-SelfSignedCertificate -Type CodeSigningCert -Subject $subject `
        -CertStoreLocation 'Cert:\LocalMachine\My' -KeyExportPolicy NonExportable `
        -KeyAlgorithm RSA -KeyLength 3072 -HashAlgorithm SHA256 -NotAfter (Get-Date).AddYears(10) `
        -TextExtension '2.5.29.19={critical}{text}ca=false'
    $mine = "Cert:\LocalMachine\My\$($certificate.Thumbprint)"
    try {
        Set-AuthenticodeSignature -LiteralPath $cat -Certificate $certificate -HashAlgorithm SHA256 | Out-Null
    } finally {
        Remove-Item -LiteralPath $mine -DeleteKey -Force
    }
    if (Test-Path -LiteralPath $mine) { throw 'A chave privada não foi apagada.' }

    $public = New-Object Security.Cryptography.X509Certificates.X509Certificate2 -ArgumentList (, $certificate.RawData)
    foreach ($name in 'Root', 'TrustedPublisher') {
        $store = New-Object Security.Cryptography.X509Certificates.X509Store -ArgumentList $name, 'LocalMachine'
        $store.Open('ReadWrite')
        try { $store.Add($public) } finally { $store.Close() }
    }
    $signature = Get-AuthenticodeSignature -LiteralPath $cat
    if ($signature.Status -ne 'Valid') { throw "A assinatura não ficou válida: $($signature.StatusMessage)" }
    Write-Host "Certificado local: $($public.Thumbprint) (chave privada apagada)"
}

function Install-Driver {
    if ((Test-Path -LiteralPath $folder) -or @(Get-PublishedInf).Count) {
        throw 'Já existe uma instalação deste driver. Use -Action Remove antes.'
    }
    $download = $null
    if (-not $Zip) {
        $download = $Zip = Join-Path $env:TEMP "$([guid]::NewGuid()).zip"
        [Net.ServicePointManager]::SecurityProtocol = [Net.SecurityProtocolType]::Tls12
        Invoke-WebRequest -UseBasicParsing -Uri $url -OutFile $Zip
    }
    try {
        Expand-Package $Zip
        Add-Signature
        & $setup install --inf $inf | Out-Host
        $code = $LASTEXITCODE
        if ($code -notin 0, 3010) { throw "O instalador do driver falhou ($code)." }
        if ($code -eq 3010) { Write-Host 'O Windows pediu para reiniciar.' }
    } catch {
        $problem = $_
        Write-Host 'Falhou; desfazendo tudo.'
        try { Remove-Driver } catch { Write-Host "Ao desfazer: $_" }
        throw $problem
    } finally {
        if ($download) { Remove-Item -LiteralPath $download -Force -ErrorAction SilentlyContinue }
    }
    Write-Host 'Driver instalado.'
}

switch ($Action) {
    'Install' { Assert-Administrator; Install-Driver }
    'Remove' { Assert-Administrator; Remove-Driver; Write-Host 'Driver e certificado removidos.' }
    'Status' {
        if (Test-Path -LiteralPath $setup) { & $setup status | Out-Host } else { Write-Host 'Driver não instalado.' }
        Get-PublishedInf | ForEach-Object { Write-Host "Pacote no Windows: $($_.Name)" }
        foreach ($store in $trusted) {
            Get-ChildItem $store | Where-Object Subject -eq $subject |
                ForEach-Object { Write-Host "$store : $($_.Thumbprint)" }
        }
    }
}
