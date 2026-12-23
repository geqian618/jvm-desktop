# 构建 JVM Desktop（gpui 版）Windows 安装包。
# 产物：target/release/bundle/nsis/JVM Desktop_<version>_x64-setup.exe
param(
    [string]$Version = ""
)

$ErrorActionPreference = "Stop"
$root = Split-Path -Parent $PSScriptRoot
Push-Location $root
try {
    if ([string]::IsNullOrWhiteSpace($Version)) {
        $cargoToml = Get-Content (Join-Path $root "Cargo.toml") -Raw
        if ($cargoToml -match '(?m)^version\s*=\s*"([^"]+)"') {
            $Version = $Matches[1]
        } else {
            throw "无法从 Cargo.toml 解析版本号"
        }
    }

    & cargo "+1.100.1" build --release -p jvm-cli -p jvm-gpui
    if ($LASTEXITCODE -ne 0) {
        throw "cargo build 失败（退出码 $LASTEXITCODE）"
    }

    $targetDir = Join-Path $root "target\release"
    $outDir = Join-Path $targetDir "bundle\nsis"
    $stage = Join-Path $outDir "stage"
    if (Test-Path $stage) {
        Remove-Item -Recurse -Force $stage
    }
    New-Item -ItemType Directory -Force -Path $stage | Out-Null

    Copy-Item (Join-Path $targetDir "jvm.exe") (Join-Path $stage "jvm.exe") -Force
    Copy-Item (Join-Path $targetDir "jvm-desktop.exe") (Join-Path $stage "JVM Desktop.exe") -Force
    Copy-Item (Join-Path $root "crates\jvm-gpui\resources\icon.ico") (Join-Path $stage "icon.ico") -Force

    $makensis = $null
    foreach ($candidate in @(
        "C:\Program Files (x86)\NSIS\makensis.exe",
        "C:\Program Files\NSIS\makensis.exe"
    )) {
        if (Test-Path $candidate) {
            $makensis = $candidate
            break
        }
    }
    if (-not $makensis) {
        $command = Get-Command makensis -ErrorAction SilentlyContinue
        if ($command) {
            $makensis = $command.Source
        }
    }
    if (-not $makensis) {
        throw "未找到 makensis，请先安装 NSIS（choco install nsis）"
    }

    $installer = Join-Path $outDir ("JVM Desktop_{0}_x64-setup.exe" -f $Version)
    if (Test-Path $installer) {
        Remove-Item -Force $installer
    }
    & $makensis `
        "/DPRODUCT_VERSION=$Version" `
        "/DSOURCE_DIR=$stage" `
        "/DOUTPUT_FILE=$installer" `
        (Join-Path $root "packaging\windows\installer.nsi")
    if ($LASTEXITCODE -ne 0) {
        throw "makensis 失败（退出码 $LASTEXITCODE）"
    }

    Write-Host "安装包已生成: $installer"
} finally {
    Pop-Location
}
