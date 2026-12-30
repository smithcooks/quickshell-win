param(
    [string]$OutDir = "C:\Users\smith\Documents\quickshell-win\dist\quickshell-win"
)

$ErrorActionPreference = "Stop"
$root = Split-Path -Parent $PSScriptRoot
& (Join-Path $PSScriptRoot "build.ps1") -Action release
if ($LASTEXITCODE -ne 0) { exit $LASTEXITCODE }

$exeSrc = Join-Path $root "target\release\qs-win.exe"
$assetsSrc = Join-Path $root "assets"
$scriptsSrc = $PSScriptRoot

New-Item -ItemType Directory -Force -Path $OutDir | Out-Null
New-Item -ItemType Directory -Force -Path (Join-Path $OutDir "scripts") | Out-Null
Copy-Item -Force $exeSrc (Join-Path $OutDir "qs-win.exe")
Copy-Item -Force -Recurse $assetsSrc $OutDir
Copy-Item -Force (Join-Path $scriptsSrc "install-fonts.ps1") (Join-Path $OutDir "scripts\install-fonts.ps1")
Copy-Item -Force (Join-Path $scriptsSrc "install-autostart.ps1") (Join-Path $OutDir "scripts\install-autostart.ps1")
Copy-Item -Force (Join-Path $root "LICENSE") (Join-Path $OutDir "LICENSE")
Copy-Item -Force (Join-Path $root "README.md") (Join-Path $OutDir "README.md")

$zipPath = Join-Path (Split-Path -Parent $OutDir) "quickshell-win.zip"
Compress-Archive -Path (Join-Path $OutDir "*") -DestinationPath $zipPath -Force

Write-Output ("Packaged portable quickshell-win into: " + $OutDir)
Write-Output ("Created ZIP archive: " + $zipPath)
Get-Item (Join-Path $OutDir "qs-win.exe"), $zipPath | Select-Object Name, Length, LastWriteTime
