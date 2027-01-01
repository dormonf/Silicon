# Compare native Studio clients using only generated files on the disposable VM.
$ErrorActionPreference = 'Stop'
if ($env:RUNNER_ENVIRONMENT -ne 'github-hosted' -or $env:RUNNER_OS -ne 'Windows' -or
    $env:GITHUB_ACTIONS -ne 'true' -or !$env:RUNNER_TEMP) {throw 'Disposable Windows runners only'}
$root = Join-Path $env:RUNNER_TEMP 'silicon-design'
$mesa = Join-Path $env:RUNNER_TEMP 'silicon-mesa'
$out = (Resolve-Path -LiteralPath 'build\ui-review').Path
$package = (Resolve-Path -LiteralPath 'build\package').Path
if ((Test-Path $root) -or !(Test-Path "$mesa\opengl32.dll") -or
    (Get-Process -Name 'Silicon','Silicon.Studio' -ErrorAction SilentlyContinue)) {throw 'Expected a fresh fixture after check-install'}
New-Item -ItemType Directory -Path $root,"$root\images" | Out-Null
curl.exe -fsSL --proto '=https' --max-time 90 --retry 2 -o "$root\before.zip" https://github.com/dormonf/Silicon/releases/download/v1.1.1/Silicon-Windows-x64.zip
if ($LASTEXITCODE -or (Get-FileHash "$root\before.zip").Hash -ne '5c3456e09f77ed7f62b7b0e3af5fcea592504813c30da41c7f3e081d76e3edee') {
    throw 'Unexpected baseline build'
}
Expand-Archive -LiteralPath "$root\before.zip" -DestinationPath "$root\Before"
Copy-Item -LiteralPath $package -Destination "$root\After" -Recurse

Add-Type -AssemblyName System.Drawing
# One generated settings panel for the editor, plus several small library studies.
function New-Example([string]$name, [int]$index) {
    $bitmap = [Drawing.Bitmap]::new(780,480)
    $g = [Drawing.Graphics]::FromImage($bitmap)
    $g.SmoothingMode = 'AntiAlias'
    $g.TextRenderingHint = 'AntiAliasGridFit'
    $accent = [Drawing.ColorTranslator]::FromHtml(@('#1765D0','#D96939','#385B83','#167962','#7657AC','#1995AC','#BB5171','#336B5F')[$index])
    $ink = [Drawing.SolidBrush]::new([Drawing.Color]::FromArgb(25,38,59))
    $color = [Drawing.SolidBrush]::new($accent)
    $title = [Drawing.Font]::new('Segoe UI',20,[Drawing.FontStyle]::Bold)
    $label = [Drawing.Font]::new('Segoe UI',13)
    try {
        $g.Clear([Drawing.Color]::FromArgb(235,241,249))
        if (!$index) {
            $g.DrawString('Settings', $label, $ink, 24, 22)
            $g.FillRectangle([Drawing.Brushes]::White,14,87,175,44)
            $g.FillRectangle($color,14,93,4,32)
            $tabs = 'Display','Sound','Notifications','Power','Storage'
            for ($i=0;$i -lt $tabs.Count;$i++) { $g.DrawString($tabs[$i],$label,$ink,36,(97+49*$i)) }
            $g.DrawString('System   /   Display',$title,$ink,218,33)
            $g.FillRectangle([Drawing.Brushes]::White,220,87,534,182)
            $g.FillRectangle($color,342,130,170,97)
            $g.FillRectangle($ink,518,149,122,78)
            $g.DrawString('1',$title,[Drawing.Brushes]::White,415,158)
            $g.DrawString('2',$title,[Drawing.Brushes]::White,569,169)
            $g.DrawString('Scale and layout',$label,$ink,218,290)
            $g.FillRectangle([Drawing.Brushes]::White,220,332,534,54)
            $g.FillRectangle([Drawing.Brushes]::White,220,389,534,54)
            $g.DrawString('Scale',$label,$ink,242,347)
            $g.DrawString('125%',$label,$ink,564,347)
            $g.DrawString('Display resolution',$label,$ink,242,404)
            $g.DrawString('1920 × 1080',$label,$ink,564,404)
        } elseif ($index % 2) {
            $g.Clear($accent)
            $g.FillEllipse([Drawing.Brushes]::BlanchedAlmond,525,59,157,157)
            $g.FillPolygon([Drawing.Brushes]::Bisque,[Drawing.Point[]]@(
                [Drawing.Point]::new(0,394),[Drawing.Point]::new(318,108),
                [Drawing.Point]::new(660,470),[Drawing.Point]::new(0,480)))
            $g.FillPolygon($ink,[Drawing.Point[]]@(
                [Drawing.Point]::new(0,305),[Drawing.Point]::new(338,370),
                [Drawing.Point]::new(780,137),[Drawing.Point]::new(780,480),[Drawing.Point]::new(0,480)))
            $g.DrawString($name,$title,[Drawing.Brushes]::White,38,391)
        } else {
            $g.Clear([Drawing.Color]::White)
            $g.DrawString($name,$title,$ink,46,39)
            $g.DrawString('Daily totals   /   Last 14 days',$label,$ink,48,92)
            for ($i=0;$i -lt 14;$i++) {
                $h = 72 + (($i*43+$index*31)%197)
                $g.FillRectangle($color,(50+49*$i),(420-$h),36,$h)
            }
        }
        $path = "$root\images\$name.png"
        $bitmap.Save($path,[Drawing.Imaging.ImageFormat]::Png)
        [IO.File]::SetLastWriteTime($path, [datetime]::new(2026,6,16,16,(50-$index*5),0))
    } finally {
        foreach ($obj in $title,$label,$color,$ink,$g,$bitmap) { $obj.Dispose() }
    }
}
$names = 'Display settings','Desert trail','Weekly activity','Evergreen','Build times','Highlands','Downloads','Northern ridge'
for ($i=0;$i -lt $names.Count;$i++) { New-Example $names[$i] $i }

