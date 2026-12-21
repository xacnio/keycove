# Release build into target\dist\Keycove (keycove.exe, keycove-host.exe, unpacked extension\), then zipped.
# extension\key.pem is never copied.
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
