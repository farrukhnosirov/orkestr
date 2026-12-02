<#
.SYNOPSIS
  Builds the signed Orkestr Android release APK for real phones (arm64-v8a).

.DESCRIPTION
  1. Version: apps/mobile/app.json `expo.version` (+ package.json); -Version X.Y.Z
     sets both first. The Android versionCode follows from it (X*10000+Y*100+Z,
     apps/mobile/app.config.js).
  2. `expo prebuild -p android` (apps/mobile/android is generated and
     git-ignored; the release signing comes from
     apps/mobile/plugins/withAndroidReleaseSigning.js) when the folder is
     missing or out of date (versionName/versionCode/signing block), or with
     -Prebuild. Prebuild recreates the folder, so the next Gradle build is cold.
  3. `gradlew assembleRelease -PreactNativeArchitectures=<abi>
     -PorkestrRequireReleaseSigning=true`: embedded Hermes JS bundle, R8 as
     configured in gradle.properties, and the build FAILS without the release key.
  4. Verifies the APK with apksigner (v2/v3 schemes, the expected certificate
     when -ExpectedCertSha256 is given) and aapt2 (package, versionName/Code).
  5. Copies it to dist-release\<version>\Orkestr_<version>_<abi-short>.apk and
     writes <apk>.sha256 + appends SHA256SUMS.txt.

  The key never lives in the repository:
    ORKESTR_ANDROID_SIGNING_PROPERTIES, else
    %USERPROFILE%\.orkestr-tools\keys\orkestr-android-release.properties
    (storeFile, storePassword, keyAlias, keyPassword).

.EXAMPLE
  powershell -ExecutionPolicy Bypass -File scripts\release\build-android.ps1 -Version 2.1.0
  powershell -ExecutionPolicy Bypass -File scripts\release\build-android.ps1 -Abi x86_64 -OutDir $env:TEMP\apk   # emulator build
#>
[CmdletBinding()]
param(
  [string]$Version = "",
  [ValidateSet("arm64-v8a", "x86_64", "armeabi-v7a")][string]$Abi = "arm64-v8a",
  [string]$OutDir = "",
  [string]$ExpectedCertSha256 = "",
  [switch]$Prebuild
)

$ErrorActionPreference = "Stop"
$started = Get-Date
$root = (Resolve-Path (Join-Path $PSScriptRoot "..\..")).Path
$mobile = Join-Path $root "apps\mobile"
if (-not $OutDir) { $OutDir = Join-Path $root "dist-release" }

function Step($text) { Write-Host "==> $text" -ForegroundColor Cyan }
function Utf8NoBom($path, $text) { [System.IO.File]::WriteAllText($path, $text, (New-Object System.Text.UTF8Encoding $false)) }
function Run($exe, [string[]]$arguments) {
  & $exe @arguments
  if ($LASTEXITCODE -ne 0) { throw "$exe $($arguments -join ' ') failed with exit code $LASTEXITCODE" }
}

# ── toolchain ─────────────────────────────────────────────────────────────
$sdk = if ($env:ANDROID_HOME) { $env:ANDROID_HOME } elseif ($env:ANDROID_SDK_ROOT) { $env:ANDROID_SDK_ROOT } else { Join-Path $env:LOCALAPPDATA "Android\Sdk" }
if (-not (Test-Path $sdk)) { throw "Android SDK not found ($sdk); set ANDROID_HOME" }
if (-not $env:JAVA_HOME) { throw "JAVA_HOME is not set (JDK 21)" }
$buildTools = Get-ChildItem (Join-Path $sdk "build-tools") -Directory | Sort-Object { [version]($_.Name -replace '[^0-9.].*$', '') } -Descending | Select-Object -First 1
if (-not $buildTools) { throw "no Android build-tools in $sdk" }
$apksigner = Join-Path $buildTools.FullName "apksigner.bat"
$aapt2 = Join-Path $buildTools.FullName "aapt2.exe"

# ── signing key present? (never printed) ──────────────────────────────────
$props = if ($env:ORKESTR_ANDROID_SIGNING_PROPERTIES) { $env:ORKESTR_ANDROID_SIGNING_PROPERTIES } else { Join-Path $env:USERPROFILE ".orkestr-tools\keys\orkestr-android-release.properties" }
if (-not (Test-Path $props) -and -not $env:ORKESTR_ANDROID_STORE_FILE) {
  throw "release signing key not configured: create $props (storeFile, storePassword, keyAlias, keyPassword) - see README > Mobile app (Android) > Release APK"
}

# ── version (app.json expo.version is the mobile version source) ─────────────
$appJson = Join-Path $mobile "app.json"
$appText = [System.IO.File]::ReadAllText($appJson)
$m = [regex]::Match($appText, '"version"\s*:\s*"([^"]+)"')
if (-not $m.Success) { throw "expo.version not found in apps/mobile/app.json" }
$current = $m.Groups[1].Value
if ($Version -and $Version -ne $current) {
  if ($Version -notmatch '^\d+\.\d{1,2}\.\d{1,2}$') { throw "invalid version $Version (X.Y.Z, Y and Z < 100)" }
  Step "Bumping the mobile version $current -> $Version"
  $re = New-Object System.Text.RegularExpressions.Regex '("version"\s*:\s*")[^"]+(")'
  foreach ($f in @("app.json", "package.json")) {
    $p = Join-Path $mobile $f
    Utf8NoBom $p ($re.Replace([System.IO.File]::ReadAllText($p), "`${1}$Version`${2}", 1))
  }
  $current = $Version
}
$ver = $current
$parts = $ver.Split("-")[0].Split(".") | ForEach-Object { [int]$_ }
$versionCode = $parts[0] * 10000 + $parts[1] * 100 + $parts[2]
Step "Orkestr mobile $ver (versionCode $versionCode), ABI $Abi"

