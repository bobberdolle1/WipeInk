function Get-NoticeGenerator([string] $Stage, [string] $ToolPath) {
    if (-not $ToolPath) {
        $ProgressPreference = 'SilentlyContinue'
        $asset = 'cargo-about-0.9.3-x86_64-pc-windows-msvc.tar.gz'
        $digest = '9e2942533ef1c592c4a70bdb384cae1550a3f5fc9ae40379b6662e3d2f16fe02'
        $archive = Join-Path $Stage $asset
        $tools = Join-Path $Stage 'tools'
        [void] (New-Item -ItemType Directory -Path $tools)
        Invoke-WebRequest -UseBasicParsing -Uri "https://github.com/EmbarkStudios/cargo-about/releases/download/0.9.3/$asset" -OutFile $archive
        if ((Get-Sha256 $archive) -cne $digest) { throw 'The downloaded cargo-about archive did not match its pinned SHA-256.' }
        & tar.exe -xf $archive -C $tools
        if ($LASTEXITCODE -ne 0) { throw 'The verified cargo-about archive could not be extracted.' }
        $found = @(Get-ChildItem -LiteralPath $tools -Recurse -File -Filter 'cargo-about.exe')
        if ($found.Count -ne 1) { throw 'The cargo-about archive did not contain exactly one tool executable.' }
        $ToolPath = $found[0].FullName
    }
    $version = & $ToolPath --version
    if ($LASTEXITCODE -ne 0 -or $version -cne 'cargo-about 0.9.3') { throw 'License generation requires cargo-about 0.9.3.' }
    return $ToolPath
}

function New-SpdxInventory {
    param($Metadata, $Contents, $PackageName, $Commit, $ExeHash)

    $app = $Metadata.packages | Where-Object { $_.name -ceq $PackageName -and $null -eq $_.source }
    $packages = @{}
    foreach ($package in $Metadata.packages) { $packages[$package.id] = $package }
    $nodes = @{}
    foreach ($node in $Metadata.resolve.nodes) { $nodes[$node.id] = $node }

    $inventory = [Collections.Generic.List[object]]::new()
    $relationships = [Collections.Generic.List[object]]::new()
    $ids = @{}
    $pending = [Collections.Generic.Queue[string]]::new()
    function Get-SpdxId([string] $PackageId) {
        if (-not $ids.ContainsKey($PackageId)) {
            $package = $packages[$PackageId]
            $label = "$($package.name)-$($package.version)" -replace '[^a-zA-Z0-9.-]', '-'
            $ids[$PackageId] = "SPDXRef-Crate-$label-$($ids.Count + 1)"
            $pending.Enqueue($PackageId)
        }
        return $ids[$PackageId]
    }

    $rootId = Get-SpdxId $app.id
    while ($pending.Count -gt 0) {
        $packageId = $pending.Dequeue()
        $package = $packages[$packageId]
        $license = if ($package.license) { $package.license -replace '\s*/\s*', ' OR ' } else { 'NOASSERTION' }
        $entry = [ordered] @{
            SPDXID = $ids[$packageId]
            name = $package.name
            versionInfo = $package.version
            downloadLocation = 'NOASSERTION'
            filesAnalyzed = $false
            licenseDeclared = $license
            licenseConcluded = 'NOASSERTION'
            copyrightText = 'NOASSERTION'
        }
        if ($package.source -ceq 'registry+https://github.com/rust-lang/crates.io-index') {
            $entry.downloadLocation = "https://crates.io/api/v1/crates/$($package.name)/$($package.version)/download"
            $entry.externalRefs = @(@{
                referenceCategory = 'PACKAGE-MANAGER'
                referenceType = 'purl'
                referenceLocator = "pkg:cargo/$($package.name)@$($package.version)"
            })
        }
        if ($packageId -ceq $app.id) {
            $entry.packageFileName = 'WipeInk.exe'
            $entry.checksums = @(@{ algorithm = 'SHA256'; checksumValue = $ExeHash })
        }
        $inventory.Add($entry)
        foreach ($dependency in $nodes[$packageId].deps) {
            if (@($dependency.dep_kinds | Where-Object { $null -eq $_.kind }).Count -gt 0) {
                $relationships.Add(@{
                    spdxElementId = $ids[$packageId]; relationshipType = 'DEPENDS_ON'
                    relatedSpdxElement = Get-SpdxId $dependency.pkg
                })
            }
            if ($dependency.dep_kinds.kind -contains 'build') {
                $relationships.Add(@{
                    spdxElementId = Get-SpdxId $dependency.pkg; relationshipType = 'BUILD_DEPENDENCY_OF'
                    relatedSpdxElement = $ids[$packageId]
                })
            }
        }
    }

    $document = [ordered] @{
        spdxVersion = 'SPDX-2.3'
        dataLicense = 'CC0-1.0'
        SPDXID = 'SPDXRef-DOCUMENT'
        name = "WipeInk-$($app.version)-win-x64"
        documentNamespace = "urn:uuid:$([guid]::NewGuid())"
        creationInfo = @{
            created = [DateTime]::UtcNow.ToString("yyyy-MM-dd'T'HH:mm:ss'Z'", [Globalization.CultureInfo]::InvariantCulture)
            creators = @('Tool: WipeInk release-notices')
        }
        comment = "Cargo metadata for the Windows x64 release at $Commit, including normal and build dependency edges, excluding dev-only edges. This is a package inventory, not an inventory of bytes linked into the executable. Rust standard library notices are shipped separately. Windows SDK/system components are outside the Cargo inventory."
        documentDescribes = @($rootId)
        packages = $inventory
        relationships = $relationships
    }
    Write-Utf8 (Join-Path $Contents 'SBOM.spdx.json') (($document | ConvertTo-Json -Depth 10) + "`n")
}

