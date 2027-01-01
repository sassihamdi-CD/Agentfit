# AgentFit installer for Windows (PowerShell 5.1+).
#
# Downloads the prebuilt x86_64 Windows archive from GitHub Releases, verifies
# its SHA-256 checksum, and installs agentfit.exe into a user-writable
# directory (default %LOCALAPPDATA%\Programs\AgentFit). No administrator
# privileges are required.
#
# Usage:
#   powershell -ExecutionPolicy Bypass -c "iwr https://raw.githubusercontent.com/sassihamdi-CD/Agentfit/master/scripts/install.ps1 -useb | iex"
#
# Or from a cloned checkout:
#   .\scripts\install.ps1
#
# Environment/parameters:
#   -Version 0.3.1        Version without leading v (default: latest)
#   -InstallDir <path>    Destination directory

[CmdletBinding()]
param(
    [string]$Version = $env:AGENTFIT_VERSION,
    [string]$InstallDir = $env:AGENTFIT_INSTALL_DIR,
    [string]$Repo = $(if ($env:AGENTFIT_REPO) { $env:AGENTFIT_REPO } else { "sassihamdi-CD/Agentfit" }),
    [switch]$TestPathOnly
)

$ErrorActionPreference = "Stop"

function Write-Step($msg) { Write-Host "agentfit-install: $msg" -ForegroundColor Cyan }
function Die($msg) { Write-Host "agentfit-install: ERROR: $msg" -ForegroundColor Red; exit 1 }

# Pure PATH helpers are defined inline so the documented remote `iwr | iex`
# installer remains self-contained. -TestPathOnly lets Windows CI dot-source
# these functions without downloading a release or changing the real user PATH.
function Normalize-AgentFitPathEntry {
    [CmdletBinding()]
    param(
        [Parameter(Mandatory = $true)]
        [ValidateNotNullOrEmpty()]
        [string]$PathValue
    )

    $TrimChars = [char[]]@(
        [System.IO.Path]::DirectorySeparatorChar,
        [System.IO.Path]::AltDirectorySeparatorChar
    )
    $Expanded = [Environment]::ExpandEnvironmentVariables($PathValue.Trim().Trim([char[]]@('"')))
    $FullPath = [System.IO.Path]::GetFullPath($Expanded)
    $RootPath = [System.IO.Path]::GetPathRoot($FullPath)
    if ($FullPath.Length -gt $RootPath.Length) {
        $FullPath = $FullPath.TrimEnd($TrimChars)
    }
    return $FullPath
}

function Get-AgentFitUserPathUpdate {
    [CmdletBinding()]
    param(
        [Parameter(Mandatory = $true)]
        [ValidateNotNullOrEmpty()]
        [string]$InstallDir,
        [AllowNull()]
        [AllowEmptyString()]
        [string]$UserPath
    )

    $NormalizedInstallDir = Normalize-AgentFitPathEntry -PathValue $InstallDir
    $AlreadyPresent = $false
    if (-not [string]::IsNullOrWhiteSpace($UserPath)) {
        foreach ($Entry in ($UserPath -split ';')) {
            if ([string]::IsNullOrWhiteSpace($Entry)) { continue }
            try {
                $NormalizedEntry = Normalize-AgentFitPathEntry -PathValue $Entry
                if ([string]::Equals($NormalizedEntry, $NormalizedInstallDir, [StringComparison]::OrdinalIgnoreCase)) {
                    $AlreadyPresent = $true
                    break
                }
            } catch {
                # Preserve malformed/unresolvable entries; ignore only for duplicate detection.
            }
        }
    }

    if ($AlreadyPresent) {
        return [PSCustomObject]@{ Added = $false; Value = $UserPath; InstallDir = $NormalizedInstallDir }
    }

    if ([string]::IsNullOrWhiteSpace($UserPath)) {
        $UpdatedPath = $NormalizedInstallDir
    } else {
        $UpdatedPath = $UserPath.TrimEnd(';') + ";$NormalizedInstallDir"
    }
    return [PSCustomObject]@{ Added = $true; Value = $UpdatedPath; InstallDir = $NormalizedInstallDir }
}

