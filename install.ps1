# CiteTrack unified installer for Windows 11 (x64 & ARM64).
#
# Usage:
#   irm https://raw.githubusercontent.com/rabimba/cite-track/main/install.ps1 | iex
#   .\install.ps1                    # release if available, else build from source
#   .\install.ps1 -Release -Version v0.1.0
#   .\install.ps1 -FromSource
#   .\install.ps1 -Uninstall
#
# Environment overrides:
#   CITETRACK_REPO   GitHub repo slug (default: rabimba/cite-track)
param(
    [switch]$Release,
    [switch]$FromSource,
    [switch]$Uninstall,
    [string]$Version = ""
)

$ErrorActionPreference = "Stop"
$Repo = if ($env:CITETRACK_REPO) { $env:CITETRACK_REPO } else { "rabimba/cite-track" }
$Dest = Join-Path $env:LOCALAPPDATA "Programs\CiteTrack"

function Write-Step { param([string]$Message) Write-Host "==> $Message" }

# Detect whether we are inside a repo checkout (Cargo.toml next to this script).
$InRepo = $false
$RootDir = $null
if ($PSScriptRoot) {
    $candidate = Join-Path $PSScriptRoot "Cargo.toml"
    if ((Test-Path $candidate) -and (Test-Path (Join-Path $PSScriptRoot "ui\package.json"))) {
        $InRepo = $true
        $RootDir = $PSScriptRoot
    }
}

function Stop-RunningApp {
    $running = Get-Process -Name "cite-track", "citetrack" -ErrorAction SilentlyContinue
    if ($running) {
        $running | Stop-Process -Force -ErrorAction SilentlyContinue
        $running | Wait-Process -Timeout 5 -ErrorAction SilentlyContinue
        Start-Sleep -Milliseconds 400
    }
}

function Get-LatestVersion {
    $rel = Invoke-RestMethod -Uri "https://api.github.com/repos/$Repo/releases/latest" -TimeoutSec 15
    return $rel.tag_name.TrimStart("v")
}

function Install-FromRelease {
    param([string]$Ver)
    $arch = if ($env:PROCESSOR_ARCHITECTURE -match "ARM64") { "arm64" } else { "x64" }
    $zipName = "citetrack-$Ver-windows-$arch.zip"
    $base = "https://github.com/$Repo/releases/download/v$Ver"
    $tmp = Join-Path ([System.IO.Path]::GetTempPath()) ("citetrack-install-" + [guid]::NewGuid().ToString("N"))
    New-Item -ItemType Directory -Force -Path $tmp | Out-Null
    try {
        Write-Step "Downloading CiteTrack v$Ver for Windows ($arch)..."
        $zipPath = Join-Path $tmp $zipName
        Invoke-WebRequest -Uri "$base/$zipName" -OutFile $zipPath -TimeoutSec 300
        # Verify against the published SHA256SUMS when available.
        try {
            $sums = Invoke-WebRequest -Uri "$base/SHA256SUMS.txt" -TimeoutSec 30 -ErrorAction Stop
            $sumsFile = Join-Path $tmp "SHA256SUMS.txt"
            $sums.Content | Set-Content -Path $sumsFile
            $expected = (Select-String -Path $sumsFile -Pattern $zipName).Line -split "\s+" | Select-Object -First 1
            if ($expected) {
                $actual = (Get-FileHash -Path $zipPath -Algorithm SHA256).Hash.ToLower()
                if ($actual -ne $expected.ToLower()) { throw "Checksum mismatch for the Windows download - aborting" }
            }
        } catch [System.Net.WebException] {
            Write-Warning "SHA256SUMS.txt not published for v$Ver; skipping checksum verification"
        }
        Write-Step "Extracting and installing to $Dest..."
        Expand-Archive -Path $zipPath -DestinationPath $tmp -Force
        $pkgDir = Get-ChildItem -Path $tmp -Directory -Filter "citetrack-*" | Select-Object -First 1
        if (-not $pkgDir) { throw "Downloaded archive is missing the citetrack package directory" }

        Stop-RunningApp
        New-Item -ItemType Directory -Force -Path $Dest | Out-Null
        foreach ($bin in @("cite-track.exe", "citetrack.exe")) {
            $src = Join-Path $pkgDir.FullName $bin
            if (Test-Path $src) { Copy-Item -Force $src (Join-Path $Dest $bin) }
        }
        $uiSrc = Join-Path $pkgDir.FullName "ui"
        if (Test-Path $uiSrc) {
            $uiDest = Join-Path $Dest "ui"
            Remove-Item -Recurse -Force -ErrorAction SilentlyContinue $uiDest
            Copy-Item -Recurse -Force $uiSrc $uiDest
        }
    } finally {
        Remove-Item -Recurse -Force -ErrorAction SilentlyContinue $tmp
    }
    Register-Install
}

