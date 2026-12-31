# Copyright (C) 2026 Alperen Çetin (xacnio)
# SPDX-License-Identifier: LicenseRef-PolyForm-Strict-1.0.0
# Packs a published desktop release into target\msix-out\*.msix for the Microsoft Store: downloads
# Keycove-<version>-windows-<arch>.zip from GitHub, checks it against SHA256SUMS.txt and adds scripts\msix.
# The packages are unsigned; the Store signs them. Needs the Windows SDK.
param([ValidateSet("x64", "arm64")][string[]]$Arch = @("x64", "arm64"), [string]$Version)
$ErrorActionPreference = "Stop"
$ProgressPreference = "SilentlyContinue"
$root = Split-Path $PSScriptRoot -Parent
$msix = Join-Path $PSScriptRoot "msix"
$out = Join-Path $root "target\msix-out"
if (-not $Version) {
    $Version = (Select-String -Path "$root\apps\desktop\Cargo.toml" -Pattern '^version = "(.+)"').Matches[0].Groups[1].Value
}
if ($Version -notmatch '^\d+\.\d+\.\d+$') { throw "The version is '$Version', not three numbers." }

function Find-SdkTool([string]$name) {
    $found = Get-ChildItem "${env:ProgramFiles(x86)}\Windows Kits\10\bin\*\x64\$name" -ErrorAction SilentlyContinue |
        Sort-Object { [version]$_.Directory.Parent.Name } -Descending | Select-Object -First 1
    if (-not $found) { throw "$name not found: install the Windows SDK." }
    $found.FullName
}
$makepri = Find-SdkTool "makepri.exe"
$makeappx = Find-SdkTool "makeappx.exe"

$release = "https://github.com/xacnio/keycove/releases/download/desktop-v$Version"
New-Item -ItemType Directory -Force $out | Out-Null
$sums = (New-Object Net.WebClient).DownloadString("$release/SHA256SUMS.txt")

foreach ($one in $Arch) {
    $work = Join-Path $root "target\msix-staging\$one"
    if (Test-Path $work) { Remove-Item $work -Recurse -Force }
    $stage = New-Item -ItemType Directory -Force "$work\package"
    $name = "Keycove-$Version-windows-$one.zip"
    $zip = Join-Path $work $name
    Invoke-WebRequest "$release/$name" -OutFile $zip -UseBasicParsing
    $wanted = [regex]::Match($sums, "(?m)^([0-9a-f]{64})  $([regex]::Escape($name))\r?$").Groups[1].Value
    if (-not $wanted -or (Get-FileHash $zip -Algorithm SHA256).Hash -ne $wanted) { throw "$name doesn't match SHA256SUMS.txt." }
    Expand-Archive $zip "$work\zip"

    foreach ($exe in "keycove.exe", "keycove-host.exe") {
        $file = "$work\zip\Keycove\$exe"
        $bytes = [IO.File]::ReadAllBytes($file)
        $machine = [BitConverter]::ToUInt16($bytes, [BitConverter]::ToInt32($bytes, 0x3C) + 4)
        if ($machine -ne @{ x64 = 0x8664; arm64 = 0xAA64 }[$one]) { throw "$exe isn't built for $one." }
        Copy-Item $file $stage
    }
    Copy-Item "$msix\Assets" $stage -Recurse
    $manifest = [IO.File]::ReadAllText("$msix\AppxManifest.template.xml").Replace("{{VERSION}}", "$Version.0").Replace("{{ARCH}}", $one)
    [IO.File]::WriteAllText("$stage\AppxManifest.xml", $manifest)

    # Lets Windows pick the image for the display's scale.
    & $makepri new /pr $stage /cf "$msix\priconfig.xml" /mn "$stage\AppxManifest.xml" /of "$stage\resources.pri" /o | Out-Null
    if ($LASTEXITCODE -ne 0) { throw "makepri failed ($LASTEXITCODE)" }
    $package = Join-Path $out "Keycove_$Version.0_$one.msix"
    & $makeappx pack /d $stage /p $package /o | Out-Null
    if ($LASTEXITCODE -ne 0) { throw "makeappx failed ($LASTEXITCODE)" }
    Write-Output "packaged $package"
}
