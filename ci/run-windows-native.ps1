<#
.SYNOPSIS
Builds and runs Light with the native Windows MSVC toolchain.
.DESCRIPTION
Stages the current source on NTFS for the build, including uncommitted files.
The snapshot is temporary. Cargo build output stays in LocalAppData.
.PARAMETER Repo
Light's checkout, including a \\wsl.localhost\ distribution path. Defaults to the
repository containing this script.
.PARAMETER Smoke
Runs the mock benchmark smoke check instead of opening the launcher.
.PARAMETER LightArgs
Arguments to pass to the interactive Light application.
.EXAMPLE
pwsh -File '.\ci\run-windows-native.ps1' -Smoke
#>
[CmdletBinding()]
param(
    [string] $Repo = (Join-Path $PSScriptRoot '..'),
    [switch] $Smoke,
    [string[]] $LightArgs = @()
)

$ErrorActionPreference = 'Stop'

function Copy-LightSource {
    param([string] $Source, [string] $Destination)

    foreach ($item in Get-ChildItem -LiteralPath $Source -Force) {
        if ($item.Name -in @('.git', 'target', '.venv', '.runs', '__pycache__', 'node_modules', '.env') -or
            $item.Name -like '.env.*') {
            continue
        }
        if ($item.Attributes -band [System.IO.FileAttributes]::ReparsePoint) {
            throw "Source link is unsupported in the native snapshot: $($item.FullName)"
        }
        $copyPath = Join-Path $Destination $item.Name
        if ($item.PSIsContainer) {
            [void][System.IO.Directory]::CreateDirectory($copyPath)
            Copy-LightSource -Source $item.FullName -Destination $copyPath
        } else {
            [System.IO.File]::Copy($item.FullName, $copyPath)
            # Cargo may reuse artifacts from an earlier snapshot whose source
            # had newer timestamps, even when the current bytes differ.
            [System.IO.File]::SetLastWriteTimeUtc($copyPath, [System.DateTime]::UtcNow)
        }
    }
}

$sourceRoot = Get-Item -LiteralPath $Repo -Force
if (!$sourceRoot.PSIsContainer -or ($sourceRoot.Attributes -band [System.IO.FileAttributes]::ReparsePoint) -or
    !(Test-Path -LiteralPath (Join-Path $sourceRoot.FullName 'apps/tui/Cargo.toml') -PathType Leaf)) {
    throw 'Specify the root of the Light checkout with -Repo.'
}

$cargo = (Get-Command cargo.exe -CommandType Application).Source
$rustc = (Get-Command rustc.exe -CommandType Application).Source
$tempRoot = (Get-Item -LiteralPath ([System.IO.Path]::GetTempPath())).FullName.TrimEnd('\')
$stageName = 'LightEngine-native-' + [System.Guid]::NewGuid().ToString('N')
$stagePath = Join-Path $tempRoot $stageName
$targetDir = Join-Path $env:LOCALAPPDATA 'LightEngine/windows-native/target'
[void][System.IO.Directory]::CreateDirectory($stagePath)

try {
    Copy-LightSource -Source $sourceRoot.FullName -Destination $stagePath
    Push-Location -LiteralPath $stagePath
    try {
        $rustVersion = & $rustc -vV
        if ($LASTEXITCODE -ne 0) { exit $LASTEXITCODE }
        $targetLine = $rustVersion | Where-Object { $_ -match '^host: (x86_64|i686|aarch64)-pc-windows-msvc$' }
        if (!$targetLine) { throw 'Light requires a native Windows MSVC Rust toolchain.' }
        $target = $targetLine.Substring('host: '.Length)

        & $cargo build --locked --release --target $target --target-dir $targetDir -p light_tui --bin light
        if ($LASTEXITCODE -ne 0) { exit $LASTEXITCODE }
        $program = Join-Path $targetDir "$target/release/light.exe"
        if ($Smoke) { $LightArgs = @('--smoke-bench') }
        & $program @LightArgs
        exit $LASTEXITCODE
    } finally {
        Pop-Location
    }
} finally {
    $staged = Get-Item -LiteralPath $stagePath -Force
    if (!$staged.PSIsContainer -or $staged.Name -ne $stageName -or $staged.Parent.FullName -ne $tempRoot -or
        ($staged.Attributes -band [System.IO.FileAttributes]::ReparsePoint)) {
        throw 'Native staging directory failed its cleanup path check.'
    }
    Remove-Item -LiteralPath $staged.FullName -Recurse -Force
}