function Build-FromSource {
    if (-not $InRepo) { throw "-FromSource must run from inside the repository checkout" }
    Write-Step "Building CiteTrack from source (needs rustup + node)..."
    Push-Location $RootDir
    try {
        if (-not (Test-Path (Join-Path $RootDir "node_modules\.bin\vite.cmd"))) {
            if (Test-Path (Join-Path $RootDir "package-lock.json")) { npm ci } else { npm install }
        }
        npm run ui:build
        cargo build --release -p cite-track-cli
        # Desktop app bundle (NSIS) is optional for dev; raw exes suffice.
        cargo build --release -p cite-track-desktop --features custom-protocol
    } finally {
        Pop-Location
    }
    Stop-RunningApp
    New-Item -ItemType Directory -Force -Path $Dest | Out-Null
    foreach ($bin in @("cite-track.exe", "citetrack.exe")) {
        $src = Join-Path $RootDir "target\release\$bin"
        if (Test-Path $src) { Copy-Item -Force $src (Join-Path $Dest $bin) }
    }
    Register-Install
}

function Register-Install {
    # User PATH
    $userPath = [Environment]::GetEnvironmentVariable("Path", "User")
    $entries = ($userPath -split ";") | Where-Object { $_ -ne "" }
    if ($entries -notcontains $Dest) {
        [Environment]::SetEnvironmentVariable("Path", (($entries + $Dest) -join ";"), "User")
    }
    # Start Menu shortcut
    $startMenuDir = Join-Path $env:APPDATA "Microsoft\Windows\Start Menu\Programs"
    if (Test-Path $startMenuDir) {
        $shell = New-Object -ComObject WScript.Shell
        $shortcut = $shell.CreateShortcut((Join-Path $startMenuDir "CiteTrack.lnk"))
        $shortcut.TargetPath = (Join-Path $Dest "cite-track.exe")
        $shortcut.WorkingDirectory = $Dest
        $shortcut.Description = "CiteTrack - Academic Citation Tracker and Desktop Widget"
        $shortcut.Save()
    }
    Write-Host "Installed CiteTrack to $Dest ('cite-track.exe' menu bar mode, 'citetrack.exe' CLI)."
}

function Uninstall-App {
    Write-Step "Uninstalling CiteTrack..."
    Stop-RunningApp
    if (Test-Path $Dest) { Remove-Item -Recurse -Force $Dest }
    $userPath = [Environment]::GetEnvironmentVariable("Path", "User")
    $entries = ($userPath -split ";") | Where-Object { $_ -ne "" -and $_ -ne $Dest }
    [Environment]::SetEnvironmentVariable("Path", ($entries -join ";"), "User")
    $shortcut = Join-Path $env:APPDATA "Microsoft\Windows\Start Menu\Programs\CiteTrack.lnk"
    if (Test-Path $shortcut) { Remove-Item -Force $shortcut }
    Write-Host "CiteTrack removed. Your citation data (SQLite) was preserved."
}

if ($Uninstall) { Uninstall-App; return }

# Dispatch mirrors install.sh:
#  - explicit -Release / -Version: prebuilt GitHub Release (checksummed)
#  - explicit -FromSource: local cargo build (repo checkout required)
#  - default inside a repo checkout: release if published, else local build
#  - default outside a repo: latest release
if ($FromSource) { Build-FromSource }
elseif ($Version) { Install-FromRelease -Ver $Version.TrimStart("v") }
elseif ($Release) {
    if (-not $Version) { $Version = Get-LatestVersion }
    Install-FromRelease -Ver $Version
}
elseif ($InRepo) {
    $published = $null
    try { $published = Get-LatestVersion } catch { $published = $null }
    if ($published) { Install-FromRelease -Ver $published } else { Build-FromSource }
}
else { Install-FromRelease -Ver (Get-LatestVersion) }

Write-Host "==> Launching CiteTrack..."
Start-Process -FilePath (Join-Path $Dest "cite-track.exe") -ArgumentList "--background" -ErrorAction SilentlyContinue
