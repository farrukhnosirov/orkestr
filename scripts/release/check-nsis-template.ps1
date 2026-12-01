<#
.SYNOPSIS
  Checks the Orkestr NSIS template (apps/desktop/src-tauri/windows/installer.nsi)
  without a full Tauri build (ADR-0058).

.DESCRIPTION
  1. Renders the handlebars template with the values of a previous bundler run
     (target\release\nsis\x64\installer.nsi + its English/Russian/utils files)
     and compiles it with the bundler's cached makensis
     (%LOCALAPPDATA%\tauri\NSIS). A tiny stand-in replaces the app binary, so
     nothing big is packed.
  2. Builds small NSIS programs from the template's modules block and runs them
     silently against -WorkDir only (they write no registry keys and no
     shortcuts): catalog defaults, the dependency cascade, and the
     keep-existing-file / update rules of modules.default.json.

  Never runs the real installer. Windows PowerShell 5.1 compatible.
#>
[CmdletBinding()]
param(
    [string]$Template = '',
    [string]$Rendered = '',
    [string]$WorkDir = (Join-Path $env:TEMP 'orkestr-nsis-check'),
    [string]$MakeNsis = (Join-Path $env:LOCALAPPDATA 'tauri\NSIS\makensis.exe')
)
$ErrorActionPreference = 'Stop'
# $PSScriptRoot is not available in 5.1 param defaults.
$repo = Split-Path -Parent (Split-Path -Parent $MyInvocation.MyCommand.Path)
$repo = Split-Path -Parent $repo
if (-not $Template) { $Template = Join-Path $repo 'apps\desktop\src-tauri\windows\installer.nsi' }
if (-not $Rendered) { $Rendered = Join-Path $repo 'target\release\nsis\x64\installer.nsi' }
foreach ($p in $Template, $Rendered, $MakeNsis) {
    if (-not (Test-Path -LiteralPath $p)) { throw "not found: $p (run a release build once, or pass -Rendered/-MakeNsis)" }
}
$Template = (Resolve-Path -LiteralPath $Template).Path
$Rendered = (Resolve-Path -LiteralPath $Rendered).Path
if (Test-Path -LiteralPath $WorkDir) { Remove-Item -LiteralPath $WorkDir -Recurse -Force }
New-Item -ItemType Directory -Path $WorkDir | Out-Null
$utf8Bom = New-Object System.Text.UTF8Encoding $true
$failures = New-Object System.Collections.ArrayList

function Invoke-MakeNsis([string]$Script) {
    Push-Location (Split-Path -Parent $Script)
    try { $out = & $MakeNsis /V2 $Script 2>&1; $code = $LASTEXITCODE } finally { Pop-Location }
    if ($code -ne 0) { $out | Select-Object -Last 30 | Out-Host; throw "makensis failed ($code): $Script" }
    return @($out | Where-Object { "$_" -match '^warning' })
}

# --- 1. Render + compile the full template ----------------------------------
$t = [IO.File]::ReadAllText($Template)
$r = [IO.File]::ReadAllText($Rendered)
$nsisDir = Split-Path -Parent $Rendered
$full = Join-Path $WorkDir 'full'
New-Item -ItemType Directory -Path $full | Out-Null
$dummy = Join-Path $full 'app-stand-in.exe'
Copy-Item (Join-Path $env:WINDIR 'System32\whoami.exe') $dummy

