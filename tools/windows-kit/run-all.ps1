param(
    [int]$IdleSecs = 10,
    [int]$AppTimeoutSecs = 45,
    [int]$ProbeTimeoutSecs = 180,
    [int]$ProbeRuns = 3,
    [int]$Latency = 2,
    [string]$OutDir = "",
    [switch]$SkipProbes
)

$ErrorActionPreference = "Stop"
$ScriptDir = Split-Path -Parent $MyInvocation.MyCommand.Path
$Timestamp = Get-Date -Format "yyyyMMdd-HHmmss"
if ([string]::IsNullOrWhiteSpace($OutDir)) {
    $OutDir = Join-Path $ScriptDir "results-$Timestamp"
}
New-Item -ItemType Directory -Force -Path $OutDir | Out-Null
$ResolvedOut = (Resolve-Path $OutDir).Path

Add-Type -AssemblyName System.Drawing
Add-Type @"
using System;
using System.Runtime.InteropServices;

public static class MaraWinKit {
    public delegate bool EnumWindowsProc(IntPtr hWnd, IntPtr lParam);

    [DllImport("kernel32.dll")]
    public static extern uint SetErrorMode(uint uMode);

    [DllImport("user32.dll")]
    public static extern bool EnumWindows(EnumWindowsProc lpEnumFunc, IntPtr lParam);

    [DllImport("user32.dll")]
    public static extern uint GetWindowThreadProcessId(IntPtr hWnd, out uint lpdwProcessId);

    [DllImport("user32.dll")]
    public static extern bool IsWindowVisible(IntPtr hWnd);

    [DllImport("user32.dll")]
    public static extern bool GetWindowRect(IntPtr hWnd, out RECT lpRect);

    [DllImport("user32.dll")]
    public static extern bool GetClientRect(IntPtr hWnd, out RECT lpRect);

    [DllImport("user32.dll")]
    public static extern bool ClientToScreen(IntPtr hWnd, ref POINT lpPoint);

    [DllImport("user32.dll")]
    public static extern bool SetWindowPos(IntPtr hWnd, IntPtr hWndInsertAfter, int X, int Y, int cx, int cy, uint uFlags);

    [DllImport("user32.dll")]
    public static extern bool PrintWindow(IntPtr hWnd, IntPtr hdcBlt, uint nFlags);

    [DllImport("user32.dll")]
    public static extern bool PostMessage(IntPtr hWnd, uint Msg, IntPtr wParam, IntPtr lParam);

    [DllImport("user32.dll")]
    public static extern IntPtr SendMessage(IntPtr hWnd, uint Msg, IntPtr wParam, IntPtr lParam);

    [DllImport("user32.dll")]
    public static extern uint GetDpiForWindow(IntPtr hWnd);

    [DllImport("user32.dll")]
    public static extern uint GetDpiForSystem();

    [DllImport("user32.dll")]
    public static extern bool SetProcessDpiAwarenessContext(IntPtr value);

    public const uint SEM_FAILCRITICALERRORS = 0x0001;
    public const uint SEM_NOGPFAULTERRORBOX = 0x0002;
    public const uint SEM_NOOPENFILEERRORBOX = 0x8000;

    public const uint PW_RENDERFULLCONTENT = 0x00000002;
    public const uint SWP_NOMOVE = 0x0002;
    public const uint SWP_NOZORDER = 0x0004;
    public const uint SWP_NOACTIVATE = 0x0010;

    public const uint WM_CLOSE = 0x0010;
    public const uint WM_NCHITTEST = 0x0084;
    public const uint WM_KEYDOWN = 0x0100;
    public const uint WM_KEYUP = 0x0101;
    public const uint WM_CHAR = 0x0102;
    public const uint WM_MOUSEMOVE = 0x0200;
    public const uint WM_LBUTTONDOWN = 0x0201;
    public const uint WM_LBUTTONUP = 0x0202;
    public const uint WM_MOUSEWHEEL = 0x020A;
    public const int MK_LBUTTON = 0x0001;

    [StructLayout(LayoutKind.Sequential)]
    public struct RECT {
        public int Left;
        public int Top;
        public int Right;
        public int Bottom;
    }

    [StructLayout(LayoutKind.Sequential)]
    public struct POINT {
        public int X;
        public int Y;
    }

