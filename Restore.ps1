# Also dot-sourced by Install.ps1. All operations are per-user.
[CmdletBinding()]
param(
    [ValidateSet('Screenpresso','Stillroom')][string]$Target = 'Screenpresso',
    [switch]$DryRun,
    [switch]$Quiet
)
$ErrorActionPreference = 'Stop'

function Get-SiliconPaths {
    $local = [Environment]::GetFolderPath('LocalApplicationData')
    $data = Join-Path $local 'Silicon'
    $apps = @{}
    foreach ($name in 'Silicon','Stillroom','Screenpresso') {
        $folder = Join-Path $local "Programs\$name"
        $argsText = '--tray'
        if ($name -eq 'Screenpresso') {
            $folder = Join-Path $local 'Learnpulse\Screenpresso'
            $argsText = 'run --hideworkspace'
        }
        $exe = Join-Path $folder "$name.exe"
        $apps[$name] = [pscustomobject]@{
            Name = $name
            Home = $folder
            Data = Join-Path $local $name
            Exe = $exe
            Command = '"' + $exe + '" ' + $argsText
            Arguments = $argsText
            Ready = Join-Path $local "$name\ready.txt"
            Backup = Join-Path $data "$name-startup.json"
        }
    }
    [pscustomobject]@{
        Apps = $apps
        Menu = [Environment]::GetFolderPath('Programs')
        PowerShell = Join-Path $env:SystemRoot 'System32\WindowsPowerShell\v1.0\powershell.exe'
        Studio = Join-Path $apps.Silicon.Home 'Silicon.Studio.exe'
        OriginalBackup = Join-Path $apps.Stillroom.Data 'Screenpresso-startup.json'
        Restore = Join-Path $apps.Silicon.Home 'Restore.ps1'
    }
}

function Assert-CapturePath {
    param([string]$Path)
    $part = [IO.Path]::GetFullPath($Path)
    while ($part) {
        if (([IO.File]::Exists($part) -or [IO.Directory]::Exists($part)) -and
            ([IO.File]::GetAttributes($part) -band [IO.FileAttributes]::ReparsePoint)) {
            throw "Refusing to follow a redirected path at $part."
        }
        $part = [IO.Path]::GetDirectoryName($part)
    }
}

function Get-CaptureStartup {
    param([ValidateSet('Silicon','Stillroom','Screenpresso')][string]$Name)
    $key = [Microsoft.Win32.Registry]::CurrentUser.OpenSubKey('Software\Microsoft\Windows\CurrentVersion\Run', $false)
    if ($null -eq $key) { throw 'The per-user startup registry key is unavailable.' }
    try {
        if ($key.GetValueNames() -notcontains $Name) { return $null }
        [pscustomobject]@{
            Kind = $key.GetValueKind($Name).ToString()
            Value = $key.GetValue($Name, $null, [Microsoft.Win32.RegistryValueOptions]::DoNotExpandEnvironmentNames)
        }
    } finally { $key.Dispose() }
}

function Set-CaptureStartup {
    param([ValidateSet('Silicon','Stillroom','Screenpresso')][string]$Name, $Entry)
    $key = [Microsoft.Win32.Registry]::CurrentUser.OpenSubKey('Software\Microsoft\Windows\CurrentVersion\Run', $true)
    if ($null -eq $key) { throw 'Cannot open the startup registry key for writing.' }
    try {
        if ($null -eq $Entry) { $key.DeleteValue($Name, $false) }
        else { $key.SetValue($Name, [string]$Entry.Value, [Microsoft.Win32.RegistryValueKind]$Entry.Kind) }
    } finally { $key.Dispose() }
}

function Test-SameStartupEntry {
    param($A, $B)
    if ($null -eq $A -or $null -eq $B) { return ($null -eq $A -and $null -eq $B) }
    return ($A.Kind -ceq $B.Kind -and $A.Value -ceq $B.Value)
}

function Assert-CaptureEntry {
    param($App, $Entry)
    if ($null -eq $Entry -or $Entry.Kind -notin @('String','ExpandString') -or $Entry.Value -isnot [string] -or
        [Environment]::ExpandEnvironmentVariables($Entry.Value) -ne $App.Command) {
        throw "The $($App.Name) startup command does not match the expected application. No unrelated command will be replaced."
    }
}

