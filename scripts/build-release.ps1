param(
    [string]$Version = "",
    [switch]$Offline
)

$ErrorActionPreference = "Stop"

$Root = Split-Path -Parent $PSScriptRoot
Set-Location $Root

$Cargo = Join-Path $env:USERPROFILE ".cargo\bin\cargo.exe"
if (-not (Test-Path $Cargo)) {
    $Cargo = "cargo"
}

if ([string]::IsNullOrWhiteSpace($Version)) {
    $CargoToml = Get-Content -Raw (Join-Path $Root "Cargo.toml")
    if ($CargoToml -match '(?m)^version\s*=\s*"([^"]+)"') {
        $Version = $Matches[1]
    } else {
        throw "Could not determine workspace version from Cargo.toml"
    }
}

$ReleaseDir = Join-Path $Root "dist\WynxExp-$Version-win64"
$PortableDir = Join-Path $ReleaseDir "Portable"
$StagingDir = Join-Path $Root "target\release\_staging"
$PayloadArchive = Join-Path $Root "target\release\WynxExp-payload.tar.zst"
$VersionedSetupName = "WynxExpSetup-v$Version-win64.exe"

Write-Host "==> 1/5 Building optimized WynxExp.exe (v$Version)..." -ForegroundColor Cyan
if ($Offline) {
    & $Cargo build --release -p wynx-app --offline
} else {
    & $Cargo build --release -p wynx-app
}
if ($LASTEXITCODE -ne 0) { exit $LASTEXITCODE }

$AppExe = Join-Path $Root "target\release\WynxExp.exe"
if (-not (Test-Path $AppExe)) {
    throw "Expected release binary at $AppExe"
}

Write-Host "==> 2/5 Packing compressed release payload..." -ForegroundColor Cyan
New-Item -ItemType Directory -Force -Path $StagingDir | Out-Null
Copy-Item -Force $AppExe (Join-Path $StagingDir "WynxExp.exe")
if (Test-Path $PayloadArchive) { Remove-Item -Force $PayloadArchive }
& tar.exe -a -cf $PayloadArchive -C $StagingDir "WynxExp.exe"
if ($LASTEXITCODE -ne 0) { exit $LASTEXITCODE }

Write-Host "==> 3/5 Building versioned setup wizard ($VersionedSetupName)..." -ForegroundColor Cyan
$env:WYNX_RELEASE_PAYLOAD = $PayloadArchive
if ($Offline) {
    & $Cargo build --release -p wynx-setup --offline
} else {
    & $Cargo build --release -p wynx-setup
}
$BuildSetupExit = $LASTEXITCODE
Remove-Item Env:WYNX_RELEASE_PAYLOAD -ErrorAction SilentlyContinue
if ($BuildSetupExit -ne 0) { exit $BuildSetupExit }

$SetupExe = Join-Path $Root "target\release\WynxExpSetup.exe"
if (-not (Test-Path $SetupExe)) {
    throw "Expected setup binary at $SetupExe"
}

Write-Host "==> 4/5 Assembling dist\WynxExp-$Version-win64..." -ForegroundColor Cyan
New-Item -ItemType Directory -Force -Path $PortableDir | Out-Null

$LegacyUnversioned = Join-Path $ReleaseDir "WynxExpSetup.exe"
if (Test-Path $LegacyUnversioned) {
    Remove-Item -Force $LegacyUnversioned -ErrorAction SilentlyContinue
}

$SetupDest = Join-Path $ReleaseDir $VersionedSetupName
try {
    Copy-Item -Force $SetupExe $SetupDest
} catch {
    throw "Cannot overwrite '$SetupDest' because the setup executable is currently open. Close any running Setup window and re-run."
}
Copy-Item -Force $AppExe (Join-Path $PortableDir "WynxExp.exe")
Copy-Item -Force (Join-Path $Root "docs\PRIVACY_POLICY.txt") (Join-Path $PortableDir "PRIVACY_POLICY.txt")
Copy-Item -Force (Join-Path $Root "docs\TERMS_AND_CONDITIONS.txt") (Join-Path $PortableDir "TERMS_AND_CONDITIONS.txt")
Copy-Item -Force (Join-Path $Root "docs\LICENSE.txt") (Join-Path $PortableDir "LICENSE.txt")

$ZipPath = Join-Path $ReleaseDir "WynxExp-$Version-win64-Portable.zip"
& tar.exe -a -cf $ZipPath -C $PortableDir "WynxExp.exe" "PRIVACY_POLICY.txt" "TERMS_AND_CONDITIONS.txt" "LICENSE.txt"
if ($LASTEXITCODE -ne 0) { exit $LASTEXITCODE }

Write-Host "==> 5/5 Writing SHA256SUMS.txt..." -ForegroundColor Cyan
$Hashes = @(
    (Get-FileHash -Algorithm SHA256 $SetupDest),
    (Get-FileHash -Algorithm SHA256 $ZipPath),
    (Get-FileHash -Algorithm SHA256 (Join-Path $PortableDir "WynxExp.exe"))
) | ForEach-Object {
    "$($_.Hash.ToLowerInvariant())  $(Split-Path -Leaf $_.Path)"
}
Set-Content -Path (Join-Path $ReleaseDir "SHA256SUMS.txt") -Value $Hashes -Encoding UTF8

Get-ChildItem -Path $ReleaseDir -Recurse -File |
    Select-Object FullName,Length,@{N='MB';E={[math]::Round($_.Length / 1MB, 2)}} |
    Format-Table -AutoSize