$t = [regex]::Replace($t, '\{\{#if signed_plugins_path\}\}.*?\{\{/if\}\}', '', 'Singleline')
$hooks = [regex]::Match($r, '!include "([^"]*installer-hooks\.nsh)"').Groups[1].Value
$t = [regex]::Replace($t, '\{\{#if installer_hooks\}\}\s*!include "\{\{installer_hooks\}\}"\s*\{\{/if\}\}', "!include `"$hooks`"", 'Singleline')
$t = $t.Replace('{{compression}}', 'lzma')
$t = [regex]::Replace($t, '\{\{#each languages\}\}.*?\{\{/each\}\}', "!insertmacro MUI_LANGUAGE `"English`"`n!insertmacro MUI_LANGUAGE `"Russian`"", 'Singleline')
$t = [regex]::Replace($t, '\{\{#each language_files\}\}.*?\{\{/each\}\}', "!include `"$nsisDir\English.nsh`"`n!include `"$nsisDir\Russian.nsh`"", 'Singleline')
do {
    # Resource / binary / association / deep-link loops are empty for Orkestr.
    $before = $t
    $t = [regex]::Replace($t, '\{\{#each [^}]*\}\}((?!\{\{#each).)*?\{\{/each\}\}', '', 'Singleline')
} while ($t -ne $before)
foreach ($m in [regex]::Matches($r, '(?m)^!define ([A-Z0-9_]+) "(.*)"\r?$')) {
    $name = $m.Groups[1].Value; $val = $m.Groups[2].Value
    if ($name -eq 'MAINBINARYSRCPATH') { $val = $dummy }
    if ($name -eq 'OUTFILE') { $val = Join-Path $full 'setup-check.exe' }
    $t = [regex]::Replace($t, "(?m)^!define $name `"\{\{[^}]*\}\}`"", { param($x) "!define $name `"$val`"" })
}
if ($t -match '\{\{') { throw "unrendered handlebars: $([regex]::Match($t, '.{0,40}\{\{.{0,40}').Value)" }
$script = Join-Path $full 'installer.nsi'
[IO.File]::WriteAllText($script, $t, $utf8Bom)
foreach ($f in 'utils.nsh', 'FileAssociation.nsh') { Copy-Item (Join-Path $nsisDir $f) $full }
$warnings = Invoke-MakeNsis $script
Write-Host "template compiles: OK ($($warnings.Count) warning(s))"
$warnings | ForEach-Object { Write-Host "  $_" }

# --- 2. Behaviour of the modules block ----------------------------------------
$src = [IO.File]::ReadAllText($Template)
$block = [regex]::Match($src, '(?s); Orkestr: modules \(ADR-0058\).*?; Orkestr: end of modules\.').Value
$vars = [regex]::Match($src, '(?s)Var OrkestrModulesPageShown.*?Var OrkPrevSync').Value
$lang = [regex]::Match($src, '(?s)LangString orkModulesTitle \$\{LANG_ENGLISH\}.*?!endif').Value
if (-not $block -or -not $vars -or -not $lang) { throw 'modules block markers not found in the template' }

function New-SeedProgram([string]$Name, [string]$Scenario) {
    $dir = Join-Path $WorkDir $Name
    New-Item -ItemType Directory -Force $dir | Out-Null
    $nsi = @(
        'Unicode true', '!include MUI2.nsh', '!include LogicLib.nsh', '!include Sections.nsh', '!include FileFunc.nsh',
        'Name "seed-check"', "OutFile `"$dir\seed.exe`"", 'RequestExecutionLevel user', "InstallDir `"$dir\inst`"",
        'Var PassiveMode', 'Var UpdateMode',
        '!define MUI_PAGE_CUSTOMFUNCTION_PRE OrkestrModulesPagePre', '!insertmacro MUI_PAGE_COMPONENTS', $vars,
        '!insertmacro MUI_PAGE_INSTFILES', '!insertmacro MUI_LANGUAGE "English"', '!insertmacro MUI_LANGUAGE "Russian"', $lang,
        'Section "-Install"', '  CreateDirectory "$INSTDIR"', 'SectionEnd', $block,
        'Function .onInit', '  ${GetOptions} $CMDLINE "/UPDATE" $UpdateMode', '  ${IfNot} ${Errors}', '    StrCpy $UpdateMode 1', '  ${EndIf}',
        $Scenario, 'FunctionEnd'
    ) -join "`r`n"
    $file = Join-Path $dir 'seed.nsi'
    [IO.File]::WriteAllText($file, $nsi, $utf8Bom)
    [void](Invoke-MakeNsis $file)
    return $dir
}
function Invoke-SeedProgram([string]$Dir, [string]$ExtraArgs = '') {
    $p = Start-Process -FilePath "$Dir\seed.exe" -ArgumentList "/S $ExtraArgs".Trim() -Wait -PassThru -WindowStyle Hidden
    if ($p.ExitCode -ne 0) { throw "seed program exited with $($p.ExitCode)" }
    $f = "$Dir\inst\modules.default.json"
    if (Test-Path -LiteralPath $f) { return [IO.File]::ReadAllText($f) } else { return $null }
}
function Assert-Equal($Name, $Actual, $Expected) {
    if ("$Actual" -ceq "$Expected") { Write-Host "  ok   $Name" }
    else { Write-Host "  FAIL $Name : got '$Actual', want '$Expected'"; [void]$failures.Add($Name) }
}

Write-Host 'modules block:'
$d = New-SeedProgram 'defaults' ''
$j = Invoke-SeedProgram $d | ConvertFrom-Json
$off = @($j.enabled.PSObject.Properties | Where-Object { -not $_.Value } | ForEach-Object Name) -join ','
Assert-Equal 'seed version' $j.version 1
Assert-Equal 'seed has 17 modules' @($j.enabled.PSObject.Properties).Count 17
Assert-Equal 'defaults off' $off 'computer,remote,sync,cluster'

$d = New-SeedProgram 'cascade-on' @'
  Call OrkestrSnapshotSelection
  !insertmacro UnselectSection ${SecOrkPlugins}
  !insertmacro UnselectSection ${SecOrkMarketplace}
  Call .onSelChange
  !insertmacro SelectSection ${SecOrkMarketplace}
  Call .onSelChange
  !insertmacro SelectSection ${SecOrkSync}
  Call .onSelChange
  !insertmacro UnselectSection ${SecOrkMonitor}
  Call .onSelChange
'@
$e = (Invoke-SeedProgram $d | ConvertFrom-Json).enabled
Assert-Equal 'marketplace on => plugins on' "$($e.marketplace)/$($e.plugins)" 'True/True'
Assert-Equal 'sync on => remote on' "$($e.sync)/$($e.remote)" 'True/True'
Assert-Equal 'monitor off => detective stays on' "$($e.monitor)/$($e.detective)" 'False/True'

$d = New-SeedProgram 'cascade-cluster' @'
  Call OrkestrSnapshotSelection
  !insertmacro SelectSection ${SecOrkCluster}
  Call .onSelChange
'@
$e = (Invoke-SeedProgram $d | ConvertFrom-Json).enabled
Assert-Equal 'cluster on => remote on' "$($e.cluster)/$($e.remote)/$($e.sync)" 'True/True/False'

$d = New-SeedProgram 'cascade-off' @'
  Call OrkestrSnapshotSelection
  !insertmacro UnselectSection ${SecOrkPlugins}
  Call .onSelChange
  !insertmacro SelectSection ${SecOrkSync}
  !insertmacro SelectSection ${SecOrkCluster}
  Call .onSelChange
  !insertmacro UnselectSection ${SecOrkRemote}
  Call .onSelChange
'@
$e = (Invoke-SeedProgram $d | ConvertFrom-Json).enabled
Assert-Equal 'plugins off => marketplace off' "$($e.plugins)/$($e.marketplace)" 'False/False'
Assert-Equal 'remote off => sync and cluster off' "$($e.remote)/$($e.sync)/$($e.cluster)" 'False/False/False'

$d = New-SeedProgram 'keep' ''
New-Item -ItemType Directory -Force "$d\inst" | Out-Null
[IO.File]::WriteAllText("$d\inst\modules.default.json", 'SENTINEL')
Assert-Equal 'silent keeps existing file' (Invoke-SeedProgram $d) 'SENTINEL'
Assert-Equal 'update keeps existing file' (Invoke-SeedProgram $d '/UPDATE') 'SENTINEL'
Remove-Item -LiteralPath "$d\inst\modules.default.json"
Assert-Equal 'update writes nothing' ([string](Invoke-SeedProgram $d '/UPDATE')) ''

Remove-Item -LiteralPath $WorkDir -Recurse -Force -ErrorAction SilentlyContinue
if ($failures.Count -gt 0) { throw "$($failures.Count) check(s) failed" }
Write-Host 'all NSIS template checks passed'
