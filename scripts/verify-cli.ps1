[CmdletBinding()]
param(
    [Parameter(Mandatory)]
    [string]$Cli
)

Set-StrictMode -Version Latest
$ErrorActionPreference = 'Stop'

function Read-BundleText([IO.BinaryReader]$Reader) {
    $length = $Reader.ReadUInt32()
    $bytes = $Reader.ReadBytes($length)
    if ($bytes.Length -ne $length) {
        throw 'Unexpected end of bundle index.'
    }
    return [Text.Encoding]::UTF8.GetString($bytes)
}

function Assert-InstallerBundle(
    [string]$File,
    [uint16]$Machine,
    [string]$Config,
    [byte[]]$Payload,
    [switch]$Zstd
) {
    $reader = [IO.BinaryReader]::new([IO.File]::OpenRead($File))
    try {
        if ($reader.ReadUInt16() -ne 0x5A4D) {
            throw 'Installer is missing the DOS header.'
        }
        $reader.BaseStream.Position = 0x3C
        $reader.BaseStream.Position = $reader.ReadUInt32()
        if ($reader.ReadUInt32() -ne 0x4550 -or $reader.ReadUInt16() -ne $Machine) {
            throw 'Installer PE architecture does not match the requested target.'
        }

        $footer = $reader.BaseStream.Length - 32
        $reader.BaseStream.Position = $footer
        $engineLength = $reader.ReadUInt64()
        $indexLength = $reader.ReadUInt64()
        $magic = [Text.Encoding]::ASCII.GetString($reader.ReadBytes(16))
        $expectedMagic = if ($Zstd) { 'InstallRsBundle3' } else { 'InstallRsBundle2' }
        if ($magic -cne $expectedMagic -or $engineLength -eq 0) {
            throw 'Installer bundle footer does not describe the expected fixture.'
        }

        $reader.BaseStream.Position = $footer - $indexLength
        if ((Read-BundleText $reader) -cne $Config -or $reader.ReadUInt32() -ne 2) {
            throw 'Installer bundle has unexpected settings or resources.'
        }

        if ($reader.ReadByte() -ne 1 -or (Read-BundleText $reader) -cne 'app' -or
            $reader.ReadUInt64() -ne 0 -or $reader.ReadUInt64() -ne 0) {
            throw 'Installer bundle is missing the fixture directory.'
        }
        if ($reader.ReadByte() -ne 0 -or (Read-BundleText $reader) -cne 'app/verify.dat' -or
            $reader.ReadUInt64() -ne $Payload.Length) {
            throw 'Installer bundle has an unexpected fixture file entry.'
        }
        $stored = $reader.ReadUInt64()
        if ($engineLength + $indexLength + $stored -ne $footer -or $reader.BaseStream.Position -ne $footer) {
            throw 'Inconsistent resource lengths in bundle index.'
        }

        $reader.BaseStream.Position = $engineLength
        if ($Zstd) {
            if ($stored -ge $Payload.Length -or $reader.ReadUInt32() -ne 0xFD2FB528L) {
                throw 'Expected a smaller Zstandard frame.'
            }
            return
        }
        if ($stored -ne $Payload.Length) { throw 'Expected the short resource to be stored verbatim.' }
        $actual = $reader.ReadBytes($Payload.Length)
        if ([Convert]::ToBase64String($actual) -cne [Convert]::ToBase64String($Payload)) {
            throw 'Embedded fixture bytes do not match the CLI input.'
        }
    } finally {
        $reader.Dispose()
    }
}

$cliPath = (Resolve-Path -LiteralPath $Cli).ProviderPath
$manifestPath = Join-Path $PSScriptRoot '../packages/install-rs-pack/package.json'
$version = (Get-Content -Raw -LiteralPath $manifestPath | ConvertFrom-Json).version
$brand = 'InstallRs CLI smoke'
$tempRoot = (Resolve-Path -LiteralPath ([IO.Path]::GetTempPath())).ProviderPath
$fixtureName = 'install-rs-cli-smoke-' + [Guid]::NewGuid().ToString('N')
$expectedFixture = Join-Path $tempRoot $fixtureName
$fixture = (New-Item -ItemType Directory -Path $expectedFixture).FullName
try {
    $resources = (New-Item -ItemType Directory -Path (Join-Path $fixture 'resources')).FullName
    $payloadDir = (New-Item -ItemType Directory -Path (Join-Path $resources 'app')).FullName
    # This short payload is smaller stored directly than in a zlib stream.
    $payload = [byte[]](0, 19, 255, 83, 27, 239)
    [IO.File]::WriteAllBytes((Join-Path $payloadDir 'verify.dat'), $payload)
    $configPath = Join-Path $fixture 'package.conf'
    $config = "app_name=$brand" + [char]10 + 'payload_dir=app' + [char]10
    [IO.File]::WriteAllText($configPath, $config, [Text.UTF8Encoding]::new($false))

    foreach ($architecture in 'x64', 'x86') {
        $output = Join-Path $fixture "CLI fixture $architecture.exe"
        & $cliPath --resources $resources --config $configPath --output $output --arch $architecture
        if ($LASTEXITCODE -ne 0) {
            throw "CLI exited with code $LASTEXITCODE for $architecture."
        }

        $machine = if ($architecture -eq 'x64') { 0x8664 } else { 0x014C }
        Assert-InstallerBundle $output $machine $config $payload
        $metadata = (Get-Item -LiteralPath $output).VersionInfo
        if ($metadata.FileDescription -cne "$brand Setup" -or $metadata.ProductName -cne $brand -or
            $metadata.OriginalFilename -cne "$brand-$version-windows-$architecture.exe" -or
            $metadata.ProductVersion -cne $version) {
            throw "Unexpected installer metadata for $architecture."
        }
        Write-Output "Verified CLI installer for $architecture."
    }

    $config += 'compression=zstd' + [char]10
    [IO.File]::WriteAllText($configPath, $config, [Text.UTF8Encoding]::new($false))
    $payload = [byte[]]::new(65536)
    [IO.File]::WriteAllBytes((Join-Path $payloadDir 'verify.dat'), $payload)
    foreach ($architecture in 'x64', 'x86') {
        $output = Join-Path $fixture "CLI Zstd $architecture.exe"
        & $cliPath --resources $resources --config $configPath --output $output --arch $architecture
        if ($LASTEXITCODE -ne 0) { throw "Zstd CLI packaging failed for $architecture." }
        $machine = if ($architecture -eq 'x64') { 0x8664 } else { 0x014C }
        Assert-InstallerBundle $output $machine $config $payload -Zstd
        Write-Output "Verified Zstandard frame for $architecture."
    }
} finally {
    if (Test-Path -LiteralPath $fixture -PathType Container) {
        $owned = Get-Item -LiteralPath $fixture
        if (-not [string]::Equals($owned.FullName, $expectedFixture, [StringComparison]::OrdinalIgnoreCase) -or
            ($owned.Attributes -band [IO.FileAttributes]::ReparsePoint) -ne 0) {
            throw 'Unexpected CLI verification directory. Cleanup skipped.'
        }
        Remove-Item -LiteralPath $owned.FullName -Recurse -Force
    }
}
