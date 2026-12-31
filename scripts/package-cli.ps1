[CmdletBinding()]
param()

Set-StrictMode -Version Latest
$ErrorActionPreference = 'Stop'
$project = [IO.Directory]::GetParent($PSScriptRoot).FullName
$distribution = Join-Path $project 'target\distribution'
$build = Join-Path $project 'target\package-build'
$architecture = 'i686-pc-windows-msvc'

Push-Location -LiteralPath $project
try {
    $metadata = & cargo metadata --locked --no-deps --format-version 1
    if ($LASTEXITCODE -ne 0) { throw "Cargo metadata failed with exit code $LASTEXITCODE." }
    $version = (($metadata | ConvertFrom-Json).packages | Where-Object { $_.name -eq 'install-rs' }).version
    $settingNames = @('INSTALL_RS_TEMPLATE_X86','INSTALL_RS_TEMPLATE_X64')
    $previous = @{}
    foreach ($name in $settingNames) { $previous[$name] = [Environment]::GetEnvironmentVariable($name, 'Process') }
    try {
        foreach ($arch in @('x86','x64')) {
            $file = Join-Path $distribution "InstallRs-$version-windows-$arch.exe"
            if (-not (Test-Path -LiteralPath $file -PathType Leaf)) {
                throw "Build both installer templates using scripts/package-windows.ps1 before building the CLI. Missing $file"
            }
            [Environment]::SetEnvironmentVariable("INSTALL_RS_TEMPLATE_$($arch.ToUpperInvariant())", $file, 'Process')
        }
        & cargo build --config scripts/windows-release.toml --release --locked --package install-rs-pack --bin install-rs-pack --target $architecture --target-dir $build
        if ($LASTEXITCODE -ne 0) { throw "CLI build failed with exit code $LASTEXITCODE." }
    } finally {
        foreach ($name in $settingNames) { [Environment]::SetEnvironmentVariable($name, $previous[$name], 'Process') }
    }

    $output = Join-Path $distribution 'install-rs-pack.exe'
    Copy-Item -LiteralPath (Join-Path $build "$architecture\release\install-rs-pack.exe") -Destination $output -Force
    $hash = (Get-FileHash -LiteralPath $output -Algorithm SHA256).Hash.ToLowerInvariant()
    [IO.File]::WriteAllText("$output.sha256", "$hash  install-rs-pack.exe" + [Environment]::NewLine, [Text.Encoding]::ASCII)
    Get-Item -LiteralPath $output
} finally {
    Pop-Location
}
