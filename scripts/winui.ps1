# Builds kopuzd and the WinUI app, then starts the app against that daemon: .\scripts\winui.ps1 [-Configuration Debug] [-Platform ARM64]
param(
    [ValidateSet('Debug', 'Release')][string]$Configuration = 'Release',
    [ValidateSet('x64', 'ARM64')][string]$Platform = $(if ($env:PROCESSOR_ARCHITECTURE -eq 'ARM64') { 'ARM64' } else { 'x64' })
)
$ErrorActionPreference = 'Stop'
$root = Split-Path -Parent $PSScriptRoot
$target = if ($env:CARGO_TARGET_DIR) { $env:CARGO_TARGET_DIR } else { Join-Path $root 'target' }

cargo build --manifest-path (Join-Path $root 'Cargo.toml') -p kopuz-kopuzd
if ($LASTEXITCODE -ne 0) { exit $LASTEXITCODE }
dotnet build (Join-Path $root 'apps/winui/Kopuz.WinUI.csproj') -c $Configuration "-p:Platform=$Platform"
if ($LASTEXITCODE -ne 0) { exit $LASTEXITCODE }

# A debug daemon keeps its own kopuz-debug.db and its own pipe, so this never touches the real library or daemon.
$env:KOPUZD = Join-Path $target 'debug/kopuzd.exe'
$env:KOPUZ_SOCKET = "kopuzd-dev-$([Security.Principal.WindowsIdentity]::GetCurrent().User.Value)"
& (Join-Path $root "apps/winui/bin/$Platform/$Configuration/net8.0-windows10.0.19041.0/Kopuz.exe")