function New-ReleaseNotices {
    param($Contents, $Stage, $Selector, $Target, $PackageName, $Commit, $ExeHash, $ToolPath)

    $metadataJson = & cargo $Selector metadata --locked --format-version 1 --filter-platform $Target
    if ($LASTEXITCODE -ne 0) { throw 'Could not resolve the locked Windows dependency inventory.' }
    New-SpdxInventory ($metadataJson | ConvertFrom-Json) $Contents $PackageName $Commit $ExeHash

    $generator = Get-NoticeGenerator $Stage $ToolPath
    $previousToolchain = $env:RUSTUP_TOOLCHAIN
    try {
        $env:RUSTUP_TOOLCHAIN = $Selector.Substring(1)
        & $generator generate --locked --fail --workspace --config (Join-Path $PSScriptRoot 'about.toml') `
            --output-file (Join-Path $Contents 'THIRD-PARTY-NOTICES.txt') (Join-Path $PSScriptRoot 'notices.hbs')
        if ($LASTEXITCODE -ne 0) { throw 'Could not generate resolved third-party copyright and license notices.' }
    } finally {
        $env:RUSTUP_TOOLCHAIN = $previousToolchain
    }

    $sysroot = & rustc $Selector --print sysroot
    if ($LASTEXITCODE -ne 0) { throw 'Could not locate the Rust sysroot.' }
    $rustDocs = Join-Path $sysroot 'share/doc/rust'
    $runtimeCopyright = Join-Path $rustDocs 'COPYRIGHT-library.html'
    if (-not (Test-Path -LiteralPath $runtimeCopyright -PathType Leaf)) {
        throw 'Rust standard library copyright notices are missing. Add the rust-docs component to the packaging toolchain.'
    }
    $rustNotices = Join-Path $Contents 'Rust-Standard-Library'
    [void] (New-Item -ItemType Directory -Path $rustNotices)
    Copy-Item -LiteralPath $runtimeCopyright -Destination $rustNotices
    Copy-Item -LiteralPath (Join-Path $rustDocs 'licenses') -Destination $rustNotices -Recurse
}
