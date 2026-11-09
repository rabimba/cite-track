param(
    [switch]$IncludeArm64,
    [switch]$Package,
    [switch]$SkipTests,
    [string]$Version = ""
)

$ErrorActionPreference = "Stop"
$RootDir = (Resolve-Path (Join-Path $PSScriptRoot "..")).Path
Push-Location $RootDir

function Get-PeMachineHex {
    param([string]$ExePath)
    $bytes = [System.IO.File]::ReadAllBytes($ExePath)
    $peOffset = [System.BitConverter]::ToInt32($bytes, 0x3C)
    $machine = [System.BitConverter]::ToUInt16($bytes, $peOffset + 4)
    return ("0x{0:X4}" -f $machine)
}

function Find-VsInstallPaths {
    $vswhere = "${env:ProgramFiles(x86)}\Microsoft Visual Studio\Installer\vswhere.exe"
    if (Test-Path $vswhere) {
        return & $vswhere -products * -property installationPath
    }
    return @()
}

function Ensure-Arm64CrossEnv {
    # Check if Visual Studio already has native MSVC lib\arm64 installed
    foreach ($vs in (Find-VsInstallPaths)) {
        $msvcRoot = Join-Path $vs "VC\Tools\MSVC"
        if (Test-Path $msvcRoot) {
            $arm64Lib = Get-ChildItem -Path $msvcRoot -Recurse -Filter "msvcrt.lib" -ErrorAction SilentlyContinue |
                Where-Object { $_.DirectoryName -match "\\lib\\arm64$" } |
                Select-Object -First 1
            if ($arm64Lib) {
                Write-Host "    Found Visual Studio MSVC ARM64 libraries: $($arm64Lib.DirectoryName)"
                return @{}
            }
        }
    }

    Write-Host "    Visual Studio VC.Tools.ARM64 not installed; configuring LLVM + Windows SDK + xwin ARM64 CRT..."
    $llvmBin = $null
    $msvcInclude = $null
    foreach ($vs in (Find-VsInstallPaths)) {
        $candLlvm = Join-Path $vs "VC\Tools\Llvm\x64\bin"
        if ((-not $llvmBin) -and (Test-Path (Join-Path $candLlvm "clang-cl.exe")) -and (Test-Path (Join-Path $candLlvm "lld-link.exe"))) {
            $llvmBin = $candLlvm
        }
        $candMsvc = Join-Path $vs "VC\Tools\MSVC"
        if ((-not $msvcInclude) -and (Test-Path $candMsvc)) {
            $verDir = Get-ChildItem -Path $candMsvc -Directory | Sort-Object Name -Descending | Select-Object -First 1
            if ($verDir -and (Test-Path (Join-Path $verDir.FullName "include"))) {
                $msvcInclude = Join-Path $verDir.FullName "include"
            }
        }
    }
    if (-not $llvmBin) {
        throw "Neither Visual Studio ARM64 BuildTools nor Visual Studio Clang/LLVM (clang-cl.exe + lld-link.exe) was found."
    }

    $sdkRoot = "${env:ProgramFiles(x86)}\Windows Kits\10"
    $sdkLibRoot = Join-Path $sdkRoot "Lib"
    $sdkVerDir = Get-ChildItem -Path $sdkLibRoot -Directory |
        Where-Object { (Test-Path (Join-Path $_.FullName "um\arm64")) -and (Test-Path (Join-Path $_.FullName "ucrt\arm64")) } |
        Sort-Object Name -Descending |
        Select-Object -First 1
    if (-not $sdkVerDir) {
        throw "Windows 10/11 SDK with um\arm64 and ucrt\arm64 libraries not found under $sdkLibRoot"
    }
    $sdkVer = $sdkVerDir.Name
    $sdkUmArm64 = Join-Path $sdkVerDir.FullName "um\arm64"
    $sdkUcrtArm64 = Join-Path $sdkVerDir.FullName "ucrt\arm64"
    $sdkIncRoot = Join-Path (Join-Path $sdkRoot "Include") $sdkVer

    # Ensure merged ARM64 CRT .lib directory via xwin in %LOCALAPPDATA%\CiteTrack\toolchains
    $tcBase = Join-Path $env:LOCALAPPDATA "CiteTrack\toolchains"
    $arm64CrtLib = Join-Path $tcBase "msvc-arm64-lib"
    if (-not (Test-Path (Join-Path $arm64CrtLib "msvcrt.lib"))) {
        New-Item -ItemType Directory -Force -Path $arm64CrtLib | Out-Null
        $xwinCache = Join-Path $tcBase "xwin-arm64"
        $unpackDir = Join-Path $xwinCache "unpack"
        if (-not (Test-Path $unpackDir)) {
            New-Item -ItemType Directory -Force -Path $xwinCache | Out-Null
            $xwinExe = Get-ChildItem -Path $tcBase -Recurse -Filter "xwin.exe" -ErrorAction SilentlyContinue | Select-Object -First 1
            if (-not $xwinExe) {
                Write-Host "    Downloading xwin to fetch official Microsoft ARM64 CRT import libraries..."
                $rel = Invoke-RestMethod -Uri "https://api.github.com/repos/Jake-Shadle/xwin/releases/latest"
                $asset = $rel.assets | Where-Object { $_.name -match "x86_64-pc-windows-msvc\.tar\.gz$" } | Select-Object -First 1
                $tarPath = Join-Path $tcBase $asset.name
                Invoke-WebRequest -Uri $asset.browser_download_url -OutFile $tarPath
                tar.exe -xf $tarPath -C $tcBase
                $xwinExe = Get-ChildItem -Path $tcBase -Recurse -Filter "xwin.exe" | Select-Object -First 1
            }
            & $xwinExe.FullName --accept-license --cache-dir $xwinCache --arch aarch64 unpack
            if ($LASTEXITCODE -ne 0) { throw "xwin unpack failed" }
        }
        Get-ChildItem -Path "$unpackDir\Microsoft.VC.*.CRT.arm64.*\lib\arm64\*.lib" | ForEach-Object {
            Copy-Item -Force $_.FullName (Join-Path $arm64CrtLib $_.Name)
        }
    }

    $clangCl = Join-Path $llvmBin "clang-cl.exe"
    $llvmLib = Join-Path $llvmBin "llvm-lib.exe"
    $lldLink = Join-Path $llvmBin "lld-link.exe"
    $llvmRc = Join-Path $llvmBin "llvm-rc.exe"

    # Build a temporary Cargo config file so paths containing spaces (e.g. "C:\Program Files (x86)\...")
    # are passed as clean TOML array arguments exclusively to target.aarch64-pc-windows-msvc.
    $cargoCfgFile = Join-Path $tcBase "cargo-aarch64-config.toml"
    $escLinker = $lldLink.Replace('\', '\\')
    $escCrt = $arm64CrtLib.Replace('\', '\\')
    $escUm = $sdkUmArm64.Replace('\', '\\')
    $escUcrt = $sdkUcrtArm64.Replace('\', '\\')
    $cfgToml = @"
[target.aarch64-pc-windows-msvc]
linker = "$escLinker"
rustflags = [
  "-C", "link-arg=/ignore:4099",
  "-L", "native=$escCrt",
  "-L", "native=$escUm",
  "-L", "native=$escUcrt",
]
"@
    Set-Content -Path $cargoCfgFile -Value $cfgToml -Encoding UTF8

    $incList = @()
    if ($msvcInclude) { $incList += $msvcInclude }
    foreach ($sub in @("ucrt", "shared", "um", "winrt")) {
        $incDir = Join-Path $sdkIncRoot $sub
        if (Test-Path $incDir) { $incList += $incDir }
    }

    return @{
        "CC_aarch64_pc_windows_msvc" = $clangCl
        "CXX_aarch64_pc_windows_msvc" = $clangCl
        "AR_aarch64_pc_windows_msvc" = $llvmLib
        "INCLUDE" = ($incList -join ";")
        "CARGO_CONFIG_FILE" = $cargoCfgFile
        "PATH_PREPEND" = $llvmBin
    }
}

try {
    $osArch = [System.Runtime.InteropServices.RuntimeInformation]::OSArchitecture.ToString().ToUpperInvariant()
    $hostTarget = if ($osArch -eq "ARM64") { "aarch64-pc-windows-msvc" } else { "x86_64-pc-windows-msvc" }
    $expectedHostMachine = if ($osArch -eq "ARM64") { "0xAA64" } else { "0x8664" }

    if ([string]::IsNullOrWhiteSpace($Version)) {
        $verLine = Select-String -Path "Cargo.toml" -Pattern '^version\s*=\s*"([^"]+)"' | Select-Object -First 1
        $Version = $verLine.Matches[0].Groups[1].Value
    }

    Write-Host "==> [1/4] Typechecking & building CiteTrack React/Vite UI..."
    npm run typecheck
    if ($LASTEXITCODE -ne 0) { throw "npm run typecheck failed" }
    npm run ui:build
    if ($LASTEXITCODE -ne 0) { throw "npm run ui:build failed" }

    if (-not $SkipTests) {
        Write-Host "==> [2/4] Running Rust workspace unit & integration tests on $hostTarget..."
        cargo test --workspace
        if ($LASTEXITCODE -ne 0) { throw "cargo test --workspace failed" }
    } else {
        Write-Host "==> [2/4] Skipping unit tests (-SkipTests)"
    }

    Write-Host "==> [3/4] Building native release binaries ($hostTarget)..."
    rustup target add $hostTarget | Out-Null
    cargo build --release --target $hostTarget -p cite-track-cli -p cite-track-desktop --features cite-track-desktop/custom-protocol
    if ($LASTEXITCODE -ne 0) { throw "Native release build failed for $hostTarget" }

    $hostCli = "target\$hostTarget\release\citetrack.exe"
    $hostGui = "target\$hostTarget\release\cite-track.exe"
    $cliMachine = Get-PeMachineHex $hostCli
    $guiMachine = Get-PeMachineHex $hostGui
    if ($cliMachine -ne $expectedHostMachine -or $guiMachine -ne $expectedHostMachine) {
        throw "Unexpected PE machine header on ${hostTarget}: cli=$cliMachine gui=$guiMachine (expected $expectedHostMachine)"
    }
    Write-Host "    Verified $hostTarget PE headers: citetrack.exe ($cliMachine), cite-track.exe ($guiMachine)"

    $builtTargets = @($hostTarget)

    if ($IncludeArm64 -and $hostTarget -ne "aarch64-pc-windows-msvc") {
        Write-Host "==> [4/4] Cross-building Windows 11 ARM64 (aarch64-pc-windows-msvc) release binaries..."
        rustup target add aarch64-pc-windows-msvc | Out-Null
        $armEnv = Ensure-Arm64CrossEnv
        $savedEnv = @{}
        $cargoCfgArg = @()
        foreach ($k in $armEnv.Keys) {
            if ($k -eq "PATH_PREPEND") {
                $savedEnv["PATH"] = $env:PATH
                $env:PATH = "$($armEnv[$k]);$env:PATH"
            } elseif ($k -eq "CARGO_CONFIG_FILE") {
                $cargoCfgArg = @("--config", $armEnv[$k])
            } else {
                $savedEnv[$k] = [Environment]::GetEnvironmentVariable($k, "Process")
                [Environment]::SetEnvironmentVariable($k, $armEnv[$k], "Process")
            }
        }
        try {
            cargo @cargoCfgArg build --release --target aarch64-pc-windows-msvc -p cite-track-cli -p cite-track-desktop --features cite-track-desktop/custom-protocol
            if ($LASTEXITCODE -ne 0) { throw "ARM64 release build failed" }
        } finally {
            foreach ($k in $savedEnv.Keys) {
                [Environment]::SetEnvironmentVariable($k, $savedEnv[$k], "Process")
            }
        }

        $armCli = "target\aarch64-pc-windows-msvc\release\citetrack.exe"
        $armGui = "target\aarch64-pc-windows-msvc\release\cite-track.exe"
        $armCliMachine = Get-PeMachineHex $armCli
        $armGuiMachine = Get-PeMachineHex $armGui
        if ($armCliMachine -ne "0xAA64" -or $armGuiMachine -ne "0xAA64") {
            throw "Expected ARM64 PE machine 0xAA64, got cli=$armCliMachine gui=$armGuiMachine"
        }
        Write-Host "    Verified aarch64-pc-windows-msvc PE headers: citetrack.exe ($armCliMachine), cite-track.exe ($armGuiMachine)"
        $builtTargets += "aarch64-pc-windows-msvc"
    }

    if ($Package) {
        $outDir = Join-Path $RootDir "dist\releases"
        $stageRoot = Join-Path $RootDir "dist\staging-win"
        New-Item -ItemType Directory -Force -Path $outDir | Out-Null
        Remove-Item -Recurse -Force -ErrorAction SilentlyContinue $stageRoot
        New-Item -ItemType Directory -Force -Path $stageRoot | Out-Null

        foreach ($t in $builtTargets) {
            $archLong = if ($t -eq "aarch64-pc-windows-msvc") { "arm64" } else { "x86_64" }
            $pkgName = "citetrack-$Version-windows-$archLong"
            $pkgDir = Join-Path $stageRoot $pkgName
            New-Item -ItemType Directory -Force -Path $pkgDir | Out-Null
            Copy-Item -Force "target\$t\release\cite-track.exe" (Join-Path $pkgDir "cite-track.exe")
            Copy-Item -Force "target\$t\release\citetrack.exe" (Join-Path $pkgDir "citetrack.exe")
            if (Test-Path "ui\dist\index.html") {
                Copy-Item -Recurse -Force "ui\dist" (Join-Path $pkgDir "ui")
            }
            Copy-Item -Force "README.md" (Join-Path $pkgDir "README.md")
            $installPs1 = @'
$ErrorActionPreference = "Stop"
$Running = Get-Process -Name "cite-track", "citetrack" -ErrorAction SilentlyContinue
if ($Running) {
    $Running | Stop-Process -Force -ErrorAction SilentlyContinue
    $Running | Wait-Process -Timeout 5 -ErrorAction SilentlyContinue
    Start-Sleep -Milliseconds 400
}
$Dest = Join-Path $env:LOCALAPPDATA "Programs\CiteTrack"
New-Item -ItemType Directory -Force -Path $Dest | Out-Null
foreach ($Bin in @("cite-track.exe", "citetrack.exe")) {
    $Src = Join-Path $PSScriptRoot $Bin
    if (Test-Path $Src) {
        Copy-Item -Force $Src (Join-Path $Dest $Bin)
    }
}
$UiSrc = Join-Path $PSScriptRoot "ui"
if (Test-Path $UiSrc) {
    $UiDest = Join-Path $Dest "ui"
    Remove-Item -Recurse -Force -ErrorAction SilentlyContinue $UiDest
    Copy-Item -Recurse -Force $UiSrc $UiDest
}
$UserPath = [Environment]::GetEnvironmentVariable("Path", "User")
$PathEntries = ($UserPath -split ";") | Where-Object { $_ -ne "" }
if ($PathEntries -notcontains $Dest) {
    $NewPath = (($PathEntries + $Dest) -join ";")
    [Environment]::SetEnvironmentVariable("Path", $NewPath, "User")
}
$DesktopExe = Join-Path $Dest "cite-track.exe"
if (Test-Path $DesktopExe) {
    $StartMenuDir = Join-Path $env:APPDATA "Microsoft\Windows\Start Menu\Programs"
    if (Test-Path $StartMenuDir) {
        $WshShell = New-Object -ComObject WScript.Shell
        $Shortcut = $WshShell.CreateShortcut((Join-Path $StartMenuDir "CiteTrack.lnk"))
        $Shortcut.TargetPath = $DesktopExe
        $Shortcut.WorkingDirectory = $Dest
        $Shortcut.Description = "CiteTrack - Academic Citation Tracker and Desktop Widget"
        $Shortcut.Save()
    }
}
Write-Host "Installed CiteTrack to $Dest (Start Menu shortcut created; run 'cite-track.exe' or 'citetrack.exe serve-studio')"
'@
            Set-Content -Path (Join-Path $pkgDir "install.ps1") -Value $installPs1 -Encoding UTF8
            $zipDest = Join-Path $outDir "$pkgName.zip"
            Remove-Item -Force -ErrorAction SilentlyContinue $zipDest
            Compress-Archive -Path $pkgDir -DestinationPath $zipDest
            Write-Host "    Packaged $zipDest"
        }
        Remove-Item -Recurse -Force -ErrorAction SilentlyContinue $stageRoot
    }

    Write-Host "SUCCESS: CiteTrack Windows verification completed for: $($builtTargets -join ', ')"
} finally {
    Pop-Location
}
