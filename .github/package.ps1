$ErrorActionPreference = 'Stop'
if ($env:RUNNER_ENVIRONMENT -ne 'github-hosted' -or $env:RUNNER_OS -ne 'Windows') {
    throw 'Use the hosted Windows release workflow'
}
$version = (Get-Content -Raw -LiteralPath Cargo.toml | Select-String -Pattern '(?m)^version = "(\d+\.\d+\.\d+)"').Matches[0].Groups[1].Value
$wix = Join-Path $env:WIX 'bin'
$stage = 'build\package'
New-Item -Path $stage, 'dist' -ItemType Directory | Out-Null
Copy-Item -LiteralPath target\release\Silicon.exe -Destination $stage
Copy-Item -LiteralPath target\release\SiliconStudio.exe -Destination "$stage\Silicon.Studio.exe"
Copy-Item -LiteralPath '.github\Start here.txt' -Destination $stage
& ./.github/third-party.ps1 -OutFile "$stage\THIRD-PARTY-NOTICES.txt"
$files = @(Get-ChildItem -LiteralPath $stage -File)
if ($files.Count -ne 4) { throw 'Unexpected package contents' }
Write-Host "Building Silicon $version for Windows x64"
& "$wix\candle.exe" -nologo -arch x64 "-dProductVersion=$version" -out build\Silicon.wixobj .github\Silicon.wxs
if ($LASTEXITCODE) {throw 'Installer compilation failed'}
& "$wix\light.exe" -nologo -spdb -out dist\Silicon-Windows-x64.msi build\Silicon.wixobj
if ($LASTEXITCODE) {throw 'Installer linking failed'}
Compress-Archive -LiteralPath $files.FullName -DestinationPath dist\Silicon-Windows-x64.zip
Get-ChildItem -LiteralPath dist -File | Where-Object Extension -In '.msi','.zip' |
    Sort-Object Name | ForEach-Object { '{0}  {1}' -f (Get-FileHash -LiteralPath $_.FullName).Hash.ToLowerInvariant(),$_.Name } |
    Set-Content -LiteralPath dist\SHA256SUMS.txt -Encoding ascii
Get-Content -LiteralPath dist\SHA256SUMS.txt