    public static IntPtr PackLParam(int x, int y) {
        int cx = Math.Max(short.MinValue, Math.Min(short.MaxValue, x));
        int cy = Math.Max(short.MinValue, Math.Min(short.MaxValue, y));
        uint packed = (((uint)(ushort)(short)cy) << 16) | (uint)(ushort)(short)cx;
        return new IntPtr(unchecked((int)packed));
    }

    public static IntPtr PackWheelWParam(int delta, int keys) {
        uint packed = (((uint)(ushort)(short)delta) << 16) | (uint)(ushort)(short)keys;
        return new IntPtr(unchecked((int)packed));
    }

    public static IntPtr FindVisibleWindow(uint targetPid) {
        IntPtr found = IntPtr.Zero;
        EnumWindows((hWnd, lParam) => {
            uint pid;
            GetWindowThreadProcessId(hWnd, out pid);
            if (pid == targetPid && IsWindowVisible(hWnd)) {
                RECT r;
                if (GetClientRect(hWnd, out r) && (r.Right - r.Left) > 50 && (r.Bottom - r.Top) > 50) {
                    found = hWnd;
                    return false;
                }
            }
            return true;
        }, IntPtr.Zero);
        return found;
    }
}
"@

# Disable crash/error/missing-file dialogs for this process and all children.
[void][MaraWinKit]::SetErrorMode(
    [MaraWinKit]::SEM_FAILCRITICALERRORS -bor
    [MaraWinKit]::SEM_NOGPFAULTERRORBOX -bor
    [MaraWinKit]::SEM_NOOPENFILEERRORBOX
)
[void][MaraWinKit]::SetProcessDpiAwarenessContext([IntPtr](-4))

$env:MARA_NO_ACTIVATE = "1"

function Get-SystemInfo {
    $osReg = Get-ItemProperty "HKLM:\SOFTWARE\Microsoft\Windows NT\CurrentVersion" -ErrorAction SilentlyContinue
    $build = if ($osReg) { "$($osReg.DisplayVersion) (Build $($osReg.CurrentBuild).$($osReg.UBR))" } else { [System.Environment]::OSVersion.VersionString }
    $dpi = [MaraWinKit]::GetDpiForSystem()
    $gpus = @()
    try {
        $gpus = @(Get-CimInstance Win32_VideoController -ErrorAction Stop | ForEach-Object {
            [PSCustomObject]@{
                name = $_.Name
                driver_version = $_.DriverVersion
                ram_mb = if ($_.AdapterRAM) { [math]::Round($_.AdapterRAM / 1MB) } else { $null }
            }
        })
    } catch {
        $gpus = @()
    }
    return [PSCustomObject]@{
        windows_build = $build
        system_dpi = $dpi
        scale_percent = [math]::Round(($dpi / 96.0) * 100.0, 1)
        gpus = $gpus
        timestamp = (Get-Date).ToString("o")
    }
}

function Capture-WindowPng {
    param([IntPtr]$Hwnd, [string]$Path)
    $rect = New-Object MaraWinKit+RECT
    [void][MaraWinKit]::GetWindowRect($Hwnd, [ref]$rect)
    $w = [Math]::Max(1, $rect.Right - $rect.Left)
    $h = [Math]::Max(1, $rect.Bottom - $rect.Top)
    $bmp = New-Object System.Drawing.Bitmap($w, $h, [System.Drawing.Imaging.PixelFormat]::Format32bppArgb)
    $gfx = [System.Drawing.Graphics]::FromImage($bmp)
    $hdc = $gfx.GetHdc()
    try {
        $ok = [MaraWinKit]::PrintWindow($Hwnd, $hdc, [MaraWinKit]::PW_RENDERFULLCONTENT)
    } finally {
        $gfx.ReleaseHdc($hdc)
    }
    $bmp.Save($Path, [System.Drawing.Imaging.ImageFormat]::Png)
    $gfx.Dispose()
    return @{ Bitmap = $bmp; Ok = $ok; Width = $w; Height = $h }
}

