# Exercise Studio's real Workspace controls on the clean, disposable MSI fixture.
param([Parameter(Mandatory)][string]$Exe)
$ErrorActionPreference = 'Stop'
if ($env:RUNNER_ENVIRONMENT -ne 'github-hosted' -or $env:RUNNER_OS -ne 'Windows' -or
    $env:GITHUB_ACTIONS -ne 'true' -or $Exe -ne "$env:LOCALAPPDATA\Silicon Capture\Silicon.exe") {
    throw 'Disposable Windows MSI fixture only'
}
$dir = Join-Path $env:LOCALAPPDATA 'Silicon'
$settings = Join-Path $dir 'Settings.xml'
$studioPath = Join-Path (Split-Path $Exe) 'Silicon.Studio.exe'
$runKey = 'HKCU:\Software\Microsoft\Windows\CurrentVersion\Run'
$command = '"' + $Exe + '" --tray'
if ((Get-Process -Name 'Silicon','Silicon.Studio' -ErrorAction SilentlyContinue) -or
    !(Test-Path (Join-Path (Split-Path $Exe) 'opengl32.dll'))) {throw 'Expected an idle MSI with test rendering available'}

Add-Type -AssemblyName System.Drawing
Add-Type -TypeDefinition @'
using System;
using System.Runtime.InteropServices;
public static class SignInWindow {
    [StructLayout(LayoutKind.Sequential)] public struct Rect { public int Left, Top, Right, Bottom; }
    [StructLayout(LayoutKind.Sequential)] public struct Point { public int X, Y; }
    private delegate bool Visitor(IntPtr h, IntPtr arg);
    [DllImport("user32.dll")] private static extern bool EnumWindows(Visitor visit, IntPtr arg);
    [DllImport("user32.dll")] private static extern bool IsWindowVisible(IntPtr h);
    [DllImport("user32.dll", CharSet=CharSet.Unicode)] private static extern int GetWindowTextW(IntPtr h, System.Text.StringBuilder text, int size);
    [DllImport("user32.dll")] public static extern uint GetWindowThreadProcessId(IntPtr h,out uint pid);
    [DllImport("user32.dll")] public static extern bool SetForegroundWindow(IntPtr h);
    [DllImport("user32.dll")] public static extern IntPtr GetForegroundWindow();
    [DllImport("user32.dll")] public static extern void mouse_event(uint flags,uint x,uint y,uint data,UIntPtr extra);
    [DllImport("user32.dll")] public static extern bool GetClientRect(IntPtr h,out Rect r);
    [DllImport("user32.dll")] public static extern bool PrintWindow(IntPtr h,IntPtr dc,uint flags);
    [DllImport("user32.dll")] public static extern bool ClientToScreen(IntPtr h,ref Point p);
    [DllImport("user32.dll")] public static extern IntPtr WindowFromPoint(Point p);
    [DllImport("user32.dll")] public static extern bool SetCursorPos(int x,int y);
    [DllImport("user32.dll")] public static extern bool SetWindowPos(IntPtr h,IntPtr after,int x,int y,int w,int height,uint flags);
    public static IntPtr Settings() {
        IntPtr found = IntPtr.Zero;
        EnumWindows((h, unused) => {
            if (!IsWindowVisible(h) || !GetClientRect(h, out Rect r) || r.Right < 590 || r.Bottom < 400) return true;
            var title = new System.Text.StringBuilder(80);
            GetWindowTextW(h, title, title.Capacity);
            if (title.ToString() != "Silicon   /   Settings") return true;
            found = h;
            return false;
        }, IntPtr.Zero);
        return found;
    }
}
'@

function Assert-Choice([bool]$enabled) {
    $entry = (Get-ItemProperty -LiteralPath $runKey).'Silicon Capture'
    if (($enabled -and $entry -cne $command) -or (!$enabled -and $null -ne $entry)) {throw "Unexpected Run entry, expected enabled=$enabled"}
    $prefs = ([xml](Get-Content -Raw -LiteralPath $settings)).Preferences
    if ($prefs.StartMinimized -eq 'false' -or $prefs.WelcomePending -ne 'false' -or $prefs.Keys.string[0] -ne 'Ctrl+Alt+S') {
        throw 'Sign-in choice changed tray minimization, onboarding or the capture shortcut'
    }
}

function Assert-Client {
    [uint32]$owner = 0
    [void][SignInWindow]::GetWindowThreadProcessId($window,[ref]$owner)
    if ($studio.HasExited -or $studio.Id -ne $owner -or $studio.Path -ne $studioPath) {throw 'Unexpected Studio client'}
}

