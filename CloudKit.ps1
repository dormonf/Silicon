# Produce the source handoff. No test, upload, install or launch is performed.
[CmdletBinding()]
param([switch]$OfflineKit,[switch]$Fetch)
$ErrorActionPreference='Stop'
Add-Type -AssemblyName System.IO.Compression
Add-Type -AssemblyName System.IO.Compression.FileSystem
$dist=Join-Path $PSScriptRoot 'dist'
$stage=Join-Path $PSScriptRoot ('build\source-'+[guid]::NewGuid().ToString('N'))
[void][IO.Directory]::CreateDirectory($dist)
[void][IO.Directory]::CreateDirectory($stage)
$files=@('Cargo.toml','Cargo.lock','build.rs','app.manifest','Silicon.rc','assets\Silicon.ico','CloudKit.ps1','CLOUD-TESTS.md','AGENTS.md','README.md','Icon.ps1','Build.ps1','Install.ps1','Restore.ps1','.gitignore','.github\workflows\silicon-checks.yml','.github\hosted-apps.ps1')
$files+=Get-ChildItem -LiteralPath (Join-Path $PSScriptRoot 'src') -Recurse -File -Filter '*.rs' | ForEach-Object { $_.FullName.Substring($PSScriptRoot.Length+1) }
foreach ($file in $files) {
    $out=Join-Path $stage $file
    [void][IO.Directory]::CreateDirectory([IO.Path]::GetDirectoryName($out))
    [IO.File]::Copy((Join-Path $PSScriptRoot $file),$out)
}
function Write-SiliconZip {
    param([string]$FileName)
    $temp="$stage.zip"
    $zip=[IO.Compression.ZipFile]::Open($temp,[IO.Compression.ZipArchiveMode]::Create)
    try {
        foreach ($path in [IO.Directory]::EnumerateFiles($stage,'*',[IO.SearchOption]::AllDirectories)) {
            $rel=$path.Substring($stage.Length+1).Replace('\','/')
            if ($rel -notlike 'portable/vendor/*' -and ($rel -match '(^|/)(build|target|bin|\.git|\.env)(/|$)|\.(exe|dll|pdb|log|png|jpg|mp4|gif|cs|xaml)$')) {throw "Unexpected entry $rel"}
            [void][IO.Compression.ZipFileExtensions]::CreateEntryFromFile($zip,$path,$rel,[IO.Compression.CompressionLevel]::Optimal)
        }
    } finally { $zip.Dispose() }
    $dest=Join-Path $dist $FileName
    [IO.File]::Copy($temp,$dest,$true)
    [IO.File]::Delete($temp)
    Get-Item -LiteralPath $dest | Select-Object Name,Length
}
try {
    Write-SiliconZip 'Silicon-Rust-Source.zip'
    if ($OfflineKit) {
        # Portable Cargo reads exactly the same Rust source via relative paths.
        # No Windows dependency is needed by the Linux test runner.
        $portable=Join-Path $stage 'portable'
        [void][IO.Directory]::CreateDirectory((Join-Path $portable '.cargo'))
        $manifest=[IO.File]::ReadAllText((Join-Path $stage 'Cargo.toml'))
        $manifest=$manifest.Substring(0,$manifest.IndexOf("[target.")).Replace('build = "build.rs"','autobins = false').Replace('path = "src/','path = "../src/')
        [IO.File]::WriteAllText((Join-Path $portable 'Cargo.toml'),$manifest,[Text.UTF8Encoding]::new($false))
        [IO.File]::Copy((Join-Path $stage 'Cargo.lock'),(Join-Path $portable 'Cargo.lock'))
        Push-Location $portable
        try {
            if ($Fetch) { cargo fetch --quiet }
            else { cargo metadata --offline --format-version 1 | Out-Null }
            if ($LASTEXITCODE) { throw 'Missing portable dependency. Use -OfflineKit -Fetch with network access.' }
            cargo vendor --quiet --locked --offline vendor | Out-Null
            if ($LASTEXITCODE) { throw 'Failed to bundle portable dependencies.' }
            $config=@'
[source.crates-io]
replace-with = "bundled"
[source.bundled]
directory = "vendor"
[net]
offline = true
'@
            [IO.File]::WriteAllText((Join-Path $portable '.cargo\config.toml'),$config,[Text.UTF8Encoding]::new($false))
            cargo metadata --quiet --format-version 1 --offline --locked --filter-platform x86_64-unknown-linux-gnu | Out-Null
            if ($LASTEXITCODE) { throw 'Offline Linux dependency check failed.' }
        } finally { Pop-Location }
        Write-SiliconZip 'Silicon-Cloud-Tests.zip'
    }
} finally {
    $full=[IO.Path]::GetFullPath($stage)
    if ([IO.Path]::GetDirectoryName($full) -eq (Join-Path $PSScriptRoot 'build') -and [IO.Path]::GetFileName($full) -match '^source-[a-f0-9]{32}$') { Remove-Item -LiteralPath $full -Recurse -Force }
}