Add-Type -TypeDefinition @'
using System;
using System.Runtime.InteropServices;
public static class DesignWindow {
    [StructLayout(LayoutKind.Sequential)] public struct Rect { public int Left, Top, Right, Bottom; }
    [StructLayout(LayoutKind.Sequential)] public struct Point { public int X, Y; }
    [DllImport("user32.dll")] public static extern bool ClientToScreen(IntPtr h, ref Point point);
    [DllImport("user32.dll")] public static extern IntPtr WindowFromPoint(Point point);
    private delegate bool Visitor(IntPtr h, IntPtr arg);
    [DllImport("user32.dll")] private static extern bool EnumWindows(Visitor visit, IntPtr arg);
    [DllImport("user32.dll")] private static extern bool IsWindowVisible(IntPtr h);
    [DllImport("user32.dll",CharSet=CharSet.Unicode)] private static extern int GetWindowTextW(IntPtr h, System.Text.StringBuilder text, int size);
    public static IntPtr Client(uint pid, string title) {
        IntPtr target = IntPtr.Zero;
        EnumWindows((h, unused) => {
            GetWindowThreadProcessId(h,out uint id);
            if (pid != id || !IsWindowVisible(h)) return true;
            var text = new System.Text.StringBuilder(256);
            GetWindowTextW(h, text, text.Capacity);
            if (text.ToString() != title || !GetClientRect(h,out Rect r) || r.Right < 500 || r.Bottom < 300) return true;
            target=h;
            return false;
        },IntPtr.Zero);
        return target;
    }
    [DllImport("user32.dll")] public static extern bool GetClientRect(IntPtr h, out Rect r);
    [DllImport("user32.dll")] public static extern bool GetWindowRect(IntPtr h, out Rect r);
    [DllImport("user32.dll")] public static extern bool MoveWindow(IntPtr h, int x, int y, int w, int height, bool repaint);
    [DllImport("user32.dll")] public static extern bool SetForegroundWindow(IntPtr h);
    [DllImport("user32.dll")] public static extern bool SetCursorPos(int x, int y);
    [DllImport("user32.dll")] public static extern int GetSystemMetrics(int metric);
    [DllImport("user32.dll")] public static extern IntPtr GetForegroundWindow();
    [DllImport("user32.dll")] public static extern uint GetWindowThreadProcessId(IntPtr h, out uint id);
    [DllImport("user32.dll")] public static extern bool PrintWindow(IntPtr h, IntPtr dc, uint flags);
    [DllImport("user32.dll")] public static extern bool PostMessageW(IntPtr h, uint id, IntPtr w, IntPtr l);
    [DllImport("user32.dll")] public static extern void keybd_event(byte vk, byte scan, uint flags, UIntPtr extra);
}
'@
function Assert-Studio {
    [uint32]$owner = 0
    [void][DesignWindow]::GetWindowThreadProcessId($window,[ref]$owner)
    if ($studio.HasExited -or $studio.Id -ne $owner -or $studio.Path -ne $start.FileName -or
        (Test-Path "$homeDir\Local\Silicon\Studio-error.txt")) {throw 'Not the isolated Studio client'}
}
function Resize-Studio([int]$width,[int]$height) {
    Assert-Studio
    if ($width + 36 -gt [DesignWindow]::GetSystemMetrics(0) -or $height + 54 -gt [DesignWindow]::GetSystemMetrics(1)) {
        throw 'Studio comparison would exceed the hosted display'
    }
    $client = [DesignWindow+Rect]::new()
    $outer = [DesignWindow+Rect]::new()
    if (![DesignWindow]::GetClientRect($window,[ref]$client) -or ![DesignWindow]::GetWindowRect($window,[ref]$outer)) {throw 'No window bounds'}
    $w = $width + $outer.Right - $outer.Left - $client.Right
    $h = $height + $outer.Bottom - $outer.Top - $client.Bottom
    # The first HWND size can precede Windows finishing its non-client metrics.
    # Measure the settled result and correct the request, never resample a PNG.
    for ($attempt=0; $attempt -lt 4; $attempt++) {
        if ($attempt -eq 0 -or $client.Right -ne $width -or $client.Bottom -ne $height) {
            if (![DesignWindow]::MoveWindow($window,12,8,$w,$h,$true)) {throw 'Resize failed'}
        }
        Start-Sleep -Milliseconds 900
        Assert-Studio
        if (![DesignWindow]::GetClientRect($window,[ref]$client)) {throw 'Missing resized client'}
        if ($client.Right -eq $width -and $client.Bottom -eq $height) {return}
        Write-Host "Correcting $variation $mode client $($client.Right) x $($client.Bottom) to $width x $height"
        $w += $width - $client.Right
        $h += $height - $client.Bottom
    }
    throw "Unexpected client size $($client.Right) x $($client.Bottom)"
}
function Save-Client([string]$name) {
    for ($tryIndex=0;$tryIndex -lt 12;$tryIndex++) {
        try {return Get-StudioPixels $name}
        catch {
            if ($_.Exception.Message -notlike 'Empty * render' -or $tryIndex -eq 11) {throw}
            Start-Sleep -Milliseconds 350
        }
    }
}
function Get-StudioPixels([string]$name) {
    Assert-Studio
    $b = [DesignWindow+Rect]::new()
    if (![DesignWindow]::GetClientRect($window,[ref]$b)) {throw 'Missing client'}
    $bmp = [Drawing.Bitmap]::new($b.Right,$b.Bottom,[Drawing.Imaging.PixelFormat]::Format24bppRgb)
    try {
        $g = [Drawing.Graphics]::FromImage($bmp)
        $dc = $g.GetHdc()
        try { $drawn = [DesignWindow]::PrintWindow($window,$dc,3) }
        finally { $g.ReleaseHdc($dc); $g.Dispose() }
        Assert-Studio
        $colors = [Collections.Generic.HashSet[int]]::new()
        for ($y=8;$y -lt $b.Bottom;$y+=11) {
            for ($x=8;$x -lt $b.Right;$x+=11) { [void]$colors.Add($bmp.GetPixel($x,$y).ToArgb()) }
        }
        if (!$drawn -or $colors.Count -lt 12) {throw "Empty $name render"}
        if ($name -and ($bmp.GetPixel(($b.Right - 3),7).ToArgb() -band 0xffffff) -ne 0x181b20) {
            throw "Empty $name render"
        }
        if ($name) {
            $bmp.Save("$out\$variation-$name.png",[Drawing.Imaging.ImageFormat]::Png)
            Write-Host "PASS $variation $name $($b.Right) x $($b.Bottom)"
        }
        if ($b.Right -eq 984) {
            $sample = [Collections.Generic.List[int]]::new()
            for ($y=300;$y -lt 352;$y++) {
                for ($x=384;$x -lt 436;$x++) { $sample.Add($bmp.GetPixel($x,$y).ToArgb()) }
            }
            return ,$sample.ToArray()
        }
    } finally { $bmp.Dispose() }
}
function Post-Client([int]$message,[int]$key,[int]$value) {
    Assert-Studio
    if (![DesignWindow]::PostMessageW($window,$message,[IntPtr]$key,[IntPtr]$value)) {throw 'Client message failed'}
}
function Test-Undo {
    # Winit discards client pointer state on WM_MOUSELEAVE. Keep the VM
    # pointer on the exact canvas location while posting the button messages.
    Assert-Studio
    $screenPoint = [DesignWindow+Point]::new()
    $screenPoint.X = 410
    $screenPoint.Y = 326
    if (![DesignWindow]::ClientToScreen($window,[ref]$screenPoint) -or
        [DesignWindow]::WindowFromPoint($screenPoint) -ne $window -or
        ![DesignWindow]::SetCursorPos($screenPoint.X,$screenPoint.Y)) {
        throw 'Editor canvas is not visible on this VM'
    }
    Start-Sleep -Milliseconds 300
    $original = Save-Client 'Editor'
    # Select a numbered step with N and place it beside the sample display.
    Post-Client 0x100 78 0x310001
    Post-Client 0x101 78 (-1070530559)
    Start-Sleep -Milliseconds 300
    $point = (326 -shl 16) + 410
    Post-Client 0x200 0 $point
    Start-Sleep -Milliseconds 150
    Post-Client 0x201 1 $point
    Start-Sleep -Milliseconds 120
    Post-Client 0x202 0 $point
    Start-Sleep -Milliseconds 650
    $marked = Save-Client 'Marked'
    $changes = 0
    for ($i=0;$i -lt $original.Count;$i++) {if ($original[$i] -ne $marked[$i]) {$changes++}}
    if ($changes -lt 50) {throw 'The keyboard-selected mark was not visible on the canvas'}
    # Winit reads the actual modifier state. Limit Ctrl to this disposable VM
    # with our editor in the foreground. Z and all pointer events are HWND-only.
    Assert-Studio
    if ([DesignWindow]::GetForegroundWindow() -ne $window) {throw 'Editor lost focus before undo'}
    [DesignWindow]::keybd_event(17,29,0,[UIntPtr]::Zero)
    try {
        Start-Sleep -Milliseconds 150
        Post-Client 0x100 90 0x2c0001
        Start-Sleep -Milliseconds 300
        Post-Client 0x101 90 (-1070858239)
    } finally { [DesignWindow]::keybd_event(17,29,2,[UIntPtr]::Zero) }
    Start-Sleep -Milliseconds 650
    $restored = Save-Client ''
    if (![Linq.Enumerable]::SequenceEqual([int[]]$original,[int[]]$restored)) {throw 'Ctrl+Z failed to restore the center of the canvas'}
    Write-Host "PASS $variation editor focus, numbered step and undo ($changes pixels restored)"
}

