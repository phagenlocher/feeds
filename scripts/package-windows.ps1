# Build the Windows release artifacts for feeds.
#
# The executable is statically linked against the MSVC C runtime (see
# .cargo/config.toml), so it runs without a Visual C++ Redistributable or
# other files beside it. Windows system libraries are still imported as usual.
#
# The NSIS installer also registers the AppUserModelId that Windows uses to
# attribute desktop notifications to feeds (see crates/feeds-app/nsis/installer.nsi).
#
# Outputs:
#   dist/packages/feeds-<version>-windows-x64.exe
#   dist/packages/feeds_<version>_x64-setup.exe
$ErrorActionPreference = 'Stop'

# Must match the template vendored in crates/feeds-app/nsis/installer.nsi.
$PackagerVersion = '0.11.8'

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
Get-ChildItem -Path $packagesDir -File -ErrorAction SilentlyContinue |
    Where-Object { $_.Name -like 'feeds-*-windows-*.exe' -or $_.Name -like 'feeds_*-setup.exe' } |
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

$installedPackager = & cargo packager --version 2>$null
if ($LASTEXITCODE -ne 0 -or "$installedPackager" -notmatch [regex]::Escape($PackagerVersion)) {
    Write-Host "Installing cargo-packager $PackagerVersion..."
    & cargo install cargo-packager --locked --version $PackagerVersion --force
    if ($LASTEXITCODE -ne 0) {
        exit $LASTEXITCODE
    }
}

& cargo packager --release -p feeds-app --formats nsis
if ($LASTEXITCODE -ne 0) {
    exit $LASTEXITCODE
}

$installer = Join-Path $packagesDir "feeds_${version}_x64-setup.exe"
if (-not (Test-Path -LiteralPath $installer)) {
    throw "error: cargo-packager did not produce $installer"
}

Write-Host ""
Write-Host "Artifacts:"
Write-Host $output
Write-Host $installer
