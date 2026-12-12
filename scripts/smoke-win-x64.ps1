#Requires -Version 5.1
[CmdletBinding()]
param(
    [string] $PackageDirectory = (Join-Path (Split-Path -Parent $PSScriptRoot) 'dist'),
    [ValidateRange(1, 180)] [int] $TimeoutSeconds = 30
)

Set-StrictMode -Version Latest
$ErrorActionPreference = 'Stop'
$names = @('WipeInk.exe', 'WipeInk-portable-win-x64.zip')
$package = (Resolve-Path -LiteralPath $PackageDirectory).ProviderPath
$checksums = @{}
foreach ($line in (Get-Content -LiteralPath (Join-Path $package 'SHA256SUMS.txt'))) {
    if ($line -cnotmatch '^([a-f0-9]{64})  (WipeInk\.exe|WipeInk-portable-win-x64\.zip)$') {
        throw "Unexpected SHA256SUMS.txt entry: $line"
    }
    if ($checksums.ContainsKey($Matches[2])) { throw "Duplicate SHA-256 entry: $($Matches[2])" }
    $checksums[$Matches[2]] = $Matches[1]
}
foreach ($name in $names) {
    $actual = (Get-FileHash -LiteralPath (Join-Path $package $name) -Algorithm SHA256).Hash
    if ($checksums[$name] -ne $actual) { throw "SHA-256 mismatch: $name" }
}

$testDirectory = Join-Path ([IO.Path]::GetTempPath()) ('wipeink-smoke-' + [guid]::NewGuid().ToString('N'))
$unpacked = Join-Path $testDirectory 'portable'
$originalLocal = $env:LOCALAPPDATA
$originalRoaming = $env:APPDATA
$process = $null
try {
    Expand-Archive -LiteralPath (Join-Path $package $names[1]) -DestinationPath $unpacked
    $exe = Join-Path $unpacked $names[0]
    $build = Get-Content -LiteralPath (Join-Path $unpacked 'BUILD-INFO.json') -Raw | ConvertFrom-Json
    $inventory = Get-Content -LiteralPath (Join-Path $unpacked 'SBOM.spdx.json') -Raw -Encoding UTF8 | ConvertFrom-Json
    if ($build.commit -cnotmatch '^[a-f0-9]{40,64}$' -or $build.target -cne 'x86_64-pc-windows-msvc' -or
        $build.executableSha256 -ne $checksums[$names[0]] -or
        (Get-FileHash -LiteralPath $exe -Algorithm SHA256).Hash -ne $checksums[$names[0]] -or
        $inventory.spdxVersion -cne 'SPDX-2.3') {
        throw 'The extracted application, its build evidence, or its SPDX inventory does not match the release.'
    }
    foreach ($required in @('LICENSE', 'THIRD-PARTY-NOTICES.txt', 'Rust-Standard-Library/COPYRIGHT-library.html')) {
        if (-not (Test-Path -LiteralPath (Join-Path $unpacked $required) -PathType Leaf)) {
            throw "Missing release notice: $required"
        }
    }

    $env:LOCALAPPDATA = Join-Path $testDirectory 'local-app-data'
    $env:APPDATA = Join-Path $testDirectory 'roaming-app-data'
    [void] (New-Item -ItemType Directory -Path $env:LOCALAPPDATA, $env:APPDATA)
    # Do not let an SDK, Cargo, or a previous install on PATH mask missing DLLs.
    $previousPath = $env:PATH
    $previousDataDirectory = $env:WIPEINK_DATA_DIR
    try {
        # Force the normal app-data lookup inside this test's temporary profile.
        $env:WIPEINK_DATA_DIR = $null
        $env:PATH = "$env:SystemRoot\System32;$env:SystemRoot"
        $process = Start-Process -FilePath $exe -WorkingDirectory $unpacked -PassThru
    } finally {
        $env:PATH = $previousPath
        $env:WIPEINK_DATA_DIR = $previousDataDirectory
    }
    $timer = [Diagnostics.Stopwatch]::StartNew()
    do {
        $process.Refresh()
        if ($process.HasExited) { throw "WipeInk exited before showing a window (exit code $($process.ExitCode))." }
        if ($process.MainWindowHandle -ne [IntPtr]::Zero -and $process.MainWindowTitle -clike 'WipeInk*' -and $process.Responding) {
            if (-not $process.CloseMainWindow() -or -not $process.WaitForExit(5000) -or $process.ExitCode -ne 0) {
                throw 'WipeInk did not exit cleanly after closing its native window.'
            }
            Write-Host "Verified the portable SHA-256 checksums and native startup/close for $($build.commit)."
            return
        }
        Start-Sleep -Milliseconds 150
    } while ($timer.Elapsed.TotalSeconds -lt $TimeoutSeconds)
    throw "No responsive WipeInk window appeared within $TimeoutSeconds seconds. Run on a Windows desktop session."
} finally {
    $env:LOCALAPPDATA = $originalLocal
    $env:APPDATA = $originalRoaming
    if ($null -ne $process) {
        try {
            if (-not $process.HasExited) {
                $process.Kill()
                [void] $process.WaitForExit(5000)
            }
        } finally { $process.Dispose() }
    }
    if (Test-Path -LiteralPath $testDirectory) { Remove-Item -LiteralPath $testDirectory -Recurse -Force }
}