function Count-BitmapDiff {
    param([System.Drawing.Bitmap]$A, [System.Drawing.Bitmap]$B)
    $w = [Math]::Min($A.Width, $B.Width)
    $h = [Math]::Min($A.Height, $B.Height)
    $diff = 0
    for ($y = 0; $y -lt $h; $y++) {
        for ($x = 0; $x -lt $w; $x++) {
            if ($A.GetPixel($x, $y).ToArgb() -ne $B.GetPixel($x, $y).ToArgb()) {
                $diff++
            }
        }
    }
    return $diff
}

function Count-BlackEdgePixels {
    param([System.Drawing.Bitmap]$Bmp)
    $black = 0
    for ($x = 0; $x -lt $Bmp.Width; $x++) {
        $t = $Bmp.GetPixel($x, 0)
        $b = $Bmp.GetPixel($x, $Bmp.Height - 1)
        if ($t.R -eq 0 -and $t.G -eq 0 -and $t.B -eq 0) { $black++ }
        if ($b.R -eq 0 -and $b.G -eq 0 -and $b.B -eq 0) { $black++ }
    }
    for ($y = 1; $y -lt ($Bmp.Height - 1); $y++) {
        $l = $Bmp.GetPixel(0, $y)
        $r = $Bmp.GetPixel($Bmp.Width - 1, $y)
        if ($l.R -eq 0 -and $l.G -eq 0 -and $l.B -eq 0) { $black++ }
        if ($r.R -eq 0 -and $r.G -eq 0 -and $r.B -eq 0) { $black++ }
    }
    return $black
}

function Find-BlueButtonCenter {
    param([System.Drawing.Bitmap]$Bmp)
    $minX = $Bmp.Width; $maxX = -1; $minY = $Bmp.Height; $maxY = -1
    for ($y = 0; $y -lt $Bmp.Height; $y++) {
        for ($x = 0; $x -lt $Bmp.Width; $x++) {
            $c = $Bmp.GetPixel($x, $y)
            if ($c.B -gt 180 -and $c.R -lt 80) {
                if ($x -lt $minX) { $minX = $x }
                if ($x -gt $maxX) { $maxX = $x }
                if ($y -lt $minY) { $minY = $y }
                if ($y -gt $maxY) { $maxY = $y }
            }
        }
    }
    if ($maxX -lt 0) { return $null }
    return @{ X = [int](($minX + $maxX) / 2); Y = [int](($minY + $maxY) / 2) }
}

function Post-Click {
    param([IntPtr]$Hwnd, [int]$Cx, [int]$Cy)
    $lp = [MaraWinKit]::PackLParam($Cx, $Cy)
    [void][MaraWinKit]::PostMessage($Hwnd, [MaraWinKit]::WM_MOUSEMOVE, [IntPtr]::Zero, $lp)
    Start-Sleep -Milliseconds 40
    [void][MaraWinKit]::PostMessage($Hwnd, [MaraWinKit]::WM_LBUTTONDOWN, [IntPtr]([MaraWinKit]::MK_LBUTTON), $lp)
    Start-Sleep -Milliseconds 40
    [void][MaraWinKit]::PostMessage($Hwnd, [MaraWinKit]::WM_LBUTTONUP, [IntPtr]::Zero, $lp)
}

function Test-HitTest {
    param([IntPtr]$Hwnd, [int]$ClientX, [int]$ClientY, [int]$Expected)
    $pt = New-Object MaraWinKit+POINT
    $pt.X = $ClientX
    $pt.Y = $ClientY
    [void][MaraWinKit]::ClientToScreen($Hwnd, [ref]$pt)
    $lp = [MaraWinKit]::PackLParam($pt.X, $pt.Y)
    $got = [MaraWinKit]::SendMessage($Hwnd, [MaraWinKit]::WM_NCHITTEST, [IntPtr]::Zero, $lp).ToInt32()
    return [PSCustomObject]@{
        x = $ClientX
        y = $ClientY
        expected = $Expected
        actual = $got
        ok = ($got -eq $Expected)
    }
}

function Stop-ProcessCleanly {
    param($Proc, [IntPtr]$Hwnd)
    if ($null -eq $Proc) { return }
    try {
        if (-not $Proc.HasExited) {
            if ($Hwnd -ne [IntPtr]::Zero) {
                [void][MaraWinKit]::PostMessage($Hwnd, [MaraWinKit]::WM_CLOSE, [IntPtr]::Zero, [IntPtr]::Zero)
                [void]$Proc.WaitForExit(2000)
            }
            if (-not $Proc.HasExited) {
                $Proc.Kill()
                [void]$Proc.WaitForExit(2000)
            }
        }
    } catch {}
}

