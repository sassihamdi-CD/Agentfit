$ErrorActionPreference = "Stop"
. (Join-Path $PSScriptRoot "install.ps1") -TestPathOnly

function Assert-Equal([string]$Actual, [string]$Expected, [string]$Name) {
    if (-not [string]::Equals($Actual, $Expected, [StringComparison]::OrdinalIgnoreCase)) {
        throw "$Name failed. Expected '$Expected'; got '$Actual'."
    }
}

$InstallDir = Join-Path $env:TEMP "AgentFit-Test-Install"
$NormalizedInstallDir = [System.IO.Path]::GetFullPath($InstallDir)

# New Windows profile: null and empty PATH values should become the install dir.
$NullPath = Get-AgentFitUserPathUpdate -InstallDir $InstallDir -UserPath $null
if (-not $NullPath.Added) { throw "null PATH should add the install directory" }
Assert-Equal $NullPath.Value $NormalizedInstallDir "null PATH"

$EmptyPath = Get-AgentFitUserPathUpdate -InstallDir $InstallDir -UserPath ""
if (-not $EmptyPath.Added) { throw "empty PATH should add the install directory" }
Assert-Equal $EmptyPath.Value $NormalizedInstallDir "empty PATH"

# Existing equivalent entry (different case and trailing separator) must not duplicate.
$ExistingEquivalent = $NormalizedInstallDir.ToUpperInvariant().TrimEnd('\', '/') + "\"
$ExistingPath = Get-AgentFitUserPathUpdate -InstallDir $InstallDir -UserPath $ExistingEquivalent
if ($ExistingPath.Added) { throw "equivalent existing PATH entry must not be duplicated" }

# A similarly named directory is not the same PATH entry (avoid substring matching).
$PrefixPath = Get-AgentFitUserPathUpdate -InstallDir $InstallDir -UserPath ($NormalizedInstallDir + "-backup")
if (-not $PrefixPath.Added) { throw "a longer prefix-like PATH entry must not count as the install directory" }

# An unrelated entry is preserved and the install directory is appended once.
$PriorPath = Join-Path $env:TEMP "Existing-Tool"
$Append = Get-AgentFitUserPathUpdate -InstallDir $InstallDir -UserPath ($PriorPath + ";")
if (-not $Append.Added) { throw "missing install directory should be appended" }
Assert-Equal $Append.Value ($PriorPath + ";" + $NormalizedInstallDir) "append preserves previous PATH"

# Environment-variable entries are expanded before duplicate comparison.
if (-not [string]::IsNullOrWhiteSpace($env:TEMP)) {
    $VariableEntry = "%TEMP%\AgentFit-Test-Install"
    $ExpandedPath = Get-AgentFitUserPathUpdate -InstallDir $InstallDir -UserPath $VariableEntry
    if ($ExpandedPath.Added) { throw "environment-variable PATH entry should be recognized" }
}

Write-Host "PASS: Windows installer PATH helper null/empty/existing/append/environment tests"