$failures = @()
foreach ($variation in 'Before','After') {
    $bin = "$root\$variation"
    $homeDir = "$bin\Demo"
    $images = "$homeDir\Pictures\Silicon"
    $settings = "$homeDir\Local\Silicon\Settings.xml"
    New-Item -ItemType Directory -Path $images,"$homeDir\Local","$homeDir\Roaming\Greenshot" | Out-Null
    Copy-Item -Path "$mesa\*.dll" -Destination $bin
    Copy-Item -Path "$root\images\*.png" -Destination $images
    Set-Content "$homeDir\Roaming\Greenshot\Greenshot.ini" @('[Core]','RegionHotkey=F9')
    foreach ($mode in 'workspace','settings','editor') {
        $start = [Diagnostics.ProcessStartInfo]::new("$bin\Silicon.Studio.exe")
        $start.UseShellExecute = $false
        $start.WorkingDirectory = $bin
        $start.Environment['USERPROFILE'] = $homeDir
        $start.Environment['LOCALAPPDATA'] = "$homeDir\Local"
        $start.Environment['APPDATA'] = "$homeDir\Roaming"
        $start.ArgumentList.Add("--$mode")
        if ($mode -eq 'editor') { $start.ArgumentList.Add("$images\Display settings.png") }
        $start.CreateNoWindow = $true
        $studio = [Diagnostics.Process]::Start($start)
        $window = [IntPtr]::Zero
        $caption = @{workspace='Silicon';settings='Silicon   /   Settings';editor='Silicon   /   Editor'}[$mode]
        try {
            # A GL helper window may be the first visible HWND in the process.
            # Do not use MainWindowHandle until the real client is visible.
            for ($n=0;$n -lt 100 -and !$studio.HasExited;$n++) {
                $studio.Refresh()
                $window = [DesignWindow]::Client($studio.Id,$caption)
                if ($window -ne [IntPtr]::Zero) {break}
                Start-Sleep -Milliseconds 150
            }
            if ($window -eq [IntPtr]::Zero) { throw "No visible Studio client for $caption. Process exited=$($studio.HasExited)" }
            Assert-Studio
            $profile = [xml](Get-Content -LiteralPath $settings -Raw)
            if ($profile.Preferences.Folder -ne $images) {throw 'Unexpected capture library'}
            [void][DesignWindow]::SetForegroundWindow($window)
            # Keep the disposable VM pointer out of the client so hover tips
            # cannot obscure the content being compared.
            if ($mode -ne 'editor') { [void][DesignWindow]::SetCursorPos(2,2) }
            Start-Sleep -Milliseconds 2500
            $initial = [DesignWindow+Rect]::new()
            [void][DesignWindow]::GetClientRect($window,[ref]$initial)
            Write-Host "$variation $mode initial $($initial.Right) x $($initial.Bottom)"
            $null = Save-Client ''
            switch ($mode) {
                workspace {
                    Resize-Studio 670 480
                    Save-Client 'Welcome'
                    Post-Client 0x100 27 0x10001
                    Post-Client 0x101 27 (-1073676287)
                    Start-Sleep -Milliseconds 2000
                    $saved = [xml](Get-Content -LiteralPath $settings -Raw)
                    if ($saved.Preferences.WelcomePending -ne 'false') {throw 'Escape did not finish welcome'}
                    Save-Client 'Library'
                }
                settings {
                    Resize-Studio 740 585
                    Save-Client 'Settings'
                }
                editor {
                    Resize-Studio 984 680
                    try { Test-Undo }
                    finally {
                        Resize-Studio 820 540
                        Save-Client 'Compact'
                    }
                }
            }
        } catch {
            $failures += "$variation $mode at $($_.InvocationInfo.ScriptLineNumber) - $($_.Exception.Message)"
            Write-Warning $failures[-1]
        } finally {
            if (!$studio.HasExited) {
                if ($window -ne [IntPtr]::Zero) {
                    [uint32]$pidCheck = 0
                    [void][DesignWindow]::GetWindowThreadProcessId($window,[ref]$pidCheck)
                    if ($pidCheck -eq $studio.Id) { [void][DesignWindow]::PostMessageW($window,0x10,[IntPtr]::Zero,[IntPtr]::Zero) }
                }
                if (!$studio.WaitForExit(5500)) {
                    # Only our own disposable Studio child may hold an unsaved test mark.
                    $studio.Kill()
                    $studio.WaitForExit()
                    Write-Warning "$variation $mode required fixture cleanup"
                }
            }
            $studio.Dispose()
        }
    }
}
if ($failures.Count) { throw ($failures -join [Environment]::NewLine) }
