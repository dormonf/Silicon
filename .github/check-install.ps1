$ErrorActionPreference = 'Stop'
if ($env:RUNNER_ENVIRONMENT -ne 'github-hosted' -or $env:RUNNER_OS -ne 'Windows' -or
    $env:GITHUB_ACTIONS -ne 'true') { throw 'Disposable Windows runners only' }
Add-Type -AssemblyName System.Drawing
$appDir = Join-Path $env:LOCALAPPDATA 'Silicon Capture'
$app = Join-Path $appDir 'Silicon.exe'
$dir = Join-Path $env:LOCALAPPDATA 'Silicon'
$ready = Join-Path $dir 'ready.txt'
$link = Join-Path ([Environment]::GetFolderPath('Programs')) 'Silicon.lnk'
$msi = (Resolve-Path -LiteralPath dist\Silicon-Windows-x64.msi).Path
if ((Test-Path $appDir) -or (Test-Path $dir) -or (Test-Path $link)) {throw 'Clean image required'}
function Invoke-SiliconMsi([string]$mode) {
    $job = Start-Process msiexec.exe -ArgumentList @($mode,('"'+$msi+'"'),'/qn','/norestart') -PassThru -Wait -WindowStyle Hidden
    if ($job.ExitCode) { throw "Installer $mode returned $($job.ExitCode)" }
}
function Send-SiliconCommand([string]$cmd) {
    $call = Start-Process $app -ArgumentList $cmd -PassThru -WindowStyle Hidden
    if (!$call.WaitForExit(12000) -or $call.ExitCode) {throw "Silicon $cmd failed"}
}
Invoke-SiliconMsi '/i'
if (!(Test-Path $link) -or (Test-Path $dir)) {throw 'Install shortcut missing or app started early'}
$unpacked = Join-Path $env:RUNNER_TEMP 'SiliconZip'
Expand-Archive -LiteralPath dist\Silicon-Windows-x64.zip -DestinationPath $unpacked
foreach ($file in 'Silicon.exe','Silicon.Studio.exe','Start here.txt','THIRD-PARTY-NOTICES.txt') {
    if ((Get-FileHash -LiteralPath "$appDir\$file").Hash -ne (Get-FileHash -LiteralPath "$unpacked\$file").Hash) {
        throw "ZIP differs from installed $file"
    }
}
Write-Host 'PASS MSI per-user installation, Start menu shortcut and ZIP parity'
$tray = Start-Process $app -ArgumentList '--tray' -PassThru -WindowStyle Hidden
try {
    for ($i=0;$i -lt 100 -and !(Test-Path $ready);$i++) { Start-Sleep -Milliseconds 150 }
    $status = Get-Content -LiteralPath $ready
    if ($status[0] -ne "$($tray.Id)" -or $status[1] -ne 'Ctrl+Alt+S') {throw 'Tray or capture shortcut failed'}
    $profile = [xml](Get-Content -Raw -LiteralPath "$dir\Settings.xml")
    $folder = Join-Path $env:USERPROFILE 'Pictures\Silicon'
    if ($profile.Preferences.Folder -ne $folder -or $profile.Preferences.WelcomePending -ne 'true') {
        throw 'Expected a new, clean distribution profile'
    }
    Write-Host 'PASS first launch, clean library, welcome flag and shortcut registration'
    Send-SiliconCommand '--workspace'
    for ($i=0;$i -lt 80;$i++) {
        $studio = Get-Process -Name 'Silicon.Studio' -ErrorAction SilentlyContinue | Where-Object MainWindowHandle | Select-Object -First 1
        if ($studio) { break }
        Start-Sleep -Milliseconds 200
    }
    if (!$studio) {
        if (Test-Path "$dir\Studio-error.txt") { Get-Content -LiteralPath "$dir\Studio-error.txt" -TotalCount 3 }
        throw 'No visible Silicon workspace'
    }
    Start-Sleep -Milliseconds 1600
    # Save a monitor capture only on this VM. Never upload it as an artifact.
    Send-SiliconCommand '--monitor'
    for ($i=0;$i -lt 80;$i++) {
        $png = Get-ChildItem -LiteralPath $folder -Filter '*.png' -ErrorAction SilentlyContinue | Select-Object -First 1
        if ($png -and $png.Length -gt 0) {break}
        Start-Sleep -Milliseconds 150
    }
    Start-Sleep -Milliseconds 550
    $studio.Refresh()
    if (!$png -or $studio.HasExited -or !$studio.MainWindowHandle) { throw 'Workspace hidden after capture or missing PNG' }
    $image = [Drawing.Bitmap]::new($png.FullName)
    try {
        # Sample the solid Studio header and orange brand. A blended workspace
        # loses those exact RGB values even if its title is still visible.
        $ink = 0
        $orange = 0
        for ($y = 0; $y -lt $image.Height; $y += 3) {
            for ($x = 0; $x -lt $image.Width; $x += 3) {
                $rgb = $image.GetPixel($x,$y).ToArgb() -band 0xffffff
                if ($rgb -eq 0x181b20) { $ink++ }
                if ($rgb -eq 0xff640d) { $orange++ }
            }
        }
        Write-Host "Sampled solid workspace colors ink=$ink orange=$orange"
        if ($ink -lt 1000 -or $orange -lt 8) {throw 'Missing opaque Silicon header and accents'}
    } finally { $image.Dispose() }
    Write-Host 'PASS saved PNG includes opaque Silicon workspace'
} finally {
    if (!$tray.HasExited) { Send-SiliconCommand '--quit' }
    if (!$tray.WaitForExit(10000)) {throw 'Silicon did not quit'}
}
Invoke-SiliconMsi '/x'
if ((Test-Path $app) -or (Test-Path $link) -or !(Test-Path $png.FullName) -or !(Test-Path "$dir\Settings.xml")) {
    throw 'Incomplete removal or lost user data'
}
Write-Host 'PASS clean exit and uninstall with capture and settings preserved'