# ── prebuild + gradle ────────────────────────────────────────────────────────
Push-Location $mobile
try {
  $gradleFile = Join-Path $mobile "android\app\build.gradle"
  $stale = -not (Test-Path $gradleFile)
  if (-not $stale) {
    $g = [System.IO.File]::ReadAllText($gradleFile)
    $stale = ($g -notmatch "versionCode $versionCode\b") -or ($g -notmatch [regex]::Escape("versionName `"$ver`"")) -or ($g -notmatch "@orkestr/release-signing")
  }
  if ($Prebuild -or $stale) {
    Step "expo prebuild -p android"
    $env:CI = "1"
    Run "npx.cmd" @("expo", "prebuild", "-p", "android", "--no-install")
  }
  Push-Location (Join-Path $mobile "android")
  try {
    Step "gradlew assembleRelease ($Abi)"
    Run ".\gradlew.bat" @("assembleRelease", "-PreactNativeArchitectures=$Abi", "-PorkestrRequireReleaseSigning=true", "--console=plain")
  } finally { Pop-Location }
} finally { Pop-Location }

$apk = Join-Path $mobile "android\app\build\outputs\apk\release\app-release.apk"
if (-not (Test-Path $apk)) { throw "APK not found: $apk" }

# ── verify ─────────────────────────────────────────────────────────────────
Step "apksigner verify"
$verify = & $apksigner verify --verbose --print-certs $apk 2>&1 | Out-String
if ($LASTEXITCODE -ne 0) { throw "apksigner verify failed:`n$verify" }
if ($verify -notmatch 'Verified using v2 scheme \(APK Signature Scheme v2\): true') { throw "APK is not signed with the v2 scheme:`n$verify" }
if ($verify -notmatch 'Verified using v3 scheme \(APK Signature Scheme v3\): true') { throw "APK is not signed with the v3 scheme:`n$verify" }
# "Signer #1 certificate …" (older build-tools) or "V3.0 Signer: certificate …" (37+).
$certSha = ([regex]::Match($verify, 'Signer(?: #1|:) certificate SHA-256 digest:\s*([0-9a-fA-F]+)')).Groups[1].Value.ToLower()
$certDn = ([regex]::Match($verify, 'Signer(?: #1|:) certificate DN:\s*(.+)')).Groups[1].Value.Trim()
if (-not $certSha -or -not $certDn) { throw "could not read the signer certificate from apksigner:`n$verify" }
if ($certDn -match 'Android Debug') { throw "APK is signed with the DEBUG key ($certDn)" }
if ($ExpectedCertSha256 -and $certSha -ne $ExpectedCertSha256.ToLower().Replace(":", "")) { throw "unexpected signer certificate $certSha" }

$badging = & $aapt2 dump badging $apk 2>&1 | Out-String
$pkg = [regex]::Match($badging, "package: name='([^']+)' versionCode='(\d+)' versionName='([^']+)'")
if (-not $pkg.Success) { throw "aapt2 dump badging failed" }
if ($pkg.Groups[1].Value -ne "dev.orkestr.mobile" -or [int]$pkg.Groups[2].Value -ne $versionCode -or $pkg.Groups[3].Value -ne $ver) {
  throw "APK badging mismatch: $($pkg.Value) (expected dev.orkestr.mobile $versionCode $ver)"
}
$abis = ([regex]::Match($badging, "native-code: (.+)")).Groups[1].Value
if ($abis -notmatch [regex]::Escape("'$Abi'") -or ($abis -split "' '").Count -ne 1) { throw "unexpected native code ABIs: $abis" }

# ── output ─────────────────────────────────────────────────────────────────
$short = @{ "arm64-v8a" = "arm64"; "x86_64" = "x86_64"; "armeabi-v7a" = "armv7" }[$Abi]
$dest = Join-Path $OutDir $ver
New-Item -ItemType Directory -Force $dest | Out-Null
$name = "Orkestr_${ver}_${short}.apk"
$out = Join-Path $dest $name
Copy-Item $apk $out -Force
$sha = (Get-FileHash $out -Algorithm SHA256).Hash.ToLower()
Utf8NoBom "$out.sha256" "$sha  $name`n"
$sums = Join-Path $dest "SHA256SUMS.txt"
$lines = @()
if (Test-Path $sums) { $lines = Get-Content $sums | Where-Object { $_ -and $_ -notmatch ([regex]::Escape("  $name") + '$') } }
$lines += "$sha  $name"
Utf8NoBom $sums (($lines -join "`n") + "`n")

$size = (Get-Item $out).Length
Write-Host ""
Write-Host "APK:          $out" -ForegroundColor Green
Write-Host ("Size:         {0:N1} MB" -f ($size / 1MB))
Write-Host "SHA-256:      $sha"
Write-Host "Signer:       $certDn"
Write-Host "Cert SHA-256: $certSha"
Write-Host "Package:      dev.orkestr.mobile $ver (versionCode $versionCode), $Abi"
Write-Host ("Took {0:N0} s" -f ((Get-Date) - $started).TotalSeconds)
