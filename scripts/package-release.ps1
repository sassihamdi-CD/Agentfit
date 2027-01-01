[CmdletBinding()]
param(
    [Parameter(Mandatory = $true)]
    [ValidatePattern('^\d+\.\d+\.\d+(?:[-+][0-9A-Za-z.-]+)?$')]
    [string]$Version,

    [Parameter(Mandatory = $true)]
    [ValidateSet("x86_64-pc-windows-msvc")]
    [string]$Target,

    [string]$BinaryPath,
    [string]$DistDir = "dist"
)

$ErrorActionPreference = "Stop"

$RepoRoot = (Resolve-Path (Join-Path $PSScriptRoot "..")).Path

if ([string]::IsNullOrWhiteSpace($BinaryPath)) {
    $BinaryPath = Join-Path $RepoRoot "target/$Target/release/agentfit.exe"
}
elseif (-not [System.IO.Path]::IsPathRooted($BinaryPath)) {
    $BinaryPath = Join-Path $RepoRoot $BinaryPath
}

if (-not (Test-Path -LiteralPath $BinaryPath -PathType Leaf)) {
    throw "Release binary not found: $BinaryPath"
}

if (-not [System.IO.Path]::IsPathRooted($DistDir)) {
    $DistDir = Join-Path $RepoRoot $DistDir
}

$DistPath = [System.IO.Path]::GetFullPath($DistDir)
$PackageName = "agentfit-$Version-$Target"
$StagePath = Join-Path $DistPath $PackageName
$ArchivePath = Join-Path $DistPath "$PackageName.zip"

Write-Host "== AgentFit Windows release packaging =="

New-Item -ItemType Directory -Force -Path $DistPath | Out-Null

if (Test-Path -LiteralPath $StagePath) {
    Remove-Item -LiteralPath $StagePath -Recurse -Force
}

New-Item -ItemType Directory -Force -Path $StagePath | Out-Null

# Copy executable
Copy-Item -LiteralPath $BinaryPath `
    -Destination (Join-Path $StagePath "agentfit.exe")

if ((Get-Item -LiteralPath (Join-Path $StagePath "agentfit.exe")).Length -eq 0) {
    throw "Release executable is empty."
}

# Mandatory distribution files
$RequiredFiles = @(
    "LICENSE-MIT",
    "LICENSE-APACHE",
    "README.md",
    "CHANGELOG.md"
)

foreach ($RelativePath in $RequiredFiles) {
    $Source = Join-Path $RepoRoot $RelativePath

    if (-not (Test-Path -LiteralPath $Source -PathType Leaf)) {
        throw "Required release file missing: $RelativePath"
    }

    Copy-Item -LiteralPath $Source -Destination $StagePath
}

# Optional documentation, matching Linux packaging
$OptionalDocs = @(
    @{
        Source = "docs/INSTALL.md"
        Destination = "INSTALL.md"
    },
    @{
        Source = "docs/SECURITY.md"
        Destination = "docs/SECURITY.md"
    }
)

foreach ($Document in $OptionalDocs) {
    $Source = Join-Path $RepoRoot $Document.Source

    if (Test-Path -LiteralPath $Source -PathType Leaf) {
        $Destination = Join-Path $StagePath $Document.Destination
        $DestinationDir = Split-Path -Parent $Destination

        New-Item -ItemType Directory -Force -Path $DestinationDir |
            Out-Null

        Copy-Item -LiteralPath $Source -Destination $Destination
    }
}

# Create archive
if (Test-Path -LiteralPath $ArchivePath) {
    Remove-Item -LiteralPath $ArchivePath -Force
}

Compress-Archive `
    -Path (Join-Path $StagePath "*") `
    -DestinationPath $ArchivePath `
    -CompressionLevel Optimal

# Verify the actual ZIP after extraction
$VerificationRoot = Join-Path `
    ([System.IO.Path]::GetTempPath()) `
    ("agentfit-verify-" + [guid]::NewGuid().ToString("N"))

try {
    Expand-Archive `
        -LiteralPath $ArchivePath `
        -DestinationPath $VerificationRoot

    $ExpectedFiles = @(
        "agentfit.exe",
        "LICENSE-MIT",
        "LICENSE-APACHE",
        "README.md",
        "CHANGELOG.md"
    )

    if (Test-Path (Join-Path $RepoRoot "docs/INSTALL.md")) {
        $ExpectedFiles += "INSTALL.md"
    }

    if (Test-Path (Join-Path $RepoRoot "docs/SECURITY.md")) {
        $ExpectedFiles += "docs/SECURITY.md"
    }

    foreach ($RelativePath in $ExpectedFiles) {
        $ExtractedPath = Join-Path $VerificationRoot $RelativePath

        if (-not (Test-Path -LiteralPath $ExtractedPath -PathType Leaf)) {
            throw "Release archive is missing: $RelativePath"
        }
    }

    if (Test-Path (Join-Path $VerificationRoot "LICENSE")) {
        throw "Archive contains obsolete LICENSE filename."
    }
}
finally {
    if (Test-Path -LiteralPath $VerificationRoot) {
        Remove-Item -LiteralPath $VerificationRoot -Recurse -Force
    }
}

$Archive = Get-Item -LiteralPath $ArchivePath

Write-Host "Packaging successful."
Write-Host "Archive: $($Archive.FullName)"
Write-Host "Size: $($Archive.Length) bytes"
Write-Host "Required archive contents verified."
