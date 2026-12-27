# Writes the uninstaller's file list for installer.nsi at compile time: one Delete per file the installer puts down,
# then one RMDir per folder, deepest first, so uninstall never removes anything it did not install.
param([Parameter(Mandatory)][string]$Publish, [Parameter(Mandatory)][string]$Out)
$ErrorActionPreference = 'Stop'
$base = (Resolve-Path $Publish).Path.TrimEnd('\') + '\'
$lines = [System.Collections.Generic.List[string]]::new()
foreach ($file in Get-ChildItem -LiteralPath $base -Recurse -File) {
    $lines.Add('Delete "$INSTDIR\' + $file.FullName.Substring($base.Length) + '"')
}
foreach ($name in 'kopuzd.exe', 'kopuzctl.exe', 'Uninstall.exe') { $lines.Add('Delete "$INSTDIR\' + $name + '"') }
$dirs = Get-ChildItem -LiteralPath $base -Recurse -Directory | Sort-Object { $_.FullName.Length } -Descending
foreach ($dir in $dirs) { $lines.Add('RMDir "$INSTDIR\' + $dir.FullName.Substring($base.Length) + '"') }
$lines.Add('RMDir "$INSTDIR"')
Set-Content -LiteralPath $Out -Value $lines -Encoding utf8
