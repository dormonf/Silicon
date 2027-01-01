# Run after reviewing the hosted release and comparing both artifacts with SHA256SUMS.txt.
# Only the public key is part of the source. The hosted simulation supplies its own ephemeral signer.
[CmdletBinding()]
param(
    [Parameter(Mandatory)][string]$Directory,
    [Security.Cryptography.ECDsaCng]$FixtureKey
)
$ErrorActionPreference = 'Stop'
$version = (Select-String -LiteralPath "$PSScriptRoot\..\Cargo.toml" -Pattern '^version = "(\d+\.\d+\.\d+)"').Matches[0].Groups[1].Value
$msi = Join-Path $Directory 'Silicon-Windows-x64.msi'
$zip = Join-Path $Directory 'Silicon-Windows-x64.zip'
$manifest = [ordered]@{
    version = $version
    msi = (Get-FileHash -LiteralPath $msi -Algorithm SHA256).Hash.ToLowerInvariant()
    zip = (Get-FileHash -LiteralPath $zip -Algorithm SHA256).Hash.ToLowerInvariant()
}
$signer = $FixtureKey
if ($FixtureKey) {
    if ($env:RUNNER_ENVIRONMENT -ne 'github-hosted' -or $env:GITHUB_ACTIONS -ne 'true') {
        throw 'Test key permitted on hosted fixtures only'
    }
} else {
    $key = [Security.Cryptography.CngKey]::Open('Silicon Stable Updates v1')
    $public = [Convert]::ToBase64String($key.Export([Security.Cryptography.CngKeyBlobFormat]::EccPublicBlob))
    $expected = (Get-Content -LiteralPath "$PSScriptRoot\..\src\update\public-key.txt" -Raw).Trim()
    if ($public -cne $expected) {throw 'The signing key does not match the installed updater'}
    $signer = [Security.Cryptography.ECDsaCng]::new($key)
    $sums = Get-Content -LiteralPath (Join-Path $Directory 'SHA256SUMS.txt')
    foreach ($type in 'zip','msi') {
        if ($sums -cnotcontains "$($manifest[$type])  Silicon-Windows-x64.$type") {throw 'Build digest mismatch'}
    }
    $wi = New-Object -ComObject WindowsInstaller.Installer
    $db = $wi.OpenDatabase((Resolve-Path -LiteralPath $msi).Path, 0)
    $query = $db.OpenView("SELECT Value FROM Property WHERE Property = 'ProductVersion'")
    $query.Execute()
    if ($query.Fetch().StringData(1) -cne $version) {throw 'Unexpected MSI version'}
}
try {
    $body = ('Silicon Windows x64 stable', $version, $manifest.msi, $manifest.zip, '') -join [char]10
    $sig = $signer.SignData([Text.Encoding]::ASCII.GetBytes($body), [Security.Cryptography.HashAlgorithmName]::SHA256)
    $manifest.signature = [Convert]::ToBase64String($sig)
    $manifest | ConvertTo-Json | Set-Content -LiteralPath (Join-Path $Directory 'Silicon-Update.json') -Encoding ascii
} finally {
    if (!$FixtureKey) { $signer.Dispose(); $key.Dispose() }
}
