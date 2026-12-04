# Read imports from our freshly built PE; works without dumpbin or a Windows SDK.
function Get-WindowsExeImports([string] $Path) {
    $reader = [IO.BinaryReader]::new([IO.File]::OpenRead($Path))
    try {
        $stream = $reader.BaseStream
        if ($reader.ReadUInt16() -ne 0x5a4d) { throw 'Expected an MZ executable.' }
        $stream.Position = 0x3c
        $stream.Position = $reader.ReadUInt32()
        if ($reader.ReadUInt32() -ne 0x4550 -or $reader.ReadUInt16() -ne 0x8664) {
            throw 'Expected an x64 PE executable.'
        }
        $sectionCount = $reader.ReadUInt16()
        $stream.Position += 12
        $optionalSize = $reader.ReadUInt16()
        $stream.Position += 2
        $optional = $stream.Position
        if ($reader.ReadUInt16() -ne 0x20b) { throw 'Expected a PE32+ optional header.' }
        $stream.Position = $optional + 68
        if ($reader.ReadUInt16() -ne 2) { throw 'Expected a Windows GUI subsystem executable.' }
        $stream.Position = $optional + 108
        $directoryCount = $reader.ReadUInt32()

        $sections = for ($index = 0; $index -lt $sectionCount; $index++) {
            $stream.Position = $optional + $optionalSize + 40 * $index + 12
            @{ Rva = $reader.ReadUInt32(); Size = $reader.ReadUInt32(); Offset = $reader.ReadUInt32() }
        }
        function Convert-ImportRva([long] $Rva) {
            foreach ($section in $sections) {
                $delta = $Rva - $section.Rva
                if ($delta -ge 0 -and $delta -lt $section.Size) { return $section.Offset + $delta }
            }
            throw "PE import RVA is not backed by a file section: $Rva"
        }

        # Ordinary imports (entry 1) and delay-load imports (entry 13).
        foreach ($index in @(1, 13)) {
            if ($directoryCount -le $index) { continue }
            $stream.Position = $optional + 112 + 8 * $index
            $tableRva = $reader.ReadUInt32()
            $tableSize = $reader.ReadUInt32()
            if ($tableRva -eq 0) { continue }
            $descriptorSize = if ($index -eq 1) { 20 } else { 32 }
            $table = Convert-ImportRva $tableRva
            for ($offset = 0; $offset + $descriptorSize -le $tableSize; $offset += $descriptorSize) {
                $stream.Position = $table + $offset
                if ($index -eq 1) {
                    $stream.Position += 12
                    $nameRva = $reader.ReadUInt32()
                } else {
                    $attributes = $reader.ReadUInt32()
                    $nameRva = $reader.ReadUInt32()
                    if ($nameRva -ne 0 -and $attributes -ne 1) { throw 'Unsupported PE delay import addressing.' }
                }
                if ($nameRva -eq 0) { break }
                $stream.Position = Convert-ImportRva $nameRva
                $name = [Text.StringBuilder]::new()
                while (($byte = $reader.ReadByte()) -ne 0) { [void] $name.Append([char] $byte) }
                $name.ToString().ToLowerInvariant()
            }
        }
    } finally {
        $reader.Dispose()
    }
}