function Run-MaraApp {
    param(
        [string]$Name,
        [string]$ExePath,
        [bool]$SelfExiting,
        [string]$CheckMode
    )
    if (-not (Test-Path $ExePath)) {
        Write-Warning "Skipping missing executable: $ExePath"
        return $null
    }
    $proc = $null
    $hwnd = [IntPtr]::Zero
    $bmpMain = $null
    $bmpExtra = $null
    try {
        $psi = New-Object System.Diagnostics.ProcessStartInfo
        $psi.FileName = $ExePath
        $psi.UseShellExecute = $false
        $psi.RedirectStandardOutput = $true
        $psi.RedirectStandardError = $true
        $psi.CreateNoWindow = $true
        $psi.WindowStyle = [System.Diagnostics.ProcessWindowStyle]::Hidden
        $psi.EnvironmentVariables["MARA_NO_ACTIVATE"] = "1"
        $sw = [System.Diagnostics.Stopwatch]::StartNew()
        $proc = [System.Diagnostics.Process]::Start($psi)

        $stdoutTask = $proc.StandardOutput.ReadToEndAsync()
        $stderrTask = $proc.StandardError.ReadToEndAsync()

        $firstVisibleMs = $null
        $waitDeadline = $sw.Elapsed.TotalSeconds + 10.0
        while ($sw.Elapsed.TotalSeconds -lt $waitDeadline -and -not $proc.HasExited) {
            $hwnd = [MaraWinKit]::FindVisibleWindow([uint32]$proc.Id)
            if ($hwnd -ne [IntPtr]::Zero) {
                $firstVisibleMs = [math]::Round($sw.Elapsed.TotalMilliseconds, 2)
                break
            }
            Start-Sleep -Milliseconds 15
        }

        if ($hwnd -eq [IntPtr]::Zero) {
            return [PSCustomObject]@{
                app = $Name
                error = "no visible window within 10s"
                exit_code = if ($proc.HasExited) { $proc.ExitCode } else { $null }
            }
        }

        Start-Sleep -Milliseconds 400
        $windowDpi = [MaraWinKit]::GetDpiForWindow($hwnd)
        $scale = $windowDpi / 96.0
        $mainPath = Join-Path $ResolvedOut "$Name.png"
        $cap = Capture-WindowPng -Hwnd $hwnd -Path $mainPath
        $bmpMain = $cap.Bitmap

        $checks = @{}

        if ($CheckMode -eq "counter") {
            Copy-Item -Force $mainPath (Join-Path $ResolvedOut "counter-before.png")
            $btn = Find-BlueButtonCenter -Bmp $bmpMain
            if ($null -ne $btn) {
                $wr = New-Object MaraWinKit+RECT
                $cr = New-Object MaraWinKit+RECT
                [void][MaraWinKit]::GetWindowRect($hwnd, [ref]$wr)
                [void][MaraWinKit]::GetClientRect($hwnd, [ref]$cr)
                $frameX = [int]((($wr.Right - $wr.Left) - ($cr.Right - $cr.Left)) / 2)
                $frameY = [int](($wr.Bottom - $wr.Top) - ($cr.Bottom - $cr.Top) - $frameX)
                Post-Click -Hwnd $hwnd -Cx ([Math]::Max(1, $btn.X - $frameX)) -Cy ([Math]::Max(1, $btn.Y - $frameY))
                Start-Sleep -Milliseconds 250
                $capAfter = Capture-WindowPng -Hwnd $hwnd -Path (Join-Path $ResolvedOut "counter-after.png")
                $bmpExtra = $capAfter.Bitmap
                $diff = Count-BitmapDiff -A $bmpMain -B $bmpExtra
                $checks["pixels_changed_after_click"] = $diff
                $checks["click_ok"] = ($diff -gt 0)
            } else {
                $checks["click_ok"] = $false
            }
        }
        elseif ($CheckMode -eq "gallery") {
            # Scroll down with WM_MOUSEWHEEL (no SendInput).
            $cr = New-Object MaraWinKit+RECT
            [void][MaraWinKit]::GetClientRect($hwnd, [ref]$cr)
            $pt = New-Object MaraWinKit+POINT
            $pt.X = [int](($cr.Right - $cr.Left) / 2)
            $pt.Y = [int](($cr.Bottom - $cr.Top) / 2)
            [void][MaraWinKit]::ClientToScreen($hwnd, [ref]$pt)
            $lp = [MaraWinKit]::PackLParam($pt.X, $pt.Y)
            $wp = [MaraWinKit]::PackWheelWParam(-720, 0)
            [void][MaraWinKit]::PostMessage($hwnd, [MaraWinKit]::WM_MOUSEWHEEL, $wp, $lp)
            Start-Sleep -Milliseconds 300
            $capScroll = Capture-WindowPng -Hwnd $hwnd -Path (Join-Path $ResolvedOut "gallery-scrolled.png")
            $scrollDiff = Count-BitmapDiff -A $bmpMain -B $capScroll.Bitmap
            $capScroll.Bitmap.Dispose()
            $checks["scroll_pixels_changed"] = $scrollDiff
            $checks["scroll_ok"] = ($scrollDiff -gt 0)

            # Resize five times via SetWindowPos (SWP_NOACTIVATE) and inspect final edges.
            $sizes = @(@(960, 720), @(1200, 860), @(820, 640), @(1120, 780), @(1080, 820))
            $edgeBlack = @()
            $idx = 0
            foreach ($sz in $sizes) {
                $idx++
                [void][MaraWinKit]::SetWindowPos(
                    $hwnd,
                    [IntPtr]::Zero,
                    0, 0,
                    $sz[0], $sz[1],
                    ([MaraWinKit]::SWP_NOMOVE -bor [MaraWinKit]::SWP_NOZORDER -bor [MaraWinKit]::SWP_NOACTIVATE)
                )
                Start-Sleep -Milliseconds 180
                $capR = Capture-WindowPng -Hwnd $hwnd -Path (Join-Path $ResolvedOut "gallery-resize-$idx.png")
                $edgeBlack += (Count-BlackEdgePixels -Bmp $capR.Bitmap)
                $capR.Bitmap.Dispose()
            }
            $checks["resize_edge_black_pixels"] = $edgeBlack
            $checks["resize_ok"] = (($edgeBlack | Measure-Object -Maximum).Maximum -eq 0)
        }
        elseif ($CheckMode -eq "widgets") {
            # Click inside the left-column "Name" text field in widgets.rs and type via WM_KEYDOWN/WM_CHAR/WM_KEYUP.
            Copy-Item -Force $mainPath (Join-Path $ResolvedOut "widgets-before.png")
            $cx = [int](160 * $scale)
            $cy = [int](426 * $scale)
            Post-Click -Hwnd $hwnd -Cx $cx -Cy $cy
            Start-Sleep -Milliseconds 150
            foreach ($ch in [char[]]"XYZ") {
                $vk = [int][char]::ToUpper($ch)
                [void][MaraWinKit]::PostMessage($hwnd, [MaraWinKit]::WM_KEYDOWN, [IntPtr]$vk, [IntPtr]1)
                [void][MaraWinKit]::PostMessage($hwnd, [MaraWinKit]::WM_CHAR, [IntPtr][int]$ch, [IntPtr]1)
                [void][MaraWinKit]::PostMessage($hwnd, [MaraWinKit]::WM_KEYUP, [IntPtr]$vk, [IntPtr]0xC0000001)
                Start-Sleep -Milliseconds 40
            }
            Start-Sleep -Milliseconds 250
            $capTyped = Capture-WindowPng -Hwnd $hwnd -Path (Join-Path $ResolvedOut "widgets-after.png")
            $typeDiff = Count-BitmapDiff -A $bmpMain -B $capTyped.Bitmap
            $capTyped.Bitmap.Dispose()
            $checks["type_pixels_changed"] = $typeDiff
            $checks["type_ok"] = ($typeDiff -gt 0)
        }
        elseif ($CheckMode -eq "frameless") {
            $cr = New-Object MaraWinKit+RECT
            [void][MaraWinKit]::GetClientRect($hwnd, [ref]$cr)
            $cw = $cr.Right - $cr.Left
            $ch = $cr.Bottom - $cr.Top
            $maxBtnX = [int]($cw - (69.0 * $scale))
            $titleY = [int](18.0 * $scale)
            $tests = @(
                (Test-HitTest -Hwnd $hwnd -ClientX $maxBtnX -ClientY $titleY -Expected 9),            # HTMAXBUTTON
                (Test-HitTest -Hwnd $hwnd -ClientX ([int](200 * $scale)) -ClientY $titleY -Expected 2), # HTCAPTION
                (Test-HitTest -Hwnd $hwnd -ClientX ([int]($cw / 2)) -ClientY ([int]($ch / 2)) -Expected 1), # HTCLIENT
                (Test-HitTest -Hwnd $hwnd -ClientX 1 -ClientY 1 -Expected 13),                       # HTTOPLEFT
                (Test-HitTest -Hwnd $hwnd -ClientX ([int]($cw / 2)) -ClientY 1 -Expected 12),        # HTTOP
                (Test-HitTest -Hwnd $hwnd -ClientX ($cw - 2) -ClientY 1 -Expected 14),               # HTTOPRIGHT
                (Test-HitTest -Hwnd $hwnd -ClientX 1 -ClientY ([int]($ch / 2)) -Expected 10),        # HTLEFT
                (Test-HitTest -Hwnd $hwnd -ClientX ($cw - 2) -ClientY ([int]($ch / 2)) -Expected 11),# HTRIGHT
                (Test-HitTest -Hwnd $hwnd -ClientX 1 -ClientY ($ch - 2) -Expected 16),               # HTBOTTOMLEFT
                (Test-HitTest -Hwnd $hwnd -ClientX ([int]($cw / 2)) -ClientY ($ch - 2) -Expected 15),# HTBOTTOM
                (Test-HitTest -Hwnd $hwnd -ClientX ($cw - 2) -ClientY ($ch - 2) -Expected 17)        # HTBOTTOMRIGHT
            )
            $checks["nchittest"] = $tests
            $checks["nchittest_ok"] = (($tests | Where-Object { -not $_.ok }).Count -eq 0)
        }

        $privBytes = $null
        $wsBytes = $null
        $peakWsBytes = $null
        $threads = $null
        $idleCpuMs = $null
        $reportedFirstMs = $firstVisibleMs
        $stdout = ""
        $stderr = ""

        if ($SelfExiting) {
            Start-Sleep -Milliseconds 2500
            if (-not $proc.HasExited) {
                $proc.Refresh()
                $cpuStart = $proc.TotalProcessorTime.TotalMilliseconds
                $sampleSecs = [Math]::Max(1, [Math]::Min($IdleSecs, 8))
                Start-Sleep -Seconds $sampleSecs
                if (-not $proc.HasExited) {
                    $proc.Refresh()
                    $cpuEnd = $proc.TotalProcessorTime.TotalMilliseconds
                    $idleCpuMs = [math]::Round(($cpuEnd - $cpuStart) * ($IdleSecs / [double]$sampleSecs), 2)
                    $privBytes = $proc.PrivateMemorySize64
                    $wsBytes = $proc.WorkingSet64
                    $peakWsBytes = $proc.PeakWorkingSet64
                    $threads = $proc.Threads.Count
                }
            }
            $remainingMs = [Math]::Max(1000, ($AppTimeoutSecs * 1000) - [int]$sw.Elapsed.TotalMilliseconds)
            $exited = $proc.WaitForExit($remainingMs)
            $stdout = if ($exited) { $stdoutTask.Result } else { "" }
            $stderr = if ($exited) { $stderrTask.Result } else { "" }
            if ($stdout -match "first_present_ms=([0-9.]+)") {
                $reportedFirstMs = [double]$matches[1]
            }
        } else {
            Start-Sleep -Milliseconds 300
            $proc.Refresh()
            $cpuStart = $proc.TotalProcessorTime.TotalMilliseconds
            Start-Sleep -Seconds $IdleSecs
            $proc.Refresh()
            $cpuEnd = $proc.TotalProcessorTime.TotalMilliseconds
            $idleCpuMs = [math]::Round($cpuEnd - $cpuStart, 2)
            $privBytes = $proc.PrivateMemorySize64
            $wsBytes = $proc.WorkingSet64
            $peakWsBytes = $proc.PeakWorkingSet64
            $threads = $proc.Threads.Count
            Stop-ProcessCleanly -Proc $proc -Hwnd $hwnd
        }

        return [PSCustomObject]@{
            app = $Name
            private_bytes = $privBytes
            working_set_bytes = $wsBytes
            peak_working_set_bytes = $peakWsBytes
            first_present_ms = $reportedFirstMs
            window_visible_ms = $firstVisibleMs
            idle_cpu_ms = $idleCpuMs
            idle_window_secs = $IdleSecs
            thread_count = $threads
            window_dpi = $windowDpi
            print_window_ok = $cap.Ok
            width = $cap.Width
            height = $cap.Height
            checks = $checks
            exit_code = if ($proc.HasExited) { $proc.ExitCode } else { $null }
            stdout = $stdout.Trim()
            stderr = $stderr.Trim()
        }
    } finally {
        if ($null -ne $bmpMain) { $bmpMain.Dispose() }
        if ($null -ne $bmpExtra) { $bmpExtra.Dispose() }
        Stop-ProcessCleanly -Proc $proc -Hwnd $hwnd
    }
}

