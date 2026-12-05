# Helpers for tests and verification runs that must never touch the real
# user profile. Dot-source this file, create a home under %TEMP%, and use
# Remove-SivtrTestHome for cleanup.

function New-SivtrTestHome {
    param([string]$Prefix = "sivtr-test")

    $root = Join-Path ([System.IO.Path]::GetTempPath()) ("{0}-{1}" -f $Prefix, [guid]::NewGuid().ToString("N"))
    New-Item -ItemType Directory -Path $root -Force | Out-Null
    return $root
}

function Remove-SivtrTestHome {
    param([Parameter(Mandatory = $true)][string]$Path)

    $full = [System.IO.Path]::GetFullPath($Path).TrimEnd('\')
    $profile = [System.IO.Path]::GetFullPath($env:USERPROFILE).TrimEnd('\')
    $temp = [System.IO.Path]::GetFullPath([System.IO.Path]::GetTempPath()).TrimEnd('\')

    if ([string]::IsNullOrWhiteSpace($full) -or $full -eq $profile) {
        throw "Refusing to delete the user profile: $full"
    }
    if (-not $full.StartsWith($temp + '\', [System.StringComparison]::OrdinalIgnoreCase)) {
        throw "Refusing to delete a path outside the temp root: $full"
    }
    if ($full -match '^[A-Za-z]:$') {
        throw "Refusing to delete a drive root: $full"
    }

    Remove-Item -LiteralPath $full -Recurse -Force
}
