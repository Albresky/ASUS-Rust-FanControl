param(
    [switch]$DebugBuild,
    [switch]$NoAdminManifest
)

$ErrorActionPreference = 'Stop'
$cargo = Join-Path $env:USERPROFILE '.cargo\bin\cargo.exe'
if (-not (Test-Path $cargo)) { $cargo = 'cargo' }

# Parse version from Cargo.toml
$cargoToml = Get-Content (Join-Path $PSScriptRoot 'Cargo.toml') -Raw
$version = if ($cargoToml -match '(?m)^version\s*=\s*"([^"]+)"') { $Matches[1] } else { '0.0.0' }
$arch = 'x86_64'

$argsList = @('build')
if (-not $DebugBuild) { $argsList += '--release' }
if ($NoAdminManifest) { $argsList += '--no-default-features' }

Push-Location $PSScriptRoot
try {
    & $cargo @argsList
    if ($LASTEXITCODE -ne 0) { exit $LASTEXITCODE }

    $profileDir = if ($DebugBuild) { 'debug' } else { 'release' }
    $builtExe = Join-Path $PSScriptRoot "target\$profileDir\asus-rust-fancontrol.exe"
    $outDir = Split-Path $PSScriptRoot -Parent
    $exeName = "ASUS-TUF-Fan-Control-v$version-windows-$arch.exe"
    $outExe = Join-Path $outDir $exeName

    if (-not $DebugBuild -and -not $NoAdminManifest) {
        Copy-Item $builtExe $outExe -Force
        Copy-Item (Join-Path $PSScriptRoot 'CHANGELOG.zh-CN.md') (Join-Path $outDir 'CHANGELOG.zh-CN.md') -Force
        Copy-Item (Join-Path $PSScriptRoot 'CHANGELOG.en-US.md') (Join-Path $outDir 'CHANGELOG.en-US.md') -Force

        $hash = (Get-FileHash -Path $outExe -Algorithm SHA256).Hash.ToLowerInvariant()
        $shaFile = Join-Path $outDir 'SHA256SUMS.txt'
        "$hash  $exeName" | Set-Content -Path $shaFile -Encoding UTF8

        $sizeMb = [Math]::Round((Get-Item $outExe).Length / 1MB, 2)
        Write-Host "Built release binary: $outExe ($sizeMb MB)" -ForegroundColor Green
        Write-Host "SHA256: $hash" -ForegroundColor DarkGray
    } else {
        Write-Host "Built dev binary: $builtExe" -ForegroundColor Cyan
    }
} finally {
    Pop-Location
}