function Get-CaptureState {
    param($Paths)
    $values = @{}
    foreach ($name in 'Silicon','Stillroom','Screenpresso') {
        $values[$name] = Get-CaptureStartup $name
        if ($null -ne $values[$name]) { Assert-CaptureEntry $Paths.Apps[$name] $values[$name] }
    }
    return $values
}

function Read-CaptureBackup {
    param($Paths, [string]$Name, $Existing)
    $app = $Paths.Apps[$Name]
    $saved = $Existing
    $locations = @($app.Backup)
    if ($Name -eq 'Screenpresso') { $locations += $Paths.OriginalBackup }
    foreach ($path in $locations) {
        if (-not [IO.File]::Exists($path)) { continue }
        Assert-CapturePath $path
        $loaded = [IO.File]::ReadAllText($path) | ConvertFrom-Json
        Assert-CaptureEntry $app $loaded
        if ($null -ne $saved -and -not (Test-SameStartupEntry $saved $loaded)) {
            throw "The saved $Name startup command differs from the current one. Both copies were left intact."
        }
        $saved = $loaded
    }
    return $saved
}

function Set-CaptureChoice {
    param([string]$Name, $Entry, $Before, $Journal)
    # Compare again after startup verification. Do not undo changes from another program.
    $order = @($Name) + @('Silicon','Stillroom','Screenpresso' | Where-Object { $_ -ne $Name })
    foreach ($item in $order) {
        if (-not (Test-SameStartupEntry (Get-CaptureStartup $item) $Before[$item])) {
            throw "The $item startup command changed during the switch."
        }
    }
    foreach ($item in $order) {
        $next = $null
        if ($item -eq $Name) { $next = $Entry }
        if (Test-SameStartupEntry $Before[$item] $next) { continue }
        if (-not (Test-SameStartupEntry (Get-CaptureStartup $item) $Before[$item])) { throw "Startup changed for $item." }
        $Journal.Add([pscustomobject]@{ Name=$item; Before=$Before[$item]; After=$next })
        Set-CaptureStartup $item $next
    }
    foreach ($item in $order) {
        $expected = $null
        if ($item -eq $Name) { $expected = $Entry }
        if (-not (Test-SameStartupEntry (Get-CaptureStartup $item) $expected)) {
            throw "Could not verify the sign-in configuration for $item."
        }
    }
}

function Undo-CaptureChoice {
    param($Journal)
    for ($i = $Journal.Count-1; $i -ge 0; $i--) {
        $change = $Journal[$i]
        try {
            $current = Get-CaptureStartup $change.Name
            if (Test-SameStartupEntry $current $change.Before) { continue }
            if (-not (Test-SameStartupEntry $current $change.After)) { throw "Startup changed externally for $($change.Name)." }
            Set-CaptureStartup $change.Name $change.Before
            if (-not (Test-SameStartupEntry (Get-CaptureStartup $change.Name) $change.Before)) {
                throw "Unable to recover the original $($change.Name) startup entry."
            }
        } catch { Write-Output $_.Exception.Message }
    }
}

function Get-CaptureProcesses {
    param([string]$Name)
    $session = [Diagnostics.Process]::GetCurrentProcess().SessionId
    Get-Process -Name $Name -ErrorAction SilentlyContinue | Where-Object { $_.SessionId -eq $session }
}

function Get-CaptureInstance {
    param($App)
    $running = @(Get-CaptureProcesses $App.Name)
    if ($running.Count -eq 0) { return $null }
    if ($running.Count -ne 1 -or $running[0].Path -ne $App.Exe) {
        throw "A different copy of $($App.Name) is running. Close it normally before switching."
    }
    return $running[0]
}

function Test-CaptureVisible {
    param([int]$ProcessId)
    # Use the new Rust binary during upgrade, or its installed copy on rollback.
    $probe = Join-Path $PSScriptRoot 'bin\Silicon-Rust\Silicon.exe'
    if (-not [IO.File]::Exists($probe)) { $probe = Join-Path $PSScriptRoot 'Silicon.exe' }
    if (-not [IO.File]::Exists($probe)) { throw 'Build Silicon first to enable the open-window check.' }
    $request = Start-Process -FilePath $probe -ArgumentList @('--check-visible',"$ProcessId") -WindowStyle Hidden -PassThru
    if (-not $request.WaitForExit(8000)) { throw 'Open-window check timed out.' }
    if ($request.ExitCode -eq 10) { return $true }
    if ($request.ExitCode -ne 0) { throw 'Open-window check failed.' }
    return $false
}

