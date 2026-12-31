[CmdletBinding()]
param(
    [ValidateSet('x86', 'x64')]
    [string]$Architecture = 'x64'
)

Set-StrictMode -Version Latest
$ErrorActionPreference = 'Stop'

if (-not (Get-Command rc.exe -ErrorAction SilentlyContinue) -or
    -not (Get-Command link.exe -ErrorAction SilentlyContinue)) {
    throw "Run this script from a Visual Studio Developer PowerShell targeting $Architecture with the Windows SDK."
}

$project = [IO.Directory]::GetParent($PSScriptRoot).FullName
$Architecture = $Architecture.ToLowerInvariant()
$rustTarget, $manifestArchitecture = if ($Architecture -eq 'x86') {
    'i686-pc-windows-msvc', 'x86'
} else {
    'x86_64-pc-windows-msvc', 'amd64'
}
$build = Join-Path $project 'target\package-build'
$resources = Join-Path $build "$rustTarget\resources"
$distribution = Join-Path $project 'target\distribution'

Push-Location -LiteralPath $project
try {
    $metadata = & cargo metadata --locked --no-deps --format-version 1
    if ($LASTEXITCODE -ne 0) {
        throw "Cargo metadata failed with exit code $LASTEXITCODE."
    }
    $package = ($metadata | ConvertFrom-Json).packages | Where-Object { $_.name -eq 'install-rs' }
    $version = $package.version
    $components = ($version -split '[-+]')[0].Split('.')
    $versionParts = @($components | ForEach-Object { [uint16]::Parse($_) }) + 0
    $fileVersion = $versionParts -join ','
    $assemblyVersion = $versionParts -join '.'
    $filename = "InstallRs-$version-windows-$Architecture.exe"

    $null = New-Item -ItemType Directory -Force -Path $resources, $distribution
    $license = [IO.File]::ReadAllText((Join-Path $project 'LICENSE')) + [Environment]::NewLine +
        [IO.File]::ReadAllText((Join-Path $project 'assets\zstd-licenses.txt'))
    [IO.File]::WriteAllText((Join-Path $resources 'LICENSE'), $license, [Text.UTF8Encoding]::new($false))
    $manifest = @"
<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<assembly xmlns="urn:schemas-microsoft-com:asm.v1" manifestVersion="1.0">
  <assemblyIdentity type="win32" name="InstallRs.Setup" version="$assemblyVersion" processorArchitecture="$manifestArchitecture" />
  <dependency>
    <dependentAssembly>
      <assemblyIdentity type="win32" name="Microsoft.Windows.Common-Controls" version="6.0.0.0" processorArchitecture="$manifestArchitecture" publicKeyToken="6595b64144ccf1df" language="*" />
    </dependentAssembly>
  </dependency>
  <trustInfo xmlns="urn:schemas-microsoft-com:asm.v3">
    <security>
      <requestedPrivileges>
        <requestedExecutionLevel level="asInvoker" uiAccess="false" />
      </requestedPrivileges>
    </security>
  </trustInfo>
  <compatibility xmlns="urn:schemas-microsoft-com:compatibility.v1">
    <application>
      <supportedOS Id="{8e0f7a12-bfb3-4fe8-b9a5-48fd50a15a9a}" />
    </application>
  </compatibility>
  <application xmlns="urn:schemas-microsoft-com:asm.v3">
    <windowsSettings>
      <dpiAwareness xmlns="http://schemas.microsoft.com/SMI/2016/WindowsSettings">PerMonitorV2</dpiAwareness>
    </windowsSettings>
  </application>
</assembly>
"@
    [IO.File]::WriteAllText((Join-Path $resources 'install-rs.manifest'), $manifest, [Text.Encoding]::ASCII)

    $resourceSource = @"
LANGUAGE 0, 0
1 24 "install-rs.manifest"
101 RCDATA "LICENSE"

LANGUAGE 9, 1
1 VERSIONINFO
FILEVERSION $fileVersion
PRODUCTVERSION $fileVersion
FILEOS 0x40004
FILETYPE 1
BEGIN
    BLOCK "StringFileInfo"
    BEGIN
        BLOCK "040904B0"
        BEGIN
            VALUE "FileDescription", "InstallRs Setup"
            VALUE "FileVersion", "$version"
            VALUE "OriginalFilename", "$filename"
            VALUE "ProductName", "InstallRs"
            VALUE "ProductVersion", "$version"
        END
    END
    BLOCK "VarFileInfo"
    BEGIN
        VALUE "Translation", 0x0409, 1200
    END
END
"@
    [IO.File]::WriteAllText((Join-Path $resources 'install-rs.rc'), $resourceSource, [Text.Encoding]::ASCII)
    Push-Location -LiteralPath $resources
    try {
        & rc.exe /nologo /fo install-rs.res install-rs.rc
        if ($LASTEXITCODE -ne 0) {
            throw "Windows resource compilation failed with exit code $LASTEXITCODE."
        }
    } finally {
        Pop-Location
    }

    $compiled = Join-Path $resources 'install-rs.res'
    $resourceHash = (Get-FileHash -LiteralPath $compiled -Algorithm SHA256).Hash
    $compiledResource = Join-Path $resources "install-rs-$resourceHash.res"
    if (-not (Test-Path -LiteralPath $compiledResource)) {
        Copy-Item -LiteralPath $compiled -Destination $compiledResource
    }
    $buildArgs = @(
        'build', '--config', 'scripts/windows-release.toml', '--locked', '--release',
        '--package', 'install-rs', '--bin', 'install-rs', '--target', $rustTarget, '--target-dir', $build
    )
    $previousResource = [Environment]::GetEnvironmentVariable('INSTALL_RS_RELEASE_RESOURCE', 'Process')
    try {
        $env:INSTALL_RS_RELEASE_RESOURCE = $compiledResource
        & cargo @buildArgs
        if ($LASTEXITCODE -ne 0) {
            throw "Release build failed with exit code $LASTEXITCODE."
        }
    } finally {
        [Environment]::SetEnvironmentVariable('INSTALL_RS_RELEASE_RESOURCE', $previousResource, 'Process')
    }

    $built = Get-Item -LiteralPath (Join-Path $build "$rustTarget\release\install-rs.exe")
    if ($built.VersionInfo.ProductVersion -ne $version) {
        throw 'The compiled executable is missing the expected product version.'
    }
    $output = Join-Path $distribution $filename
    Copy-Item -LiteralPath $built.FullName -Destination $output -Force
    $hash = (Get-FileHash -LiteralPath $output -Algorithm SHA256).Hash.ToLowerInvariant()
    [IO.File]::WriteAllText("$output.sha256", "$hash  $filename" + [Environment]::NewLine, [Text.Encoding]::ASCII)
    Copy-Item -LiteralPath (Join-Path $resources 'LICENSE') -Destination $distribution -Force
    Get-Item -LiteralPath $output, "$output.sha256"
} finally {
    Pop-Location
}
