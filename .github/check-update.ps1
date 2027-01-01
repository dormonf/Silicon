$ErrorActionPreference = 'Stop'
if ($env:RUNNER_ENVIRONMENT -ne 'github-hosted' -or $env:RUNNER_OS -ne 'Windows' -or
    $env:GITHUB_ACTIONS -ne 'true') { throw 'Disposable Windows runners only' }

# Reuse only the synthetic profile and capture from check-install.ps1.
$data = Join-Path $env:LOCALAPPDATA 'Silicon'
$installed = Join-Path $env:LOCALAPPDATA 'Silicon Capture'
$settings = Join-Path $data 'Settings.xml'
$ready = Join-Path $data 'ready.txt'
$status = Join-Path $data 'update-status.txt'
$lastCheck = Join-Path $data 'last-update-check.txt'
$png = Get-ChildItem -LiteralPath "$env:USERPROFILE\Pictures\Silicon" -Filter '*.png' -File | Select-Object -First 1
if (!$png -or !(Test-Path $settings) -or (Test-Path $installed) -or (Test-Path $ready)) {
    throw 'Run after the successful clean install and removal check'
}
$pngHash = (Get-FileHash -LiteralPath $png.FullName).Hash
$fixture = Join-Path $pwd 'build\update-fixture'
$feed = Join-Path $env:RUNNER_TEMP 'Silicon update feed'
$portable = Join-Path $env:RUNNER_TEMP 'Silicon portable'
New-Item -ItemType Directory -Path $feed | Out-Null
$env:SILICON_TEST_FEED = $feed
$name = 'Silicon-Windows-x64'
$version = ([regex]::Match((Get-Content Cargo.toml -Raw), '(?m)^version = "(\d+\.\d+\.\d+)"')).Groups[1].Value
if (!$version -or [version]$version -le [version]'1.1.0') { throw 'Expected a newer Silicon version' }

# Only the public key and transport change in this isolated build of 1.1.0.
# check-published.ps1 separately tests unmodified, publicly shipped binaries.
if ((git -C $fixture rev-parse HEAD) -ne '98de08a506d0fe569e225b7a80cff3f38282bee7') {throw 'Wrong baseline'}
function Get-PreviousPackage([string]$extension, [string]$digest) {
    $file = Join-Path $env:RUNNER_TEMP "Silicon-1.1.0.$extension"
    curl.exe -fsSL --proto '=https' --max-time 90 --retry 2 -o $file "https://github.com/dormonf/Silicon/releases/download/v1.1.0/$name.$extension"
    if ($LASTEXITCODE -or (Get-FileHash -LiteralPath $file).Hash -ne $digest) { throw "Wrong 1.1.0 $extension" }
    return $file
}
$priorMsi = Get-PreviousPackage msi 'b62644aecdec7fa3c94b5ae96bb99315f86b655aec117ec9e87b376ca1eceb69'
$priorZip = Get-PreviousPackage zip '6b678257fbba084f642d9df90497ca3e6cac3a0416b8f5dcbb421198d117fe6e'
Expand-Archive -LiteralPath $priorZip -DestinationPath $portable
Copy-Item -LiteralPath "dist\$name.msi","dist\$name.zip" -Destination $feed
$key = [Security.Cryptography.ECDsaCng]::new(256)
try {
    $public = $key.Key.Export([Security.Cryptography.CngKeyBlobFormat]::EccPublicBlob)
    [IO.File]::WriteAllText("$fixture\src\update\public-key.txt", [Convert]::ToBase64String($public))
    & ./.github/sign-update.ps1 -Directory $feed -FixtureKey $key
} finally { $key.Dispose() }
if (!(Test-Path "$feed\Silicon-Update.json")) { throw 'Missing signed update feed' }
@'
pub(super) fn get(url: &str, limit: usize) -> Result<Vec<u8>, String> {
    let feed = std::path::PathBuf::from(std::env::var_os("SILICON_TEST_FEED").unwrap());
    let file = url.rsplit('/').next().unwrap();
    std::fs::write(feed.join("requested"), file).unwrap();
    match file {
        "Silicon-Update.json" | "Silicon-Windows-x64.zip" | "Silicon-Windows-x64.msi" => {}
        _ => return Err("Unexpected test feed request".into()),
    }
    let body = std::fs::read(feed.join(file)).map_err(|e| e.to_string())?;
    if body.len() > limit { return Err("Fixture exceeds download limit".into()); }
    Ok(body)
}
'@ | Set-Content -LiteralPath "$fixture\src\update\http.rs" -Encoding utf8NoBOM
cargo build --manifest-path "$fixture\Cargo.toml" --target-dir "$pwd\target" --locked --release --features distribution --bin Silicon
if ($LASTEXITCODE) { throw 'Test tray build failed' }
$testTray = Join-Path $pwd 'target\release\Silicon.exe'
if ((Get-Item $testTray).VersionInfo.FileVersion -ne '1.1.0.0') { throw 'Wrong test tray version' }

