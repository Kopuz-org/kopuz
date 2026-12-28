# Signs files with the release certificate: .\scripts\sign-windows.ps1 dist/*.exe dist/*.msi
# Reads WINDOWS_CERT_PFX_BASE64, WINDOWS_CERT_PASSWORD and, optionally, WINDOWS_TIMESTAMP_URL.
param([Parameter(Mandatory, ValueFromRemainingArguments)][string[]]$Path)
$ErrorActionPreference = 'Stop'

$files = @(Get-Item $Path)
if (!$files) { throw "Nothing to sign in $Path" }
$timestamp = if ($env:WINDOWS_TIMESTAMP_URL) { $env:WINDOWS_TIMESTAMP_URL } else { 'http://timestamp.digicert.com' }
$signtool = Get-ChildItem 'C:\Program Files (x86)\Windows Kits\10\bin\*\x64\signtool.exe' | Sort-Object FullName -Descending | Select-Object -First 1 -ExpandProperty FullName
if (!$signtool) { throw 'signtool.exe not found' }

$pfx = Join-Path ([IO.Path]::GetTempPath()) 'kopuz-signing.pfx'
try {
    [IO.File]::WriteAllBytes($pfx, [Convert]::FromBase64String($env:WINDOWS_CERT_PFX_BASE64))
    foreach ($file in $files) {
        & $signtool sign /fd SHA256 /tr $timestamp /td SHA256 /f $pfx /p $env:WINDOWS_CERT_PASSWORD $file.FullName
        if ($LASTEXITCODE -ne 0) { throw "signtool failed for $($file.Name)" }
    }
} finally {
    Remove-Item $pfx -Force -ErrorAction Ignore
}