$sysInfo = Get-SystemInfo
$appResults = @()

Write-Host "System: $($sysInfo.windows_build) | DPI $($sysInfo.system_dpi) ($($sysInfo.scale_percent)%)"
foreach ($g in $sysInfo.gpus) {
    Write-Host "GPU: $($g.name) (driver $($g.driver_version))"
}

$appSpecs = @(
    @{ Name = "bare"; Exe = (Join-Path $ScriptDir "bare.exe"); SelfExiting = $true; CheckMode = "" },
    @{ Name = "counter"; Exe = (Join-Path $ScriptDir "counter.exe"); SelfExiting = $false; CheckMode = "counter" },
    @{ Name = "gallery"; Exe = (Join-Path $ScriptDir "gallery.exe"); SelfExiting = $false; CheckMode = "gallery" },
    @{ Name = "widgets"; Exe = (Join-Path $ScriptDir "widgets.exe"); SelfExiting = $false; CheckMode = "widgets" },
    @{ Name = "frameless"; Exe = (Join-Path $ScriptDir "frameless.exe"); SelfExiting = $false; CheckMode = "frameless" }
)

foreach ($spec in $appSpecs) {
    Write-Host "Running $($spec.Name)..."
    $res = Run-MaraApp -Name $spec.Name -ExePath $spec.Exe -SelfExiting $spec.SelfExiting -CheckMode $spec.CheckMode
    if ($null -ne $res) {
        $appResults += $res
    }
}

