#Requires -Version 5.1
<#
.SYNOPSIS
  Install prebuilt single-binary `specdraw` CLI from Cloudflare R2 (`https://dl.specdraw.dev`)
  with automatic GitHub Releases fallback and SHA-256 verification.

.DESCRIPTION
  Downloads `specdraw-cli-x86_64-pc-windows-msvc.zip` from `https://dl.specdraw.dev`
  (falling back to GitHub Releases on error, or pass `-Mirror github`), verifies its
  SHA-256 digest against `SHA256SUMS.txt` (unless `-NoVerify` is passed), installs
  `specdraw.exe` into `-InstallDir` (default: `%LOCALAPPDATA%\SpecDraw\bin`), and adds
  the directory to the current user PATH if not already present.

.EXAMPLE
  irm https://dl.specdraw.dev/install.ps1 | iex

.EXAMPLE
  .\scripts\install.ps1 -Version v0.13.1 -InstallDir "$HOME\.local\bin" -Mirror r2
#>
[CmdletBinding()]
param(
  [string]$Version = $(if ($env:SPECDRAW_VERSION) { $env:SPECDRAW_VERSION } else { 'latest' }),
  [string]$InstallDir = $(if ($env:SPECDRAW_INSTALL_DIR) { $env:SPECDRAW_INSTALL_DIR } else { Join-Path $env:LOCALAPPDATA 'SpecDraw\bin' }),
  [string]$Mirror = $(if ($env:SPECDRAW_MIRROR) { $env:SPECDRAW_MIRROR } else { '' }),
  [switch]$NoVerify,
  [switch]$DryRun
)

Set-StrictMode -Version Latest
$ErrorActionPreference = 'Stop'

$Repo = if ($env:SPECDRAW_REPO) { $env:SPECDRAW_REPO } else { 'specdraw/specdraw' }
$R2BaseUrl = if ($env:SPECDRAW_BASE_URL) { $env:SPECDRAW_BASE_URL.TrimEnd('/') } else { 'https://dl.specdraw.dev' }
if ([string]::IsNullOrWhiteSpace($Mirror)) {
  $Mirror = if ($Repo -eq 'specdraw/specdraw') { 'r2' } else { 'github' }
}
if ($Mirror -ne 'r2' -and $Mirror -ne 'github') {
  throw "Unsupported mirror '$Mirror' (expected 'r2' or 'github')"
}
$Arch = if ($env:SPECDRAW_TEST_ARCH) { $env:SPECDRAW_TEST_ARCH } else { $env:PROCESSOR_ARCHITECTURE }

switch -Regex ($Arch) {
  '^(AMD64|x86_64|x64)$' { $Target = 'x86_64-pc-windows-msvc' }
  default {
    throw "Unsupported Windows architecture '$Arch'. Install from crates.io: cargo install specdraw-cli"
  }
}

$Archive = "specdraw-cli-$Target.zip"
if ($Version -eq 'latest') {
  $GitHubBaseUrl = "https://github.com/$Repo/releases/latest/download"
  $R2ReleaseBaseUrl = "$R2BaseUrl/releases/latest"
} else {
  $Tag = if ($Version.StartsWith('v')) { $Version } else { "v$Version" }
  $GitHubBaseUrl = "https://github.com/$Repo/releases/download/$Tag"
  $R2ReleaseBaseUrl = "$R2BaseUrl/releases/$Tag"
}

if ($Mirror -eq 'r2') {
  $PrimaryBaseUrl = $R2ReleaseBaseUrl
  $FallbackBaseUrl = $GitHubBaseUrl
} else {
  $PrimaryBaseUrl = $GitHubBaseUrl
  $FallbackBaseUrl = $GitHubBaseUrl
}

$ArchiveUrl = "$PrimaryBaseUrl/$Archive"
$FallbackArchiveUrl = "$FallbackBaseUrl/$Archive"
$ChecksumUrl = "$PrimaryBaseUrl/SHA256SUMS.txt"

if ($DryRun) {
  Write-Output "target=$Target"
  Write-Output "mirror=$Mirror"
  Write-Output "archive=$Archive"
  Write-Output "archive_url=$ArchiveUrl"
  Write-Output "fallback_archive_url=$FallbackArchiveUrl"
  Write-Output "checksum_url=$ChecksumUrl"
  Write-Output "install_dir=$InstallDir"
  Write-Output "verify_checksum=$(if ($NoVerify) { '0' } else { '1' })"
  exit 0
}

$TmpDir = Join-Path ([System.IO.Path]::GetTempPath()) ("specdraw-install-" + [System.Guid]::NewGuid().ToString('N'))
New-Item -ItemType Directory -Force -Path $TmpDir | Out-Null

try {
  $ArchivePath = Join-Path $TmpDir $Archive
  $ActiveBaseUrl = $PrimaryBaseUrl
  Write-Host "Downloading $Archive ($Target) from $ActiveBaseUrl..."
  try {
    Invoke-WebRequest -Uri "$ActiveBaseUrl/$Archive" -OutFile $ArchivePath -UseBasicParsing
  } catch {
    if ($FallbackBaseUrl -ne $ActiveBaseUrl) {
      Write-Warning "Primary mirror download failed; falling back to GitHub Releases ($FallbackBaseUrl)..."
      $ActiveBaseUrl = $FallbackBaseUrl
      Invoke-WebRequest -Uri "$ActiveBaseUrl/$Archive" -OutFile $ArchivePath -UseBasicParsing
    } else {
      throw
    }
  }

  if (-not $NoVerify) {
    Write-Host "Verifying SHA-256 checksum..."
    $ChecksumPath = Join-Path $TmpDir 'SHA256SUMS.txt'
    Invoke-WebRequest -Uri "$ActiveBaseUrl/SHA256SUMS.txt" -OutFile $ChecksumPath -UseBasicParsing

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
