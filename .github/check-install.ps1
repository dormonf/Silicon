$ErrorActionPreference = 'Stop'
if ($env:RUNNER_ENVIRONMENT -ne 'github-hosted' -or $env:RUNNER_OS -ne 'Windows' -or
    $env:GITHUB_ACTIONS -ne 'true') { throw 'Disposable Windows runners only' }
Add-Type -AssemblyName System.Drawing
$appDir = Join-Path $env:LOCALAPPDATA 'Silicon Capture'
$app = Join-Path $appDir 'Silicon.exe'
$dir = Join-Path $env:LOCALAPPDATA 'Silicon'
$ready = Join-Path $dir 'ready.txt'
$link = Join-Path ([Environment]::GetFolderPath('Programs')) 'Silicon.lnk'
$run = 'HKCU:\Software\Microsoft\Windows\CurrentVersion\Run'
$expectedStartup = '"' + $app + '" --tray'
function Get-SiliconStartup {
    (Get-ItemProperty -LiteralPath $run -ErrorAction SilentlyContinue).'Silicon Capture'
}
if ($null -ne (Get-SiliconStartup)) {throw 'Expected a clean startup configuration'}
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
if ((Get-SiliconStartup) -cne $expectedStartup) {throw 'MSI did not register quiet startup at sign-in'}
Write-Host 'PASS MSI registered the quoted per-user sign-in command without opening Studio'
$unpacked = Join-Path $env:RUNNER_TEMP 'SiliconZip'
Expand-Archive -LiteralPath dist\Silicon-Windows-x64.zip -DestinationPath $unpacked
foreach ($file in 'Silicon.exe','Silicon.Studio.exe','Start here.txt','THIRD-PARTY-NOTICES.txt') {
    if ((Get-FileHash -LiteralPath "$appDir\$file").Hash -ne (Get-FileHash -LiteralPath "$unpacked\$file").Hash) {
        throw "ZIP differs from installed $file"
    }
}
Write-Host 'PASS MSI per-user installation, Start menu shortcut and ZIP parity'
# The hosted display driver only supports OpenGL 1.1. Provide Mesa software
# rendering to this disposable installation after comparing the actual packages.
# No VM drivers or captured images are distributed.
$mesa = Join-Path $env:RUNNER_TEMP 'silicon-mesa'
New-Item -ItemType Directory -Path $mesa | Out-Null
curl.exe -fsSL --proto '=https' --max-time 90 --retry 2 -o "$mesa\mesa.7z" https://github.com/mmozeiko/build-mesa/releases/download/26.3.3/mesa-llvmpipe-x64-26.3.3.7z
if ($LASTEXITCODE -or (Get-FileHash -LiteralPath "$mesa\mesa.7z").Hash -ne '4c4480b7378bc82658dcc7c78a8e0a2cff74490f7738e06771678b3f897fae47') {
    throw 'Unexpected Mesa software renderer archive'
}
& 7z.exe e "$mesa\mesa.7z" '-r' '*.dll' "-o$mesa" -y
if ($LASTEXITCODE -or !(Test-Path "$mesa\opengl32.dll")) {throw 'Software rendering unavailable'}
$testLibraries = @(Get-ChildItem -LiteralPath $mesa -Filter '*.dll' -File)
foreach ($lib in $testLibraries) {
    if (Test-Path -LiteralPath (Join-Path $appDir $lib.Name)) {throw 'Unexpected existing app library'}
    Copy-Item -LiteralPath $lib.FullName -Destination $appDir
}
Write-Host 'Test VM graphics driver is Mesa llvmpipe 26.3.3'
$stub = Join-Path $env:APPDATA 'Greenshot'
New-Item -ItemType Directory -Path $stub | Out-Null
Set-Content -LiteralPath "$stub\Greenshot.ini" -Value @('[Core]', 'RegionHotkey=F9', 'WindowHotkey=Alt + PrintScreen')
$original = (Get-FileHash -LiteralPath "$stub\Greenshot.ini").Hash
$tray = Start-Process $app -PassThru -WindowStyle Hidden
try {
    for ($i=0;$i -lt 100 -and !(Test-Path $ready);$i++) { Start-Sleep -Milliseconds 150 }
    $status = Get-Content -LiteralPath $ready
    if ($status[0] -ne "$($tray.Id)" -or $status[1] -ne 'Ctrl+Alt+S') {throw 'Tray or capture shortcut failed'}
    $profile = [xml](Get-Content -Raw -LiteralPath "$dir\Settings.xml")
    $folder = Join-Path $env:USERPROFILE 'Pictures\Silicon'
    if ($profile.Preferences.Folder -ne $folder -or !(Test-Path -LiteralPath $folder -PathType Container) -or $profile.Preferences.WelcomePending -ne 'true') {
        throw 'Expected a new, clean distribution profile'
    }
    Write-Host 'PASS first launch, clean library, welcome flag and shortcut registration'
    # The first normal launch must show setup without any extra command.
    Add-Type -TypeDefinition @'
using System;
using System.Runtime.InteropServices;
public static class SiliconTestBounds {
    [StructLayout(LayoutKind.Sequential)] public struct Bounds {public int Left,Top,Right,Bottom;}
    [DllImport("user32.dll")] public static extern bool GetWindowRect(IntPtr hWnd, out Bounds rect);
    [DllImport("user32.dll")] public static extern IntPtr GetForegroundWindow();
    [DllImport("user32.dll")] public static extern bool SetForegroundWindow(IntPtr hWnd);
    [DllImport("user32.dll")] public static extern bool PostMessageW(IntPtr hWnd, uint msg, IntPtr wp, IntPtr lp);
    [DllImport("user32.dll")] public static extern bool GetClientRect(IntPtr hWnd, out Bounds rect);
    [DllImport("user32.dll")] public static extern bool PrintWindow(IntPtr hWnd, IntPtr dc, uint flags);
    [DllImport("user32.dll", CharSet=CharSet.Unicode)] public static extern IntPtr FindWindowW(string cls, string title);
    private delegate bool Visitor(IntPtr h, IntPtr arg);
    [DllImport("user32.dll")] private static extern bool EnumWindows(Visitor visit, IntPtr arg);
    [DllImport("user32.dll")] private static extern bool IsWindowVisible(IntPtr h);
    [DllImport("user32.dll")] private static extern uint GetWindowThreadProcessId(IntPtr h, out uint id);
    [DllImport("user32.dll", CharSet=CharSet.Unicode)] private static extern int GetWindowTextW(IntPtr h, System.Text.StringBuilder text, int size);
    // MainWindowHandle can select the transient 16x16 graphics bootstrap window.
    public static IntPtr Library(uint pid) {
        IntPtr found = IntPtr.Zero;
        EnumWindows((h, unused) => {
            GetWindowThreadProcessId(h, out uint owner);
            if (owner != pid || !IsWindowVisible(h)) return true;
            var title = new System.Text.StringBuilder(256);
            GetWindowTextW(h, title, title.Capacity);
            if (title.ToString() != "Silicon" || !GetClientRect(h, out Bounds bounds) ||
                bounds.Right < 500 || bounds.Bottom < 300) return true;
            found = h;
            return false;
        }, IntPtr.Zero);
        return found;
    }
}
'@
    function Wait-SiliconLibrary {
        for ($i=0;$i -lt 100;$i++) {
            $process = Get-Process -Name 'Silicon.Studio' -ErrorAction SilentlyContinue |
                Where-Object { [SiliconTestBounds]::Library($_.Id) -ne [IntPtr]::Zero } | Select-Object -First 1
            if ($process) { return $process }
            Start-Sleep -Milliseconds 200
        }
        throw 'No visible Silicon library with a usable client area'
    }
    $studio = Wait-SiliconLibrary
    $rect = New-Object SiliconTestBounds+Bounds
    $hwnd = [SiliconTestBounds]::Library($studio.Id)
    [void][SiliconTestBounds]::SetForegroundWindow($hwnd)
    Start-Sleep -Milliseconds 2500
    if (Test-Path "$dir\Studio-error.txt") {throw 'Studio could not render the workspace'}
    if (![SiliconTestBounds]::GetWindowRect($hwnd, [ref]$rect)) {throw 'No Studio bounds'}
    $focused = [SiliconTestBounds]::GetForegroundWindow() -eq $hwnd
    Write-Host "Studio bounds $($rect.Left),$($rect.Top) to $($rect.Right),$($rect.Bottom) foreground=$focused"
    # Only render our own generated, empty test fixture. Never export a
    # desktop capture, a personal profile or any actual captured document.
    New-Item -ItemType Directory -Path build\ui-review -Force | Out-Null
    function Save-SiliconFixture([string]$name) {
        if ($studio.HasExited -or [SiliconTestBounds]::Library($studio.Id) -ne $hwnd -or $studio.Path -ne "$appDir\Silicon.Studio.exe") {throw 'Wrong test window'}
        if (Test-Path $folder) {
            if (Get-ChildItem -LiteralPath $folder -File) { throw 'Fixture must be empty' }
        }
        $bounds = New-Object SiliconTestBounds+Bounds
        if (![SiliconTestBounds]::GetClientRect($hwnd,[ref]$bounds)) {throw 'Client bounds unavailable'}
        $client = [Drawing.Bitmap]::new($bounds.Right,$bounds.Bottom,[Drawing.Imaging.PixelFormat]::Format24bppRgb)
        $graphics = [Drawing.Graphics]::FromImage($client)
        $dc = $graphics.GetHdc()
        try { $drawn = [SiliconTestBounds]::PrintWindow($hwnd,$dc,3) }
        finally { $graphics.ReleaseHdc($dc); $graphics.Dispose() }
        try {
            if ($drawn -and ($client.GetPixel(210,22).ToArgb() -band 0xffffff) -eq 0x181b20) {
                $client.Save("$pwd\build\ui-review\$name.png",[Drawing.Imaging.ImageFormat]::Png)
                Write-Host "Prepared $name test layout"
            }
        } finally { $client.Dispose() }
    }
    Save-SiliconFixture 'Welcome'
    # Escape chooses defaults on the new profile. Target this test HWND only.
    [void][SiliconTestBounds]::PostMessageW($hwnd,0x100,[IntPtr]27,[IntPtr]0x10001)
    [void][SiliconTestBounds]::PostMessageW($hwnd,0x101,[IntPtr]27,[IntPtr](-1073676287))
    Start-Sleep -Milliseconds 1400
    $saved = [xml](Get-Content -LiteralPath "$dir\Settings.xml" -Raw)
    if ($saved.Preferences.WelcomePending -ne 'false' -or $saved.Preferences.Keys.string[0] -ne 'Ctrl+Alt+S' -or
        (Get-FileHash -LiteralPath "$stub\Greenshot.ini").Hash -ne $original) {throw 'Default choice failed'}
    Write-Host 'PASS existing configuration preserved and defaults kept'
    Save-SiliconFixture 'Library'
    $screen = [Drawing.Bitmap]::new(1,1)
    $g = [Drawing.Graphics]::FromImage($screen)
    $g.CopyFromScreen(($rect.Left + 210),($rect.Top + 55),0,0,$screen.Size)
    $ref = $screen.GetPixel(0,0)
    Write-Host "Header before capture RGB $($ref.R) $($ref.G) $($ref.B)"
    $g.Dispose()
    $screen.Dispose()
    # Save a monitor capture only on this VM. Never upload it as an artifact.
    Send-SiliconCommand '--monitor'
    for ($i=0;$i -lt 80;$i++) {
        $png = Get-ChildItem -LiteralPath $folder -Filter '*.png' -ErrorAction SilentlyContinue | Select-Object -First 1
        if ($png -and $png.Length -gt 0) {break}
        Start-Sleep -Milliseconds 150
    }
    Start-Sleep -Milliseconds 550
    $studio.Refresh()
    if (!$png -or $studio.HasExited -or [SiliconTestBounds]::Library($studio.Id) -ne $hwnd) { throw 'Workspace hidden after capture or missing PNG' }
    $image = [Drawing.Bitmap]::new($png.FullName)
    try {
        # Sample the solid Studio header and orange brand. A blended workspace
        # loses those exact RGB values even if its title is still visible.
        $ink = 0
        $orange = 0
        for ($y = 0; $y -lt $image.Height; $y += 3) {
            for ($x = 0; $x -lt $image.Width; $x += 3) {
                $rgb = $image.GetPixel($x,$y).ToArgb() -band 0xffffff
                if ($x -le $rect.Left -or $x -ge $rect.Right -or $y -le $rect.Top -or $y -ge $rect.Bottom) {continue}
                if ($rgb -eq 0x181b20) { $ink++ }
                if ($rgb -eq 0xff640d) { $orange++ }
            }
        }
        Write-Host "Sampled solid workspace colors ink=$ink orange=$orange"
        if ($ink -lt 1000 -or $orange -lt 8) {throw 'Missing opaque Silicon header and accents'}
    } finally { $image.Dispose() }
    Write-Host 'PASS saved PNG includes opaque Silicon workspace'
} finally {
    if (Test-Path "$dir\Studio-error.txt") { Get-Content -LiteralPath "$dir\Studio-error.txt" -TotalCount 4 }
    if (!$tray.HasExited) { Send-SiliconCommand '--quit' }
    if (!$tray.WaitForExit(10000)) {throw 'Silicon did not quit'}
}
if (!$studio.WaitForExit(10000)) {
    $studio.Refresh()
    throw "Workspace did not exit. Window=$($studio.MainWindowHandle) Responding=$($studio.Responding)"
}
function Test-SiliconWindowLaunch([string]$mode) {
    $argsForTray = @{}
    if ($mode -eq 'explicit') { $argsForTray.ArgumentList = '--workspace' }
    $hostProcess = Start-Process $app @argsForTray -PassThru -WindowStyle Hidden
    $library = $null
    try {
        for ($i=0; $i -lt 100; $i++) {
            $info = Get-Content -LiteralPath $ready -ErrorAction SilentlyContinue
            if ($info -and $info[0] -eq "$($hostProcess.Id)" -and $info[1] -eq 'Ctrl+Alt+S') { break }
            Start-Sleep -Milliseconds 100
        }
        if ($i -eq 100) { throw "No tray or shortcut during $mode" }
        if ($mode -in 'second launch','tray click') {
            # A tray-only start must not even spawn Studio, including a hidden window.
            for ($i=0; $i -lt 20; $i++) {
                if ($hostProcess.HasExited -or (Get-Process -Name 'Silicon.Studio' -ErrorAction SilentlyContinue)) {
                    throw "Expected only the tray before $mode"
                }
                Start-Sleep -Milliseconds 100
            }
            if ($mode -eq 'second launch') {
                $open = Start-Process $app -PassThru -WindowStyle Hidden
                if (!$open.WaitForExit(10000) -or $open.ExitCode) { throw 'Second launch did not forward to the tray' }
            } else {
                # Deliver the left-button notification used by the Windows shell.
                $window = [SiliconTestBounds]::FindWindowW('Silicon.Capture.Host.v1','Silicon')
                if (!$window -or ![SiliconTestBounds]::PostMessageW($window,(0x8000 + 60),[IntPtr]0,[IntPtr]0x202)) {
                    throw 'Tray click notification failed'
                }
            }
        }
        $library = Wait-SiliconLibrary
        Start-Sleep -Milliseconds 1000
        if ($library.HasExited -or [SiliconTestBounds]::Library($library.Id) -eq [IntPtr]::Zero -or
            $library.Path -ne "$appDir\Silicon.Studio.exe" -or
            $hostProcess.HasExited -or (Get-Content $ready -First 1) -ne "$($hostProcess.Id)" -or
            ([xml](Get-Content "$dir\Settings.xml" -Raw)).Preferences.WelcomePending -ne 'false' -or
            @(Get-Process -Name 'Silicon.Studio').Count -ne 1) {
            throw "Expected one visible library on the original tray during $mode"
        }
        Write-Host "PASS $mode opened one library on the same tray after setup"
    } finally {
        if (!$hostProcess.HasExited) { Send-SiliconCommand '--quit' }
        if (!$hostProcess.WaitForExit(10000) -or ($library -and !$library.WaitForExit(10000))) { throw "Exit failed for $mode" }
    }
}
Test-SiliconWindowLaunch 'second launch'
Test-SiliconWindowLaunch 'tray click'
Test-SiliconWindowLaunch 'explicit'
$settingsPath = Join-Path $dir 'Settings.xml'
$prior = [IO.File]::ReadAllText($settingsPath)
try {
    $doc = $prior -replace '<StartMinimized>[^<]*</StartMinimized>', ''
    [IO.File]::WriteAllText($settingsPath, $doc.Replace('</Preferences>', '<StartMinimized>false</StartMinimized></Preferences>'))
    Test-SiliconWindowLaunch 'minimize disabled'
} finally { [IO.File]::WriteAllText($settingsPath, $prior) }
& "$PSScriptRoot\check-signin-ui.ps1" -Exe $app
foreach ($lib in $testLibraries) {
    $copy = Join-Path $appDir $lib.Name
    if ((Get-FileHash -LiteralPath $copy).Hash -eq (Get-FileHash -LiteralPath $lib.FullName).Hash) {
        Remove-Item -LiteralPath $copy
    }
}
& "$PSScriptRoot\check-startup.ps1" -Exe $app
Invoke-SiliconMsi '/x'
if ((Test-Path $app) -or (Test-Path $link) -or !(Test-Path $png.FullName) -or !(Test-Path "$dir\Settings.xml")) {
    throw 'Incomplete removal or lost user data'
}
Write-Host 'PASS clean exit and uninstall with capture and settings preserved'
if ($null -ne (Get-SiliconStartup)) {throw 'MSI left a startup command after removal'}
Write-Host 'PASS MSI removed its own sign-in entry'

# A replacement entry must survive both installation and removal. Only use
# an inert value on this disposable runner, never run the replacement.
$other = 'Silicon test fixture (unrelated)'
New-ItemProperty -LiteralPath $run -Name 'Silicon Capture' -Value $other -PropertyType String | Out-Null
try {
    Invoke-SiliconMsi '/i'
    if ((Get-SiliconStartup) -cne $other) {throw 'MSI overwrote a foreign entry'}
    Invoke-SiliconMsi '/x'
    if ((Get-SiliconStartup) -cne $other) {throw 'MSI uninstaller removed a foreign entry'}
    Write-Host 'PASS a different startup entry survived install and uninstall'
} finally {
    if ((Get-SiliconStartup) -ceq $other) {Remove-ItemProperty -LiteralPath $run -Name 'Silicon Capture'}
}
