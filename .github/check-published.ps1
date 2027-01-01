# Run in a fresh hosted VM per format. No recompilation, update command,
# replacement feed, injected settings or timer manipulation in this test.
param(
    [Parameter(Mandatory)][ValidateSet('msi','zip')][string]$Package,
    [Parameter(Mandatory)][ValidateSet('1.1.0','1.1.1','1.1.2','1.1.3','1.1.4')][string]$Baseline
)
$ErrorActionPreference = 'Stop'
if ($env:RUNNER_ENVIRONMENT -ne 'github-hosted' -or $env:RUNNER_OS -ne 'Windows' -or
    $env:GITHUB_ACTIONS -ne 'true') { throw 'Disposable Windows runners only' }
$version = ([regex]::Match((Get-Content Cargo.toml -Raw), '(?m)^version = "(\d+\.\d+\.\d+)"')).Groups[1].Value
if (!$version -or [version]$version -le [version]$Baseline) {throw 'Expected a newer target'}
$hash = @{
    '1.1.0' = @{
        msi = 'b62644aecdec7fa3c94b5ae96bb99315f86b655aec117ec9e87b376ca1eceb69'
        zip = '6b678257fbba084f642d9df90497ca3e6cac3a0416b8f5dcbb421198d117fe6e'
    }
    '1.1.1' = @{
        msi = '40e5cb242c323708f3d137564190ed785c294f22b08496cbe9b4a6c7dd81753e'
        zip = '5c3456e09f77ed7f62b7b0e3af5fcea592504813c30da41c7f3e081d76e3edee'
    }
    '1.1.2' = @{
        msi = 'c17d79a84543fd84afa364a9b28716e57b60fbe455be0324c02bcb178f6f538d'
        zip = 'bf7bbb7b8380735bf99c6fd76ed907cfd71444eaecfb891590283bc2e0653763'
    }
    '1.1.3' = @{
        msi = '6c5b35efb842c73e4946f1519b9326c95d80317e0cd730e530da1fc30da574db'
        zip = 'df7ddaf004ff986a5d5f67c2521c5fc6d432274874fd0f29f81f2c87f69f3aab'
    }
    '1.1.4' = @{
        msi = '59122b569eeb96377989e1dde97a2fc1d4cc44282a7a1a9d475244c7a86b4f5f'
        zip = 'b8d9501f1b635263265a8996781be995dcdf49134cf02b849a9f46e8ee5c0d6e'
    }
}
$data = Join-Path $env:LOCALAPPDATA 'Silicon'
$installed = Join-Path $env:LOCALAPPDATA 'Silicon Capture'
$reg = 'HKCU:\Software\dormonf\Silicon'
$link = Join-Path ([Environment]::GetFolderPath('Programs')) 'Silicon.lnk'
$captures = Join-Path $env:USERPROFILE 'Pictures\Silicon'
$dir = if ($Package -eq 'msi') { $installed } else { Join-Path $env:RUNNER_TEMP 'Portable Silicon' }
foreach ($path in $installed,$dir,$data,$link,$captures,$reg) {
    if (Test-Path -LiteralPath $path) {throw 'A clean Windows image is required'}
}
$base = 'https://github.com/dormonf/Silicon/releases/download'
$asset = "Silicon-Windows-x64.$Package"
$prior = Join-Path $env:RUNNER_TEMP "baseline.$Package"
curl.exe -fsSL --proto '=https' --max-time 90 --retry 2 -o $prior "$base/v$Baseline/$asset"
if ($LASTEXITCODE -or (Get-FileHash $prior).Hash -ne $hash[$Baseline][$Package]) {throw 'Wrong baseline package'}
if ($Package -eq 'msi') {
    $msi = Start-Process msiexec.exe -ArgumentList @('/i',('"'+$prior+'"'),'/qn','/norestart') -PassThru -Wait -WindowStyle Hidden
    if ($msi.ExitCode -or (Get-ItemPropertyValue $reg Version) -ne $Baseline -or !(Test-Path $link)) {throw 'Baseline MSI failed'}
} else {
    Expand-Archive -LiteralPath $prior -DestinationPath $dir
    Set-Content -LiteralPath "$dir\keep.txt" -Value 'preserve'
}
$exe = Join-Path $dir 'Silicon.exe'
$ready = Join-Path $data 'ready.txt'
$status = Join-Path $data 'update-status.txt'
$settings = Join-Path $data 'Settings.xml'
$stage = Join-Path $dir '.silicon-update-v1'
foreach ($file in 'Silicon.exe','Silicon.Studio.exe') {
    if ((Get-Item "$dir\$file").VersionInfo.FileVersion -ne "$Baseline.0") {throw 'Wrong starting version'}
}
Write-Host "PASS original $Baseline $Package hash and both executable versions"
# Preserve an existing image without ever exporting pixels from the test machine.
Add-Type -AssemblyName System.Drawing
New-Item -Path $captures -ItemType Directory | Out-Null
$kept = Join-Path $captures 'keep.png'
$png = [Drawing.Bitmap]::new(16,16)
try { $png.Save($kept,[Drawing.Imaging.ImageFormat]::Png) } finally { $png.Dispose() }
$pictureHash = (Get-FileHash $kept).Hash

function Wait-SiliconState([scriptblock]$condition, [string]$description, [int]$seconds = 90) {
    $end = [datetime]::UtcNow.AddSeconds($seconds)
    do {
        if (& $condition) { return }
        Start-Sleep -Milliseconds 200
    } while ([datetime]::UtcNow -lt $end)
    $message = Get-Content -LiteralPath $status -Raw -ErrorAction SilentlyContinue
    throw "Timeout waiting for $description. $message"
}