$probeResults = $null
$probeScript = Join-Path $ScriptDir "probes\run-windows.ps1"
if (-not $SkipProbes -and (Test-Path $probeScript)) {
    Write-Host "Running probe kit..."
    $probeOut = Join-Path $ResolvedOut "probes"
    New-Item -ItemType Directory -Force -Path $probeOut | Out-Null
    $job = Start-Job -ScriptBlock {
        param($Script, $Out, $Runs, $Idle, $Lat)
        $env:MARA_NO_ACTIVATE = "1"
        & powershell -NoProfile -ExecutionPolicy Bypass -File $Script -Runs $Runs -IdleSecs $Idle -Latency $Lat -OutDir $Out
    } -ArgumentList $probeScript, $probeOut, $ProbeRuns, $IdleSecs, $Latency
    if (Wait-Job $job -Timeout $ProbeTimeoutSecs) {
        Receive-Job $job | Out-Null
        $probeJson = Join-Path $probeOut "results.json"
        if (Test-Path $probeJson) {
            $probeResults = Get-Content $probeJson -Raw | ConvertFrom-Json
        }
    } else {
        Write-Warning "Probe kit timed out after $ProbeTimeoutSecs s; stopping job and stray probes."
        Stop-Job $job -ErrorAction SilentlyContinue
        Get-Process -Name "probe-*" -ErrorAction SilentlyContinue | Stop-Process -Force -ErrorAction SilentlyContinue
    }
    Remove-Job $job -Force -ErrorAction SilentlyContinue
}

