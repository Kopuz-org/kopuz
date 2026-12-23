# Builds Kopuz-WinUI-<version>-<arch>-setup.exe: kopuzd and kopuzctl in release, the WinUI app published self-contained,
# then NSIS (the copy dx installs under ~/.dx/tools, or makensis on PATH) packs them into a per-user installer.
# -Arch arm64 cross-builds the daemon for aarch64-pc-windows-msvc, which needs that Rust target and the MSVC ARM64 tools.
param([string]$Version = "0.1.0", [ValidateSet('x64', 'arm64')][string]$Arch = 'x64', [switch]$SkipDaemon)
$ErrorActionPreference = 'Stop'
$root = Resolve-Path (Join-Path $PSScriptRoot '..')
$winui = Join-Path $root 'apps\winui'
$publish = Join-Path $winui "bin\publish\win-$Arch"
$platform = if ($Arch -eq 'arm64') { 'ARM64' } else { 'x64' }
# The build writes where Cargo is told to, so package from the same place rather than a stale checkout copy.
$target = if ($env:CARGO_TARGET_DIR) {
    if ([IO.Path]::IsPathRooted($env:CARGO_TARGET_DIR)) { $env:CARGO_TARGET_DIR }
    else { [IO.Path]::GetFullPath((Join-Path (Get-Location).ProviderPath $env:CARGO_TARGET_DIR)) }
} else {
    Join-Path $root 'target'
}
$triple = if ($Arch -eq 'arm64') { 'aarch64-pc-windows-msvc' } else { $null }
$daemon = if ($triple) { Join-Path $target "$triple\release" } else { Join-Path $target 'release' }
$out = Join-Path $winui 'bin\setup'
$numeric = $Version -replace '-.*$', ''

if (!$SkipDaemon) {
    $cargo = @('build', '--release', '--locked', '-p', 'kopuz-kopuzd', '-p', 'kopuz-ctl', '--manifest-path', (Join-Path $root 'Cargo.toml'))
    if ($triple) { $cargo += @('--target', $triple) }
    cargo @cargo
    if ($LASTEXITCODE -ne 0) { throw 'cargo build failed' }
}

if (Test-Path $publish) { Remove-Item $publish -Recurse -Force }
dotnet publish (Join-Path $winui 'Kopuz.WinUI.csproj') -c Release -r "win-$Arch" --self-contained true -p:Platform=$platform -p:Version=$numeric -o $publish -nodeReuse:false
if ($LASTEXITCODE -ne 0) { throw 'dotnet publish failed' }

$makensis = Join-Path $HOME '.dx\tools\nsis-3.11\makensis.exe'
if (!(Test-Path $makensis)) { $makensis = (Get-Command makensis -ErrorAction Stop).Source }
New-Item -ItemType Directory -Force $out | Out-Null
$exe = Join-Path $out "Kopuz-WinUI-$Version-$Arch-setup.exe"
& $makensis -V2 "-DARCH=$Arch" "-DVERSION=$Version" "-DVI_VERSION=$numeric.0" "-DPUBLISH=$publish" "-DDAEMON=$daemon" "-DOUTFILE=$exe" (Join-Path $winui 'installer.nsi')
if ($LASTEXITCODE -ne 0) { throw 'makensis failed' }
Write-Host "Built $exe"