function Invoke-ClientClick([int]$x,[int]$y) {
    Assert-Client
    $pt = [SignInWindow+Point]::new()
    $pt.X = $x
    $pt.Y = $y
    if (![SignInWindow]::ClientToScreen($window,[ref]$pt) -or [SignInWindow]::WindowFromPoint($pt) -ne $window -or
        ![SignInWindow]::SetCursorPos($pt.X,$pt.Y)) {throw 'Settings control is not visible'}
    Start-Sleep -Milliseconds 220
    if ([SignInWindow]::GetForegroundWindow() -ne $window -or [SignInWindow]::WindowFromPoint($pt) -ne $window) {
        throw 'Settings lost focus during the hosted test'
    }
    [SignInWindow]::mouse_event(2,0,0,0,[UIntPtr]::Zero)
    try { Start-Sleep -Milliseconds 120 }
    finally { [SignInWindow]::mouse_event(4,0,0,0,[UIntPtr]::Zero) }
    Start-Sleep -Milliseconds 220
    [void][SignInWindow]::SetCursorPos(2,2)
    Start-Sleep -Milliseconds 450
}

# Only the disposable runner's generated Settings client is eligible for review.
function Get-Controls([bool]$workspace) {
    $phase = 'Settings client'
    for ($attempt=0;$attempt -lt 14;$attempt++) {
        Assert-Client
        Start-Sleep -Milliseconds 240
        $r = [SignInWindow+Rect]::new()
        if (![SignInWindow]::GetClientRect($window,[ref]$r) -or $r.Right -lt 590 -or $r.Bottom -lt 400) {continue}
        $bmp = [Drawing.Bitmap]::new($r.Right,$r.Bottom,[Drawing.Imaging.PixelFormat]::Format24bppRgb)
        try {
            $graphics = [Drawing.Graphics]::FromImage($bmp)
            $dc = $graphics.GetHdc()
            try { $drawn = [SignInWindow]::PrintWindow($window,$dc,3) }
            finally { $graphics.ReleaseHdc($dc); $graphics.Dispose() }
            if (!$drawn) {continue}
            if ($workspace -and $attempt -eq 13) {
                $bmp.Save("$pwd\build\ui-review\SignIn-Diagnostic.png",[Drawing.Imaging.ImageFormat]::Png)
            }
            $scale = $r.Right / 740.0
            # Locate the active tab's orange underline and derive the second tab's center.
            $tabX = [int]($r.Right / 4)
            $selectedX = if ($workspace) { $tabX } else { [int]($r.Right / 10) }
            $line = 0
            for ($y=[int](65*$scale);$y -lt 113*$scale;$y++) {
                if (($bmp.GetPixel($selectedX,$y).ToArgb() -band 0xffffff) -eq 0xff640d) { $line=$y; break }
            }
            $phase = 'selected tab'
            if (!$line) {
                if ($workspace -and $attempt -eq 5) { Invoke-ClientClick $tabX ([int](74*$scale)) }
                continue
            }
            if (!$workspace) {return @{X=$tabX;Y=$line-15*$scale}}
            # The second orange heading marks Window behavior. Locate the first
            # two checkbox squares below it and count the dark pixels in each tick.
            $heading = 0
            for ($y=$line+1;$y -lt $r.Bottom-60*$scale;$y++) {
                if (($bmp.GetPixel([int](23*$scale),$y).ToArgb() -band 0xffffff) -eq 0xff640d) { $heading=$y }
            }
            $phase = 'heading'
            if (!$heading) {continue}
            $cx = [int](29*$scale)
            $rows = @()
            $top = 0
            for ($y=$heading+1;$y -lt $r.Bottom-50*$scale -and $rows.Count -lt 2;$y++) {
                $color = $bmp.GetPixel($cx,$y)
                if ($color.R -lt 247) {
                    if (!$top) { $top=$y }
                } elseif ($top) {
                    if ($y-$top -ge 10*$scale -and $y-$top -le 20*$scale) { $rows += [int](($top+$y)/2) }
                    $top=0
                }
            }
            $phase = "checkboxes below $heading, rows $rows"
            if ($rows.Count -ne 2) {continue}
            $ticks = foreach ($cy in $rows) {
                $count=0
                for ($x=$cx-5;$x -le $cx+5;$x++) {
                    for ($y=$cy-5;$y -le $cy+5;$y++) {
                        if ($bmp.GetPixel($x,$y).R -lt 140) { $count++ }
                    }
                }
                $count -gt 3
            }
            # Save is the orange button in the footer. Cancel is its adjacent sibling.
            $footer = $r.Bottom - [int](27*$scale)
            for ($left=[int]($r.Right/2);$left -lt $r.Right;$left++) {
                if (($bmp.GetPixel($left,$footer).ToArgb() -band 0xffffff) -eq 0xff640d) {break}
            }
            $phase = 'Save button'
            if ($left -ge $r.Right) {continue}
            $bmp.Save("$pwd\build\ui-review\SignIn-$($ticks[0]).png",[Drawing.Imaging.ImageFormat]::Png)
            return @{X=$cx;Y=$rows[0];Enabled=$ticks[0];Minimized=$ticks[1];Footer=$footer;Save=$left+32*$scale;Cancel=$left-32*$scale}
        } finally { $bmp.Dispose() }
    }
    throw "Could not identify Settings controls (Workspace=$workspace, $phase)"
}