Add-Type -TypeDefinition @'
using System;
using System.Runtime.InteropServices;
public static class SiliconUpdateProbe {
    [DllImport("user32.dll", CharSet=CharSet.Unicode)]
    public static extern IntPtr FindWindowW(string name, string title);
    [DllImport("user32.dll")]
    public static extern bool PostMessageW(IntPtr window, uint message, IntPtr wp, IntPtr lp);
}
'@
function Invoke-SiliconInstaller([string]$mode, [string]$file) {
    $job = Start-Process msiexec.exe -ArgumentList @($mode,('"'+$file+'"'),'/qn','/norestart') -PassThru -Wait -WindowStyle Hidden
    if ($job.ExitCode) { throw "Installer $mode returned $($job.ExitCode)" }
}
function Wait-ForUpgradeState([scriptblock]$condition, [string]$description) {
    $end = [datetime]::UtcNow.AddSeconds(75)
    do {
        if (& $condition) { return }
        Start-Sleep -Milliseconds 250
    } while ([datetime]::UtcNow -lt $end)
    throw "Timeout waiting for $description. $(Get-Content -LiteralPath $status -Raw -ErrorAction SilentlyContinue)"
}
function Test-SiliconUpgrade([string]$directory, [bool]$automatic) {
    $exe = Join-Path $directory 'Silicon.exe'
    $profileHash = (Get-FileHash -LiteralPath $settings).Hash
    foreach ($path in $lastCheck,$status,"$feed\requested") {
        if (Test-Path -LiteralPath $path) { Remove-Item -LiteralPath $path }
    }
    if (Test-Path $ready) { throw 'Previous tray still running' }
    Copy-Item -LiteralPath $testTray -Destination $exe -Force
    $busy = $null
    if ($automatic) {
        $busy = [Threading.EventWaitHandle]::new($true, [Threading.EventResetMode]::ManualReset, 'Local\Silicon.Studio.1.Active')
    }
    try {
        $old = Start-Process $exe -ArgumentList '--tray' -PassThru -WindowStyle Hidden
        Wait-ForUpgradeState { (Get-Content $ready -First 1 -ErrorAction SilentlyContinue) -eq "$($old.Id)" } 'test tray'
        if ($automatic) {
            Wait-ForUpgradeState { (Get-Content $status -Raw -ErrorAction SilentlyContinue) -match 'ready to install' } 'staged automatic update'
            Start-Sleep -Seconds 6
            if ($old.HasExited) { throw 'Tray exited during Studio activity' }
            Write-Host 'PASS signed update staged and deferred while simulated Studio activity is present'
        } else {
            Start-Sleep -Seconds 8
            if ($old.HasExited -or (Test-Path "$feed\requested")) { throw 'Automatic updates ignored opt-out' }
            $window = [SiliconUpdateProbe]::FindWindowW('Silicon.Capture.Host.v1', 'Silicon')
            if (!$window -or ![SiliconUpdateProbe]::PostMessageW($window, (0x8000 + 67), [IntPtr]::Zero, [IntPtr]::Zero)) {
                throw 'Manual update request failed'
            }
            Write-Host 'PASS opted-out portable tray made no request until manual check'
        }
    } finally { if ($busy) { $busy.Dispose() } }
    Wait-ForUpgradeState {
        $old.HasExited -and (Get-Content $status -Raw -ErrorAction SilentlyContinue) -like "*Updated to Silicon $version*" -and (Test-Path $ready)
    } 'updated tray relaunch'
    $info = Get-Content -LiteralPath $ready
    $new = Get-Process -Id ([int]$info[0])
    if ($new.Path -ne $exe -or $new.Id -eq $old.Id -or $info[1] -ne 'Ctrl+Alt+S') { throw 'Relaunch or shortcut failed' }
    foreach ($file in 'Silicon.exe','Silicon.Studio.exe','Start here.txt','THIRD-PARTY-NOTICES.txt') {
        if ((Get-FileHash "$directory\$file").Hash -ne (Get-FileHash "build\package\$file").Hash) { throw "Wrong updated $file" }
    }
    if ((Get-FileHash $settings).Hash -ne $profileHash -or (Get-FileHash -LiteralPath $png.FullName).Hash -ne $pngHash) {
        throw 'Upgrade modified preferences or capture'
    }
    $quit = Start-Process $exe -ArgumentList '--quit' -WindowStyle Hidden -PassThru
    if (!$quit.WaitForExit(10000) -or $quit.ExitCode -or !$new.WaitForExit(10000)) { throw 'Updated tray did not quit' }
    Write-Host "PASS Silicon $version relaunch, Ctrl+Alt+S registration, package parity, preferences and PNG"
}

