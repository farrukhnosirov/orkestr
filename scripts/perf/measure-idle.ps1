<#
.SYNOPSIS
  Measures the idle footprint of a headless Orkestr core (orkestrd).

.DESCRIPTION
  Starts the given orkestrd executable with a fresh, empty ORKESTR_HOME in %TEMP%,
  ORKESTR_COMPUTER_BACKEND=mock and an in-memory secret backend (the user's keyring
  is never touched), waits until GET /health answers, warms up, then samples the
  process and all of its descendants once per -IntervalMs for -Seconds:

    * working set (average / peak) of the core and of the whole process tree
    * private bytes (average / peak)
    * thread and handle counts (average / peak)
    * CPU time of the core and of all descendants consumed inside the window
    * number of descendant processes (peak, and distinct ones seen)

  Afterwards it stops ONLY the process it started and its descendants (walked by
  parent PID with creation-time checks, never by image name) and removes the
  temporary home. The result is printed as JSON to stdout and written to -OutFile.

  Windows PowerShell 5.1 compatible.

.EXAMPLE
  cargo build -j 6 -p orkestr-app --bin orkestrd   # the core + every built-in module crate
  powershell -NoProfile -File scripts/perf/measure-idle.ps1 -Exe target\debug\orkestrd.exe -Label before
.EXAMPLE
  ... -Label core-only -Env @{ ORKESTR_MODULES = 'core' }
#>
[CmdletBinding()]
param(
    [Parameter(Mandatory = $true)][string]$Exe,
    [int]$Seconds = 60,
    [string]$Label = 'run',
    [hashtable]$Env = @{},
    [int]$WarmupSeconds = 20,
    [int]$IntervalMs = 1000,
    [int]$ReadyTimeoutSeconds = 120,
    [string]$OutFile = ''
)

Set-StrictMode -Version 2.0
$ErrorActionPreference = 'Stop'

$exePath = (Resolve-Path -LiteralPath $Exe).Path
if (-not $OutFile) {
    $stamp = Get-Date -Format 'yyyyMMdd-HHmmss'
    $OutFile = Join-Path $env:TEMP ("orkestr-perf-{0}-{1}.json" -f $Label, $stamp)
}

function Get-FreePort {
    $l = New-Object System.Net.Sockets.TcpListener ([System.Net.IPAddress]::Loopback, 0)
    $l.Start()
    try { return ([System.Net.IPEndPoint]$l.LocalEndpoint).Port } finally { $l.Stop() }
}

# Descendants of $RootId by parent PID. A child must have been created after its
# parent, which guards against PID reuse by unrelated processes.
function Get-Descendants([int]$RootId, [datetime]$RootStart) {
    $all = @(Get-CimInstance Win32_Process -Property ProcessId, ParentProcessId, CreationDate, Name)
    $byParent = @{}
    foreach ($p in $all) {
        $key = [int]$p.ParentProcessId
        if (-not $byParent.ContainsKey($key)) { $byParent[$key] = New-Object System.Collections.ArrayList }
        [void]$byParent[$key].Add($p)
    }
    $result = New-Object System.Collections.ArrayList
    $queue = New-Object System.Collections.Queue
    $queue.Enqueue(@{ Id = $RootId; Start = $RootStart })
    $seen = @{ $RootId = $true }
    while ($queue.Count -gt 0) {
        $cur = $queue.Dequeue()
        if (-not $byParent.ContainsKey($cur.Id)) { continue }
        foreach ($c in $byParent[$cur.Id]) {
            $cid = [int]$c.ProcessId
            if ($seen.ContainsKey($cid)) { continue }
            if ($null -ne $c.CreationDate -and $c.CreationDate -lt $cur.Start.AddSeconds(-1)) { continue }
            $seen[$cid] = $true
            $start = if ($null -ne $c.CreationDate) { $c.CreationDate } else { $cur.Start }
            [void]$result.Add([pscustomobject]@{ Id = $cid; Name = $c.Name; Start = $start })
            $queue.Enqueue(@{ Id = $cid; Start = $start })
        }
    }
    return , $result
}

function Get-Stats([double[]]$Values) {
    if ($Values.Count -eq 0) { return [ordered]@{ avg = 0; peak = 0 } }
    $m = $Values | Measure-Object -Average -Maximum
    return [ordered]@{ avg = [math]::Round($m.Average, 1); peak = [math]::Round($m.Maximum, 1) }
}

function ConvertTo-MB([double[]]$Bytes) { return , @($Bytes | ForEach-Object { $_ / 1MB }) }

