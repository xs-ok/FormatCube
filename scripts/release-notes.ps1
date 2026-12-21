param(
    [Parameter(Mandatory = $true)]
    [string]$Version,
    [string]$ChangelogPath = ''
)

$ErrorActionPreference = 'Stop'
$root = Split-Path -Parent $PSScriptRoot
if (-not $ChangelogPath) {
    $ChangelogPath = Join-Path $root 'CHANGELOG.md'
}
if (-not (Test-Path -LiteralPath $ChangelogPath)) {
    throw "找不到更新日志：$ChangelogPath"
}

$lines = Get-Content -LiteralPath $ChangelogPath -Encoding UTF8
$inside = $false
$out = New-Object System.Collections.Generic.List[string]
foreach ($line in $lines) {
    if ($line -match '^## \[([^\]]+)\]') {
        if ($inside) { break }
        if ($Matches[1] -eq $Version) { $inside = $true }
        continue
    }
    if ($inside) { $out.Add($line) }
}

$text = ($out -join "`n").Trim()
if ([string]::IsNullOrWhiteSpace($text)) {
    throw "CHANGELOG.md 中没有 $Version 的更新说明"
}
Write-Output $text
