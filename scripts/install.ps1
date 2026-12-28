#Requires -Version 5.1
<#
.SYNOPSIS
  Install prebuilt single-binary `specdraw` CLI from GitHub Releases with SHA-256 verification.

.DESCRIPTION
  Downloads `specdraw-cli-x86_64-pc-windows-msvc.zip` from GitHub Releases, verifies its
  SHA-256 digest against `SHA256SUMS.txt` (unless `-NoVerify` is passed), installs
  `specdraw.exe` into `-InstallDir` (default: `%LOCALAPPDATA%\SpecDraw\bin`), and adds
  the directory to the current user PATH if not already present.

.EXAMPLE
  irm https://raw.githubusercontent.com/specdraw/specdraw/main/scripts/install.ps1 | iex

.EXAMPLE
  .\scripts\install.ps1 -Version v0.11.1 -InstallDir "$HOME\.local\bin"
#>
[CmdletBinding()]
param(
  [string]$Version = $(if ($env:SPECDRAW_VERSION) { $env:SPECDRAW_VERSION } else { 'latest' }),
  [string]$InstallDir = $(if ($env:SPECDRAW_INSTALL_DIR) { $env:SPECDRAW_INSTALL_DIR } else { Join-Path $env:LOCALAPPDATA 'SpecDraw\bin' }),
  [switch]$NoVerify,
  [switch]$DryRun
)

Set-StrictMode -Version Latest
$ErrorActionPreference = 'Stop'

$Repo = if ($env:SPECDRAW_REPO) { $env:SPECDRAW_REPO } else { 'specdraw/specdraw' }
$Arch = if ($env:SPECDRAW_TEST_ARCH) { $env:SPECDRAW_TEST_ARCH } else { $env:PROCESSOR_ARCHITECTURE }

switch -Regex ($Arch) {
  '^(AMD64|x86_64|x64)$' { $Target = 'x86_64-pc-windows-msvc' }
  default {
    throw "Unsupported Windows architecture '$Arch'. Install from crates.io: cargo install specdraw-cli"
  }
}

$Archive = "specdraw-cli-$Target.zip"
if ($Version -eq 'latest') {
  $BaseUrl = "https://github.com/$Repo/releases/latest/download"
} else {
  $Tag = if ($Version.StartsWith('v')) { $Version } else { "v$Version" }
  $BaseUrl = "https://github.com/$Repo/releases/download/$Tag"
}

$ArchiveUrl = "$BaseUrl/$Archive"
$ChecksumUrl = "$BaseUrl/SHA256SUMS.txt"

if ($DryRun) {
  Write-Output "target=$Target"
  Write-Output "archive=$Archive"
  Write-Output "archive_url=$ArchiveUrl"
  Write-Output "checksum_url=$ChecksumUrl"
  Write-Output "install_dir=$InstallDir"
  Write-Output "verify_checksum=$(if ($NoVerify) { '0' } else { '1' })"
  exit 0
}

$TmpDir = Join-Path ([System.IO.Path]::GetTempPath()) ("specdraw-install-" + [System.Guid]::NewGuid().ToString('N'))
New-Item -ItemType Directory -Force -Path $TmpDir | Out-Null

try {
  $ArchivePath = Join-Path $TmpDir $Archive
  Write-Host "Downloading $Archive ($Target)..."
  Invoke-WebRequest -Uri $ArchiveUrl -OutFile $ArchivePath -UseBasicParsing

  if (-not $NoVerify) {
    Write-Host "Verifying SHA-256 checksum..."
    $ChecksumPath = Join-Path $TmpDir 'SHA256SUMS.txt'
    Invoke-WebRequest -Uri $ChecksumUrl -OutFile $ChecksumPath -UseBasicParsing

    $Expected = $null
    foreach ($Line in Get-Content -Path $ChecksumPath) {
      if ($Line -match '^([0-9a-fA-F]{64})\s+\*?(.+)$') {
        if ($Matches[2].Trim() -eq $Archive) {
          $Expected = $Matches[1].ToLowerInvariant()
          break
        }
      }
    }
    if (-not $Expected) {
      throw "Checksum entry for '$Archive' not found in SHA256SUMS.txt"
    }

    $Actual = (Get-FileHash -Path $ArchivePath -Algorithm SHA256).Hash.ToLowerInvariant()
    if ($Actual -ne $Expected) {
      throw "SHA-256 mismatch for $Archive`n  expected: $Expected`n  actual:   $Actual"
    }
  }

  $ExtractDir = Join-Path $TmpDir 'extract'
  Expand-Archive -Path $ArchivePath -DestinationPath $ExtractDir -Force

  $BinSource = Join-Path $ExtractDir 'specdraw.exe'
  if (-not (Test-Path -LiteralPath $BinSource)) {
    throw "Archive did not contain 'specdraw.exe'"
  }

  New-Item -ItemType Directory -Force -Path $InstallDir | Out-Null
  $BinDest = Join-Path $InstallDir 'specdraw.exe'
  Copy-Item -LiteralPath $BinSource -Destination $BinDest -Force

  Write-Host "Installed specdraw to $BinDest"
  try {
    & $BinDest --version
  } catch {
    # Non-fatal if binary version query fails in constrained shells.
  }

  $UserPath = [Environment]::GetEnvironmentVariable('Path', 'User')
  $PathItems = if ($UserPath) { $UserPath -split ';' | Where-Object { $_ -ne '' } } else { @() }
  $NormalizedTarget = $InstallDir.TrimEnd('\')
  $AlreadyInPath = $false
  foreach ($Item in $PathItems) {
    if ($Item.TrimEnd('\') -ieq $NormalizedTarget) {
      $AlreadyInPath = $true
      break
    }
  }
  if (-not $AlreadyInPath) {
    $NewUserPath = if ($UserPath) { "$UserPath;$InstallDir" } else { $InstallDir }
    [Environment]::SetEnvironmentVariable('Path', $NewUserPath, 'User')
    if ($env:Path -notlike "*$NormalizedTarget*") {
      $env:Path = "$env:Path;$InstallDir"
    }
    Write-Host "Added $InstallDir to your User PATH (restart open terminals if needed)."
  }
} finally {
  if (Test-Path -LiteralPath $TmpDir) {
    Remove-Item -LiteralPath $TmpDir -Recurse -Force -ErrorAction SilentlyContinue
  }
}
