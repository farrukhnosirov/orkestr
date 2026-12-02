<#
.SYNOPSIS
  Live check of the NSIS "Modules" components page (ADR-0058) in real
  installer GUIs, plus a full install / seed / uninstall round trip of a
  test-identity build of the same template. Writes PNGs and a manifest with
  PASS/FAIL checks.

.DESCRIPTION
  Safety first — this runs on a machine where the real Orkestr may be
  installed and running:
  * Every GUI process is started on a private Win32 desktop (CreateDesktop),
    and all automation (window messages, PrintWindow) runs on threads
    attached to that desktop (scripts/smoke/w14-native-gui.cs). Nothing shows
    up on the user's desktop; no SendInput, no clipboard, no focus changes.
  * The test installer is rendered from apps/desktop/src-tauri/windows/installer.nsi
    (like scripts/release/check-nsis-template.ps1) with a different identity:
    product/manufacturer "OrkW14InstallerTest", bundle id
    dev.orkestr.w14installertest, main binary "orkw14-stand-in.exe" (a copy of
    whoami.exe — so the running-app check never sees orkestr-desktop.exe), no
    shortcuts (/NS forced), no "run after install", WebView2 step skipped, and
    the installer hooks with every %APPDATA% / %LOCALAPPDATA% path redirected
    into the work dir. It installs into the work dir only.
  * The real release installer (-RealInstaller) is only walked to the
    components page and cancelled. On the "already installed" page it only
    ever proceeds with "Add/Reinstall components" or "Do not uninstall"
    (checked by the button labels); anything else → Cancel.

  Steps:
   I1  test installer GUI (en, chosen in the language dialog): page texts,
       17 module checkboxes + read-only core, catalog defaults, description of
       every entry, dependency cascade (cluster/sync ⇒ remote,
       marketplace ⇒ plugins, and back), group toggle, screenshot; Cancel
   I2  the same in Russian
   I3  real release installer (optional): components page, names, defaults,
       screenshot; Cancel
   I4  interactive install of the test build with a custom selection
       (voice off, cluster on ⇒ remote on, benchmarks off) into the work dir
       → modules.default.json has exactly that selection
   I5  silent install (/S /D=…) → modules.default.json = catalog defaults
   I6  the desktop app (debug build copied next to the seed, isolated
       ORKESTR_HOME, ORKESTR_ALLOW_SECOND_INSTANCE=1) seeds modules.json from it
   I7  silent uninstall of both → no files, uninstall key gone, hooks removed
       the (redirected) cache and kept the (redirected) app data, no
       shortcuts; Tauri's HKCU\Software\<manufacturer>\<product> install-location
       key is reported and then removed by the script