$home_ = Join-Path $env:TEMP ("orkestr-perf-home-" + [guid]::NewGuid().ToString('N'))
New-Item -ItemType Directory -Path $home_ | Out-Null
$logBase = Join-Path $env:TEMP ("orkestr-perf-" + [guid]::NewGuid().ToString('N'))
$stdoutLog = "$logBase.out.log"
$stderrLog = "$logBase.err.log"
$port = Get-FreePort

$vars = [ordered]@{
    ORKESTR_HOME             = $home_
    ORKESTR_COMPUTER_BACKEND = 'mock'
    ORKESTR_SECRET_BACKEND   = 'memory'
}
foreach ($k in $Env.Keys) { $vars[[string]$k] = [string]$Env[$k] }

# Start-Process in 5.1 has no -Environment: set the variables on this process,
# start the child (it inherits them) and restore the previous values.
$saved = @{}
foreach ($k in $vars.Keys) {
    $saved[$k] = [Environment]::GetEnvironmentVariable($k, 'Process')
    [Environment]::SetEnvironmentVariable($k, $vars[$k], 'Process')
}
$proc = $null
$descendantsAtEnd = @()
$result = $null
try {
    try {
        $proc = Start-Process -FilePath $exePath -ArgumentList @('--port', "$port", '--background') `
            -WindowStyle Hidden -PassThru -RedirectStandardOutput $stdoutLog -RedirectStandardError $stderrLog
    } finally {
        foreach ($k in $saved.Keys) { [Environment]::SetEnvironmentVariable($k, $saved[$k], 'Process') }
    }
    $rootId = $proc.Id
    $rootStart = $proc.StartTime

    # Readiness: GET /health on the fixed port.
    $sw = [System.Diagnostics.Stopwatch]::StartNew()
    $ready = $false
    while ($sw.Elapsed.TotalSeconds -lt $ReadyTimeoutSeconds) {
        if ($proc.HasExited) { throw "orkestrd exited early with code $($proc.ExitCode); see $stderrLog" }
        try {
            $r = Invoke-RestMethod -Uri "http://127.0.0.1:$port/health" -TimeoutSec 2 -UseBasicParsing
            if ($r.status -eq 'ok') { $ready = $true; $version = $r.version; break }
        } catch { }
        Start-Sleep -Milliseconds 250
    }
    if (-not $ready) { throw "orkestrd did not become healthy within $ReadyTimeoutSeconds s" }
    $readyMs = [math]::Round($sw.Elapsed.TotalMilliseconds)

    Start-Sleep -Seconds $WarmupSeconds

    # Sampling window.
    $ws = New-Object System.Collections.Generic.List[double]
    $treeWs = New-Object System.Collections.Generic.List[double]
    $priv = New-Object System.Collections.Generic.List[double]
    $treePriv = New-Object System.Collections.Generic.List[double]
    $threads = New-Object System.Collections.Generic.List[double]
    $handles = New-Object System.Collections.Generic.List[double]
    $childCounts = New-Object System.Collections.Generic.List[double]
    # Per-child CPU bookkeeping: key "pid@ticks" -> @{ first; last; name }.
    $childCpu = @{}
    $windowStart = Get-Date
    $proc.Refresh()
    $rootCpu0 = $proc.TotalProcessorTime.TotalSeconds
    $rootCpuLast = $rootCpu0
    $wall = [System.Diagnostics.Stopwatch]::StartNew()
    $firstTick = $true
    while ($wall.Elapsed.TotalSeconds -lt $Seconds) {
        if ($proc.HasExited) { throw "orkestrd exited during the window (code $($proc.ExitCode))" }
        $proc.Refresh()
        $rootCpuLast = $proc.TotalProcessorTime.TotalSeconds
        $ws.Add($proc.WorkingSet64); $priv.Add($proc.PrivateMemorySize64)
        $threads.Add($proc.Threads.Count); $handles.Add($proc.HandleCount)
        $tws = [double]$proc.WorkingSet64; $tpv = [double]$proc.PrivateMemorySize64
        $desc = Get-Descendants $rootId $rootStart
        $childCounts.Add($desc.Count)
        foreach ($d in $desc) {
            $p = Get-Process -Id $d.Id -ErrorAction SilentlyContinue
            if ($null -eq $p) { continue }
            $tws += $p.WorkingSet64; $tpv += $p.PrivateMemorySize64
            try { $cpu = $p.TotalProcessorTime.TotalSeconds } catch { continue }
            $key = "{0}@{1}" -f $d.Id, $d.Start.Ticks
            if (-not $childCpu.ContainsKey($key)) {
                # Children alive at the first tick: count only what they burn from now on;
                # children born inside the window: count everything.
                $first = if ($firstTick -or $d.Start -lt $windowStart) { $cpu } else { 0.0 }
                $childCpu[$key] = @{ first = $first; last = $cpu; name = $d.Name }
            } else {
                $childCpu[$key].last = $cpu
            }
        }
        $treeWs.Add($tws); $treePriv.Add($tpv)
        $firstTick = $false
        $remaining = $IntervalMs - ($wall.Elapsed.TotalMilliseconds % $IntervalMs)
        Start-Sleep -Milliseconds ([int][math]::Max(50, $remaining))
    }
    $windowSec = [math]::Round($wall.Elapsed.TotalSeconds, 2)
    $proc.Refresh()
    $rootCpuLast = $proc.TotalProcessorTime.TotalSeconds

    $rootCpu = $rootCpuLast - $rootCpu0
    $childCpuSec = 0.0
    $childNames = @{}
    foreach ($v in $childCpu.Values) {
        $childCpuSec += [math]::Max(0, $v.last - $v.first)
        $childNames[$v.name] = 1 + $(if ($childNames.ContainsKey($v.name)) { $childNames[$v.name] } else { 0 })
    }
    $cores = [Environment]::ProcessorCount
    $totalCpu = $rootCpu + $childCpuSec

    $result = [ordered]@{
        label             = $Label
        exe               = $exePath
        version           = $version
        timestamp         = (Get-Date).ToString('o')
        machine           = [ordered]@{ logicalCpus = $cores; os = [Environment]::OSVersion.VersionString }
        env               = $Env
        readyMs           = $readyMs
        warmupSeconds     = $WarmupSeconds
        windowSeconds     = $windowSec
        samples           = $ws.Count
        workingSetMB      = Get-Stats (ConvertTo-MB $ws.ToArray())
        privateBytesMB    = Get-Stats (ConvertTo-MB $priv.ToArray())
        treeWorkingSetMB  = Get-Stats (ConvertTo-MB $treeWs.ToArray())
        treePrivateBytesMB = Get-Stats (ConvertTo-MB $treePriv.ToArray())
        threads           = Get-Stats $threads.ToArray()
        handles           = Get-Stats $handles.ToArray()
        cpuSeconds        = [ordered]@{
            core     = [math]::Round($rootCpu, 3)
            children = [math]::Round($childCpuSec, 3)
            total    = [math]::Round($totalCpu, 3)
            # Share of ONE logical CPU and of the whole machine over the window.
            percentOfOneCpu = [math]::Round(100 * $totalCpu / $windowSec, 2)
            percentOfMachine = [math]::Round(100 * $totalCpu / $windowSec / $cores, 3)
        }
        childProcesses    = [ordered]@{
            peak         = (Get-Stats $childCounts.ToArray()).peak
            distinctSeen = $childCpu.Count
            byName       = $childNames
        }
    }
} finally {
    if ($null -ne $proc) {
        # Stop only our tree: collect descendants first, then the root, then the rest.
        try { $descendantsAtEnd = @(Get-Descendants $proc.Id $proc.StartTime) } catch { $descendantsAtEnd = @() }
        if (-not $proc.HasExited) {
            try { $proc.Kill() } catch { }
            [void]$proc.WaitForExit(10000)
        }
        foreach ($d in $descendantsAtEnd) {
            $p = Get-Process -Id $d.Id -ErrorAction SilentlyContinue
            if ($null -ne $p) {
                try {
                    if ([math]::Abs(($p.StartTime - $d.Start).TotalSeconds) -lt 2) { $p.Kill() }
                } catch { }
            }
        }
    }
    Start-Sleep -Milliseconds 500
    for ($i = 0; $i -lt 10 -and (Test-Path -LiteralPath $home_); $i++) {
        try { Remove-Item -LiteralPath $home_ -Recurse -Force -ErrorAction Stop } catch { Start-Sleep -Milliseconds 500 }
    }
    # Keep the core's logs only when the run failed (for diagnosis).
    if ($null -ne $result) {
        # Killed children may still hold the inherited redirect handles for a moment.
        for ($i = 0; $i -lt 10 -and ((Test-Path -LiteralPath $stdoutLog) -or (Test-Path -LiteralPath $stderrLog)); $i++) {
            Remove-Item -LiteralPath $stdoutLog, $stderrLog -Force -ErrorAction SilentlyContinue
            if ((Test-Path -LiteralPath $stdoutLog) -or (Test-Path -LiteralPath $stderrLog)) { Start-Sleep -Milliseconds 500 }
        }
    } else {
        Write-Warning "measurement failed; core logs kept at $stdoutLog / $stderrLog"
    }
}

$json = $result | ConvertTo-Json -Depth 6
$dir = Split-Path -Parent $OutFile
if ($dir -and -not (Test-Path -LiteralPath $dir)) { New-Item -ItemType Directory -Path $dir | Out-Null }
[System.IO.File]::WriteAllText($OutFile, $json, (New-Object System.Text.UTF8Encoding $false))
Write-Output $json