Invoke-SiliconInstaller '/i' $priorMsi
$reg = 'HKCU:\Software\dormonf\Silicon'
if ((Get-ItemPropertyValue $reg Version) -ne '1.1.0') { throw 'Expected installed 1.1.0' }
$runKey = 'HKCU:\Software\Microsoft\Windows\CurrentVersion\Run'
$prefs = 'HKCU:\Software\dormonf\SiliconPreferences'
if ($null -ne (Get-ItemProperty -LiteralPath $runKey).'Silicon Capture') {throw 'Unexpected prior startup entry'}
# Model an existing opt-out on this disposable upgrade fixture.
if (!(Test-Path $prefs)) { New-Item -Path $prefs | Out-Null }
New-ItemProperty -LiteralPath $prefs -Name SignInInitialized -Value '1' -PropertyType String | Out-Null
Test-SiliconUpgrade $installed $true
if ((Get-ItemPropertyValue $reg Version) -ne $version) { throw 'MSI registration did not update' }
if ($null -ne (Get-ItemProperty -LiteralPath $runKey).'Silicon Capture') { throw 'Upgrade re-enabled startup' }
Invoke-SiliconInstaller '/x' "$feed\$name.msi"
if (Test-Path "$installed\Silicon.exe") { throw 'Updated MSI did not uninstall' }
if ((Get-ItemPropertyValue $prefs SignInInitialized) -ne '1') {throw 'Uninstall discarded sign-in opt-out'}
Remove-ItemProperty -LiteralPath $prefs -Name SignInInitialized
Write-Host 'PASS MSI upgrade, restart and uninstall preserved sign-in opt-out'
Write-Host 'PASS MSI major upgrade, registration and uninstall'

Set-Content -LiteralPath "$portable\keep.txt" -Value 'unrelated'
Test-SiliconUpgrade $portable $true
if ((Get-ItemPropertyValue $runKey 'Silicon Capture') -cne ('"' + $portable + '\Silicon.exe" --tray')) {
    throw 'Wrong portable startup command'
}
Remove-ItemProperty -LiteralPath $runKey -Name 'Silicon Capture'
if ((Get-Content -LiteralPath "$portable\keep.txt") -ne 'unrelated') { throw 'Portable upgrade touched unrelated file' }
Write-Host 'PASS unattended ZIP upgrade preserves unrelated files'

# Exercise the optional manual path separately from both automatic updates.
$portable = Join-Path $env:RUNNER_TEMP 'Silicon opt out'
Expand-Archive -LiteralPath $priorZip -DestinationPath $portable
$profileText = [IO.File]::ReadAllText($settings)
$profileText = $profileText -replace '<AutomaticUpdates>[^<]*</AutomaticUpdates>', ''
[IO.File]::WriteAllText($settings, $profileText.Replace('</Preferences>', '<AutomaticUpdates>false</AutomaticUpdates></Preferences>'))
Set-Content -LiteralPath "$portable\keep.txt" -Value 'unrelated'
Test-SiliconUpgrade $portable $false
if ($null -ne (Get-ItemProperty -LiteralPath $runKey).'Silicon Capture') { throw 'Restored externally removed startup' }
Write-Host 'PASS ZIP registration and external startup removal respected'
if ((Get-Content -LiteralPath "$portable\keep.txt") -ne 'unrelated') { throw 'Portable upgrade touched unrelated file' }
Write-Host 'PASS manual ZIP upgrade preserves unrelated files'

# The upgraded tray is the production candidate. A startup check must honor
# the same opt-out as the prior version, even with no future daily deadline.
$current = Join-Path $portable 'Silicon.exe'
$optOutHash = (Get-FileHash -LiteralPath $settings).Hash
foreach ($path in $lastCheck,$status) {
    if (Test-Path -LiteralPath $path) { Remove-Item -LiteralPath $path }
}
$optOut = Start-Process $current -ArgumentList '--tray' -PassThru -WindowStyle Hidden
try {
    Wait-ForUpgradeState { (Get-Content $ready -First 1 -ErrorAction SilentlyContinue) -eq "$($optOut.Id)" } 'opted-out startup'
    Start-Sleep -Seconds 8
    if ($optOut.HasExited -or (Test-Path $status) -or (Test-Path $lastCheck) -or
        (Get-FileHash -LiteralPath $settings).Hash -ne $optOutHash) { throw 'Startup ignored automatic update opt-out' }
    Write-Host "PASS Silicon $version skipped startup check with automatic updates off"
} finally {
    if (!$optOut.HasExited) {
        $quit = Start-Process $current -ArgumentList '--quit' -PassThru -WindowStyle Hidden
        if (!$quit.WaitForExit(10000) -or $quit.ExitCode -or !$optOut.WaitForExit(10000)) { throw 'Opted-out tray did not quit' }
    }
}
