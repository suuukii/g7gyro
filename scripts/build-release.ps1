<#
.SYNOPSIS
  Gera em dist\ o instalador, um .zip com os executáveis e os SHA-256.
#>
$ErrorActionPreference = 'Stop'
$repo = Split-Path -Parent $PSScriptRoot
Set-Location $repo

$version = [regex]::Match([IO.File]::ReadAllText("$repo\Cargo.toml"), '(?m)^version = "([^"]+)"').Groups[1].Value
$iscc = @("$env:LOCALAPPDATA\Programs\Inno Setup 6\ISCC.exe", "${env:ProgramFiles(x86)}\Inno Setup 6\ISCC.exe") |
    Where-Object { Test-Path $_ } | Select-Object -First 1
if (-not $iscc) { throw 'Falta o Inno Setup 6: winget install --exact --id JRSoftware.InnoSetup' }

# Pasta própria: um g7gyro aberto de target\release trava o arquivo.
$target = 'x86_64-pc-windows-msvc'
& cargo build --release --locked --target $target --target-dir target\dist -p g7gyro-svc -p g7gyro-ui
if ($LASTEXITCODE) { throw 'A compilação falhou.' }

$dist = Join-Path $repo 'dist'
$stage = Join-Path $dist 'g7gyro'
if (Test-Path $dist) { Remove-Item $dist -Recurse -Force }
New-Item -ItemType Directory $stage | Out-Null
Copy-Item "target\dist\$target\release\g7gyro.exe", "target\dist\$target\release\g7gyro-svc.exe" $stage
Copy-Item scripts\virtual-pad-driver.ps1 $stage
Copy-Item LICENSE-MIT "$stage\LICENSE-MIT.txt"
Copy-Item LICENSE-APACHE "$stage\LICENSE-APACHE.txt"

# As licenças das bibliotecas pedem que o texto delas acompanhe os executáveis.
$utf8 = New-Object Text.UTF8Encoding $false
$used = & cargo tree --locked --target $target -e normal --prefix none -f '{p}' -p g7gyro-svc -p g7gyro-ui
if ($LASTEXITCODE) { throw 'cargo tree falhou.' }
$used = @($used | ForEach-Object { ($_ -split ' ')[0..1] -join ' ' } | Where-Object { $_ } | Sort-Object -Unique)
$metadata = (& cargo metadata --locked --format-version 1 --filter-platform $target) -join '' | ConvertFrom-Json
$text = New-Object Text.StringBuilder ([IO.File]::ReadAllText("$repo\THIRD_PARTY_NOTICES.md"))
[void] $text.AppendLine("`n# Rust libraries")
foreach ($package in $metadata.packages | Where-Object { $_.source -and $used -contains "$($_.name) v$($_.version)" }) {
    [void] $text.AppendLine("`n## $($package.name) $($package.version) ($($package.license))`n")
    $files = Get-ChildItem (Split-Path $package.manifest_path) -Recurse -File -Depth 1 |
        Where-Object { $_.Name -match '^(LICEN[CS]E|COPYING|NOTICE|OFL|UFL)' -and $_.Extension -notin '.rs', '.html' }
    foreach ($file in $files) { [void] $text.AppendLine([IO.File]::ReadAllText($file.FullName)) }
}
[IO.File]::WriteAllText("$stage\THIRD_PARTY_NOTICES.txt", $text.ToString(), $utf8)

& $iscc /Qp "/DAppVersion=$version" "/DStage=$stage" "/O$dist" installer\g7gyro.iss
if ($LASTEXITCODE) { throw 'O instalador não pôde ser gerado.' }
Compress-Archive $stage "$dist\g7gyro-$version-windows-x64.zip"

$sums = Get-ChildItem $dist -File | ForEach-Object { "$((Get-FileHash $_.FullName).Hash.ToLower())  $($_.Name)" }
[IO.File]::WriteAllText("$dist\SHA256SUMS.txt", ($sums -join "`n") + "`n", $utf8)
Get-ChildItem $dist -File | ForEach-Object { "{0,10:N0} bytes  {1}" -f $_.Length, $_.Name }
