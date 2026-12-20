param(
    [Parameter(Mandatory = $true)]
    [ValidatePattern('^\d+\.\d+\.\d+$')]
    [string]$Version
)

$ErrorActionPreference = "Stop"

$Root = Split-Path -Parent $PSScriptRoot
Set-Location $Root

# 1. Update [workspace.package] version in Cargo.toml (single source of truth for all crates + Win32 VERSIONINFO + Setup Wizard).
$CargoPath = Join-Path $Root "Cargo.toml"
$CargoRaw = Get-Content -Raw $CargoPath
$UpdatedCargo = [regex]::Replace(
    $CargoRaw,
    '(?ms)(^\[workspace\.package\]\s+version\s*=\s*")([^"]+)(")',
    "`${1}$Version`${3}",
    1
)
if ($UpdatedCargo -eq $CargoRaw) {
    Write-Warning "Cargo.toml already set to $Version or pattern not found."
} else {
    Set-Content -Path $CargoPath -Value $UpdatedCargo -NoNewline -Encoding UTF8
    Write-Host "Updated Cargo.toml workspace version -> $Version" -ForegroundColor Green
}

# 2. Update Inno Setup script version.
$IssPath = Join-Path $Root "installer\WynxExp.iss"
if (Test-Path $IssPath) {
    $IssRaw = Get-Content -Raw $IssPath
    $UpdatedIss = [regex]::Replace(
        $IssRaw,
        '(?m)^(#define\s+MyAppVersion\s+")([^"]+)(")',
        "`${1}$Version`${3}",
        1
    )
    Set-Content -Path $IssPath -Value $UpdatedIss -NoNewline -Encoding UTF8
    Write-Host "Updated installer/WynxExp.iss MyAppVersion -> $Version" -ForegroundColor Green
}

Write-Host ""
Write-Host "Next steps:" -ForegroundColor Cyan
Write-Host "  1. Update CHANGELOG.md with changes for v$Version"
Write-Host "  2. Run: powershell -ExecutionPolicy Bypass -File .\scripts\build-release.ps1"
Write-Host "     -> Produces dist\WynxExp-$Version-win64\WynxExpSetup-v$Version-win64.exe"