function Assert-CaptureIdle {
    param($Paths, $App, $Instance)
    if ($App.Name -eq 'Screenpresso') { throw 'Exit Screenpresso from its tray menu, then retry.' }
    if ($App.Name -eq 'Silicon') {
        foreach ($helper in @(Get-CaptureProcesses 'Silicon.Studio')) {
            if ($helper.Path -ne $Paths.Studio -or (Test-CaptureVisible $helper.Id)) {
                throw 'Close Silicon Studio windows and finish recording before switching.'
            }
            if ($null -eq $Instance) { throw 'Wait for Silicon Studio to finish closing, then retry.' }
        }
    }
    if ($null -ne $Instance -and (Test-CaptureVisible $Instance.Id)) {
        throw "Close every $($App.Name) window, including its workspace, before switching. Open work was left alone."
    }
}

function Close-CaptureSafely {
    param($Paths, $App, [int]$ExpectedId)
    $instance = Get-CaptureInstance $App
    if ($null -eq $instance) { return }
    if ($instance.Id -ne $ExpectedId) { throw "$($App.Name) restarted during the switch." }
    Assert-CaptureIdle $Paths $App $instance
    $request = Start-Process -FilePath $App.Exe -WorkingDirectory $App.Home -ArgumentList '--quit' -WindowStyle Hidden -PassThru
    if (-not $request.WaitForExit(10000) -or $request.ExitCode -ne 0) { throw "$($App.Name) did not accept its normal quit command." }
    for ($i=0; $i -lt 65; $i++) {
        if (@(Get-CaptureProcesses $App.Name).Count -eq 0 -and
            ($App.Name -ne 'Silicon' -or @(Get-CaptureProcesses 'Silicon.Studio').Count -eq 0)) { return }
        Start-Sleep -Milliseconds 125
    }
    throw "$($App.Name) is still active. Finish any recording or capture and close its windows before retrying."
}

function Test-CaptureReady {
    param($App, $Instance)
    if ($null -eq $Instance -or $Instance.HasExited -or $Instance.Path -ne $App.Exe) { return $false }
    if ($App.Name -eq 'Screenpresso') { return $true }
    if (-not [IO.File]::Exists($App.Ready)) { return $false }
    if ([IO.File]::GetLastWriteTimeUtc($App.Ready) -lt $Instance.StartTime.ToUniversalTime()) { return $false }
    try { $lines = [IO.File]::ReadAllLines($App.Ready,[Text.Encoding]::UTF8) }
    catch [IO.IOException] { return $false }
    return ($lines.Length -ge 2 -and $lines[0].Trim() -ceq [string]$Instance.Id -and $lines[1].Trim() -ieq 'F24')
}

function Start-CaptureVerified {
    param($App, $Tracker)
    $instance = Get-CaptureInstance $App
    if ($null -eq $instance) {
        $instance = Start-Process -FilePath $App.Exe -ArgumentList $App.Arguments -WorkingDirectory $App.Home -WindowStyle Hidden -PassThru
        $Tracker.Started = $instance
    }
    for ($i=0; $i -lt 175; $i++) {
        Start-Sleep -Milliseconds 200
        if ($App.Name -eq 'Screenpresso') { $instance = Get-CaptureInstance $App }
        elseif ($instance.HasExited) { throw "$($App.Name) exited during startup with code $($instance.ExitCode)." }
        if (Test-CaptureReady $App $instance) {
            Start-Sleep -Milliseconds 400
            if (Test-CaptureReady $App $instance) { return $instance }
        }
    }
    if ($App.Name -eq 'Screenpresso') { throw 'Screenpresso did not stay running.' }
    throw "$($App.Name) did not confirm its own process ID and the F24 shortcut within 35 seconds."
}

function Restart-PreviousCapture {
    param($Paths, $Previous)
    if ($null -eq $Previous) { return }
    $app = $Paths.Apps[$Previous]
    if ($null -ne (Get-CaptureInstance $app)) { return }
    foreach ($name in 'Silicon','Stillroom','Screenpresso') {
        if (@(Get-CaptureProcesses $name).Count -gt 0) { throw "Cannot restart $Previous while $name is running." }
    }
    $recovery = [pscustomobject]@{ Started = $null }
    [void](Start-CaptureVerified $app $recovery)
}

