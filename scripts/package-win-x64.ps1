#Requires -Version 5.1
[CmdletBinding(DefaultParameterSetName = 'Package')]
param(
    [Parameter(ParameterSetName = 'BuildOnly', Mandatory)] [switch] $BuildOnly,
    [Parameter(ParameterSetName = 'Reuse', Mandatory)] [switch] $SkipBuild,
    [string] $Toolchain = 'stable-x86_64-pc-windows-msvc',
    [string] $OutputDirectory = 'dist',
    [string] $CargoAboutPath
)

Set-StrictMode -Version Latest
$ErrorActionPreference = 'Stop'
. (Join-Path $PSScriptRoot 'pe-imports.ps1')
. (Join-Path $PSScriptRoot 'release-notices.ps1')

function Get-Sha256([string] $Path) {
    (Get-FileHash -LiteralPath $Path -Algorithm SHA256).Hash.ToLowerInvariant()
}

function Write-Utf8([string] $Path, [string] $Text) {
    [IO.File]::WriteAllText($Path, $Text, [Text.UTF8Encoding]::new($false))
}

function Get-CleanCommit {
    $commit = & git rev-parse --verify HEAD
    if ($LASTEXITCODE -ne 0) { throw 'Commit the release sources before packaging.' }
    $dirty = & git --no-optional-locks status --porcelain=v1 --untracked-files=all --ignore-submodules=none
    if ($LASTEXITCODE -ne 0) { throw 'Could not check the source tree.' }
    if ($dirty) { throw "Release builds require a clean source tree:`n$($dirty -join "`n")" }
    return $commit
}

$root = Split-Path -Parent $PSScriptRoot
$target = 'x86_64-pc-windows-msvc'
$selector = "+$Toolchain"
$cargoTarget = Join-Path $root 'target'
$binary = Join-Path $cargoTarget "$target/release/WipeInk.exe"
$receipt = Join-Path $cargoTarget "$target/release/WipeInk.build.json"
$packageName = 'wipeink-app'
$zipName = 'WipeInk-portable-win-x64.zip'
$stage = $null

Push-Location -LiteralPath $root
try {
    if ($env:OS -ne 'Windows_NT' -or -not [Environment]::Is64BitProcess) {
        throw 'Use an x64 PowerShell process on Windows.'
    }
    $commit = Get-CleanCommit
    & git ls-files --error-unmatch -- Cargo.lock LICENSE | Out-Null
    if ($LASTEXITCODE -ne 0) { throw 'Cargo.lock and LICENSE must both be committed.' }
    $lockHash = Get-Sha256 (Join-Path $root 'Cargo.lock')
    $compiler = & rustc $selector --version
    if ($LASTEXITCODE -ne 0 -or $compiler -notmatch '^rustc 1\.98\.0 \(') {
        throw "Release requires stable Rust 1.98.0; selected toolchain: $Toolchain ($compiler)."
    }

    if (-not $SkipBuild) {
        if (Test-Path -LiteralPath $receipt) { Remove-Item -LiteralPath $receipt }
        $previousFlags = $env:CARGO_ENCODED_RUSTFLAGS
        $separator = [char] 31
        $staticFlags = "-C${separator}target-feature=+crt-static"
        if ($previousFlags) {
            $staticFlags = "$previousFlags$separator$staticFlags"
        } else {
            $plainFlags = $env:RUSTFLAGS
            if ($null -eq $plainFlags) { $plainFlags = $env:CARGO_TARGET_X86_64_PC_WINDOWS_MSVC_RUSTFLAGS }
            if ($plainFlags) { $staticFlags = (($plainFlags -split ' ' | Where-Object { $_ }) -join $separator) + $separator + $staticFlags }
        }
        try {
            $env:CARGO_ENCODED_RUSTFLAGS = $staticFlags
            & cargo $selector build --locked --release --target $target --target-dir $cargoTarget --package $packageName --bin WipeInk
            if ($LASTEXITCODE -ne 0) { throw 'The Windows release build failed.' }
        } finally {
            $env:CARGO_ENCODED_RUSTFLAGS = $previousFlags
        }
        if ((Get-CleanCommit) -cne $commit) { throw 'HEAD changed during the release build.' }
        $imports = @(Get-WindowsExeImports $binary | Sort-Object -Unique)
        if ($imports.Count -eq 0) { throw 'The Windows GUI executable contained no PE imports.' }
        $redistributable = @($imports | Where-Object {
            $_ -match '^(?:api-ms-win-crt-|ucrtbase\.|msvcr|msvcp\d|vcruntime|vccorlib|concrt|vcomp|std-|panic_unwind-|dxcompiler\.|dxil\.)'
        })
        if ($redistributable.Count -ne 0) {
            throw "Portable build imports a disallowed runtime DLL: $($redistributable -join ', ')."
        }
        $buildInfo = [ordered] @{
            schemaVersion = 1
            commit = $commit
            cargoLockSha256 = $lockHash
            target = $target
            profile = 'release'
            rustc = $compiler
            executableSha256 = Get-Sha256 $binary
            peImports = $imports
        }
        Write-Utf8 $receipt (($buildInfo | ConvertTo-Json -Depth 4) + "`n")
        if ($BuildOnly) {
            Write-Host "Built $binary from $commit. Receipt: $receipt"
            return
        }
    } else {
        if (-not (Test-Path -LiteralPath $receipt -PathType Leaf)) {
            throw 'No build receipt was found. Run this script with -BuildOnly from the release commit first.'
        }
        $buildInfo = Get-Content -LiteralPath $receipt -Raw -Encoding UTF8 | ConvertFrom-Json
        if ($buildInfo.schemaVersion -ne 1 -or $buildInfo.commit -cne $commit -or
            $buildInfo.cargoLockSha256 -cne $lockHash -or $buildInfo.target -cne $target -or
            $buildInfo.profile -cne 'release' -or $buildInfo.rustc -cne $compiler -or
            $buildInfo.executableSha256 -cne (Get-Sha256 $binary)) {
            throw 'The binary or source differs from the release build receipt. Run -BuildOnly again.'
        }
    }

    $output = $ExecutionContext.SessionState.Path.GetUnresolvedProviderPathFromPSPath($OutputDirectory)
    $stage = Join-Path ([IO.Path]::GetTempPath()) ('wipeink-package-' + [guid]::NewGuid().ToString('N'))
    $contents = Join-Path $stage 'portable'
    [void] (New-Item -ItemType Directory -Path $contents)
    Copy-Item -LiteralPath $binary -Destination $contents
    Copy-Item -LiteralPath $receipt -Destination (Join-Path $contents 'BUILD-INFO.json')
    Copy-Item -LiteralPath (Join-Path $root 'LICENSE') -Destination $contents
    if ((Get-Sha256 (Join-Path $contents 'WipeInk.exe')) -cne $buildInfo.executableSha256) {
        throw 'The executable changed while packaging.'
    }
    New-ReleaseNotices $contents $stage $selector $target $packageName $commit $buildInfo.executableSha256 $CargoAboutPath
    if ((Get-CleanCommit) -cne $commit) { throw 'HEAD changed during packaging.' }

    Add-Type -AssemblyName System.IO.Compression.FileSystem
    $zip = Join-Path $stage $zipName
    [IO.Compression.ZipFile]::CreateFromDirectory($contents, $zip, [IO.Compression.CompressionLevel]::Optimal, $false)
    $sums = Join-Path $stage 'SHA256SUMS.txt'
    $zipHash = Get-Sha256 $zip
    Write-Utf8 $sums "$($buildInfo.executableSha256)  WipeInk.exe`n$zipHash  $zipName`n"

    [void] (New-Item -ItemType Directory -Force -Path $output)
    Copy-Item -LiteralPath (Join-Path $contents 'WipeInk.exe'), $zip, $sums -Destination $output -Force
    Write-Host "Packaged commit $commit in $output"
    Get-Content -LiteralPath $sums
} finally {
    if ($null -ne $stage -and (Test-Path -LiteralPath $stage)) { Remove-Item -LiteralPath $stage -Recurse -Force }
    Pop-Location
}