function Test-Choice([bool]$before,[bool]$save) {
    Assert-Choice $before
    $original = (Get-FileHash $settings).Hash
    $studio = $null
    $tray = Start-Process $Exe -ArgumentList '--settings' -PassThru -WindowStyle Hidden
    try {
        for ($i=0;$i -lt 100;$i++) {
            $window = [SignInWindow]::Settings()
            if ($window -ne [IntPtr]::Zero) {break}
            Start-Sleep -Milliseconds 150
        }
        if ($i -eq 100 -or $tray.HasExited) { throw 'No Settings client on the MSI tray' }
        [uint32]$owner=0
        [void][SignInWindow]::GetWindowThreadProcessId($window,[ref]$owner)
        $studio = Get-Process -Id $owner
        Assert-Client
        # Repeated launches cascade below the VM's 768-pixel desktop. Keep
        # the real client size and position its top-left inside the work area.
        if (![SignInWindow]::SetWindowPos($window,[IntPtr]::Zero,20,20,0,0,1)) {
            throw 'Could not place the synthetic Settings window'
        }
        [void][SignInWindow]::SetForegroundWindow($window)
        [void][SignInWindow]::SetCursorPos(2,2)
        Start-Sleep -Milliseconds 1000
        $tab = Get-Controls $false
        Invoke-ClientClick $tab.X $tab.Y
        $ui = Get-Controls $true
        if ($ui.Enabled -ne $before -or !$ui.Minimized) {throw 'Settings did not reflect the saved sign-in and tray choices'}
        Invoke-ClientClick $ui.X $ui.Y
        $ui = Get-Controls $true
        if ($ui.Enabled -eq $before -or !$ui.Minimized) {throw 'Expected only the first Workspace checkbox to change'}
        Assert-Choice $before
        $button = if ($save) { $ui.Save } else { $ui.Cancel }
        Invoke-ClientClick $button $ui.Footer
        if (!$studio.WaitForExit(10000) -or $studio.ExitCode) {throw 'Settings did not close normally'}
        if (!$save -and (Get-FileHash $settings).Hash -ne $original) {throw 'Cancel modified the profile'}
        Assert-Choice ($before -xor $save)
        Write-Host "PASS Workspace sign-in toggle, initial=$before save=$save, Start minimized and shortcut preserved"
    } finally {
        if ($studio -and !$studio.HasExited -and $studio.Path -eq $studioPath) {
            [void]$studio.CloseMainWindow()
            if (!$studio.WaitForExit(8000)) {throw 'Settings did not exit'}
        }
        if (!$tray.HasExited) {
            $quit = Start-Process $Exe -ArgumentList '--quit' -PassThru -WindowStyle Hidden
            if (!$quit.WaitForExit(10000) -or $quit.ExitCode -or !$tray.WaitForExit(10000)) {throw 'Tray did not exit'}
        }
    }
    Assert-Choice ($before -xor $save)
}
Test-Choice $true $false
Test-Choice $true $true
# A regular launch must remember opt-out before the next Settings session.
$background = Start-Process $Exe -PassThru -WindowStyle Hidden
try {
    for ($i=0; $i -lt 100; $i++) {
        if ((Get-Content "$dir\ready.txt" -First 1 -ErrorAction SilentlyContinue) -eq "$($background.Id)") {break}
        Start-Sleep -Milliseconds 100
    }
    Start-Sleep -Milliseconds 700
    if ($i -eq 100 -or $background.HasExited -or (Get-Process -Name 'Silicon.Studio' -ErrorAction SilentlyContinue)) {
        throw 'Expected a minimized normal launch after sign-in opt-out'
    }
    Assert-Choice $false
    Write-Host 'PASS ordinary tray startup preserved sign-in opt-out'
} finally {
    if (!$background.HasExited) {
        $quit = Start-Process $Exe -ArgumentList '--quit' -PassThru -WindowStyle Hidden
        if (!$quit.WaitForExit(10000) -or $quit.ExitCode -or !$background.WaitForExit(10000)) {throw 'Tray did not exit'}
    }
}
Test-Choice $false $true
Test-Choice $true $false
