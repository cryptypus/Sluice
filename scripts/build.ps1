# Builds the release programs and the installer. The result is in dist\.
$ErrorActionPreference = 'Stop'
$root = Split-Path $PSScriptRoot
$target = if ($env:CARGO_TARGET_DIR) { $env:CARGO_TARGET_DIR } else { Join-Path $root 'target' }
# Messages in the programs name source files. Leave out where they were built.
$cargo = if ($env:CARGO_HOME) { $env:CARGO_HOME } else { Join-Path $env:USERPROFILE '.cargo' }
$env:CARGO_ENCODED_RUSTFLAGS = @("--remap-path-prefix=$env:USERPROFILE=~", "--remap-path-prefix=$cargo=cargo", "--remap-path-prefix=$target=target", "--remap-path-prefix=$root=sluice") -join [char]0x1f
# Only the exit code counts: tools also write normal progress to the error stream.
function Run {
    $ErrorActionPreference = 'Continue'
    $program, $rest = $args
    & $program @rest
    if ($LASTEXITCODE) { throw "$args failed" }
}
Push-Location $root
try {
    Run cargo build --release --locked -p sluice-service -p sluice-cli -p sluice-rescue
    $bin = Join-Path $root 'app\src-tauri\bin'
    New-Item -ItemType Directory -Force $bin, 'dist' | Out-Null
    'sluice.exe', 'sluice-service.exe', 'sluice-rescue.exe' | ForEach-Object { Copy-Item "$target\release\$_" $bin -Force }
    Push-Location app
    if (-not (Test-Path node_modules)) { Run npm ci }
    Run npx tauri build --config src-tauri/tauri.release.json
    Pop-Location
    # Only this version: the folder may still hold older ones.
    $version = (Get-Content app\src-tauri\tauri.conf.json -Raw | ConvertFrom-Json).version
    Copy-Item "$target\release\bundle\nsis\Sluice_${version}_x64-setup.exe" dist -Force
    Get-ChildItem dist | Select-Object Name, Length
} finally { Set-Location $root; Pop-Location }
