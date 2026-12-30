# Times a one-line rebuild of a small Mara app on Windows with link.exe, with the
# rust-lld that comes with the Rust toolchain, and with the `dynamic` feature.
#
#   powershell -NoProfile -ExecutionPolicy Bypass -File tools\windows-link\measure.ps1
#
# Needs what building a Mara app needs anyway (Rust for MSVC, Visual Studio
# Build Tools) and several GB under %TEMP%. No administrator rights, nothing is
# installed or configured, the built program is never started, and the temporary
# folder is removed at the end.
param(
    [string]$Mara = "",
    [int]$Rounds = 5
)

$ErrorActionPreference = "Stop"
if (-not $Mara) { $Mara = Join-Path $PSScriptRoot "..\.." }
$Mara = (Resolve-Path -LiteralPath $Mara).Path
$crate = Join-Path $Mara "crates\mara"
if (-not (Test-Path -LiteralPath $crate)) { throw "no crates\mara under $Mara" }

$version = & rustc -vV
$hostLine = $version | Where-Object { $_ -like "host: *" }
$triple = $hostLine.Substring(6)
if ($triple -notlike "*-windows-msvc") { throw "this needs an MSVC toolchain, rustc reports $triple" }
$sysroot = (& rustc --print sysroot).Trim()
$lld = Join-Path $sysroot "lib\rustlib\$triple\bin\rust-lld.exe"
if (-not (Test-Path -LiteralPath $lld)) { throw "rust-lld.exe not found at $lld" }

$linkerVar = "CARGO_TARGET_" + $triple.ToUpper().Replace("-", "_") + "_LINKER"
$variants = @(
    @{ Name = "link.exe"; Linker = $null; Features = @() },
    @{ Name = "rust-lld"; Linker = "rust-lld.exe"; Features = @() },
    @{ Name = "dynamic"; Linker = $null; Features = @("--features", "mara/dynamic") }
)

# Sets a variable of this process, or removes it for an empty value.
function Set-EnvValue([string]$name, [string]$value) {
    if ($value) { Set-Item -LiteralPath "env:$name" -Value $value }
    elseif (Test-Path -LiteralPath "env:$name") { Remove-Item -LiteralPath "env:$name" }
}

# Everything this script changes in the environment, to put back afterwards.
$saved = @{}
foreach ($name in @($linkerVar, "CARGO_TARGET_DIR", "RUSTFLAGS", "CARGO_ENCODED_RUSTFLAGS")) {
    $saved[$name] = [Environment]::GetEnvironmentVariable($name)
    Set-EnvValue $name ""
}

$work = Join-Path ([IO.Path]::GetTempPath()) ("mara-link-" + [Guid]::NewGuid().ToString("N"))
$app = Join-Path $work "app"
$start = Get-Location

function Write-Text([string]$path, [string]$text) {
    # Without a byte order mark, which cargo's TOML reader need not expect.
    [IO.File]::WriteAllText($path, $text, (New-Object Text.UTF8Encoding($false)))
}

function Write-Main([int]$round) {
    Write-Text (Join-Path $app "src\main.rs") @"
use mara::prelude::*;

fn view(cx: Scope) -> Element {
    let count = cx.signal(0);
    column()
        .padding(24.0)
        .gap(12.0)
        .child(label("edit number $round"))
        .child(text_rx(move || format!("{}", count.get())))
        .child(button("Click me").on_click(move || count.update(|n| *n += 1)))
}

fn main() -> mara::Result<()> {
    App::new().window(Window::new("link test"), view).run()
}
"@
}

# Builds one variant and returns the seconds it took, or $null if it failed.
function Invoke-Build($variant) {
    $env:CARGO_TARGET_DIR = Join-Path $work ("target-" + $variant.Name)
    Set-EnvValue $linkerVar $variant.Linker
    $features = $variant.Features
    $log = Join-Path $work ($variant.Name + ".log")
    # cargo reports on stderr, which must not count as an error here.
    $ErrorActionPreference = "Continue"
    $watch = [Diagnostics.Stopwatch]::StartNew()
    & cargo build @features *> $log
    $code = $LASTEXITCODE
    $watch.Stop()
    if ($code -ne 0) {
        Write-Host "$($variant.Name): build failed, last lines:"
        Get-Content -LiteralPath $log -Tail 25 | Write-Host
        return $null
    }
    return $watch.Elapsed.TotalSeconds
}

