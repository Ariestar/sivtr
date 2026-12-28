#!/usr/bin/env pwsh
<#
.SYNOPSIS
Package the NSH desktop console for the host platform (Windows, Linux or macOS).

.DESCRIPTION
Builds the sivtr CLI, checks and packages the desktop app with NSH, stages the
CLI beside the packaged executable (where the sivtr-native extension resolves
it), and verifies the resulting app and archive. Archives are written to
desktop/.nsh/out/dist/; nothing is published or signed.
#>
[CmdletBinding()]
param(
    [ValidateSet("windows", "linux", "macos")]
    [string]$Target = "",
    [string]$AppVersion = "",
    [string]$BuildNumber = "",
    [string]$NshVersion = "0.11.0"
)

Set-StrictMode -Version Latest
$ErrorActionPreference = "Stop"

if ($PSVersionTable.PSVersion.Major -lt 6) {
    throw "PowerShell 7 or newer is required (pwsh)."
}

function Invoke-Native {
    param(
        [Parameter(Mandatory = $true)][string]$FilePath,
        [string[]]$Arguments = @(),
        [Parameter(Mandatory = $true)][string]$WorkingDirectory
    )
    Push-Location $WorkingDirectory
    try {
        & $FilePath @Arguments
        if ($LASTEXITCODE -ne 0) {
            throw "$FilePath $($Arguments -join ' ') failed with exit code $LASTEXITCODE"
        }
    } finally {
        Pop-Location
    }
}

function Test-ArchiveContains {
    param(
        [Parameter(Mandatory = $true)][string]$ArchivePath,
        [Parameter(Mandatory = $true)][string]$Entry
    )
    if ($ArchivePath.EndsWith(".zip", [StringComparison]::OrdinalIgnoreCase)) {
        Add-Type -AssemblyName System.IO.Compression.FileSystem
        $archive = [System.IO.Compression.ZipFile]::OpenRead($ArchivePath)
        try {
            return [bool]($archive.Entries | Where-Object { $_.FullName -eq $Entry })
        } finally {
            $archive.Dispose()
        }
    }
    if ($ArchivePath.EndsWith(".tar.gz", [StringComparison]::OrdinalIgnoreCase)) {
        $entries = @(& tar -tzf $ArchivePath)
        if ($LASTEXITCODE -ne 0) {
            throw "tar -tzf failed for $ArchivePath"
        }
        return $entries -contains $Entry
    }
    throw "Unsupported archive type: $ArchivePath"
}

$hostTarget = if ($IsWindows) {
    "windows"
} elseif ($IsMacOS) {
    "macos"
} elseif ($IsLinux) {
    "linux"
} else {
    throw "Unsupported host platform."
}
if ([string]::IsNullOrWhiteSpace($Target)) {
    $Target = $hostTarget
}
if ($Target -ne $hostTarget) {
    throw "NSH packages '$Target' only on a $Target host (this host is $hostTarget)."
}

$repoRoot = (Resolve-Path (Join-Path $PSScriptRoot "../..")).Path
$desktop = Join-Path $repoRoot "desktop"
$metadata = Get-Content -Raw (Join-Path $desktop "nsh.json") | ConvertFrom-Json
$appName = [string]$metadata.name
if ([string]::IsNullOrWhiteSpace($appName)) {
    throw "desktop/nsh.json does not declare an app name."
}
$version = if ([string]::IsNullOrWhiteSpace($AppVersion)) {
    [string]$metadata.version
} else {
    $AppVersion
}
if ([string]::IsNullOrWhiteSpace($version)) {
    throw "No app version: set it in desktop/nsh.json or pass -AppVersion."
}
$arch = switch ([System.Runtime.InteropServices.RuntimeInformation]::OSArchitecture) {
    "X64" { "x64" }
    "Arm64" { "arm64" }
    "X86" { "x86" }
    default { throw "Unsupported architecture: $([System.Runtime.InteropServices.RuntimeInformation]::OSArchitecture)" }
}

