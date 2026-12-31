# Per-user Silicon install or update. Build.ps1 produces the bin\Silicon package.
[CmdletBinding()]
param([switch]$DryRun)
$ErrorActionPreference = 'Stop'
$previewInstall = [bool]$DryRun
$restoreSource = Join-Path $PSScriptRoot 'Restore.ps1'
$sourceDir = [IO.Path]::GetFullPath((Join-Path $PSScriptRoot 'bin\Silicon-Rust'))
. $restoreSource

function Get-InstallTree {
    param([string]$Folder)
    # Inspect each directory before entering it. Never recurse through a junction.
    foreach ($item in Get-ChildItem -LiteralPath $Folder -Force) {
        if ($item.Attributes -band [IO.FileAttributes]::ReparsePoint) { throw "Unexpected redirected item at $($item.FullName)." }
        if ($item.PSIsContainer) { Get-InstallTree $item.FullName }
        else { Write-Output $item.FullName }
    }
}

function Get-InstallFiles {
    param($Paths, [string]$Package, [string]$RestoreScript)
    $app = $Paths.Apps.Silicon
    if ($Package -eq $app.Home) { throw 'Use the distribution folder to install or update Silicon.' }
    foreach ($dir in @($Package,$app.Home,$app.Data,$Paths.Apps.Stillroom.Data,$Paths.Menu)) { Assert-CapturePath $dir }
    foreach ($required in @('Silicon.exe','Silicon.Studio.exe')) {
        if (-not [IO.File]::Exists((Join-Path $Package $required))) { throw "Build Silicon first. The package is missing $required." }
    }
    foreach ($path in @($RestoreScript,$Paths.PowerShell)) {
        if (-not [IO.File]::Exists($path)) { throw "Missing required file at $path." }
    }
    if ([IO.File]::Exists($app.Exe) -and (-not [IO.File]::Exists($Paths.Studio) -or -not [IO.File]::Exists($Paths.Restore))) {
        throw "An unrecognized Silicon installation is present at $($app.Home)."
    }
    foreach ($file in Get-InstallTree $Package) {
        $relative = $file.Substring($Package.Length+1)
        $dest = [IO.Path]::GetFullPath((Join-Path $app.Home $relative))
        if (-not $dest.StartsWith($app.Home + '\',[StringComparison]::OrdinalIgnoreCase)) { throw 'Invalid package path.' }
        Assert-CapturePath $dest
        if ($dest -ne $Paths.Restore) { [pscustomobject]@{ Source=$file; Target=$dest } }
    }
    Assert-CapturePath $Paths.Restore
    [pscustomobject]@{ Source=$RestoreScript; Target=$Paths.Restore }
}

function Get-ProfileMigration {
    param($Paths)
    $from = $Paths.Apps.Stillroom.Data
    $to = $Paths.Apps.Silicon.Data
    foreach ($name in 'Settings.xml','Stars.txt','Screenpresso-startup.json','Owned','Edits') {
        $path = Join-Path $from $name
        Assert-CapturePath $path
        Assert-CapturePath (Join-Path $to $name)
        if ([IO.Directory]::Exists($path) -and $name -in @('Owned','Edits')) { $files = @(Get-InstallTree $path) }
        elseif ([IO.File]::Exists($path) -and $name -notin @('Owned','Edits')) { $files = @($path) }
        else { continue }
        foreach ($file in $files) {
            $dest = [IO.Path]::GetFullPath((Join-Path $to $file.Substring($from.Length+1)))
            if (-not $dest.StartsWith($to + '\',[StringComparison]::OrdinalIgnoreCase)) { throw 'Invalid migration path.' }
            Assert-CapturePath $dest
            if (-not [IO.File]::Exists($dest)) { [pscustomobject]@{ Source=$file; Target=$dest } }
        }
    }
}

function Get-MenuPlan {
    param($Paths, $Backups)
    $app = $Paths.Apps.Silicon
    $launcher = Join-Path $Paths.Menu 'Silicon.lnk'
    $legacy = Join-Path $Paths.Menu 'Stillroom.lnk'
    $links = @([pscustomobject]@{ Path=$launcher; Target=$app.Exe; Args=''; Icon=$app.Exe; Description='Open Silicon captures' })
    $prefix = '-NoProfile -WindowStyle Hidden -ExecutionPolicy RemoteSigned -File "'
    $oldArgs = $prefix + (Join-Path $Paths.Apps.Stillroom.Home 'Restore.ps1') + '"'
    foreach ($name in 'Screenpresso','Stillroom') {
        if ($null -eq $Backups[$name] -or -not [IO.File]::Exists($Paths.Apps[$name].Exe)) { continue }
        $links += [pscustomobject]@{
            Path=Join-Path $Paths.Menu "Restore $name.lnk"
            Target=$Paths.PowerShell
            Args=$prefix + $Paths.Restore + '" -Target ' + $name
            Icon=$Paths.Apps[$name].Exe
            Description="Return capture and sign-in startup to $name"
        }
    }
    $shell = $null
    foreach ($link in $links) {
        Assert-CapturePath $link.Path
        if (-not [IO.File]::Exists($link.Path)) { continue }
        if ($null -eq $shell) { $shell = New-Object -ComObject WScript.Shell }
        $prior = $shell.CreateShortcut($link.Path)
        $oldRecovery = $link.Path -eq (Join-Path $Paths.Menu 'Restore Screenpresso.lnk') -and
            $prior.TargetPath -eq $Paths.PowerShell -and $prior.Arguments -eq $oldArgs
        if (-not $oldRecovery -and ($prior.TargetPath -ne $link.Target -or $prior.Arguments -ne $link.Args)) {
            throw "A different Start menu shortcut already exists at $($link.Path)."
        }
    }
    $archive = $null
    if ([IO.File]::Exists($legacy)) {
        Assert-CapturePath $legacy
        if ($null -eq $shell) { $shell = New-Object -ComObject WScript.Shell }
        $oldLink = $shell.CreateShortcut($legacy)
        if ($oldLink.TargetPath -eq $Paths.Apps.Stillroom.Exe -and [string]::IsNullOrEmpty($oldLink.Arguments)) {
            $archive = $legacy
        }
    }
    return [pscustomobject]@{ Links=$links; Legacy=$archive }
}

function Get-SiliconInstallPlan {
    param($Paths, [string]$Package, [string]$RestoreScript)
    $files = @(Get-InstallFiles $Paths $Package $RestoreScript)
    $before = Get-CaptureState $Paths
    $backups = @{}
    foreach ($name in 'Stillroom','Screenpresso') { $backups[$name] = Read-CaptureBackup $Paths $name $before[$name] }
    $menu = Get-MenuPlan $Paths $backups
    $migration = @(Get-ProfileMigration $Paths)
    $previous = $null
    $process = $null
    foreach ($name in 'Silicon','Stillroom','Screenpresso') {
        $app = $Paths.Apps[$name]
        $instance = Get-CaptureInstance $app
        if ($name -eq 'Silicon' -or $null -ne $instance) { Assert-CaptureIdle $Paths $app $instance }
        if ($null -ne $instance) {
            if ($previous) { throw 'More than one capture application is running. Close the extra copy normally.' }
            $previous = $name
            $process = $instance
        }
    }
    return [pscustomobject]@{ Files=$files; Migration=$migration; Before=$before; Backups=$backups;
        Menu=$menu; Previous=$previous; Process=$process }
}

function Write-NewCaptureFile {
    param([string]$Path, [byte[]]$Value)
    [void][IO.Directory]::CreateDirectory([IO.Path]::GetDirectoryName($Path))
    $temp = Join-Path ([IO.Path]::GetDirectoryName($Path)) ([Guid]::NewGuid().ToString('N') + '.tmp')
    try {
        $stream = [IO.File]::Open($temp,[IO.FileMode]::CreateNew,[IO.FileAccess]::Write,[IO.FileShare]::None)
        try { $stream.Write($Value,0,$Value.Length); $stream.Flush($true) } finally { $stream.Dispose() }
        [IO.File]::Move($temp,$Path)
    } finally { if ([IO.File]::Exists($temp)) { [IO.File]::Delete($temp) } }
}

function Copy-CaptureProfile {
    param($Paths, $Plan)
    # Re-enumerate after graceful exit, including any final saved changes. Never
    # replace a Silicon preference, user edit, star list, or existing marker.
    foreach ($copy in Get-ProfileMigration $Paths) {
        [void][IO.Directory]::CreateDirectory([IO.Path]::GetDirectoryName($copy.Target))
        $temp = Join-Path ([IO.Path]::GetDirectoryName($copy.Target)) ([Guid]::NewGuid().ToString('N') + '.tmp')
        try {
            [IO.File]::Copy($copy.Source,$temp,$false)
            if ((Get-FileHash -LiteralPath $copy.Source).Hash -ne (Get-FileHash -LiteralPath $temp).Hash) {
                throw "Profile copy verification failed for $($copy.Source)."
            }
            [IO.File]::Move($temp,$copy.Target)
        } finally { if ([IO.File]::Exists($temp)) { [IO.File]::Delete($temp) } }
    }
    foreach ($name in 'Stillroom','Screenpresso') {
        $backup = $Plan.Backups[$name]
        if ($null -eq $backup) { continue }
        $path = $Paths.Apps[$name].Backup
        if (-not [IO.File]::Exists($path)) {
            $json = $backup | ConvertTo-Json -Compress
            Write-NewCaptureFile $path ([Text.Encoding]::UTF8.GetBytes($json))
        }
        $saved = [IO.File]::ReadAllText($path) | ConvertFrom-Json
        Assert-CaptureEntry $Paths.Apps[$name] $saved
        if (-not (Test-SameStartupEntry $saved $backup)) { throw "Backup verification failed for $name." }
    }
}

function Set-InstallFile {
    param($Journal, [string]$Path, [string]$Source, [switch]$Archive)
    Assert-CapturePath $Path
    [void][IO.Directory]::CreateDirectory([IO.Path]::GetDirectoryName($Path))
    $record = [pscustomobject]@{ Path=$Path; Before=$null; Hash=$null }
    if ([IO.File]::Exists($Path)) { $record.Before = [IO.File]::ReadAllBytes($Path) }
    if ($Archive) {
        # Only the checked shortcut created by the Stillroom installer is retired.
        $dest = Join-Path $Source ('Stillroom-launcher-' + [Guid]::NewGuid().ToString('N') + '.lnk.bak')
        [IO.File]::Move($Path,$dest)
        $Journal.Add($record)
        return
    }
    $temp = Join-Path ([IO.Path]::GetDirectoryName($Path)) ([Guid]::NewGuid().ToString('N') + '.tmp')
    try {
        $record.Hash = (Get-FileHash -LiteralPath $Source).Hash
        [IO.File]::Copy($Source,$temp,$false)
        if ((Get-FileHash -LiteralPath $temp).Hash -ne $record.Hash) { throw "Copy verification failed for $Source." }
        if ($null -eq $record.Before) { [IO.File]::Move($temp,$Path) }
        else { [IO.File]::Replace($temp,$Path,[System.Management.Automation.Language.NullString]::Value) }
        $Journal.Add($record)
        if ((Get-FileHash -LiteralPath $Path).Hash -ne $record.Hash) { throw "Installed file verification failed for $Path." }
    } finally { if ([IO.File]::Exists($temp)) { [IO.File]::Delete($temp) } }
}

function Undo-InstallFiles {
    param($Journal)
    for ($i = $Journal.Count-1; $i -ge 0; $i--) {
        $entry = $Journal[$i]
        try {
            Assert-CapturePath $entry.Path
            if ([IO.File]::Exists($entry.Path)) {
                if ($null -eq $entry.Hash -or (Get-FileHash -LiteralPath $entry.Path).Hash -ne $entry.Hash) {
                    throw "A file changed externally at $($entry.Path). It was left intact."
                }
                if ($null -eq $entry.Before) { [IO.File]::Delete($entry.Path) }
                else { [IO.File]::WriteAllBytes($entry.Path,$entry.Before) }
            } elseif ($null -ne $entry.Before) { Write-NewCaptureFile $entry.Path $entry.Before }
        } catch { Write-Output $_.Exception.Message }
    }
}

function Set-SiliconMenu {
    param($Paths, $Plan, $Journal)
    $menu = Get-MenuPlan $Paths $Plan.Backups
    $shell = New-Object -ComObject WScript.Shell
    [void][IO.Directory]::CreateDirectory($Paths.Menu)
    foreach ($link in $menu.Links) {
        $temp = Join-Path $Paths.Apps.Silicon.Data ([Guid]::NewGuid().ToString('N') + '.lnk')
        try {
            $shortcut = $shell.CreateShortcut($temp)
            $shortcut.TargetPath = $link.Target
            $shortcut.Arguments = $link.Args
            $shortcut.WorkingDirectory = $Paths.Apps.Silicon.Home
            $shortcut.IconLocation = $link.Icon + ',0'
            $shortcut.Description = $link.Description
            $shortcut.Save()
            Set-InstallFile $Journal $link.Path $temp
            $check = $shell.CreateShortcut($link.Path)
            if ($check.TargetPath -ne $link.Target -or $check.Arguments -ne $link.Args) {
                throw "Unable to verify the shortcut at $($link.Path)."
            }
        } finally { if ([IO.File]::Exists($temp)) { [IO.File]::Delete($temp) } }
    }
    if ($menu.Legacy) { Set-InstallFile $Journal $menu.Legacy $Paths.Apps.Silicon.Data -Archive }
}

function Invoke-SiliconInstall {
    param([switch]$Preview)
    $paths = Get-SiliconPaths
    $app = $paths.Apps.Silicon
    $plan = Get-SiliconInstallPlan $paths $sourceDir $restoreSource
    if ($Preview) {
        Write-Output "Validated $($plan.Files.Count) package files for $($app.Home)."
        Write-Output "Would copy $($plan.Migration.Count) missing profile files and install $($plan.Menu.Links.Count) Start menu shortcuts."
        Write-Output 'Silicon must report its own PID and F24 before startup changes. Dry run only. No changes made.'
        return
    }
    $files = [Collections.Generic.List[object]]::new()
    $menu = [Collections.Generic.List[object]]::new()
    $startup = [Collections.Generic.List[object]]::new()
    $tracker = [pscustomobject]@{ Started=$null }
    try {
        if ($plan.Previous) { Close-CaptureSafely $paths $paths.Apps[$plan.Previous] $plan.Process.Id }
        [void][IO.Directory]::CreateDirectory($app.Data)
        Copy-CaptureProfile $paths $plan
        foreach ($file in $plan.Files) { Set-InstallFile $files $file.Target $file.Source }
        foreach ($name in 'Screenpresso','Stillroom','Silicon','Silicon.Studio') {
            if (@(Get-CaptureProcesses $name).Count) { throw "$name reopened during installation. Finish any work and retry." }
        }
        $live = Start-CaptureVerified $app $tracker
        if ($null -eq $tracker.Started -or $live.Id -ne $tracker.Started.Id) { throw 'A different Silicon process started during installation.' }
        Set-SiliconMenu $paths $plan $menu
        if (-not (Test-CaptureReady $app $live)) { throw 'Silicon lost its F24 registration before the switch.' }
        Set-CaptureChoice 'Silicon' ([pscustomobject]@{Kind='String';Value=$app.Command}) $plan.Before $startup
        if (-not (Test-CaptureReady $app $live)) { throw 'Silicon stopped reporting F24 during the startup switch.' }
        Write-Output "Silicon is running with F24 under process $($live.Id) and will start at sign-in. Installed at $($app.Home)."
        foreach ($link in $plan.Menu.Links) { Write-Output "Start menu entry $($link.Path)" }
    } catch {
        $reason = $_.Exception.Message
        $issues = @(Undo-CaptureChoice $startup)
        $issues += @(Undo-InstallFiles $menu)
        if ($null -ne $tracker.Started) {
            try { Close-CaptureSafely $paths $app $tracker.Started.Id } catch { $issues += $_.Exception.Message }
        }
        if ($files.Count) {
            if (@(Get-CaptureProcesses 'Silicon').Count -eq 0 -and @(Get-CaptureProcesses 'Silicon.Studio').Count -eq 0) {
                $issues += @(Undo-InstallFiles $files)
            } else { $issues += 'Silicon is still open. Its program files were left untouched to protect open work.' }
        }
        try { Restart-PreviousCapture $paths $plan.Previous } catch { $issues += $_.Exception.Message }
        if ($issues.Count) { throw ($reason + ' Recovery needs attention. ' + ($issues -join ' ')) }
        throw ($reason + ' Previous startup and program files were preserved. Profile copies were retained.')
    }
}

if ($MyInvocation.InvocationName -ne '.') {
    $gate = $null
    try {
        if (-not $previewInstall) { $gate = Enter-CaptureSwitch }
        Invoke-SiliconInstall -Preview:$previewInstall
    } finally {
        if ($null -ne $gate) { $gate.ReleaseMutex(); $gate.Dispose() }
    }
}