.EXAMPLE
  powershell -NoProfile -ExecutionPolicy Bypass -File scripts\smoke\w14-installer-modules.ps1 `
    -OutDir $env:TEMP\w14-shots -RealInstaller dist-release\2.0.0\Orkestr_2.0.0_x64-setup.exe

  Needs a previous release bundling run (target\release\nsis\x64\installer.nsi
  and its English/Russian/utils files) and the bundler's makensis
  (%LOCALAPPDATA%\tauri\NSIS). -DesktopExe defaults to target\debug\orkestr-desktop.exe
  (build with `npm run build` + `cargo build -p orkestr-desktop --features custom-protocol`);
  step I6 is skipped when it is missing. Windows PowerShell 5.1 compatible.
#>
[CmdletBinding()]
param(
    [string]$OutDir = (Join-Path $env:TEMP 'orkestr-w14-installer'),
    [string]$WorkDir = (Join-Path $env:TEMP 'orkestr-w14-installer-work'),
    [string]$Rendered = '',
    [string]$MakeNsis = (Join-Path $env:LOCALAPPDATA 'tauri\NSIS\makensis.exe'),
    [string]$RealInstaller = '',
    [string]$DesktopExe = '',
    [switch]$VisibleDesktop,
    # Only I1/I2 (+ I3 with -RealInstaller): no install, no uninstall.
    [switch]$PagesOnly
)
$ErrorActionPreference = 'Stop'
$repo = Split-Path -Parent (Split-Path -Parent (Split-Path -Parent $MyInvocation.MyCommand.Path))
$template = Join-Path $repo 'apps\desktop\src-tauri\windows\installer.nsi'
$hooksSrc = Join-Path $repo 'apps\desktop\src-tauri\windows\installer-hooks.nsh'
if (-not $Rendered) { $Rendered = Join-Path $repo 'target\release\nsis\x64\installer.nsi' }
if (-not $DesktopExe) { $DesktopExe = Join-Path $repo 'target\debug\orkestr-desktop.exe' }
foreach ($p in $template, $Rendered, $MakeNsis) { if (-not (Test-Path -LiteralPath $p)) { throw "not found: $p" } }
New-Item -ItemType Directory -Force $OutDir | Out-Null
if (Test-Path -LiteralPath $WorkDir) { Remove-Item -LiteralPath $WorkDir -Recurse -Force }
New-Item -ItemType Directory -Force $WorkDir | Out-Null

Add-Type -AssemblyName System.Drawing
Add-Type -Path (Join-Path $repo 'scripts\smoke\w14-native-gui.cs') -ReferencedAssemblies System.Drawing

$TestProduct = 'OrkW14InstallerTest'
$TestBundle = 'dev.orkestr.w14installertest'
$TestBinary = 'orkw14-stand-in'
$utf8Bom = New-Object System.Text.UTF8Encoding $true
$utf8 = New-Object System.Text.UTF8Encoding $false

# ── checks + manifest ─────────────────────────────────────────────────────
$checks = New-Object System.Collections.ArrayList
$shots = New-Object System.Collections.ArrayList
function Check([string]$Id, [string]$Label, $Ok, [string]$Detail = '') {
    $ok = [bool]$Ok
    [void]$checks.Add([ordered]@{ id = $Id; label = $Label; ok = $ok; detail = $Detail })
    $tag = if ($ok) { 'PASS' } else { 'FAIL' }
    Write-Host "$tag $Id $Label$(if ($Detail) { " — $Detail" })"
}
function Wait-Until([scriptblock]$Cond, [int]$Ms = 15000, [string]$What = 'condition') {
    $end = [DateTime]::UtcNow.AddMilliseconds($Ms)
    while ($true) {
        $v = & $Cond
        if ($v) { return $v }
        if ([DateTime]::UtcNow -gt $end) { throw "timed out waiting for $What" }
        Start-Sleep -Milliseconds 200
    }
}

# ── expectations: module catalog + template texts ─────────────────────────
$catalog = (Get-Content -Raw -Encoding UTF8 (Join-Path $repo 'packages\protocol\src\generated\moduleCatalog.json') | ConvertFrom-Json).modules
$tsrc = [IO.File]::ReadAllText($template)
$secIds = [ordered]@{}
foreach ($m in [regex]::Matches($tsrc, 'OrkSeedEntry \$\{(SecOrk\w+)\} "(\w+)"')) { $secIds[$m.Groups[1].Value] = $m.Groups[2].Value }
$texts = @{ en = @{}; ru = @{} }
foreach ($m in [regex]::Matches($tsrc, '(?m)^LangString (ork\w+) \$\{LANG_(ENGLISH|RUSSIAN)\} "(.*)"\r?$')) {
    $l = if ($m.Groups[2].Value -eq 'ENGLISH') { 'en' } else { 'ru' }
    $texts[$l][$m.Groups[1].Value] = $m.Groups[3].Value
}
$secOfId = @{}; foreach ($k in $secIds.Keys) { $secOfId[$secIds[$k]] = $k }
function Expected-Name([string]$Lang, [string]$Id) { $texts[$Lang]['orkMod' + $secOfId[$Id].Substring(6)] }
function Expected-Desc([string]$Lang, [string]$Key) { $texts[$Lang]['orkDesc' + $Key] }

# ── test installer build ──────────────────────────────────────────────────
$sandbox = Join-Path $WorkDir 'sandbox'          # stands in for %APPDATA% / %LOCALAPPDATA% in the hooks
function Build-TestInstaller {
    $dir = Join-Path $WorkDir 'build'
    New-Item -ItemType Directory -Force $dir | Out-Null
    $standIn = Join-Path $dir "$TestBinary.exe"
    Copy-Item (Join-Path $env:WINDIR 'System32\whoami.exe') $standIn
    $nsisDir = Split-Path -Parent $Rendered
    $r = [IO.File]::ReadAllText($Rendered)
    $t = $tsrc
    # Hooks: the real file with the user's data folders redirected into the sandbox.
    $hooks = [IO.File]::ReadAllText($hooksSrc)
    $hooks = $hooks.Replace('$LOCALAPPDATA\Orkestr', "$sandbox\localappdata\Orkestr").Replace('$APPDATA\Orkestr', "$sandbox\appdata\Orkestr")
    if ($hooks -match '\$(LOCALAPPDATA|APPDATA)\\') { throw 'hooks still reference the real %APPDATA% / %LOCALAPPDATA%' }
    $hooksFile = Join-Path $dir 'installer-hooks.nsh'
    [IO.File]::WriteAllText($hooksFile, $hooks, $utf8Bom)
    $t = [regex]::Replace($t, '\{\{#if signed_plugins_path\}\}.*?\{\{/if\}\}', '', 'Singleline')
    $t = [regex]::Replace($t, '\{\{#if installer_hooks\}\}\s*!include "\{\{installer_hooks\}\}"\s*\{\{/if\}\}', "!include `"$hooksFile`"", 'Singleline')
    $t = $t.Replace('{{compression}}', 'zlib')
    $t = [regex]::Replace($t, '\{\{#each languages\}\}.*?\{\{/each\}\}', "!insertmacro MUI_LANGUAGE `"English`"`n!insertmacro MUI_LANGUAGE `"Russian`"", 'Singleline')
    $t = [regex]::Replace($t, '\{\{#each language_files\}\}.*?\{\{/each\}\}', "!include `"$nsisDir\English.nsh`"`n!include `"$nsisDir\Russian.nsh`"", 'Singleline')
    do {
        $before = $t
        $t = [regex]::Replace($t, '\{\{#each [^}]*\}\}((?!\{\{#each).)*?\{\{/each\}\}', '', 'Singleline')
    } while ($t -ne $before)
    $override = @{
        MANUFACTURER = $TestProduct; PRODUCTNAME = $TestProduct; BUNDLEID = $TestBundle; MAINBINARYNAME = $TestBinary
        MAINBINARYSRCPATH = $standIn; OUTFILE = (Join-Path $dir 'w14-test-setup.exe'); STARTMENUFOLDER = ''
        INSTALLWEBVIEW2MODE = 'skip'; HOMEPAGE = ''
    }
    foreach ($m in [regex]::Matches($r, '(?m)^!define ([A-Z0-9_]+) "(.*)"\r?$')) {
        $name = $m.Groups[1].Value; $val = $m.Groups[2].Value
        if ($override.ContainsKey($name)) { $val = $override[$name] }
        $t = [regex]::Replace($t, "(?m)^!define $name `"\{\{[^}]*\}\}`"", { param($x) "!define $name `"$val`"" })
    }
    if ($t -match '\{\{') { throw "unrendered handlebars: $([regex]::Match($t, '.{0,40}\{\{.{0,40}').Value)" }
    # No "run after install", no desktop-shortcut checkbox, never any shortcut.
    $t = [regex]::Replace($t, '(?m)^!define MUI_FINISHPAGE_(RUN|SHOWREADME)\b.*$', '')
    $t = [regex]::Replace($t, '(?m)^(Function \.onInit\r?\n)', "`$1  StrCpy `$NoShortcutMode 1`r`n")
    foreach ($name in 'MANUFACTURER', 'PRODUCTNAME', 'BUNDLEID', 'MAINBINARYNAME') {
        if ($t -notmatch "(?m)^!define $name `"$([regex]::Escape($override[$name]))`"") { throw "test identity not applied: $name" }
    }
    $script = Join-Path $dir 'installer.nsi'
    [IO.File]::WriteAllText($script, $t, $utf8Bom)
    foreach ($f in 'utils.nsh', 'FileAssociation.nsh') { Copy-Item (Join-Path $nsisDir $f) $dir }
    Push-Location $dir
    try { $out = & $MakeNsis /V2 $script 2>&1; $code = $LASTEXITCODE } finally { Pop-Location }
    if ($code -ne 0) { $out | Select-Object -Last 30 | Out-Host; throw "makensis failed ($code)" }
    return (Join-Path $dir 'w14-test-setup.exe')
}

# ── installer automation ──────────────────────────────────────────────────
$BS_TYPEMASK = 0xF
function Top-Windows([int]$ProcId) { @([W14Gui]::TopWindows($ProcId) | Where-Object { $_.Visible }) }
function Find-Dialogs([int]$ProcId) {
    $tops = Top-Windows $ProcId | Where-Object { $_.Cls -eq '#32770' }
    $lang = $null; $main = $null
    foreach ($w in $tops) {
        $kids = [W14Gui]::Children($w.Hwnd)
        if ($kids | Where-Object { $_.Cls -eq 'ComboBox' -and $_.Visible -and $_.Parent -eq $w.Hwnd }) { $lang = $w }
        elseif ($kids | Where-Object { $_.Id -eq 2 -and $_.Cls -eq 'Button' }) { $main = $w }
    }
    [pscustomobject]@{ Lang = $lang; Main = $main }
}
function Page-Of($Main) {
    $kids = @([W14Gui]::Children($Main.Hwnd))
    $page = $kids | Where-Object { $_.Cls -eq '#32770' -and $_.Parent -eq $Main.Hwnd -and $_.Visible } | Select-Object -First 1
    $vis = @($kids | Where-Object { $_.Visible })
    $kind = 'other'
    if ($vis | Where-Object { $_.Cls -eq 'SysTreeView32' }) { $kind = 'components' }
    elseif ($vis | Where-Object { $_.Cls -eq 'msctls_progress32' }) { $kind = 'instfiles' }
    elseif ($vis | Where-Object { $_.Cls -eq 'Edit' -and $_.Id -eq 1019 }) { $kind = 'directory' }
    elseif ($vis | Where-Object { $_.Cls -eq 'Button' -and (($_.Style -band $BS_TYPEMASK) -eq 9) }) { $kind = 'reinstall' }
    elseif ($vis | Where-Object { $_.Id -eq 1201 }) { $kind = 'welcome-or-finish' }
    [pscustomobject]@{ Kind = $kind; Page = $page; Kids = $kids }
}
function Click([object]$Main, [int]$Id) {
    $btn = [W14Gui]::Children($Main.Hwnd) | Where-Object { $_.Id -eq $Id -and $_.Cls -eq 'Button' -and $_.Parent -eq $Main.Hwnd } | Select-Object -First 1
    if (-not $btn) { throw "button $Id not found" }
    Wait-Until { [W14Gui]::Children($Main.Hwnd) | Where-Object { $_.Hwnd -eq $btn.Hwnd -and $_.Enabled } } 120000 "button $Id enabled" | Out-Null
    [void][W14Gui]::Command($Main.Hwnd, $Id, $btn.Hwnd)
}
function Next-Page($Main, $Prev) {
    Click $Main 1
    Wait-Until { $p = Page-Of $Main; if ($p.Page -and $p.Page.Hwnd -ne $Prev.Page.Hwnd) { $p } } 30000 'next page'
}
$safeReinstall = @('Add/Reinstall components', 'Do not uninstall', 'Добавить/Переустановить компоненты', 'Не удалять')
function Shot($Hwnd, [string]$Name, [string]$Note) {
    $file = Join-Path $OutDir "$Name.png"
    $lit = [W14Gui]::Capture($Hwnd, $file, 0)
    if ($lit -lt 0.2) { $lit = [W14Gui]::Capture($Hwnd, $file, 2) }
    [void]$shots.Add([ordered]@{ name = $Name; file = $file; note = $Note; litShare = [math]::Round($lit, 2) })
    Write-Host "shot $file ($([math]::Round($lit * 100))% non-black)"
}

<# Starts an installer and walks it to the components page. Returns @{ Pid; Main; Page; LangDialog }. #>
function Open-ComponentsPage([string]$Exe, [string]$Lang, [string]$Args = '', [string]$Dir = '') {
    $procId = [W14Gui]::Launch("`"$Exe`" $Args".Trim(), (Split-Path -Parent $Exe))
    $first = Wait-Until { $d = Find-Dialogs $procId; if ($d.Lang -or $d.Main) { $d } } 30000 'installer window'
    $langShown = $false
    if ($first.Lang) {
        $langShown = $true
        $combo = [W14Gui]::Children($first.Lang.Hwnd) | Where-Object { $_.Cls -eq 'ComboBox' } | Select-Object -First 1
        $items = [W14Gui]::ComboItems($combo.Hwnd)
        $want = if ($Lang -eq 'ru') { 'Русский' } else { 'English' }
        $idx = [array]::IndexOf($items, $want)
        if ($idx -lt 0) { throw "language $want not offered: $($items -join ', ')" }
        [void][W14Gui]::ComboSelect($combo.Hwnd, $idx)
        [void][W14Gui]::Command($first.Lang.Hwnd, 1, [IntPtr]::Zero)
    }
    $main = (Wait-Until { (Find-Dialogs $procId).Main } 30000 'installer main window')
    $page = Wait-Until { $p = Page-Of $main; if ($p.Page) { $p } } 30000 'first page'
    for ($i = 0; $i -lt 8 -and $page.Kind -ne 'components'; $i++) {
        switch ($page.Kind) {
            'reinstall' {
                $radios = @($page.Kids | Where-Object { $_.Visible -and $_.Cls -eq 'Button' -and (($_.Style -band $BS_TYPEMASK) -eq 9) })
                $safe = $radios | Where-Object { $safeReinstall -contains $_.Text } | Select-Object -First 1
                Write-Host "reinstall page: $(($radios | ForEach-Object { $_.Text }) -join ' / ')"
                if (-not $safe) { Click $main 2; throw "reinstall page without a safe choice ($(($radios | ForEach-Object Text) -join ' / ')) — cancelled" }
                foreach ($r in $radios) { [W14Gui]::SetCheck($r.Hwnd, ($r.Hwnd -eq $safe.Hwnd)) }
                if ([W14Gui]::GetCheck($safe.Hwnd) -ne 1) { Click $main 2; throw 'could not select the safe reinstall choice — cancelled' }
            }
            'directory' {
                if ($Dir) { $edit = $page.Kids | Where-Object { $_.Id -eq 1019 -and $_.Cls -eq 'Edit' } | Select-Object -First 1; [void][W14Gui]::SetText($edit.Hwnd, $Dir) }
            }
            'instfiles' { throw 'reached the installation page before the components page' }
        }
        $page = Next-Page $main $page
    }
    if ($page.Kind -ne 'components') { Click $main 2; throw "components page not reached (last page: $($page.Kind))" }
    [pscustomobject]@{ Pid = $procId; Main = $main; Page = $page; LangDialog = $langShown }
}

function Tree-Of($Ctx) { ($Ctx.Page.Kids | Where-Object { $_.Cls -eq 'SysTreeView32' } | Select-Object -First 1) }
function Items-Of($Ctx) { @([W14Gui]::TreeItems((Tree-Of $Ctx).Hwnd, $Ctx.Pid)) }
function Description-Of($Ctx) {
    $d = [W14Gui]::Children($Ctx.Page.Page.Hwnd) | Where-Object { $_.Id -eq 1043 } | Select-Object -First 1
    if ($d) { $d.Text } else { $null }
}
<# Selection by module id (+ "core", "group") from the tree, given the checked state image. #>
function Selection($Ctx, [int]$OnImage) {
    $items = Items-Of $Ctx
    $sel = [ordered]@{}
    $i = 0
    foreach ($id in $secIds.Values) { $sel[$id] = ($items[2 + $i].StateImage -eq $OnImage); $i++ }
    $sel
}
function Toggle($Ctx, [string]$Id) {
    $items = Items-Of $Ctx
    $idx = if ($Id -eq 'core') { 0 } elseif ($Id -eq 'group') { 1 } else { 2 + [array]::IndexOf(@($secIds.Values), $Id) }
    $tree = Tree-Of $Ctx
    [W14Gui]::TreeSelect($tree.Hwnd, $items[$idx].Handle)
    [W14Gui]::TreeToggleSelected($tree.Hwnd)
    Start-Sleep -Milliseconds 150
}
function Fmt($Sel) { ($Sel.Keys | Where-Object { $Sel[$_] }) -join ',' }

<# The shared inspection of a components page. $Tag = I1/I2/I3. #>
function Inspect-ComponentsPage($Ctx, [string]$Lang, [string]$Tag, [string]$ShotName, [bool]$Cascade) {
    $L = $texts[$Lang]
    $title = ([W14Gui]::Children($Ctx.Main.Hwnd) | Where-Object { $_.Id -eq 1037 } | Select-Object -First 1).Text
    $sub = ([W14Gui]::Children($Ctx.Main.Hwnd) | Where-Object { $_.Id -eq 1038 } | Select-Object -First 1).Text
    Check $Tag "[$Lang] header = `"$($L.orkModulesTitle)`" / subtitle" ($title -eq $L.orkModulesTitle -and $sub -eq $L.orkModulesSubtitle) "$title | $sub"
    $pageTexts = @($Ctx.Page.Kids | Where-Object { $_.Visible -and $_.Cls -eq 'Static' -and $_.Text } | ForEach-Object { $_.Text })
    Check $Tag "[$Lang] intro + list label texts on the page" (($pageTexts -contains $L.orkModulesTop) -and ($pageTexts -contains $L.orkModulesList)) ($pageTexts -join ' | ')
    $combo = $Ctx.Page.Kids | Where-Object { $_.Cls -eq 'ComboBox' -and $_.Visible }
    Check $Tag "[$Lang] no install-type combo box" (-not $combo)

    $items = Items-Of $Ctx
    $tree = Tree-Of $Ctx
    $names = @($items | ForEach-Object { $_.Text })
    $want = @($L.orkModCore, $L.orkModGroup) + @($secIds.Values | ForEach-Object { Expected-Name $Lang $_ })
    Check $Tag "[$Lang] tree = core + group + 17 modules, catalog order, translated" (($names -join '|') -ceq ($want -join '|')) ($names -join ', ')
    Check $Tag "[$Lang] modules nested under the expanded group" (($items | Select-Object -Skip 2 | Where-Object { $_.Level -ne 1 }).Count -eq 0 -and $items[1].Expanded) "levels: $(($items | ForEach-Object Level) -join '')"
    $width = [W14Gui]::ClientWidth($tree.Hwnd)
    $clipped = @($items | Where-Object { $_.TextRight -gt $width } | ForEach-Object { $_.Text })
    $hscroll = (([W14Gui]::Children($Ctx.Page.Page.Hwnd) | Where-Object { $_.Hwnd -eq $tree.Hwnd }).Style -band 0x00100000) -ne 0
    Check $Tag "[$Lang] every entry fits the tree width (no clipping / horizontal scroll)" ($clipped.Count -eq 0 -and -not $hscroll) "width $width; clipped: $($clipped -join ', ')"
    # Layout: tree, its label and the description box inside the page, nothing overlapping.
    $pg = $Ctx.Page.Page
    $byId = @{}; foreach ($k in [W14Gui]::Children($pg.Hwnd)) { if ($k.Visible) { $byId[$k.Id] = $k } }
    $inside = { param($c) $c -and $c.X -ge $pg.X -and $c.Y -ge $pg.Y -and ($c.X + $c.W) -le ($pg.X + $pg.W) -and ($c.Y + $c.H) -le ($pg.Y + $pg.H) }
    $overlap = { param($a, $b) $a -and $b -and $a.X -lt ($b.X + $b.W) -and $b.X -lt ($a.X + $a.W) -and $a.Y -lt ($b.Y + $b.H) -and $b.Y -lt ($a.Y + $a.H) }
    $rect = { param($c) if ($c) { "$($c.X - $pg.X),$($c.Y - $pg.Y) $($c.W)x$($c.H)" } else { 'hidden' } }
    $layoutOk = (& $inside $byId[1032]) -and (& $inside $byId[1042]) -and (& $inside $byId[1022]) -and -not (& $overlap $byId[1032] $byId[1042]) -and -not (& $overlap $byId[1032] $byId[1022]) -and -not (& $overlap $byId[1032] $byId[1006])
    Check $Tag "[$Lang] tree, list label and description box inside the page, not overlapping" $layoutOk "page $($pg.W)x$($pg.H); tree $(& $rect $byId[1032]); label $(& $rect $byId[1022]); desc $(& $rect $byId[1042]); intro $(& $rect $byId[1006]); space $(& $rect $byId[1023])"

    # State images: catalog default-on modules share one image, default-off another.
    $defaults = [ordered]@{}; foreach ($id in $secIds.Values) { $defaults[$id] = [bool](($catalog | Where-Object { $_.id -eq $id }).defaultEnabled) }
    $ids = @($secIds.Values); $onAll = @(); $offAll = @()
    for ($i = 0; $i -lt $ids.Count; $i++) { if ($defaults[$ids[$i]]) { $onAll += $items[2 + $i].StateImage } else { $offAll += $items[2 + $i].StateImage } }
    $onImg = @($onAll | Sort-Object -Unique)
    $offImg = @($offAll | Sort-Object -Unique)
    $on = if ($onImg.Count -eq 1) { $onImg[0] } else { -1 }
    Check $Tag "[$Lang] defaults = catalog (off: $((($defaults.Keys | Where-Object { -not $defaults[$_] }) -join ',')))" ($onImg.Count -eq 1 -and $offImg.Count -eq 1 -and $onImg[0] -ne $offImg[0]) "on image $($onImg -join '/'), off image $($offImg -join '/'), core $($items[0].StateImage), group $($items[1].StateImage)"
    Check $Tag "[$Lang] core entry is checked and read-only-styled, group partly checked" ($items[0].StateImage -ne $on -and $items[0].StateImage -gt 0 -and $items[1].StateImage -ne $on -and $items[1].StateImage -gt 0) "core $($items[0].StateImage), group $($items[1].StateImage), on $on"

    # Descriptions on selection.
    $bad = @()
    $keys = @('Core', 'Group') + @($secIds.Keys | ForEach-Object { $_.Substring(6) })
    # The core entry is selected when the page opens: visit it last so its selection changes too.
    foreach ($i in @(1..($items.Count - 1)) + 0) {
        [W14Gui]::TreeSelect($tree.Hwnd, $items[$i].Handle)
        Start-Sleep -Milliseconds 60
        $d = Description-Of $Ctx
        if ($d -ne (Expected-Desc $Lang $keys[$i])) { $bad += "$($keys[$i])='$d'" }
    }
    Check $Tag "[$Lang] description shown for every entry (on selection)" ($bad.Count -eq 0) ($bad -join '; ')
    [W14Gui]::TreeSelect($tree.Hwnd, $items[2 + [array]::IndexOf(@($secIds.Values), 'sync')].Handle)
    Start-Sleep -Milliseconds 300
    Shot $Ctx.Main.Hwnd $ShotName "Installer modules page ($Lang), catalog defaults, description of Sync"

    if (-not $Cascade -or $on -lt 0) { return $on }
    $s = Selection $Ctx $on
    Toggle $Ctx 'core'
    Check $Tag "[$Lang] core cannot be unticked" ((Items-Of $Ctx)[0].StateImage -eq $items[0].StateImage)
    Toggle $Ctx 'cluster'; $s = Selection $Ctx $on
    Check $Tag "[$Lang] tick Cluster ⇒ Remote access ticked, Sync untouched" ($s.cluster -and $s.remote -and -not $s.sync) (Fmt $s)
    Toggle $Ctx 'sync'; $s = Selection $Ctx $on
    Check $Tag "[$Lang] tick Sync (Remote already on)" ($s.sync -and $s.remote -and $s.cluster) (Fmt $s)
    Toggle $Ctx 'remote'; $s = Selection $Ctx $on
    Check $Tag "[$Lang] untick Remote access ⇒ Sync and Cluster unticked" (-not $s.remote -and -not $s.sync -and -not $s.cluster) (Fmt $s)
    Toggle $Ctx 'sync'; $s = Selection $Ctx $on
    Check $Tag "[$Lang] tick Sync ⇒ Remote access ticked, Cluster stays off" ($s.sync -and $s.remote -and -not $s.cluster) (Fmt $s)
    Toggle $Ctx 'plugins'; $s = Selection $Ctx $on
    Check $Tag "[$Lang] untick Plugins ⇒ Marketplace unticked" (-not $s.plugins -and -not $s.marketplace) (Fmt $s)
    Toggle $Ctx 'marketplace'; $s = Selection $Ctx $on
    Check $Tag "[$Lang] tick Marketplace ⇒ Plugins ticked" ($s.plugins -and $s.marketplace) (Fmt $s)
    Toggle $Ctx 'marketplace'; $s = Selection $Ctx $on
    Check $Tag "[$Lang] untick Marketplace keeps Plugins" ($s.plugins -and -not $s.marketplace) (Fmt $s)
    Toggle $Ctx 'monitor'; $s = Selection $Ctx $on
    Check $Tag "[$Lang] untick Monitoring keeps Detective (soft dependency)" (-not $s.monitor -and $s.detective) (Fmt $s)
    # The group checkbox (all on / all off) and the cascade afterwards.
    $before = Fmt $s
    for ($k = 0; $k -lt 3; $k++) {
        Toggle $Ctx 'group'; $s = Selection $Ctx $on
        if (-not ($s.Values -contains $true)) { break }
    }
    Check $Tag "[$Lang] group checkbox unticks every module" (-not ($s.Values -contains $true)) "from $before"
    Toggle $Ctx 'cluster'; $s = Selection $Ctx $on
    Check $Tag "[$Lang] after the group toggle: tick Cluster ⇒ Remote access ticked" ($s.cluster -and $s.remote -and -not $s.sync) (Fmt $s)
    Toggle $Ctx 'remote'; $s = Selection $Ctx $on
    Check $Tag "[$Lang] after the group toggle: untick Remote ⇒ Cluster unticked" (-not $s.cluster -and -not $s.remote) (Fmt $s)
    return $on
}

function Close-Installer($Ctx) {
    if ([W14Gui]::Wait($Ctx.Pid, 0)) { return }
    Click $Ctx.Main 2
    if (-not [W14Gui]::Wait($Ctx.Pid, 15000)) { [W14Gui]::Kill($Ctx.Pid) }
}

function Read-Seed([string]$Dir) {
    $f = Join-Path $Dir 'modules.default.json'
    if (-not (Test-Path -LiteralPath $f)) { return $null }
    $j = Get-Content -Raw -LiteralPath $f | ConvertFrom-Json
    $o = [ordered]@{}; foreach ($p in $j.enabled.PSObject.Properties) { $o[$p.Name] = [bool]$p.Value }
    [pscustomobject]@{ Version = $j.version; Enabled = $o }
}

$uninstKey = "HKCU:\Software\Microsoft\Windows\CurrentVersion\Uninstall\$TestProduct"
$manuKey = "HKCU:\Software\$TestProduct"
$appPids = @()
$exitCode = 0
try {
    if (-not $VisibleDesktop) { [W14Gui]::UseDesktop("orkw14-" + [Guid]::NewGuid().ToString('N').Substring(0, 8)); Write-Host "private desktop: $([W14Gui]::DesktopName)" }
    if ((Test-Path $uninstKey) -or (Test-Path $manuKey)) { throw "leftover test registry keys from an earlier run: $uninstKey / $manuKey — remove them first" }
    $setup = Build-TestInstaller
    Write-Host "test installer: $setup"

    # ── I1 / I2 ────────────────────────────────────────────────────────
    $onImage = -1
    foreach ($lang in 'en', 'ru') {
        $tag = if ($lang -eq 'en') { 'I1' } else { 'I2' }
        $ctx = Open-ComponentsPage $setup $lang
        try {
            Check $tag "[$lang] language dialog offered English + Русский and the page appears after welcome + folder pages" $ctx.LangDialog
            $onImage = Inspect-ComponentsPage $ctx $lang $tag "installer-modules-page-$lang" $true
        } finally { Close-Installer $ctx }
        Check $tag "[$lang] Cancel closes the installer (nothing installed)" ((-not (Test-Path $uninstKey)) -and [W14Gui]::Wait($ctx.Pid, 0))
    }

    # ── I3: the real release installer (walk + cancel only) ────────────
    if ($RealInstaller) {
        $real = (Resolve-Path -LiteralPath $RealInstaller).Path
        try {
            $ctx = Open-ComponentsPage $real 'en'
            try {
                $title = ([W14Gui]::Children($ctx.Main.Hwnd) | Where-Object { $_.Id -eq 1037 } | Select-Object -First 1).Text
                $lang = if ($title -eq $texts.ru.orkModulesTitle) { 'ru' } else { 'en' }
                Inspect-ComponentsPage $ctx $lang 'I3' "installer-modules-page-release-$lang" $true | Out-Null
            } finally { Close-Installer $ctx }
            Check 'I3' 'release installer cancelled from the components page' ([W14Gui]::Wait($ctx.Pid, 0))
        } catch { Check 'I3' 'release installer reaches the components page' $false $_.Exception.Message }
    }

    if ($PagesOnly) { return }
    # ── I4: interactive install with a custom selection ─────────────────
    New-Item -ItemType Directory -Force "$sandbox\localappdata\Orkestr\Orkestr\cache", "$sandbox\appdata\Orkestr\Orkestr\config" | Out-Null
    Set-Content "$sandbox\localappdata\Orkestr\Orkestr\cache\x.bin" 'cache'
    Set-Content "$sandbox\appdata\Orkestr\Orkestr\config\keep.txt" 'data'
    $guiDir = Join-Path $WorkDir 'inst-gui'
    $ctx = Open-ComponentsPage $setup 'en' '' $guiDir
    try {
        Toggle $ctx 'voice'; Toggle $ctx 'cluster'; Toggle $ctx 'benchmarks'
        $chosen = Selection $ctx $onImage
        Shot $ctx.Main.Hwnd 'installer-modules-page-custom-en' 'Custom selection before installing (voice off, cluster ⇒ remote, benchmarks off)'
        $page = Next-Page $ctx.Main $ctx.Page
        Check 'I4' 'Next from the modules page goes to the installation page' ($page.Kind -eq 'instfiles') $page.Kind
        Wait-Until { (Page-Of $ctx.Main).Kids | Where-Object { $_.Id -eq 1 -and $_.Parent -eq $ctx.Main.Hwnd -and $_.Enabled } } 120000 'installation finished' | Out-Null
        Shot $ctx.Main.Hwnd 'installer-installed-en' 'Installation page after installing the test build'
        $page = Next-Page $ctx.Main (Page-Of $ctx.Main)
        Click $ctx.Main 1
        Check 'I4' 'installer finishes and exits' ([W14Gui]::Wait($ctx.Pid, 30000)) "exit $([W14Gui]::ExitCode($ctx.Pid))"
    } finally { Close-Installer $ctx }
    $seed = Read-Seed $guiDir
    $expect = [ordered]@{}; foreach ($id in $secIds.Values) { $expect[$id] = [bool](($catalog | Where-Object { $_.id -eq $id }).defaultEnabled) }
    $expect.voice = $false; $expect.cluster = $true; $expect.remote = $true; $expect.benchmarks = $false
    Check 'I4' 'page selection before install = voice off, cluster + remote on, benchmarks off' ((Fmt $chosen) -eq (Fmt $expect)) (Fmt $chosen)
    Check 'I4' 'modules.default.json written with exactly the chosen set' ($seed -and $seed.Version -eq 1 -and $seed.Enabled.Count -eq 17 -and (Fmt $seed.Enabled) -eq (Fmt $expect)) $(if ($seed) { "v$($seed.Version): $(Fmt $seed.Enabled)" } else { 'missing' })
    Check 'I4' 'uninstall key written under the test identity only' ((Get-ItemProperty $uninstKey -ErrorAction SilentlyContinue).DisplayName -eq $TestProduct)

    # ── I5: silent install = catalog defaults ─────────────────────────
    $silentDir = Join-Path $WorkDir 'inst-silent'
    $p = [W14Gui]::Launch("`"$setup`" /S /D=$silentDir", (Split-Path -Parent $setup))
    Check 'I5' 'silent install exits 0' ([W14Gui]::Wait($p, 120000) -and [W14Gui]::ExitCode($p) -eq 0) "exit $([W14Gui]::ExitCode($p))"
    $seed2 = Read-Seed $silentDir
    $defaults = [ordered]@{}; foreach ($id in $secIds.Values) { $defaults[$id] = [bool](($catalog | Where-Object { $_.id -eq $id }).defaultEnabled) }
    Check 'I5' 'silent install writes the catalog defaults' ($seed2 -and (Fmt $seed2.Enabled) -eq (Fmt $defaults)) $(if ($seed2) { Fmt $seed2.Enabled } else { 'missing' })

    # ── I6: the app seeds modules.json from the installer file ─────────
    if (Test-Path -LiteralPath $DesktopExe) {
        $appExe = Join-Path $guiDir 'orkestr-desktop.exe'
        Copy-Item -LiteralPath $DesktopExe $appExe
        $home6 = Join-Path $WorkDir 'app-home'
        New-Item -ItemType Directory -Force $home6 | Out-Null
        $envSet = @{
            ORKESTR_HOME = $home6; ORKESTR_ALLOW_SECOND_INSTANCE = '1'; ORKESTR_SECRET_BACKEND = 'vault-file'
            ORKESTR_COMPUTER_BACKEND = 'mock'; WEBVIEW2_USER_DATA_FOLDER = (Join-Path $WorkDir 'app-wv2'); CODEX_HOME = (Join-Path $WorkDir 'codex-home')
        }
        $saved = @{}; foreach ($k in $envSet.Keys) { $saved[$k] = [Environment]::GetEnvironmentVariable($k); [Environment]::SetEnvironmentVariable($k, $envSet[$k]) }
        try { $appPid = [W14Gui]::Launch("`"$appExe`"", $guiDir); $appPids += $appPid }
        finally { foreach ($k in $saved.Keys) { [Environment]::SetEnvironmentVariable($k, $saved[$k]) } }
        try {
            Wait-Until { Test-Path (Join-Path $home6 'core.json') } 120000 'core.json' | Out-Null
            $mj = Wait-Until { Get-ChildItem -LiteralPath $home6 -Recurse -Filter 'modules.json' -ErrorAction SilentlyContinue | Select-Object -First 1 } 30000 'modules.json'
            $j = Get-Content -Raw -LiteralPath $mj.FullName | ConvertFrom-Json
            $got = [ordered]@{}; foreach ($id in $secIds.Values) { $got[$id] = [bool]$j.enabled.$id }
            Check 'I6' 'first start of the app copies modules.default.json to modules.json' ((Fmt $got) -eq (Fmt $expect)) "$($mj.FullName): $(Fmt $got)"
        } catch { Check 'I6' 'first start of the app copies modules.default.json to modules.json' $false $_.Exception.Message }
        finally {
            & taskkill.exe /T /F /PID $appPid 2>&1 | Out-Null
            [W14Gui]::Kill($appPid)
            Start-Sleep -Seconds 2
            Remove-Item -LiteralPath $appExe -Force -ErrorAction SilentlyContinue
        }
    } else { Write-Host "skip I6: $DesktopExe not found" }

    # ── I7: uninstall ─────────────────────────────────────────────────
    foreach ($d in $guiDir, $silentDir) {
        $u = Join-Path $d 'uninstall.exe'
        if (-not (Test-Path -LiteralPath $u)) { Check 'I7' "uninstaller present in $d" $false; continue }
        $p = [W14Gui]::Launch("`"$u`" /S", $WorkDir)
        [void][W14Gui]::Wait($p, 60000)
        $gone = $false
        try { $gone = [bool](Wait-Until { -not (Test-Path -LiteralPath $d) } 60000 "$d removed") } catch { }
        $left = if (Test-Path -LiteralPath $d) { (Get-ChildItem -LiteralPath $d -Recurse | ForEach-Object Name) -join ', ' } else { '' }
        Check 'I7' "silent uninstall removes $(Split-Path -Leaf $d) completely (incl. modules.default.json)" $gone $left
    }
    Start-Sleep -Seconds 2
    Check 'I7' 'uninstall key removed' (-not (Test-Path $uninstKey))
    Check 'I7' 'hooks: (redirected) cache folder removed, app data kept' ((-not (Test-Path "$sandbox\localappdata\Orkestr\Orkestr\cache")) -and (Test-Path "$sandbox\appdata\Orkestr\Orkestr\config\keep.txt"))
    $lnks = @("$env:APPDATA\Microsoft\Windows\Start Menu\Programs\$TestProduct.lnk", "$env:USERPROFILE\Desktop\$TestProduct.lnk", "$([Environment]::GetFolderPath('Desktop'))\$TestProduct.lnk") | Where-Object { Test-Path -LiteralPath $_ }
    Check 'I7' 'no shortcuts were created' ($lnks.Count -eq 0) ($lnks -join ', ')
    $manuLeft = if (Test-Path $manuKey) { (Get-ChildItem $manuKey -Recurse | ForEach-Object Name) + @((Get-Item "$manuKey\$TestProduct" -ErrorAction SilentlyContinue).Property) -join ', ' } else { '' }
    Check 'I7' "only Tauri's HKCU\Software\<manufacturer>\<product> (install location + installer language) is left" (-not (Test-Path $manuKey) -or ((Get-ChildItem $manuKey | Measure-Object).Count -eq 1)) $manuLeft
} catch {
    $exitCode = 1
    Write-Host "ERROR: $($_.Exception.Message)"
    Write-Host $_.ScriptStackTrace
    Check 'X' 'script completed' $false $_.Exception.Message
} finally {
    foreach ($procId in [W14Gui]::OwnPids()) { if (-not [W14Gui]::Wait($procId, 0)) { & taskkill.exe /T /F /PID $procId 2>&1 | Out-Null; [W14Gui]::Kill($procId) } }
    if (Test-Path $manuKey) { Remove-Item $manuKey -Recurse -Force }
    if (Test-Path $uninstKey) { Remove-Item $uninstKey -Recurse -Force }
    Start-Sleep -Seconds 1
    [W14Gui]::ReleaseDesktop()
    Remove-Item -LiteralPath $WorkDir -Recurse -Force -ErrorAction SilentlyContinue
    $manifest = [ordered]@{
        script = 'scripts/smoke/w14-installer-modules.ps1'; date = (Get-Date).ToString('s'); desktop = $(if ($VisibleDesktop) { 'user' } else { 'private' })
        passed = @($checks | Where-Object { $_.ok }).Count; failed = @($checks | Where-Object { -not $_.ok }).Count
        checks = $checks; screenshots = $shots
    }
    [IO.File]::WriteAllText((Join-Path $OutDir 'installer-manifest.json'), ($manifest | ConvertTo-Json -Depth 6), $utf8)
    Write-Host "manifest: $(Join-Path $OutDir 'installer-manifest.json') — $($manifest.passed) passed, $($manifest.failed) failed"
    if ($exitCode -ne 0 -or $manifest.failed -gt 0) { exit 1 }
}
