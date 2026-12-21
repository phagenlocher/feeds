# Build the Windows release artifact for feeds.
#
# The executable is statically linked against the MSVC C runtime (see
# .cargo/config.toml), so it runs without a Visual C++ Redistributable or
# other files beside it. Windows system libraries are still imported as usual.
#
# Outputs:
#   dist/packages/feeds-<version>-windows-x64.exe
$ErrorActionPreference = 'Stop'

$Root = Split-Path -Parent (Split-Path -Parent $MyInvocation.MyCommand.Path)
Set-Location -LiteralPath $Root

$metadataJson = & cargo metadata --no-deps --format-version 1 --locked
if ($LASTEXITCODE -ne 0) {
    exit $LASTEXITCODE
}
$metadata = $metadataJson | ConvertFrom-Json
$package = $metadata.packages | Where-Object { $_.name -eq 'feeds-app' } | Select-Object -First 1
if (-not $package) {
    throw "could not find the feeds-app package in cargo metadata"
}
$version = $package.version

& cargo build --release --locked -p feeds-app --bin feeds
if ($LASTEXITCODE -ne 0) {
    exit $LASTEXITCODE
}

$packagesDir = Join-Path $Root 'dist/packages'
New-Item -ItemType Directory -Force -Path $packagesDir | Out-Null
Get-ChildItem -Path $packagesDir -Filter 'feeds-*-windows-*.exe' -File -ErrorAction SilentlyContinue |
    Remove-Item -Force

$binary = Join-Path $Root 'target/release/feeds.exe'
$output = Join-Path $packagesDir "feeds-$version-windows-x64.exe"
Copy-Item -LiteralPath $binary -Destination $output -Force

# The executable must not depend on the dynamic C runtime DLLs.
$ascii = [System.Text.Encoding]::ASCII.GetString([System.IO.File]::ReadAllBytes($output))
foreach ($needle in @('VCRUNTIME140.dll', 'VCRUNTIME140_1.dll', 'MSVCP140.dll', 'ucrtbase.dll', 'api-ms-win-crt-')) {
    if ($ascii.IndexOf($needle, [System.StringComparison]::OrdinalIgnoreCase) -ge 0) {
        throw "error: $output imports the dynamic C runtime ($needle). Build with +crt-static."
    }
}

Write-Host ""
Write-Host "Artifacts:"
Write-Host $output
