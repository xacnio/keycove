# Builds Keycove for release and lays it out the way it runs:
#
#   target\dist\Keycove\keycove.exe        the app
#   target\dist\Keycove\keycove-host.exe   the browser's native messaging host
#   target\dist\Keycove\extension\         the Chromium extension, to load unpacked
#
# and zips that folder. The extension signing key (extension\key.pem) is never copied.
param([switch]$NoZip)
$ErrorActionPreference = "Stop"
$root = Split-Path $PSScriptRoot -Parent
Push-Location $root
try {
    cargo build --release -p keycove -p keycove-host
    if ($LASTEXITCODE -ne 0) { throw "cargo build failed" }
    $dist = Join-Path $root "target\dist\Keycove"
    if (Test-Path $dist) { Remove-Item $dist -Recurse -Force }
    New-Item -ItemType Directory -Force "$dist\extension" | Out-Null
    Copy-Item "target\release\keycove.exe", "target\release\keycove-host.exe" $dist
    Copy-Item "extension\*" "$dist\extension" -Recurse -Exclude "key.pem"
    if (Test-Path "$dist\extension\key.pem") { throw "the extension key must not be packaged" }
    if (-not $NoZip) {
        $version = (Select-String -Path "Cargo.toml" -Pattern '^version = "(.+)"').Matches[0].Groups[1].Value
        $zip = Join-Path $root "target\dist\Keycove-$version-windows-x64.zip"
        if (Test-Path $zip) { Remove-Item $zip -Force }
        Compress-Archive -Path $dist -DestinationPath $zip
        Write-Output "packaged $zip"
    } else {
        Write-Output "laid out $dist"
    }
} finally {
    Pop-Location
}
