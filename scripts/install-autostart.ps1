param(
    [ValidateSet("enable", "disable", "status")]
    [string]$Action = "enable",
    [string]$ExePath = "C:\Users\smith\Documents\quickshell-win\target\release\qs-win.exe"
)

$ErrorActionPreference = "Stop"
$startupDir = [Environment]::GetFolderPath("Startup")
$lnkPath = Join-Path $startupDir "quickshell-win.lnk"

switch ($Action) {
    "status" {
        if (Test-Path $lnkPath) {
            Write-Output ("Autostart ENABLED: " + $lnkPath)
        } else {
            Write-Output "Autostart DISABLED"
        }
    }
    "enable" {
        if (-not (Test-Path $ExePath)) {
            throw "Executable not found at '$ExePath'. Run .\scripts\build.ps1 -Action release first."
        }
        $ws = New-Object -ComObject WScript.Shell
        $sc = $ws.CreateShortcut($lnkPath)
        $sc.TargetPath = $ExePath
        $sc.Arguments = "daemon"
        $sc.WorkingDirectory = Split-Path -Parent $ExePath
        $sc.WindowStyle = 7
        $sc.Description = "quickshell-win Windows 10 Desktop Shell"
        $sc.Save()
        Write-Output ("Created startup shortcut: " + $lnkPath)
    }
    "disable" {
        if (Test-Path $lnkPath) {
            Remove-Item -Force $lnkPath
            Write-Output ("Removed startup shortcut: " + $lnkPath)
        } else {
            Write-Output "Autostart already disabled."
        }
    }
}
