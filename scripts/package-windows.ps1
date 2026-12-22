[CmdletBinding()]
param(
    [string]$Version = '',
    [string]$DistPath = ''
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

$portableRoot = Join-Path $dist 'portable-stage'
$portableFolder = Join-Path $portableRoot 'FormatCube'
$setupStage = Join-Path $dist 'setup-stage'
foreach ($dir in @($portableRoot, $setupStage)) {
    if (Test-Path -LiteralPath $dir) {
        Remove-Item -LiteralPath $dir -Recurse -Force
    }
}
New-Item -ItemType Directory -Path $portableFolder -Force | Out-Null
New-Item -ItemType Directory -Path $setupStage -Force | Out-Null

$builtExe = Join-Path $root 'target\release\formatcube.exe'
$oldPreference = $ErrorActionPreference
$ErrorActionPreference = 'Continue'
try {
    # 便携版使用独立的便携构建：设置文件放在 exe 同目录。
    & cargo build --release -p formatcube-desktop --locked --features portable
    if ($LASTEXITCODE -ne 0) { throw 'cargo build（便携版）失败' }
    if (-not (Test-Path -LiteralPath $builtExe)) { throw "找不到编译结果：$builtExe" }
    Copy-Item -LiteralPath $builtExe -Destination (Join-Path $portableFolder 'FormatCube.exe') -Force

    # 安装版使用默认构建：设置文件放在 %APPDATA%。
    & cargo build --release -p formatcube-desktop --locked
    if ($LASTEXITCODE -ne 0) { throw 'cargo build（安装版）失败' }
    if (-not (Test-Path -LiteralPath $builtExe)) { throw "找不到编译结果：$builtExe" }
    Copy-Item -LiteralPath $builtExe -Destination (Join-Path $setupStage 'FormatCube.exe') -Force
} finally {
    $ErrorActionPreference = $oldPreference
}

$portableZip = Join-Path $dist ("FormatCube-$Version-portable.zip")
if (Test-Path -LiteralPath $portableZip) {
    Remove-Item -LiteralPath $portableZip -Force
}
Compress-Archive -LiteralPath $portableFolder -DestinationPath $portableZip -CompressionLevel Optimal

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
& $makensis '/V2' "/DAPP_DIR=$setupStage" "/DOUT_FILE=$setupFile" "/DAPP_VER=$Version" $nsi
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

foreach ($dir in @($portableRoot, $setupStage)) {
    Remove-Item -LiteralPath $dir -Recurse -Force
}

Write-Host ''
Write-Host "打包完成：$Version" -ForegroundColor Green
foreach ($file in @($setupFile, $portableZip, $checksumFile)) {
    $item = Get-Item -LiteralPath $file
    Write-Host ("  {0}  ({1:N1} MB)" -f $item.Name, ($item.Length / 1MB))
}
