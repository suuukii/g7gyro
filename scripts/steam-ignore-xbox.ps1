# Faz a Steam ignorar o G7 como controle de Xbox, para os comandos não chegarem duas vezes.
# Vale para qualquer controle com o mesmo número (045E:02FF). Feche a Steam antes de Add e Remove.
#   powershell -ExecutionPolicy Bypass -File scripts\steam-ignore-xbox.ps1 -Action Add|Remove|Status
param(
    [ValidateSet('Add', 'Remove', 'Status')] [string] $Action = 'Status',
    [string] $File
)
$ErrorActionPreference = 'Stop'
$id = '45e/2ff'
$real = -not $File
if ($real) {
    $steam = (Get-ItemProperty 'HKCU:\Software\Valve\Steam').SteamPath
    $File = Join-Path $steam 'config\config.vdf'
}
# Um byte por caractere: o que não for mexido volta idêntico.
$latin = [Text.Encoding]::GetEncoding(28591)
$text = $latin.GetString([IO.File]::ReadAllBytes($File))
$pattern = '(?m)^([ \t]*"controller_blacklist"[ \t]+")([^"\r\n]*)(")[ \t]*\r?\n'
$match = [regex]::Match($text, $pattern)
$ids = @(if ($match.Success) { $match.Groups[2].Value -split ',' | Where-Object { $_ } })
$present = $ids -contains $id

if ($Action -eq 'Status') {
    if ($present) { 'A Steam está configurada para ignorar o G7 como controle de Xbox.' }
    else { 'A Steam não está configurada para ignorar o G7.' }
    exit
}
if ($real -and (Get-Process steam -ErrorAction SilentlyContinue)) {
    Write-Host 'Feche a Steam primeiro (menu Steam > Sair). Aberta, ela desfaz a mudança.'
    exit 1
}
if ($present -eq ($Action -eq 'Add')) { 'Nada a mudar.'; exit }

$ids = if ($Action -eq 'Add') { $ids + $id } else { $ids | Where-Object { $_ -ne $id } }
$ids = @($ids)
$newline = if ($text.Contains("`r`n")) { "`r`n" } else { "`n" }
$line = if ($ids.Count) { "`t`"controller_blacklist`"`t`t`"$($ids -join ',')`"$newline" } else { '' }
if ($match.Success) {
    $text = $text.Remove($match.Index, $match.Length).Insert($match.Index, $line)
} else {
    $end = $text.LastIndexOf('}')
    if ($end -lt 0) { throw 'O arquivo da Steam não tem o formato esperado.' }
    $text = $text.Insert($end, $line)
}
$backup = "$File.g7gyro-$(Get-Date -Format 'yyyyMMdd-HHmmss').bak"
Copy-Item $File $backup
[IO.File]::WriteAllBytes($File, $latin.GetBytes($text))
"Pronto. Cópia do arquivo anterior: $backup"
