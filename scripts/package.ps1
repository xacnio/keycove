# Copyright (C) 2026 Alperen Çetin (xacnio)
# SPDX-License-Identifier: LicenseRef-PolyForm-Strict-1.0.0
# Release build into target\dist\Keycove (keycove.exe, keycove-host.exe), then zipped as
# target\dist\Keycove-windows-<arch>.zip. -Arch arm64 cross-builds for Windows on Arm. The browser extension
# comes from the Chrome Web Store.
param([switch]$NoZip, [ValidateSet("x64", "arm64")][string]$Arch = "x64")
$ErrorActionPreference = "Stop"
$root = Split-Path $PSScriptRoot -Parent
Push-Location $root
try {
    if ($Arch -eq "arm64") {
        cargo build --release --target aarch64-pc-windows-msvc -p keycove -p keycove-host
        $out = "target\aarch64-pc-windows-msvc\release"
    } else {
        cargo build --release -p keycove -p keycove-host
        $out = "target\release"
    }
    if ($LASTEXITCODE -ne 0) { throw "cargo build failed" }
    $dist = Join-Path $root "target\dist\Keycove"
    if (Test-Path $dist) { Remove-Item $dist -Recurse -Force }
    New-Item -ItemType Directory -Force $dist | Out-Null
    Copy-Item "$out\keycove.exe", "$out\keycove-host.exe" $dist
    if (-not $NoZip) {
        $zip = Join-Path $root "target\dist\Keycove-windows-$Arch.zip"
        if (Test-Path $zip) { Remove-Item $zip -Force }
        Compress-Archive -Path $dist -DestinationPath $zip
        Write-Output "packaged $zip"
    } else {
        Write-Output "laid out $dist"
    }
} finally {
    Pop-Location
}