if ($TestPathOnly) { return }

if ([string]::IsNullOrWhiteSpace($InstallDir)) {
    if (-not [string]::IsNullOrWhiteSpace($env:LOCALAPPDATA)) {
        $InstallDir = Join-Path $env:LOCALAPPDATA "Programs\AgentFit"
    } else {
        $InstallDir = Join-Path $HOME "AppData\Local\Programs\AgentFit"
    }
}
try {
    $InstallDir = [System.IO.Path]::GetFullPath($InstallDir)
} catch {
    Die "invalid installation directory: $InstallDir"
}

# Windows releases currently ship x86_64 only.
$Target = "x86_64-pc-windows-msvc"

if (-not $Version) {
    Write-Step "resolving latest release..."
    try {
        $latest = Invoke-RestMethod -Uri "https://api.github.com/repos/$Repo/releases/latest" -Headers @{ "User-Agent" = "agentfit-installer" }
        $Version = $latest.tag_name -replace '^v', ''
    } catch {
        Die "could not determine latest version: $_"
    }
}
$Tag = "v$Version"
$Archive = "agentfit-$Version-$Target.zip"
$BaseUrl = "https://github.com/$Repo/releases/download/$Tag"

$Tmp = Join-Path ([System.IO.Path]::GetTempPath()) ("agentfit-install-" + [System.Guid]::NewGuid().ToString("N"))
New-Item -ItemType Directory -Force -Path $Tmp | Out-Null

try {
    Write-Step "downloading $Archive"
    $ArchivePath = Join-Path $Tmp $Archive
    Invoke-WebRequest -Uri "$BaseUrl/$Archive" -OutFile $ArchivePath -UseBasicParsing

    Write-Step "verifying checksum"
    $SumsPath = Join-Path $Tmp "SHA256SUMS"
    Invoke-WebRequest -Uri "$BaseUrl/SHA256SUMS" -OutFile $SumsPath -UseBasicParsing
    $expectedLine = Select-String -Path $SumsPath -Pattern ([regex]::Escape("  $Archive")) | Select-Object -First 1
    if (-not $expectedLine) { Die "no checksum entry for $Archive" }
    $expected = ($expectedLine.Line -split '\s+')[0].ToLower()
    $actual = (Get-FileHash -Algorithm SHA256 $ArchivePath).Hash.ToLower()
    if ($expected -ne $actual) { Die "checksum mismatch (expected $expected, got $actual)" }

    Write-Step "extracting"
    $ExtractDir = Join-Path $Tmp "extract"
    Expand-Archive -Path $ArchivePath -DestinationPath $ExtractDir -Force
    $Exe = Get-ChildItem -Path $ExtractDir -Recurse -Filter agentfit.exe | Select-Object -First 1
    if (-not $Exe) { Die "agentfit.exe missing from archive" }

    New-Item -ItemType Directory -Force -Path $InstallDir | Out-Null
    Copy-Item $Exe.FullName (Join-Path $InstallDir "agentfit.exe") -Force

    # Add the normalized install directory to the user PATH if absent.
    # A fresh Windows profile can have a null or empty user PATH.
    $UserPath = [Environment]::GetEnvironmentVariable("Path", "User")
    $PathUpdate = Get-AgentFitUserPathUpdate -InstallDir $InstallDir -UserPath $UserPath
    if ($PathUpdate.Added) {
        [Environment]::SetEnvironmentVariable("Path", $PathUpdate.Value, "User")
        Write-Step "added $($PathUpdate.InstallDir) to your user PATH (restart the terminal)."
    }

    Write-Step "installed agentfit $Version to $InstallDir"
    & (Join-Path $InstallDir "agentfit.exe") --version
}
finally {
    Remove-Item -Recurse -Force $Tmp -ErrorAction SilentlyContinue
}
