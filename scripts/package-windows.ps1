[CmdletBinding()]
param(
    [string]$Version = '',
    [string]$DistPath = '',
    [switch]$SkipBuild
)

$ErrorActionPreference = 'Stop'
$root = Split-Path -Parent $PSScriptRoot
Set-Location -LiteralPath $root

$cargoToml = Join-Path $root 'Cargo.toml'
$cargoText = [System.IO.File]::ReadAllText($cargoToml, [System.Text.Encoding]::UTF8)
$versionMatch = [regex]::Match(
    $cargoText,
    '(?ms)^\[workspace\.package\].*?^version\s*=\s*"([^"]+)"'
)
if (-not $versionMatch.Success) {
    throw 'Cargo.toml 中找不到 [workspace.package] version'
}
$cargoVersion = $versionMatch.Groups[1].Value
if (-not $Version) { $Version = $cargoVersion }
if ($Version -ne $cargoVersion) {
    throw "打包版本 $Version 与 Cargo.toml 中的版本 $cargoVersion 不一致"
}
if ($Version -notmatch '^\d+\.\d+\.\d+(-[0-9A-Za-z.-]+)?$') {
    throw "版本号格式不正确：$Version"
}

if (-not $DistPath) {
    $dist = Join-Path $root 'dist'
} else {
    $dist = $ExecutionContext.SessionState.Path.GetUnresolvedProviderPathFromPSPath($DistPath)
}
New-Item -ItemType Directory -Path $dist -Force | Out-Null

$stage = Join-Path $dist 'portable'
if (Test-Path -LiteralPath $stage) {
    Remove-Item -LiteralPath $stage -Recurse -Force
}
New-Item -ItemType Directory -Path $stage -Force | Out-Null

if (-not $SkipBuild) {
    $oldPreference = $ErrorActionPreference
    $ErrorActionPreference = 'Continue'
    & cargo build --release -p formatcube-desktop --locked
    $buildExit = $LASTEXITCODE
    $ErrorActionPreference = $oldPreference
    if ($buildExit -ne 0) { throw 'cargo build 失败' }
}

$builtExe = Join-Path $root 'target\release\formatcube.exe'
if (-not (Test-Path -LiteralPath $builtExe)) {
    throw "找不到编译结果：$builtExe"
}
$stagedExe = Join-Path $stage 'FormatCube.exe'
Copy-Item -LiteralPath $builtExe -Destination $stagedExe -Force

$portableZip = Join-Path $dist ("FormatCube-$Version-portable.zip")
if (Test-Path -LiteralPath $portableZip) {
    Remove-Item -LiteralPath $portableZip -Force
}
Compress-Archive -LiteralPath $stagedExe -DestinationPath $portableZip -CompressionLevel Optimal

$setupFile = Join-Path $dist ("FormatCube-$Version-setup.exe")
if (Test-Path -LiteralPath $setupFile) {
    Remove-Item -LiteralPath $setupFile -Force
}

$candidates = @()
if ($env:NSIS_HOME) { $candidates += (Join-Path $env:NSIS_HOME 'makensis.exe') }
$candidates += @(
    (Join-Path $root 'tools\nsis\makensis.exe'),
    'C:\Program Files (x86)\NSIS\makensis.exe',
    'C:\Program Files\NSIS\makensis.exe',
    'D:\Software\Software Development\nsis-3.13\makensis.exe'
)
$makensisCommand = Get-Command makensis.exe -ErrorAction SilentlyContinue
if ($makensisCommand) { $candidates += $makensisCommand.Source }
$makensis = $candidates | Where-Object { $_ -and (Test-Path -LiteralPath $_) } | Select-Object -First 1
if (-not $makensis) {
    throw '未找到 makensis.exe，请安装 NSIS 3 或设置 NSIS_HOME'
}

$nsi = Join-Path $root 'installer.nsi'
if (-not (Test-Path -LiteralPath $nsi)) {
    throw "找不到安装器脚本：$nsi"
}
$oldPreference = $ErrorActionPreference
$ErrorActionPreference = 'Continue'
& $makensis '/V2' "/DAPP_DIR=$stage" "/DOUT_FILE=$setupFile" "/DAPP_VER=$Version" $nsi
$nsisExit = $LASTEXITCODE
$ErrorActionPreference = $oldPreference
if ($nsisExit -ne 0 -or -not (Test-Path -LiteralPath $setupFile)) {
    throw 'makensis 生成安装包失败'
}

$hashLines = foreach ($file in @($setupFile, $portableZip)) {
    $hash = (Get-FileHash -Algorithm SHA256 -LiteralPath $file).Hash.ToLowerInvariant()
    "$hash  $(Split-Path -Leaf $file)"
}
$checksumFile = Join-Path $dist 'SHA256SUMS.txt'
[System.IO.File]::WriteAllText($checksumFile, (($hashLines -join "`n") + "`n"), [System.Text.Encoding]::ASCII)

Remove-Item -LiteralPath $stage -Recurse -Force

Write-Host ''
Write-Host "打包完成：$Version" -ForegroundColor Green
foreach ($file in @($setupFile, $portableZip, $checksumFile)) {
    $item = Get-Item -LiteralPath $file
    Write-Host ("  {0}  ({1:N1} MB)" -f $item.Name, ($item.Length / 1MB))
}
