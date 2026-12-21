# Every apps/winui/locales/*.ftl has exactly en.ftl's keys, as scripts/check_locales.nu holds GPUI's locales to theirs.
$ErrorActionPreference = 'Stop'
$dir = Join-Path $PSScriptRoot '..\apps\winui\locales'
function Get-Keys([string]$path) {
    $seen = [Collections.Generic.HashSet[string]]::new([StringComparer]::Ordinal)
    Get-Content -LiteralPath $path -Encoding UTF8 | ForEach-Object {
        if ($_ -match '^([A-Za-z0-9_-]+) = ') { [void]$seen.Add($Matches[1]) }
    }
    @($seen) | Sort-Object -CaseSensitive
}
$baseline = Get-Keys (Join-Path $dir 'en.ftl')
$failed = $false
foreach ($file in Get-ChildItem $dir -Filter *.ftl | Where-Object Name -ne 'en.ftl') {
    $keys = Get-Keys $file.FullName
    $missing = @($baseline | Where-Object { $keys -cnotcontains $_ })
    $extra = @($keys | Where-Object { $baseline -cnotcontains $_ })
    if ($missing.Count -or $extra.Count) {
        $failed = $true
        Write-Host "::error file=apps/winui/locales/$($file.Name)::$($missing.Count) missing, $($extra.Count) extra: $(($missing + $extra | Select-Object -First 5) -join ', ')"
    }
}
if ($failed) { exit 1 }
Write-Host "WinUI locales match en.ftl ($($baseline.Count) keys)."