$payload = [PSCustomObject]@{
    system = $sysInfo
    apps = $appResults
    probes = $probeResults
}

$resultsPath = Join-Path $ResolvedOut "results.json"
$payload | ConvertTo-Json -Depth 10 | Set-Content -Path $resultsPath -Encoding UTF8

$summaryLines = @()
$summaryLines += "Mara Windows Test Kit Summary"
$summaryLines += "============================="
$summaryLines += "Windows : $($sysInfo.windows_build)"
$summaryLines += "DPI     : $($sysInfo.system_dpi) ($($sysInfo.scale_percent)%)"
foreach ($g in $sysInfo.gpus) {
    $summaryLines += "GPU     : $($g.name) (driver $($g.driver_version))"
}
$summaryLines += ""
$summaryLines += "Apps:"
$summaryLines += ($appResults | ForEach-Object {
    [PSCustomObject]@{
        App = $_.app
        "Priv MB" = if ($_.private_bytes) { [math]::Round($_.private_bytes / 1MB, 1) } else { "n/a" }
        "WS MB" = if ($_.working_set_bytes) { [math]::Round($_.working_set_bytes / 1MB, 1) } else { "n/a" }
        "1st ms" = $_.first_present_ms
        "Idle ms" = $_.idle_cpu_ms
        Threads = $_.thread_count
        DPI = $_.window_dpi
        PrintWin = $_.print_window_ok
    }
} | Format-Table -AutoSize | Out-String)

