# Both runtime executables are native Rust. The build does not start either app.
[CmdletBinding()]
param([switch]$Test,[switch]$Online,[ValidateRange(1,16)][int]$Jobs=2)
$ErrorActionPreference='Stop'
Push-Location $PSScriptRoot
try {
    $package=Join-Path $PSScriptRoot 'bin\Silicon-Rust'
    [void][IO.Directory]::CreateDirectory($package)
    [void][IO.Directory]::CreateDirectory((Join-Path $PSScriptRoot 'build'))
    if (!(Test-Path -LiteralPath '.\assets\Silicon.ico')) { & .\Icon.ps1 }
    $flags=@('--release','--locked','-j',"$Jobs")
    if (!$Online) { $flags+='--offline' }
    & cargo build --bins @flags
    if ($LASTEXITCODE) { throw 'Rust build failed.' }
    if ($Test) {
        & cargo test @flags -- --test-threads=1 --nocapture | Tee-Object -FilePath .\build\rust-tests.txt
        if ($LASTEXITCODE) { throw 'Rust checks failed.' }
    }
    Copy-Item -LiteralPath '.\target\release\Silicon.exe' -Destination $package -Force
    Copy-Item -LiteralPath '.\target\release\SiliconStudio.exe' -Destination (Join-Path $package 'Silicon.Studio.exe') -Force
    Copy-Item -LiteralPath '.\README.md' -Destination $package -Force
    Write-Output "Built Silicon in $package. No app launched."
} finally { Pop-Location }