$outBase = Join-Path (Join-Path $desktop ".nsh") "out"
$artifactDir = Join-Path $outBase "dist"
$cliName = if ($Target -eq "windows") { "sivtr.exe" } else { "sivtr" }
$cliPath = Join-Path (Join-Path (Join-Path $repoRoot "target") "release") $cliName

$tempHome = Join-Path ([System.IO.Path]::GetTempPath()) ("sivtr-desktop-home-" + [guid]::NewGuid().ToString("N"))
$packageRoot = Join-Path $tempHome "package"
New-Item -ItemType Directory -Path $tempHome -ErrorAction Stop | Out-Null
$previousHome = $env:SIVTR_HOME
$previousOffline = $env:SIVTR_DAEMON_OFFLINE
$env:SIVTR_HOME = $tempHome
$env:SIVTR_DAEMON_OFFLINE = "1"

try {
    $nshCommand = Get-Command nsh -ErrorAction SilentlyContinue
    if (-not $nshCommand) {
        throw "nsh is required (expected $NshVersion): install it as described in desktop/README.md."
    }
    $nshVersionText = ((& nsh --version) -join " ").Trim()
    if ($LASTEXITCODE -ne 0) {
        throw "nsh --version failed with exit code $LASTEXITCODE"
    }
    Write-Host "Using $nshVersionText"
    if ($nshVersionText -notmatch ("\b" + [regex]::Escape($NshVersion.TrimStart("v")) + "\b")) {
        throw "Expected NSH $NshVersion, got: $nshVersionText"
    }

    # Never delete a developer's previous builds. Stage the unpacked runner in
    # this invocation's private scratch directory; only copy finished archives out.
    New-Item -ItemType Directory -Path $packageRoot -ErrorAction Stop | Out-Null
    New-Item -ItemType Directory -Path $artifactDir -Force -ErrorAction Stop | Out-Null

    Write-Host "Building the sivtr CLI..."
    Invoke-Native -FilePath cargo -Arguments @("build", "--release", "--locked", "--bin", "sivtr") -WorkingDirectory $repoRoot
    if (-not (Test-Path -PathType Leaf $cliPath)) {
        throw "CLI build did not produce $cliPath"
    }

    Write-Host "Checking the desktop app with NSH..."
    Invoke-Native -FilePath nsh -Arguments @("check") -WorkingDirectory $desktop

    Write-Host "Packaging the desktop app for $Target ($arch)..."
    $packageArgs = @("package", "--target", $Target, "--out", $packageRoot)
    if (-not [string]::IsNullOrWhiteSpace($AppVersion)) {
        $packageArgs += @("--app-version", $AppVersion)
    }
    if (-not [string]::IsNullOrWhiteSpace($BuildNumber)) {
        $packageArgs += @("--build", $BuildNumber)
    }
    Invoke-Native -FilePath nsh -Arguments $packageArgs -WorkingDirectory $desktop

    # NSH 0.11.0 writes the workspace `nsh check` and `nsh package` describe
    # and package the app from to `.nsh/rust-describe` (`.nsh/rust` is only
    # the unified dev/test workspace). That workspace builds the runner with
    # the app's Rust nshm (ext/sivtr-native); confirm the generated host
    # manifest links it instead of taking the package on faith.
    $hostManifest = Join-Path (Join-Path (Join-Path (Join-Path $desktop ".nsh") "rust-describe") "$Target-app") "Cargo.toml"
    if (-not (Test-Path -PathType Leaf $hostManifest)) {
        throw "NSH did not generate the $Target host manifest: $hostManifest"
    }
    if (-not (Select-String -Path $hostManifest -Pattern "sivtr-native" -SimpleMatch -Quiet)) {
        throw "The $Target runner manifest does not link the sivtr-native Rust extension: $hostManifest"
    }

    $artifact = ""
    $archiveEntry = ""
    if ($Target -eq "windows") {
        $appDir = Join-Path $packageRoot $appName
        if (-not (Test-Path -PathType Leaf (Join-Path $appDir "$appName.exe"))) {
            throw "NSH did not produce the Windows app directory at $appDir"
        }
        $sidecarDir = Join-Path $appDir "bin"
        New-Item -ItemType Directory -Force $sidecarDir | Out-Null
        $packagedCli = Join-Path $sidecarDir $cliName
        Copy-Item -Path $cliPath -Destination $packagedCli -Force
        $artifact = Join-Path $artifactDir "$appName-$version-$Target-$arch.zip"
        Compress-Archive -Path $appDir -DestinationPath $artifact -CompressionLevel Optimal -Force
        Copy-Item -Path $artifact -Destination (Join-Path $packageRoot "$appName.zip") -Force
        $archiveEntry = "$appName/bin/$cliName"

        $issPath = Join-Path $packageRoot "$appName.iss"
        if (Test-Path -PathType Leaf $issPath) {
            $iscc = Get-Command ISCC.exe -ErrorAction SilentlyContinue
            if (-not $iscc) {
                $isccCandidates = @()
                if (${env:ProgramFiles(x86)}) {
                    $isccCandidates += Join-Path ${env:ProgramFiles(x86)} "Inno Setup 6/ISCC.exe"
                }
                if ($env:ProgramFiles) {
                    $isccCandidates += Join-Path $env:ProgramFiles "Inno Setup 6/ISCC.exe"
                }
                if ($env:LOCALAPPDATA) {
                    $isccCandidates += Join-Path $env:LOCALAPPDATA "Programs/Inno Setup 6/ISCC.exe"
                }
                foreach ($candidate in $isccCandidates) {
                    if (Test-Path -PathType Leaf $candidate) {
                        $iscc = Get-Item $candidate
                        break
                    }
                }
            }
            if ($iscc) {
                Write-Host "Rebuilding the Inno Setup installer with the bundled CLI..."
                $isccPath = if ($iscc -is [System.Management.Automation.CommandInfo]) { $iscc.Source } else { $iscc.FullName }
                $setupPath = Join-Path $packageRoot "$appName-setup.exe"
                # nsh compiled an installer before the CLI was staged above;
                # remove it so a failed recompile cannot leave that copy behind.
                if (Test-Path -PathType Leaf $setupPath) {
                    Remove-Item -Force $setupPath
                }
                # ISCC defaults to an Output/ subdirectory; /O writes the
                # installer beside the package, as `nsh package` does.
                Invoke-Native -FilePath $isccPath -Arguments @("/Q", "/O$packageRoot", $issPath) -WorkingDirectory $packageRoot
                if (-not (Test-Path -PathType Leaf $setupPath)) {
                    throw "Inno Setup did not produce $setupPath"
                }
                Copy-Item -Path $setupPath -Destination (Join-Path $artifactDir "$appName-$version-$Target-$arch-setup.exe") -Force
            } else {
                Write-Host "Inno Setup 6 not found; skipping installer compilation."
            }
        }
    } elseif ($Target -eq "linux") {
        $appDir = Join-Path $packageRoot $appName
        if (-not (Test-Path -PathType Leaf (Join-Path $appDir $appName))) {
            throw "NSH did not produce the Linux app directory at $appDir"
        }
        $sidecarDir = Join-Path $appDir "bin"
        New-Item -ItemType Directory -Force $sidecarDir | Out-Null
        $packagedCli = Join-Path $sidecarDir $cliName
        Copy-Item -Path $cliPath -Destination $packagedCli -Force
        Invoke-Native -FilePath chmod -Arguments @("+x", $packagedCli) -WorkingDirectory $repoRoot
        $artifact = Join-Path $artifactDir "$appName-$version-$Target-$arch.tar.gz"
        Invoke-Native -FilePath tar -Arguments @("-czf", $artifact, "-C", $packageRoot, $appName) -WorkingDirectory $repoRoot
        Copy-Item -Path $artifact -Destination (Join-Path $packageRoot "$appName.tar.gz") -Force
        $archiveEntry = "$appName/bin/$cliName"
    } else {
        $appDir = Join-Path $packageRoot "$appName.app"
        $appExecutable = Join-Path (Join-Path (Join-Path $appDir "Contents") "MacOS") $appName
        if (-not (Test-Path -PathType Leaf $appExecutable)) {
            throw "NSH did not produce the macOS app bundle at $appDir"
        }
        $sidecarDir = Join-Path (Join-Path (Join-Path $appDir "Contents") "MacOS") "bin"
        New-Item -ItemType Directory -Force $sidecarDir | Out-Null
        $packagedCli = Join-Path $sidecarDir $cliName
        Copy-Item -Path $cliPath -Destination $packagedCli -Force
        Invoke-Native -FilePath chmod -Arguments @("+x", $packagedCli) -WorkingDirectory $repoRoot
        $artifact = Join-Path $artifactDir "$appName-$version-$Target-$arch.zip"
        Invoke-Native -FilePath ditto -Arguments @("-c", "-k", "--keepParent", $appDir, $artifact) -WorkingDirectory $repoRoot
        $archiveEntry = "$appName.app/Contents/MacOS/bin/$cliName"
    }

    $cliVersion = ""
    Push-Location $repoRoot
    try {
        $cliVersion = ((& $packagedCli --version 2>&1) -join "`n").Trim()
        if ($LASTEXITCODE -ne 0) {
            throw "Packaged CLI failed --version with exit code $LASTEXITCODE"
        }
    } finally {
        Pop-Location
    }
    if ([string]::IsNullOrWhiteSpace($cliVersion)) {
        throw "Packaged CLI printed no version: $packagedCli"
    }
    Write-Host "Packaged CLI: $cliVersion"

    if (-not (Test-Path -PathType Leaf $artifact)) {
        throw "NSH package archive was not created: $artifact"
    }
    if (-not (Test-ArchiveContains -ArchivePath $artifact -Entry $archiveEntry)) {
        throw "Archive $artifact does not contain the bundled CLI at $archiveEntry"
    }

    Write-Host "Desktop package artifacts:"
    Get-ChildItem -File $artifactDir | Sort-Object Name | ForEach-Object {
        Write-Host ("  " + $_.FullName)
    }
} finally {
    if ($null -eq $previousHome) {
        Remove-Item Env:SIVTR_HOME -ErrorAction SilentlyContinue
    } else {
        $env:SIVTR_HOME = $previousHome
    }
    if ($null -eq $previousOffline) {
        Remove-Item Env:SIVTR_DAEMON_OFFLINE -ErrorAction SilentlyContinue
    } else {
        $env:SIVTR_DAEMON_OFFLINE = $previousOffline
    }
    $tempRoot = (Resolve-Path -LiteralPath ([System.IO.Path]::GetTempPath())).Path
    $scratch = Get-Item -LiteralPath $tempHome -Force -ErrorAction Stop
    $profile = [Environment]::GetFolderPath([Environment+SpecialFolder]::UserProfile)
    if ($scratch.Name -notmatch '^sivtr-desktop-home-[0-9a-f]{32}$' -or
        $scratch.FullName -eq $profile -or $scratch.FullName -eq $scratch.Root.FullName -or
        $scratch.Parent.FullName -ne [IO.Path]::TrimEndingDirectorySeparator($tempRoot) -or
        ($scratch.Attributes -band [IO.FileAttributes]::ReparsePoint)) {
        throw "Refusing to remove unsafe package scratch path: $tempHome"
    }
    Remove-Item -LiteralPath $scratch.FullName -Recurse -Force -ErrorAction Stop
}