# The linker version in the program's header tells which linker really ran:
# lld writes 14.0, Microsoft's linker 14.x with its own minor number.
function Get-LinkerVersion($variant) {
    $exe = Join-Path $work ("target-" + $variant.Name + "\debug\linktest.exe")
    $bytes = [IO.File]::ReadAllBytes($exe)
    $optional = [BitConverter]::ToInt32($bytes, 0x3c) + 24
    return "$($bytes[$optional + 2]).$($bytes[$optional + 3])"
}

try {
    New-Item -ItemType Directory -Path (Join-Path $app "src") | Out-Null
    $cratePath = $crate.Replace("\", "/")
    $shipPath = (Join-Path $Mara "crates\mara-ship").Replace("\", "/")
    # The profile and build script of an app made by `mara-ship new`.
    Write-Text (Join-Path $app "Cargo.toml") @"
[package]
name = "linktest"
version = "0.1.0"
edition = "2024"

[workspace]

[dependencies]
mara = { path = '$cratePath' }

[build-dependencies]
mara-ship = { path = '$shipPath' }

[profile.dev]
debug = "line-tables-only"

[profile.dev.package."*"]
opt-level = 2
debug = false
"@
    Write-Text (Join-Path $app "build.rs") @"
fn main() {
    if let Err(err) = mara_ship::build::run() {
        panic!("failed to embed Windows resources: {err}");
    }
}
"@
    Write-Text (Join-Path $app "mara-ship.toml") @"
[app]
name = "linktest"
version = "0.1.0"
icon = "icon.svg"
"@
    Write-Text (Join-Path $app "icon.svg") @"
<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 128 128"><rect x="8" y="8" width="112" height="112" rx="28" fill="#1e3a5f"/></svg>
"@
    # The versions Mara itself is tested with.
    Copy-Item -LiteralPath (Join-Path $Mara "Cargo.lock") -Destination $app
    Write-Main 0
    Set-Location -LiteralPath $app

    $results = @{}
    foreach ($variant in $variants) {
        Write-Host "$($variant.Name): first build, not timed ..."
        $results[$variant.Name] = @()
        if ($null -eq (Invoke-Build $variant)) {
            $variant.Failed = $true
            # Without the plain build there is nothing to compare with.
            if ($variant.Name -eq "link.exe") { throw "the first build failed" }
        }
    }
    # In turns, so that a busy moment does not fall on one variant only.
    for ($round = 1; $round -le $Rounds; $round++) {
        Write-Main $round
        foreach ($variant in $variants) {
            if ($variant.Failed) { continue }
            $seconds = Invoke-Build $variant
            if ($null -eq $seconds) { $variant.Failed = $true; continue }
            $results[$variant.Name] += $seconds
            Write-Host ("round {0}  {1,-9} {2,6:N2} s" -f $round, $variant.Name, $seconds)
        }
    }

    Write-Host ""
    Write-Host ($version | Select-Object -First 1)
    Write-Host "one-line rebuild, debug, $Rounds rounds, $env:NUMBER_OF_PROCESSORS threads"
    Write-Host ("{0,-9} {1,8} {2,8} {3,8}  {4}" -f "variant", "median", "min", "max", "linker in the exe")
    foreach ($variant in $variants) {
        if ($variant.Failed) {
            Write-Host ("{0,-9} failed, see above" -f $variant.Name)
            continue
        }
        $sorted = @($results[$variant.Name] | Sort-Object)
        $median = ($sorted[[int][Math]::Floor(($sorted.Count - 1) / 2)] + $sorted[[int][Math]::Floor($sorted.Count / 2)]) / 2
        Write-Host ("{0,-9} {1,6:N2} s {2,6:N2} s {3,6:N2} s  {4}" -f $variant.Name, $median, $sorted[0], $sorted[-1], (Get-LinkerVersion $variant))
    }
}
finally {
    Set-Location -LiteralPath $start.Path
    foreach ($name in $saved.Keys) { Set-EnvValue $name $saved[$name] }
    if (Test-Path -LiteralPath $work) {
        # link.exe's PDB server can hold a file for a moment after the last build.
        for ($try = 1; $try -le 5; $try++) {
            Remove-Item -LiteralPath $work -Recurse -Force -ErrorAction SilentlyContinue
            if (-not (Test-Path -LiteralPath $work)) { break }
            Start-Sleep -Seconds 3
        }
        if (Test-Path -LiteralPath $work) { Write-Host "could not remove $work, delete it by hand" }
    }
}
