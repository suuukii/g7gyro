<#
.SYNOPSIS
  Compila, testa e mede o g7gyro no Windows, e grava um relatório na pasta
  reports\ do projeto, pronta para o commit.
.PARAMETER Phase
  0 = tudo, 1 = leitura e botões, 2 = eixos e escala, 3 = DSU.
.PARAMETER SkipHardware
  Só compila e testa, sem pedir o controle.
#>
param(
    [ValidateRange(0, 3)] [int] $Phase = 0,
    [switch] $SkipHardware
)

# Compatível com o Windows PowerShell 5.1, que já vem no Windows.
$ErrorActionPreference = 'Stop'
[Console]::OutputEncoding = [System.Text.Encoding]::UTF8
$repo = Split-Path -Parent $PSScriptRoot
Set-Location $repo

$label = if ($Phase -eq 0) { 'all' } else { "phase$Phase" }
$root = Join-Path $repo 'reports'
$base = Join-Path $root ('{0}_{1}' -f (Get-Date -Format 'yyyy-MM-dd_HHmm'), $label)
$out = $base
for ($n = 2; Test-Path $out; $n++) { $out = "$base-$n" }
New-Item -ItemType Directory -Force -Path $out | Out-Null

function Hide-Personal([string] $text) {
    $text = $text.Replace($env:USERPROFILE, '%USERPROFILE%')
    $text = $text.Replace($env:USERPROFILE.Replace('\', '/'), '%USERPROFILE%')
    $text = $text.Replace($env:USERPROFILE.Replace('\', '\\'), '%USERPROFILE%')
    if ($env:COMPUTERNAME) { $text = $text.Replace($env:COMPUTERNAME, '%COMPUTERNAME%') }
    return $text
}

function Write-Text([string] $name, [string] $text) {
    $encoding = New-Object System.Text.UTF8Encoding $false
    [IO.File]::WriteAllText((Join-Path $out $name), (Hide-Personal $text), $encoding)
}

function Read-Text([string] $path) {
    if (-not (Test-Path $path)) { return '' }
    return [IO.File]::ReadAllText($path, [System.Text.Encoding]::UTF8)
}

$steps = New-Object System.Collections.ArrayList

# O cmd.exe faz o redirecionamento porque o PowerShell 5.1 trata stderr como erro.
function Invoke-Step([string] $id, [string] $title, [string] $command, [string] $log) {
    Write-Host "`n== $title" -ForegroundColor Cyan
    $raw = Join-Path $out "$id.tmp"
    $watch = [Diagnostics.Stopwatch]::StartNew()
    & cmd.exe /d /c "$command > `"$raw`" 2>&1"
    $code = $LASTEXITCODE
    $text = "> $command`n" + (Read-Text $raw)
    Remove-Item $raw -ErrorAction SilentlyContinue
    $existing = Read-Text (Join-Path $out "$log.full.log")
    $full = $existing + $text + "`n"
    Write-Text "$log.full.log" $full
    $lines = $full -split "`r?`n"
    Write-Text "$log.log" (($lines | Select-Object -Last 300) -join "`n")
    $ok = $code -eq 0
    if ($ok) {
        Write-Host ('   ok ({0:n0} s)' -f $watch.Elapsed.TotalSeconds) -ForegroundColor Green
    } else {
        Write-Host "   FALHOU (código $code)" -ForegroundColor Red
        ($text -split "`r?`n") | Select-Object -Last 25 | ForEach-Object { Write-Host "   $_" }
    }
    [void] $steps.Add([ordered]@{
        id = $id; title = $title; ok = $ok; exit_code = $code
        seconds = [math]::Round($watch.Elapsed.TotalSeconds, 1)
    })
    return $ok
}

function Get-FileVersion([string] $path) {
    if (Test-Path $path) { return (Get-Item $path).VersionInfo.FileVersion }
    return $null
}

function Get-Environment {
    $os = Get-ItemProperty 'HKLM:\SOFTWARE\Microsoft\Windows NT\CurrentVersion'
    $uninstall = @(
        'HKLM:\SOFTWARE\Microsoft\Windows\CurrentVersion\Uninstall\*',
        'HKLM:\SOFTWARE\WOW6432Node\Microsoft\Windows\CurrentVersion\Uninstall\*',
        'HKCU:\SOFTWARE\Microsoft\Windows\CurrentVersion\Uninstall\*'
    )
    $apps = Get-ItemProperty $uninstall -ErrorAction SilentlyContinue |
        Where-Object { $_.PSObject.Properties['DisplayName'] -and
            $_.DisplayName -match 'HidHide|HIDMaestro|usbip|GameSir|GameInput|G7 InputBridge|G7 Bridge' } |
        ForEach-Object { '{0} {1}' -f $_.DisplayName, $_.DisplayVersion } | Sort-Object -Unique

    # GUIDs de interface que o controle expõe, sem o número de série.
    $interfaces = New-Object System.Collections.ArrayList
    $classes = 'HKLM:\SYSTEM\CurrentControlSet\Control\DeviceClasses'
    foreach ($class in (Get-ChildItem $classes -ErrorAction SilentlyContinue)) {
        foreach ($name in $class.GetSubKeyNames()) {
            if ($name -match 'VID_3537&PID_([0-9A-F]{4})([^#]*)') {
                [void] $interfaces.Add(('{0} {1}{2}' -f $class.PSChildName, $Matches[1], $Matches[2]))
            }
        }
    }
    # Os dois mudam o que o Windows entrega a um processo em segundo plano.
    $unlock = Get-ItemProperty 'HKLM:\SOFTWARE\Microsoft\Windows\CurrentVersion\AppModelUnlock' `
        -ErrorAction SilentlyContinue
    $developer = $unlock -and $unlock.PSObject.Properties['AllowDevelopmentWithoutDevLicense'] -and
        $unlock.AllowDevelopmentWithoutDevLicense -eq 1
    $principal = New-Object Security.Principal.WindowsPrincipal(
        [Security.Principal.WindowsIdentity]::GetCurrent())
    $nexus = @(Get-Process | Where-Object {
        $_.ProcessName -like 'HJC.GameSir*' -or $_.ProcessName -match 'GameSir.*Nexus' })
    return [ordered]@{
        windows = '{0} (build {1}.{2})' -f $os.DisplayVersion, $os.CurrentBuild, $os.UBR
        architecture = $env:PROCESSOR_ARCHITECTURE
        rustc = (& rustc --version)
        gameinput = Get-FileVersion (Join-Path $env:SystemRoot 'System32\GameInput.dll')
        nexus_running = $nexus.Count -gt 0
        developer_mode = [bool] $developer
        elevated = $principal.IsInRole([Security.Principal.WindowsBuiltInRole]::Administrator)
        software = @($apps)
        device_interfaces = @($interfaces | Sort-Object -Unique)
    }
}

# Mede o processo que fica em segundo plano, com um cliente DSU conectado.
function Measure-Service {
    $stats = Join-Path $out 'service.json'
    $exe = Join-Path $repo 'target\release\g7gyro-svc.exe'
    $probe = Join-Path $repo 'target\release\dsu-probe.exe'
    Write-Host "`n== Medindo o serviço por 20 s (mexa o controle à vontade)" -ForegroundColor Cyan
    $service = Start-Process $exe -PassThru -NoNewWindow `
        -ArgumentList @('--console', '--seconds', '20', '--stats', "`"$stats`"")
    Start-Sleep -Seconds 3
    & $probe 12 | Select-Object -Last 1 | Write-Host
    $probeOk = $LASTEXITCODE -eq 0
    if (-not $service.WaitForExit(30000)) { $service.Kill() }
    $text = Read-Text $stats
    if (-not $text) { return $null }
    $data = $text | ConvertFrom-Json
    $data | Add-Member probe_ok $probeOk
    return $data
}

# --- 1. Ferramentas -----------------------------------------------------------
if (-not (Get-Command cargo -ErrorAction SilentlyContinue)) {
    Write-Host @'
O Rust não está instalado. Instale nesta ordem e rode o script de novo:
  1. winget install Microsoft.VisualStudio.2022.BuildTools --override "--wait --passive --add Microsoft.VisualStudio.Workload.VCTools --includeRecommended"
  2. winget install Rustlang.Rustup
  3. feche e abra o terminal
'@ -ForegroundColor Yellow
    exit 1
}

$commit = 'desconhecido'
if (Get-Command git -ErrorAction SilentlyContinue) {
    $commit = (& git log -1 '--format=%h %s') -join ' '
    if (& git status --porcelain -- . ':!reports') { $commit += ' (com alterações locais)' }
}

# --- 2. Compilação e testes ---------------------------------------------------
$built = Invoke-Step 'build' 'Compilação' 'cargo build --release --workspace' 'build'
if ($built) {
    [void] (Invoke-Step 'test' 'Testes automáticos' 'cargo test --workspace' 'test')
    [void] (Invoke-Step 'clippy' 'Clippy' 'cargo clippy --workspace --all-targets -- -D warnings' 'test')
    [void] (Invoke-Step 'fmt' 'Formatação' 'cargo fmt --all -- --check' 'test')
}

# --- 3. Ambiente --------------------------------------------------------------
$environment = $null
try { $environment = Get-Environment }
catch { Write-Host "   não consegui ler o ambiente: $_" -ForegroundColor Yellow }

# --- 4. Controle --------------------------------------------------------------
$hardwareOk = $true
$service = $null
if ($built -and -not $SkipHardware) {
    Write-Host "`n== Testes com o controle" -ForegroundColor Cyan
    & (Join-Path $repo 'target\release\g7gyro-diag.exe') $out $Phase
    $hardwareOk = $LASTEXITCODE -eq 0
    try { $service = Measure-Service }
    catch { Write-Host "   medição do serviço falhou: $_" -ForegroundColor Yellow }
}

# --- 5. Relatório -------------------------------------------------------------
$serviceRows = New-Object System.Collections.ArrayList
if ($service) {
    $limits = @(
        @('Memória (só DSU)', $service.memory_mb, 8, 'MB'),
        @('CPU (de um núcleo)', $service.cpu_percent_of_one_core, 0.5, '%'),
        @('Latência interna média', $service.latency_ms.mean, 2, 'ms')
    )
    foreach ($l in $limits) {
        $ok = $l[1] -lt $l[2]
        $text = '{0}: {1:n2} {3} (meta < {2} {3})' -f $l
        [void] $serviceRows.Add(@{ ok = $ok; text = $text })
    }
    [void] $serviceRows.Add(@{ ok = [bool] $service.probe_ok
        text = 'Cliente DSU recebeu amostras do serviço' })
    $rate = '{0:n1} Hz, {1} amostras' -f $service.stream.rate_hz, $service.stream.samples
    [void] $serviceRows.Add(@{ ok = $service.stream.samples -gt 0; text = "Telemetria: $rate" })
} elseif ($built -and -not $SkipHardware) {
    [void] $serviceRows.Add(@{ ok = $false; text = 'O serviço não gerou medições' })
}

$failed = @($steps | Where-Object { -not $_.ok }).Count +
    @($serviceRows | Where-Object { -not $_.ok }).Count
$passed = $failed -eq 0 -and $hardwareOk
function Get-Icon($ok) { if ($ok) { [string][char]0x2705 } else { [string][char]0x274C } }

$md = New-Object System.Text.StringBuilder
function Add-Line([string] $text = '') { [void] $md.AppendLine($text) }
Add-Line '# Relatório g7gyro'
Add-Line
Add-Line "- **Resultado:** $(Get-Icon $passed) $(if ($passed) { 'tudo passou' } else { 'há falhas' })"
Add-Line "- **Commit:** $commit"
Add-Line "- **Fase:** $label$(if ($SkipHardware) { ' (sem o controle)' })"
Add-Line "- **Data:** $(Get-Date -Format 'yyyy-MM-dd HH:mm')"
Add-Line
$hardware = Read-Text (Join-Path $out 'hardware.md')
if ($hardware) { Add-Line $hardware }
if ($serviceRows.Count) {
    Add-Line '## Serviço em segundo plano'
    Add-Line
    foreach ($row in $serviceRows) { Add-Line "- $(Get-Icon $row.ok) $($row.text)" }
    Add-Line
}
Add-Line '## Compilação e testes'
Add-Line
foreach ($s in $steps) { Add-Line "- $(Get-Icon $s.ok) $($s.title) ($($s.seconds) s)" }
Add-Line
foreach ($s in @($steps | Where-Object { -not $_.ok })) {
    $log = if ($s.id -eq 'build') { 'build.log' } else { 'test.log' }
    Add-Line "Fim de ``$log`` ($($s.title)):"
    Add-Line '```'
    (Read-Text (Join-Path $out $log)) -split "`n" | Select-Object -Last 40 | ForEach-Object { Add-Line $_ }
    Add-Line '```'
}
Add-Line '## Ambiente'
Add-Line
if ($environment) {
    foreach ($key in $environment.Keys) { Add-Line "- **$key**: $($environment[$key] -join '; ')" }
}
Write-Text 'report.md' $md.ToString()

$hardwareJson = Read-Text (Join-Path $out 'hardware.json')
$report = [ordered]@{
    schema = 1
    commit = $commit
    phase = $Phase
    date = (Get-Date -Format 's')
    passed = $passed
    steps = @($steps)
    environment = $environment
    hardware = $(if ($hardwareJson) { $hardwareJson | ConvertFrom-Json })
    service = $service
}
Write-Text 'report.json' ($report | ConvertTo-Json -Depth 20)
foreach ($name in 'hardware.md', 'hardware.json', 'service.json') {
    Remove-Item (Join-Path $out $name) -ErrorAction SilentlyContinue
}
Copy-Item (Join-Path $out 'report.md') (Join-Path $root 'latest.md') -Force

Write-Host "`nRelatório: $out\report.md" -ForegroundColor Cyan
Write-Host "Cópia:     $root\latest.md"
Write-Host @'

Para enviar o relatório:
  git add reports
  git commit -m "test: add hardware report"
  git push
'@ -ForegroundColor Cyan
if (-not $passed) { exit 1 }
