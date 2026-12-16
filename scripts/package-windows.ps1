[CmdletBinding()]
param()

Set-StrictMode -Version Latest
$ErrorActionPreference = 'Stop'

if (-not (Get-Command rc.exe -ErrorAction SilentlyContinue) -or
    -not (Get-Command link.exe -ErrorAction SilentlyContinue)) {
    throw 'Run this script from an x64 Visual Studio Developer PowerShell with the Windows SDK.'
}

$project = [IO.Directory]::GetParent($PSScriptRoot).FullName
$rustTarget = 'x86_64-pc-windows-msvc'
$build = Join-Path $project 'target\package-build'
$resources = Join-Path $build 'resources'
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
    $filename = "InstallRs-$version-windows-x64.exe"

    $null = New-Item -ItemType Directory -Force -Path $resources, $distribution
    Copy-Item -LiteralPath (Join-Path $project 'LICENSE') -Destination $resources -Force
    $manifest = @"
<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<assembly xmlns="urn:schemas-microsoft-com:asm.v1" manifestVersion="1.0">
  <assemblyIdentity type="win32" name="InstallRs.Setup" version="$assemblyVersion" processorArchitecture="amd64" />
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
    Copy-Item -LiteralPath $compiled -Destination $compiledResource -Force
    $buildArgs = @(
        'rustc', '--locked', '--release', '--bin', 'install-rs',
        '--target', $rustTarget, '--target-dir', $build, '--',
        '-C', 'target-feature=+crt-static',
        '-C', 'link-arg=/MANIFEST:NO',
        '-C', "link-arg=$compiledResource"
    )
    & cargo @buildArgs
    if ($LASTEXITCODE -ne 0) {
        throw "Release build failed with exit code $LASTEXITCODE."
    }

    $built = Get-Item -LiteralPath (Join-Path $build "$rustTarget\release\install-rs.exe")
    if ($built.VersionInfo.ProductVersion -ne $version) {
        throw 'The compiled executable is missing the expected product version.'
    }
    $output = Join-Path $distribution $filename
    Copy-Item -LiteralPath $built.FullName -Destination $output -Force
    $hash = (Get-FileHash -LiteralPath $output -Algorithm SHA256).Hash.ToLowerInvariant()
    [IO.File]::WriteAllText("$output.sha256", "$hash  $filename" + [Environment]::NewLine, [Text.Encoding]::ASCII)
    Copy-Item -LiteralPath (Join-Path $project 'LICENSE') -Destination $distribution -Force
    Get-Item -LiteralPath $output, "$output.sha256"
} finally {
    Pop-Location
}
