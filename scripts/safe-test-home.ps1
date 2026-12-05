# Helpers for tests and verification runs that must never touch the real
# user profile. Dot-source this file, create a home under %TEMP%, and use
# Remove-SivtrTestHome for cleanup.

function New-SivtrTestHome {
    param([string]$Prefix = "sivtr-test")

    if ([string]::IsNullOrWhiteSpace($Prefix) -or
        [System.IO.Path]::IsPathRooted($Prefix) -or
        $Prefix -match '[\\/]' -or
        $Prefix.IndexOfAny([System.IO.Path]::GetInvalidFileNameChars()) -ge 0) {
        throw "Prefix must be a single directory name segment: $Prefix"
    }
    $root = Join-Path ([System.IO.Path]::GetTempPath()) ("{0}-{1}" -f $Prefix, [guid]::NewGuid().ToString("N"))
    New-Item -ItemType Directory -Path $root -Force -ErrorAction Stop | Out-Null
    return $root
}

function Remove-SivtrTestHome {
    param([Parameter(Mandatory = $true)][string]$Path)

    if ([string]::IsNullOrWhiteSpace($Path)) {
        throw "Refusing to delete an empty path"
    }
    $full = [System.IO.Path]::GetFullPath($Path).TrimEnd('\')
    $profile = [System.IO.Path]::GetFullPath($env:USERPROFILE).TrimEnd('\')
    $temp = [System.IO.Path]::GetFullPath([System.IO.Path]::GetTempPath()).TrimEnd('\')

    if ($full -eq $profile) {
        throw "Refusing to delete the user profile: $full"
    }
    if (-not $full.StartsWith($temp + '\', [System.StringComparison]::OrdinalIgnoreCase)) {
        throw "Refusing to delete a path outside the temp root: $full"
    }
    if ($full -match '^[A-Za-z]:$') {
        throw "Refusing to delete a drive root: $full"
    }

    # GetFullPath only normalizes the string. Walk the physical path so a
    # junction or symlink between the temp root and the target cannot redirect
    # the delete into the real user profile.
    $cursor = $full
    while ($cursor.StartsWith($temp, [System.StringComparison]::OrdinalIgnoreCase)) {
        $item = Get-Item -LiteralPath $cursor -Force -ErrorAction Stop
        if (($item.Attributes -band [System.IO.FileAttributes]::ReparsePoint) -ne 0) {
            throw "Refusing to delete through a reparse point: $cursor"
        }
        if ($cursor -eq $temp) {
            break
        }
        $parent = Split-Path -Parent $cursor
        if ([string]::IsNullOrEmpty($parent) -or $parent -eq $cursor) {
            throw "Refusing to delete a path outside the temp root: $full"
        }
        $cursor = $parent
    }
    if ($cursor -ne $temp) {
        throw "Refusing to delete a path outside the temp root: $full"
    }

    Remove-Item -LiteralPath $full -Recurse -Force
}
