param(
    [int]$Runs = 5,
    [int]$Frames = 300,
    [int]$IdleSecs = 5,
    [int]$Latency = 2,
    [string]$OutDir = "."
)

$ErrorActionPreference = "Stop"
$ScriptDir = Split-Path -Parent $MyInvocation.MyCommand.Path
$ResolvedOut = (Resolve-Path $OutDir).Path

$Probes = @(
    @{ Name = "probe-cpu"; Exe = "probe-cpu.exe"; Args = @("--frames", "$Frames", "--idle-secs", "$IdleSecs") },
    @{ Name = "probe-wgpu-dx12-usage"; Exe = "probe-wgpu-dx12.exe"; Args = @("--memory-hint", "usage", "--latency", "$Latency", "--frames", "$Frames", "--idle-secs", "$IdleSecs") },
    @{ Name = "probe-wgpu-dx12-perf"; Exe = "probe-wgpu-dx12.exe"; Args = @("--memory-hint", "performance", "--latency", "$Latency", "--frames", "$Frames", "--idle-secs", "$IdleSecs") },
    @{ Name = "probe-wgpu-vulkan-usage"; Exe = "probe-wgpu-vulkan.exe"; Args = @("--memory-hint", "usage", "--latency", "$Latency", "--frames", "$Frames", "--idle-secs", "$IdleSecs") },
    @{ Name = "probe-wgpu-vulkan-perf"; Exe = "probe-wgpu-vulkan.exe"; Args = @("--memory-hint", "performance", "--latency", "$Latency", "--frames", "$Frames", "--idle-secs", "$IdleSecs") },
    @{ Name = "probe-d3d11"; Exe = "probe-d3d11.exe"; Args = @("--frames", "$Frames", "--idle-secs", "$IdleSecs") },
    @{ Name = "probe-d3d11-single-thread"; Exe = "probe-d3d11.exe"; Args = @("--single-thread", "--frames", "$Frames", "--idle-secs", "$IdleSecs") }
)

$AllResults = @()

foreach ($p in $Probes) {
    $ExePath = Join-Path $ScriptDir $p.Exe
    if (-not (Test-Path $ExePath)) {
        Write-Warning "Skipping missing binary: $ExePath"
        continue
    }
    Write-Host "Running $($p.Name) ($Runs runs)..."
    for ($i = 1; $i -le $Runs; $i++) {
        $stdoutFile = [System.IO.Path]::GetTempFileName()
        $stderrFile = [System.IO.Path]::GetTempFileName()
        try {
            $proc = Start-Process -FilePath $ExePath -ArgumentList $p.Args `
                -NoNewWindow -Wait -PassThru `
                -RedirectStandardOutput $stdoutFile `
                -RedirectStandardError $stderrFile
            if ($proc.ExitCode -ne 0) {
                $errText = Get-Content $stderrFile -Raw
                Write-Warning "$($p.Name) run $i failed (exit $($proc.ExitCode)): $errText"
                continue
            }
            $lines = @(Get-Content $stdoutFile | Where-Object { $_.Trim().StartsWith("{") })
            if ($lines) {
                $obj = $lines[-1] | ConvertFrom-Json
                $obj | Add-Member -NotePropertyName "label" -NotePropertyValue $p.Name -Force
                $obj | Add-Member -NotePropertyName "run" -NotePropertyValue $i -Force
                $AllResults += $obj
                Write-Host ("  run {0}: priv={1:N1} MB  ws={2:N1} MB  peak={3:N1} MB  1st={4:N1} ms  avg={5:N2} ms  p99={6:N2} ms  idleCpu={7:N1} ms  threads={8}" -f `
                    $i,
                    ($obj.private_bytes / 1MB),
                    ($obj.working_set_bytes / 1MB),
                    ($obj.peak_working_set_bytes / 1MB),
                    $obj.first_pixel_ms,
                    $obj.frame_avg_ms,
                    $obj.frame_p99_ms,
                    $obj.idle_cpu_ms,
                    $obj.thread_count)
            }
        } finally {
            Remove-Item $stdoutFile, $stderrFile -ErrorAction SilentlyContinue
        }
    }
}

$TextExe = Join-Path $ScriptDir "probe-text.exe"
if (Test-Path $TextExe) {
    $TextOut = Join-Path $ResolvedOut "text-out"
    Write-Host "Running probe-text -> $TextOut ..."
    $stdoutFile = [System.IO.Path]::GetTempFileName()
    $stderrFile = [System.IO.Path]::GetTempFileName()
    try {
        $proc = Start-Process -FilePath $TextExe -ArgumentList @("--out-dir", $TextOut) `
            -NoNewWindow -Wait -PassThru `
            -RedirectStandardOutput $stdoutFile `
            -RedirectStandardError $stderrFile
        if ($proc.ExitCode -eq 0) {
            $lines = @(Get-Content $stdoutFile | Where-Object { $_.Trim().StartsWith("{") })
            if ($lines) {
                $textObj = $lines[-1] | ConvertFrom-Json
                $AllResults += $textObj
                Write-Host "  wrote $($textObj.files_written) PNGs using $($textObj.font)"
            }
        } else {
            $errText = Get-Content $stderrFile -Raw
            Write-Warning "probe-text failed (exit $($proc.ExitCode)): $errText"
        }
    } finally {
        Remove-Item $stdoutFile, $stderrFile -ErrorAction SilentlyContinue
    }
}

$ResultsPath = Join-Path $ResolvedOut "results.json"
$AllResults | ConvertTo-Json -Depth 6 | Set-Content -Path $ResultsPath -Encoding UTF8
Write-Host ""
Write-Host "Wrote $ResultsPath"
Write-Host ""

$Windowed = $AllResults | Where-Object { $_.probe -ne "probe-text" }
if ($Windowed) {
    $Summary = $Windowed | Group-Object { if ($_.label) { $_.label } else { $_.probe } } | ForEach-Object {
        $g = $_.Group
        $priv = ($g | ForEach-Object { $_.private_bytes / 1MB } | Measure-Object -Average).Average
        $ws = ($g | ForEach-Object { $_.working_set_bytes / 1MB } | Measure-Object -Average).Average
        $peak = ($g | ForEach-Object { $_.peak_working_set_bytes / 1MB } | Measure-Object -Average).Average
        $first = ($g | ForEach-Object { $_.first_pixel_ms } | Measure-Object -Average).Average
        $avgMs = ($g | ForEach-Object { $_.frame_avg_ms } | Measure-Object -Average).Average
        $p99Ms = ($g | ForEach-Object { $_.frame_p99_ms } | Measure-Object -Average).Average
        $idleCpu = ($g | ForEach-Object { $_.idle_cpu_ms } | Measure-Object -Average).Average
        $threads = ($g | ForEach-Object { $_.thread_count } | Measure-Object -Average).Average
        [PSCustomObject]@{
            Probe       = $_.Name
            Runs        = $g.Count
            "Priv MB"   = [math]::Round($priv, 1)
            "WS MB"     = [math]::Round($ws, 1)
            "Peak MB"   = [math]::Round($peak, 1)
            "1st px ms" = [math]::Round($first, 1)
            "Avg ms"    = [math]::Round($avgMs, 2)
            "p99 ms"    = [math]::Round($p99Ms, 2)
            "Idle CPU ms" = [math]::Round($idleCpu, 1)
            Threads     = [math]::Round($threads, 1)
            Hint        = $g[0].memory_hint
            Adapter     = $g[0].adapter
        }
    }
    $Summary | Format-Table -AutoSize
}
