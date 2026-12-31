# Copyright (C) 2026 Alperen Çetin (xacnio)
# SPDX-License-Identifier: LicenseRef-PolyForm-Strict-1.0.0
# Builds target\dist\Keycove-windows-<arch>-setup.exe (Inno Setup 6.6 or later) from the folder
# scripts/package.ps1 laid out in target\dist\Keycove. Run package.ps1 with the same -Arch first.
param([ValidateSet("x64", "arm64")][string]$Arch = "x64")
$ErrorActionPreference = "Stop"
$root = Split-Path $PSScriptRoot -Parent
$source = Join-Path $root "target\dist\Keycove"
if (-not (Test-Path "$source\keycove.exe")) { throw "No keycove.exe in $($source): run scripts/package.ps1 first." }

$version = (Select-String -Path "$root\apps\desktop\Cargo.toml" -Pattern '^version = "(.+)"').Matches[0].Groups[1].Value
if ($version -notmatch '^\d+\.\d+\.\d+$') { throw "The version in apps\desktop\Cargo.toml is '$version', not three numbers." }

$iscc = (Get-Command ISCC.exe -ErrorAction SilentlyContinue).Source
if (-not $iscc) {
    $iscc = @("${env:ProgramFiles(x86)}\Inno Setup 6\ISCC.exe", "$env:ProgramFiles\Inno Setup 6\ISCC.exe", "$env:LOCALAPPDATA\Programs\Inno Setup 6\ISCC.exe") |
        Where-Object { Test-Path $_ } | Select-Object -First 1
}
if (-not $iscc) { throw "Inno Setup 6 (ISCC.exe) is not installed: winget install JRSoftware.InnoSetup" }

$output = Join-Path $root "target\dist"
& $iscc /Qp "/DAppVersion=$version" "/DArch=$Arch" "/DSourceDir=$source" "/DOutputDir=$output" "$root\apps\desktop\installer\keycove.iss"
if ($LASTEXITCODE -ne 0) { throw "ISCC failed ($LASTEXITCODE)" }
$setup = Join-Path $output "Keycove-windows-$Arch-setup.exe"
if (-not (Test-Path $setup)) { throw "$setup was not made." }
Write-Output "packaged $setup"
