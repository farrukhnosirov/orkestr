<#
.SYNOPSIS
  Fast local checks for what changed: only the touched crates and packages.

.DESCRIPTION
  Collects the changed files (git diff --name-only <Base> + untracked files),
  maps them to workspace crates (crates/<dir>, apps/desktop/src-tauri) and JS
  workspaces (apps/desktop, packages/*), then runs, one cargo command at a time:

    clippy  cargo clippy -j <Jobs> -p <crates> --all-targets -- -D warnings
            (clippy includes `cargo check`, so check is not run twice)
    check   cargo check -j <Jobs> -p <crates> --all-targets   (with -Steps check)
    test    cargo test  -j <Jobs> -p <crates>                 (with -Test)

  and for the front end: `npx vitest related --run <changed files>` in
  apps/desktop (it follows imports into packages/*) plus `npm run typecheck`
  when TypeScript changed.

  -Dependents also checks workspace crates that depend directly on a touched
  crate (e.g. a protocol change also checks core). A change to Cargo.toml,
  Cargo.lock or .cargo/ is workspace-wide: the script says so and checks only
  the crates it can map (use -Package to add more).

  Windows PowerShell 5.1 compatible. Never sets CARGO_TARGET_DIR.

.EXAMPLE
  powershell -File scripts/dev/check.ps1                 # clippy + vitest related + typecheck
  powershell -File scripts/dev/check.ps1 -Test           # + cargo test of the touched crates
  powershell -File scripts/dev/check.ps1 -Steps check -NoFront
  powershell -File scripts/dev/check.ps1 -Base origin/main -Dependents
#>
[CmdletBinding()]
param(
    [string]$Base = 'HEAD',
    [ValidateSet('check', 'clippy')][string[]]$Steps = @('clippy'),
    [switch]$Test,
    [switch]$Dependents,
    [string[]]$Package = @(),
    [int]$Jobs = 6,
    [switch]$NoRust,
    [switch]$NoFront,
    [switch]$DryRun
)
$ErrorActionPreference = 'Stop'
$repo = (git rev-parse --show-toplevel).Trim()
if ($LASTEXITCODE -ne 0) { throw 'not inside a git repository' }
Set-Location $repo

$changed = @(git -c core.safecrlf=false diff --name-only $Base 2>$null) + @(git ls-files --others --exclude-standard 2>$null) |
    Where-Object { $_ } | Sort-Object -Unique
if ($changed.Count -eq 0 -and $Package.Count -eq 0) { Write-Host "nothing changed against $Base"; exit 0 }

# --- crates --------------------------------------------------------------------
function Get-CrateName([string]$Dir) {
    $manifest = Join-Path $repo "$Dir/Cargo.toml"
    if (-not (Test-Path -LiteralPath $manifest)) { return $null }
    foreach ($line in [IO.File]::ReadAllLines($manifest)) {
        if ($line -match '^\s*name\s*=\s*"([^"]+)"') { return $Matches[1] }
    }
    return $null
}

$crates = New-Object System.Collections.Generic.List[string]
foreach ($p in $Package) { if (-not $crates.Contains($p)) { $crates.Add($p) } }
$workspaceWide = $false
$frontFiles = New-Object System.Collections.Generic.List[string]
$tsChanged = $false
foreach ($f in $changed) {
    $dir = $null
    if ($f -match '^(crates/[^/]+)/') { $dir = $Matches[1] }
    elseif ($f -match '^apps/desktop/src-tauri/') { $dir = 'apps/desktop/src-tauri' }
    elseif ($f -match '^(Cargo\.toml|Cargo\.lock|\.cargo/|rust-toolchain)') { $workspaceWide = $true }
    if ($dir) {
        $name = Get-CrateName $dir
        if ($name -and -not $crates.Contains($name)) { $crates.Add($name) }
        continue
    }
    if ($f -match '^(apps/desktop|packages/[^/]+)/' -and $f -notmatch '^apps/desktop/src-tauri/') {
        if (Test-Path -LiteralPath (Join-Path $repo $f)) {
            if ($f -match '\.(ts|tsx|js|jsx|mjs|css|json)$') { $frontFiles.Add($f) }
        }
        if ($f -match '\.(ts|tsx)$') { $tsChanged = $true }
    }
}

if ($Dependents -and $crates.Count -gt 0) {
    $meta = cargo metadata --no-deps --format-version 1 | ConvertFrom-Json
    $seed = @($crates)
    foreach ($pkg in $meta.packages) {
        foreach ($dep in $pkg.dependencies) {
            if ($seed -contains $dep.name -and -not $crates.Contains($pkg.name)) { $crates.Add($pkg.name) }
        }
    }
}

Write-Host "changed files : $($changed.Count) (against $Base)"
Write-Host "crates        : $(if ($crates.Count) { $crates -join ', ' } else { '-' })"
Write-Host "front files   : $($frontFiles.Count)"
if ($workspaceWide) { Write-Warning 'Cargo.toml / Cargo.lock / .cargo changed: this is workspace-wide; only the mapped crates are checked.' }

$failed = New-Object System.Collections.Generic.List[string]
function Invoke-Step([string]$Title, [string]$Exe, [string[]]$Arguments, [string]$Dir = $repo) {
    Write-Host ""
    Write-Host "==> $Title" -ForegroundColor Cyan
    Write-Host "    $Exe $($Arguments -join ' ')"
    if ($DryRun) { return }
    $sw = [Diagnostics.Stopwatch]::StartNew()
    Push-Location $Dir
    try { & $Exe @Arguments; $code = $LASTEXITCODE } finally { Pop-Location }
    $status = if ($code -eq 0) { 'ok' } else { "FAILED ($code)" }
    Write-Host ("    {0} in {1:N1} s" -f $status, $sw.Elapsed.TotalSeconds)
    if ($code -ne 0) { $failed.Add($Title) }
}

# --- Rust: strictly one cargo command at a time ----------------------------------
if (-not $NoRust -and $crates.Count -gt 0) {
    $pkgArgs = @(); foreach ($c in $crates) { $pkgArgs += @('-p', $c) }
    if ($Steps -contains 'check') {
        Invoke-Step 'cargo check' 'cargo' (@('check', '-j', "$Jobs") + $pkgArgs + @('--all-targets'))
    }
    if ($Steps -contains 'clippy') {
        Invoke-Step 'cargo clippy' 'cargo' (@('clippy', '-j', "$Jobs") + $pkgArgs + @('--all-targets', '--', '-D', 'warnings'))
    }
    if ($Test) {
        Invoke-Step 'cargo test' 'cargo' (@('test', '-j', "$Jobs") + $pkgArgs)
    }
}

# --- Front end -------------------------------------------------------------------
if (-not $NoFront) {
    $desktop = Join-Path $repo 'apps/desktop'
    if ($tsChanged) { Invoke-Step 'typecheck (apps/desktop)' 'npm.cmd' @('run', 'typecheck') $desktop }
    if ($frontFiles.Count -gt 0) {
        $abs = @($frontFiles | ForEach-Object { (Join-Path $repo $_) -replace '\\', '/' })
        Invoke-Step 'vitest related (apps/desktop)' 'npx.cmd' (@('vitest', 'related', '--run', '--passWithNoTests') + $abs) $desktop
    }
}

Write-Host ""
if ($failed.Count -gt 0) { Write-Host "failed: $($failed -join ', ')" -ForegroundColor Red; exit 1 }
Write-Host 'all checks passed' -ForegroundColor Green
