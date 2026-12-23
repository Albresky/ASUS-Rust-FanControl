param(
    [switch]$DebugBuild,
    [switch]$NoAdminManifest,
    [switch]$SkipInstaller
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
    $portableName = "ASUS-TUF-Fan-Control-v$version-portable-$arch.exe"
    $outPortable = Join-Path $outDir $portableName

    if (-not $DebugBuild -and -not $NoAdminManifest) {
        Copy-Item $builtExe $outPortable -Force
        Copy-Item (Join-Path $PSScriptRoot 'CHANGELOG.zh-CN.md') (Join-Path $outDir 'CHANGELOG.zh-CN.md') -Force
        Copy-Item (Join-Path $PSScriptRoot 'CHANGELOG.en-US.md') (Join-Path $outDir 'CHANGELOG.en-US.md') -Force

        $shaLines = @()
        $hashPortable = (Get-FileHash -Path $outPortable -Algorithm SHA256).Hash.ToLowerInvariant()
        $shaLines += "$hashPortable  $portableName"

        $sizeMb = [Math]::Round((Get-Item $outPortable).Length / 1MB, 2)
        Write-Host "Built portable binary: $outPortable ($sizeMb MB)" -ForegroundColor Green
        Write-Host "SHA256 (portable): $hashPortable" -ForegroundColor DarkGray

        # Build Inno Setup installer if ISCC.exe is installed
        if (-not $SkipInstaller) {
            $isccCandidates = @(
                'C:\Program Files (x86)\Inno Setup 6\ISCC.exe',
                'C:\Program Files\Inno Setup 6\ISCC.exe',
                "$env:LOCALAPPDATA\Programs\Inno Setup 6\ISCC.exe"
            )
            $iscc = $isccCandidates | Where-Object { Test-Path $_ } | Select-Object -First 1
            if ($iscc) {
                $issFile = Join-Path $PSScriptRoot 'installer\setup.iss'
                & $iscc "/DMyAppVersion=$version" "/DMyOutDir=$outDir" $issFile
                if ($LASTEXITCODE -ne 0) { exit $LASTEXITCODE }

                $setupName = "ASUS-TUF-Fan-Control-v$version-setup-$arch.exe"
                $outSetup = Join-Path $outDir $setupName
                $hashSetup = (Get-FileHash -Path $outSetup -Algorithm SHA256).Hash.ToLowerInvariant()
                $shaLines += "$hashSetup  $setupName"

                $setupMb = [Math]::Round((Get-Item $outSetup).Length / 1MB, 2)
                Write-Host "Built installer binary: $outSetup ($setupMb MB)" -ForegroundColor Green
                Write-Host "SHA256 (setup):    $hashSetup" -ForegroundColor DarkGray
            } else {
                Write-Warning "Inno Setup 6 (ISCC.exe) not found; skipped installer build."
            }
        }

        $shaFile = Join-Path $outDir 'SHA256SUMS.txt'
        $shaLines | Set-Content -Path $shaFile -Encoding UTF8
        Write-Host "Wrote checksums: $shaFile" -ForegroundColor Cyan
    } else {
        Write-Host "Built dev binary: $builtExe" -ForegroundColor Cyan
    }
} finally {
    Pop-Location
}
