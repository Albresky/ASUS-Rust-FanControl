param(
    [switch]$DebugBuild,
    [switch]$NoAdminManifest
)

$ErrorActionPreference = 'Stop'
$cargo = Join-Path $env:USERPROFILE '.cargo\bin\cargo.exe'
if (-not (Test-Path $cargo)) { $cargo = 'cargo' }

$argsList = @('build')
if (-not $DebugBuild) { $argsList += '--release' }
if ($NoAdminManifest) { $argsList += '--no-default-features' }

Push-Location $PSScriptRoot
try {
    & $cargo @argsList
    if ($LASTEXITCODE -ne 0) { exit $LASTEXITCODE }

    $profileDir = if ($DebugBuild) { 'debug' } else { 'release' }
    $builtExe = Join-Path $PSScriptRoot "target\$profileDir\asus-rust-fancontrol.exe"
    $outExe = Join-Path (Split-Path $PSScriptRoot -Parent) 'ASUS TUF Fan Control.exe'

    if (-not $DebugBuild -and -not $NoAdminManifest) {
        Copy-Item $builtExe $outExe -Force
        $outDir = Split-Path $PSScriptRoot -Parent
        Copy-Item (Join-Path $PSScriptRoot 'CHANGELOG.zh-CN.md') (Join-Path $outDir 'CHANGELOG.zh-CN.md') -Force
        Copy-Item (Join-Path $PSScriptRoot 'CHANGELOG.en-US.md') (Join-Path $outDir 'CHANGELOG.en-US.md') -Force
        $sizeMb = [Math]::Round((Get-Item $outExe).Length / 1MB, 2)
        Write-Host "Built release binary: $outExe ($sizeMb MB)" -ForegroundColor Green
    } else {
        Write-Host "Built dev binary: $builtExe" -ForegroundColor Cyan
    }
} finally {
    Pop-Location
}
