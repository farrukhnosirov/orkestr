<#
.SYNOPSIS
  Starts a program on a private Win32 desktop and stays alive until it exits.

.DESCRIPTION
  Used by scripts/smoke/w14-modules-ui.mjs (and reusable by any smoke script)
  so the app under test never shows a window, a tray icon, the orb or a HUD on
  the user's desktop and can never take their keyboard / mouse focus. The
  child inherits this process's environment (set it before starting this
  script) and is started with CreateProcess(lpDesktop = WinSta0\<name>)
  (scripts/smoke/w14-native-gui.cs).

  Prints "PID <n>" once the program runs, then waits for it. Kill the
  program (by that PID, e.g. `taskkill /T /F /PID <n>`) to end both; the
  desktop is closed when this script exits.

.EXAMPLE
  powershell -NoProfile -ExecutionPolicy Bypass -File scripts\smoke\w14-desktop-launch.ps1 -Exe target\debug\orkestr-desktop.exe
#>
param(
    [Parameter(Mandatory = $true)][string]$Exe,
    [string]$Arguments = '',
    [string]$Cwd = '',
    [string]$DesktopName = ''
)
$ErrorActionPreference = 'Stop'
$repo = Split-Path -Parent (Split-Path -Parent (Split-Path -Parent $MyInvocation.MyCommand.Path))
Add-Type -AssemblyName System.Drawing
Add-Type -Path (Join-Path $repo 'scripts\smoke\w14-native-gui.cs') -ReferencedAssemblies System.Drawing
if (-not $DesktopName) { $DesktopName = 'orkw14-' + [Guid]::NewGuid().ToString('N').Substring(0, 8) }
$Exe = (Resolve-Path -LiteralPath $Exe).Path
if (-not $Cwd) { $Cwd = Split-Path -Parent $Exe }
[W14Gui]::UseDesktop($DesktopName)
try {
    $procId = [W14Gui]::Launch(("`"$Exe`" $Arguments").Trim(), $Cwd)
    [Console]::Out.WriteLine("DESKTOP $DesktopName")
    [Console]::Out.WriteLine("PID $procId")
    [Console]::Out.Flush()
    while (-not [W14Gui]::Wait($procId, 1000)) { }
    [Console]::Out.WriteLine("EXIT $([W14Gui]::ExitCode($procId))")
} finally {
    [W14Gui]::ReleaseDesktop()
}