# Exactly one launch. Only read files and process state until the new tray is ready.
$watch = [Diagnostics.Stopwatch]::StartNew()
$old = Start-Process $exe -ArgumentList '--tray' -PassThru -WindowStyle Hidden
Wait-SiliconState { (Get-Content $ready -First 1 -ErrorAction SilentlyContinue) -eq "$($old.Id)" } 'initial tray' 20
$keys = @(Get-Content $ready | Select-Object -Skip 1)
$profileHash = (Get-FileHash $settings).Hash
if ($keys[0] -ne 'Ctrl+Alt+S' -or ([xml](Get-Content $settings -Raw)).Preferences.AutomaticUpdates -eq 'false') {
    throw 'Unexpected default profile'
}
Wait-SiliconState {
    (Get-Content $status -Raw -ErrorAction SilentlyContinue) -like "Silicon $version is ready to install*"
} 'automatic staging'
if ($old.HasExited) {throw "Could not observe staging in $Baseline"}
$manifest = Get-Content "$stage\Silicon-Update.json" -Raw | ConvertFrom-Json
$staged = (Get-FileHash -LiteralPath "$stage\$asset").Hash
if ($manifest.version -ne $version -or $manifest.$Package -ne $staged) {throw 'Staged download mismatch'}
Write-Host "PASS $Baseline discovered $version and staged $asset with SHA256 $staged"
Wait-SiliconState {
    $old.HasExited -and (Get-Content $status -Raw -ErrorAction SilentlyContinue) -eq "Updated to Silicon $version." -and (Test-Path $ready)
} 'automatic restart'
$info = Get-Content -LiteralPath $ready
$new = Get-Process -Id ([int]$info[0])
if ($old.ExitCode -ne 0 -or $new.Path -ne $exe -or $new.Id -eq $old.Id) {throw 'Unexpected process transition'}
if ((Compare-Object $keys @($info | Select-Object -Skip 1)) -or (Get-FileHash $settings).Hash -ne $profileHash -or
    (Get-FileHash $kept).Hash -ne $pictureHash) {throw 'Shortcut, settings or image changed'}
$elapsed = [Math]::Round($watch.Elapsed.TotalSeconds,1)
Write-Host "PASS unattended $Baseline to $version after $elapsed seconds, new PID, same settings, PNG and Ctrl+Alt+S"
foreach ($file in 'Silicon.exe','Silicon.Studio.exe') {
    if ((Get-Item "$dir\$file").VersionInfo.FileVersion -ne "$version.0") {throw "Wrong updated version of $file"}
}
if ($Package -eq 'msi') {
    if ((Get-ItemPropertyValue $reg Version) -ne $version -or !(Test-Path $link)) {throw 'MSI registration or shortcut lost'}
} elseif ((Test-Path $reg) -or (Test-Path $link) -or (Get-Content "$dir\keep.txt") -ne 'preserve') {
    throw 'Portable install touched unrelated data or registered an MSI'
}
# Only after automatic relaunch, independently compare the live files with
# the published ZIP and exercise a real capture using the updated tray.
$archive = Join-Path $env:RUNNER_TEMP 'reference.zip'
curl.exe -fsSL --proto '=https' --max-time 90 --retry 2 -o $archive "$base/v$version/Silicon-Windows-x64.zip"
if ($LASTEXITCODE -or (Get-FileHash $archive).Hash -ne $manifest.zip) {throw 'Published reference mismatch'}
$ref = Join-Path $env:RUNNER_TEMP 'reference'
Expand-Archive -LiteralPath $archive -DestinationPath $ref
foreach ($file in 'Silicon.exe','Silicon.Studio.exe','Start here.txt','THIRD-PARTY-NOTICES.txt') {
    if ((Get-FileHash "$dir\$file").Hash -ne (Get-FileHash "$ref\$file").Hash) {throw "Installed file differs from release: $file"}
}
Wait-SiliconState { !(Test-Path $stage) } 'staging cleanup' 20
$runKey = 'HKCU:\Software\Microsoft\Windows\CurrentVersion\Run'
if ((Get-ItemPropertyValue $runKey 'Silicon Capture') -cne ('"' + $exe + '" --tray')) {
    throw 'Updated installation did not register the expected per-user startup command'
}
Write-Host 'PASS upgraded installation registered the correct quiet Windows sign-in command'
$call = Start-Process $exe -ArgumentList '--monitor' -PassThru -WindowStyle Hidden
if (!$call.WaitForExit(10000) -or $call.ExitCode) {throw 'Capture command failed'}
Wait-SiliconState { Get-ChildItem $captures -Filter '*.png' -File | Where-Object { $_.FullName -ne $kept -and $_.Length -gt 0 } } 'new PNG' 20
if ($new.HasExited -or (Get-Content $ready -First 1) -ne "$($new.Id)") {throw 'Tray restarted unexpectedly'}
Write-Host 'PASS both executable versions, all four package hashes, install type, cleanup and post-update capture'
$quit = Start-Process $exe -ArgumentList '--quit' -WindowStyle Hidden -PassThru
if (!$quit.WaitForExit(10000) -or $quit.ExitCode -or !$new.WaitForExit(10000)) {throw 'Updated tray did not quit'}
if ($Baseline -in '1.1.3','1.1.4') {
    & "$PSScriptRoot\check-startup.ps1" -Exe $exe
}