function Enter-CaptureSwitch {
    $gate = [Threading.Mutex]::new($false, 'Local\Silicon.InstallOrRestore.v1')
    try { $entered = $gate.WaitOne(0) } catch [Threading.AbandonedMutexException] { $entered = $true }
    if (-not $entered) { $gate.Dispose(); throw 'Another install or recovery is already in progress.' }
    return $gate
}

function Invoke-SiliconRestore {
    param([ValidateSet('Stillroom','Screenpresso')][string]$Name, [switch]$Preview)
    $paths = Get-SiliconPaths
    $before = Get-CaptureState $paths
    $app = $paths.Apps[$Name]
    $saved = Read-CaptureBackup $paths $Name $before[$Name]
    if ($null -eq $saved) { throw "No saved startup entry is available for $Name." }
    Assert-CapturePath $app.Exe
    if (-not [IO.File]::Exists($app.Exe)) { throw "Missing $Name at $($app.Exe)." }
    $previous = $null
    $current = $null
    foreach ($other in 'Silicon','Stillroom','Screenpresso') {
        $instance = Get-CaptureInstance $paths.Apps[$other]
        if ($other -eq $Name) { continue }
        if ($other -eq 'Silicon' -or $null -ne $instance) { Assert-CaptureIdle $paths $paths.Apps[$other] $instance }
        if ($null -ne $instance) {
            if ($previous) { throw 'More than one capture application is running. Close the extra copy normally.' }
            $previous = $other
            $current = $instance
        }
    }
    if ($Preview) { return "Ready to restore $Name. Dry run only. No startup entries, processes or files changed." }
    $journal = [Collections.Generic.List[object]]::new()
    $tracker = [pscustomobject]@{ Started = $null }
    try {
        if ($previous) { Close-CaptureSafely $paths $paths.Apps[$previous] $current.Id }
        if ($Name -eq 'Screenpresso') {
            # Screenpresso can update its own Run value during startup.
            Set-CaptureChoice $Name $saved $before $journal
            [void](Start-CaptureVerified $app $tracker)
        } else {
            $live = Start-CaptureVerified $app $tracker
            Set-CaptureChoice $Name $saved $before $journal
            if (-not (Test-CaptureReady $app $live)) { throw 'Stillroom lost F24 during recovery.' }
        }
        $after = Get-CaptureState $paths
        foreach ($item in 'Silicon','Stillroom','Screenpresso') {
            if (($item -eq $Name -and -not (Test-SameStartupEntry $after[$item] $saved)) -or
                ($item -ne $Name -and $null -ne $after[$item])) { throw 'The restored startup configuration changed unexpectedly.' }
        }
    } catch {
        $failure = $_.Exception.Message
        $problems = @(Undo-CaptureChoice $journal)
        if ($null -ne $tracker.Started -and $Name -eq 'Stillroom') {
            try { Close-CaptureSafely $paths $app $tracker.Started.Id } catch { $problems += $_.Exception.Message }
        }
        try { Restart-PreviousCapture $paths $previous } catch { $problems += $_.Exception.Message }
        if ($problems.Count) { throw ($failure + ' Recovery needs attention. ' + ($problems -join ' ')) }
        throw ($failure + ' The previous startup configuration is intact.')
    }
    return "$Name is running and will start at sign-in. Existing captures, settings and installed applications remain available."
}

if ($MyInvocation.InvocationName -ne '.') {
    $gate = $null
    try {
        if (-not $DryRun) { $gate = Enter-CaptureSwitch }
        $message = Invoke-SiliconRestore -Name $Target -Preview:$DryRun
        Write-Output $message
        if (-not $Quiet -and -not $DryRun) {
            Add-Type -AssemblyName System.Windows.Forms
            [void][System.Windows.Forms.MessageBox]::Show($message, "Restore $Target", 'OK', 'Information')
        }
    } catch {
        if (-not $Quiet -and -not $DryRun) {
            Add-Type -AssemblyName System.Windows.Forms
            [void][System.Windows.Forms.MessageBox]::Show($_.Exception.Message, "Cannot restore $Target", 'OK', 'Warning')
        }
        throw
    } finally {
        if ($null -ne $gate) { $gate.ReleaseMutex(); $gate.Dispose() }
    }
}