foreach ($a in $appResults) {
    if ($a.checks) {
        if ($null -ne $a.checks.click_ok) {
            $summaryLines += "Check counter click  : ok=$($a.checks.click_ok) (pixels_changed=$($a.checks.pixels_changed_after_click))"
        }
        if ($null -ne $a.checks.scroll_ok) {
            $summaryLines += "Check gallery scroll : ok=$($a.checks.scroll_ok) (pixels_changed=$($a.checks.scroll_pixels_changed))"
        }
        if ($null -ne $a.checks.resize_ok) {
            $summaryLines += "Check gallery resize : ok=$($a.checks.resize_ok) (edge_black=$($a.checks.resize_edge_black_pixels -join ','))"
        }
        if ($null -ne $a.checks.type_ok) {
            $summaryLines += "Check widgets typing : ok=$($a.checks.type_ok) (pixels_changed=$($a.checks.type_pixels_changed))"
        }
        if ($a.checks.nchittest) {
            $summaryLines += ""
            $summaryLines += "Frameless WM_NCHITTEST (ok=$($a.checks.nchittest_ok)):"
            $summaryLines += ($a.checks.nchittest | Format-Table -AutoSize | Out-String)
        }
    }
}

if ($probeResults) {
    $windowedProbes = @($probeResults | Where-Object { $_.probe -ne "probe-text" })
    if ($windowedProbes.Count -gt 0) {
        $summaryLines += "Probes:"
        $summaryLines += ($windowedProbes | Group-Object { if ($_.label) { $_.label } else { $_.probe } } | ForEach-Object {
            $g = $_.Group
            [PSCustomObject]@{
                Probe = $_.Name
                Runs = $g.Count
                "Priv MB" = [math]::Round((($g | ForEach-Object { $_.private_bytes / 1MB } | Measure-Object -Average).Average), 1)
                "WS MB" = [math]::Round((($g | ForEach-Object { $_.working_set_bytes / 1MB } | Measure-Object -Average).Average), 1)
                "1st ms" = [math]::Round((($g | ForEach-Object { $_.first_pixel_ms } | Measure-Object -Average).Average), 1)
                "Avg ms" = [math]::Round((($g | ForEach-Object { $_.frame_avg_ms } | Measure-Object -Average).Average), 2)
                "Idle ms" = [math]::Round((($g | ForEach-Object { $_.idle_cpu_ms } | Measure-Object -Average).Average), 1)
                Threads = [math]::Round((($g | ForEach-Object { $_.thread_count } | Measure-Object -Average).Average), 1)
                Hint = $g[0].memory_hint
            }
        } | Format-Table -AutoSize | Out-String)
    }
}

$summaryPath = Join-Path $ResolvedOut "summary.txt"
$summaryLines -join "`r`n" | Set-Content -Path $summaryPath -Encoding UTF8
Write-Host ""
Write-Host ($summaryLines -join "`n")
Write-Host "Wrote $resultsPath and $summaryPath"
