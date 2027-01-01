# Use the actual public build. Leave the profile, clock, status and next check untouched.
param([Parameter(Mandatory)][string]$Exe)
$ErrorActionPreference = 'Stop'
if ($env:RUNNER_ENVIRONMENT -ne 'github-hosted' -or $env:RUNNER_OS -ne 'Windows' -or
    $env:GITHUB_ACTIONS -ne 'true') { throw 'Disposable Windows runners only' }
$data = Join-Path $env:LOCALAPPDATA 'Silicon'
$ready = Join-Path $data 'ready.txt'
$settings = Join-Path $data 'Settings.xml'
$stamp = Join-Path $data 'last-update-check.txt'
$status = Join-Path $data 'update-status.txt'
$profileHash = (Get-FileHash -LiteralPath $settings).Hash
$version = ([version](Get-Item -LiteralPath $Exe).VersionInfo.FileVersion).ToString(3)
if (Test-Path -LiteralPath $ready) { throw 'Previous tray still running' }

foreach ($launch in 1,2) {
    $previous = [long](Get-Content -LiteralPath $stamp -Raw -ErrorAction SilentlyContinue)
    $start = [DateTimeOffset]::UtcNow.ToUnixTimeSeconds()
    if ($launch -eq 2 -and $previous -lt ($start + 23 * 3600)) { throw 'Expected a future daily check' }
    $watch = [Diagnostics.Stopwatch]::StartNew()
    $options = @{ ArgumentList = '--tray' }
    if ($launch -eq 2 -and ([xml](Get-Content $settings -Raw)).Preferences.WelcomePending -eq 'false') {
        # Check for updates on a normal minimized launch as well as --tray.
        $options = @{}
    }
    $tray = Start-Process $Exe @options -WindowStyle Hidden -PassThru
    try {
        do {
            Start-Sleep -Milliseconds 200
            if ($tray.HasExited) { throw 'Tray exited during startup' }
            if (Get-Process -Name 'Silicon.Studio' -ErrorAction SilentlyContinue) { throw 'Unexpected Studio during tray startup' }
            $next = [long](Get-Content -LiteralPath $stamp -Raw -ErrorAction SilentlyContinue)
            $message = Get-Content -LiteralPath $status -Raw -ErrorAction SilentlyContinue
            if ($watch.Elapsed.TotalSeconds -gt 45) { throw "No fresh startup check. $message" }
        } until ($next -gt $previous -and $next -ge ($start + 86400) -and $message -eq "Silicon $version is up to date.")
        $info = Get-Content -LiteralPath $ready
        if ($info[0] -ne "$($tray.Id)" -or $info[1] -ne 'Ctrl+Alt+S' -or
            (Get-FileHash -LiteralPath $settings).Hash -ne $profileHash) { throw 'Unexpected tray, shortcut or profile' }
        Write-Host "PASS Silicon $version startup $launch checked in $([Math]::Round($watch.Elapsed.TotalSeconds,1))s. Previous deadline $previous, startup $start, next deadline $next"
    } finally {
        if (!$tray.HasExited) {
            $quit = Start-Process $Exe -ArgumentList '--quit' -PassThru -WindowStyle Hidden
            if (!$quit.WaitForExit(10000) -or $quit.ExitCode -or !$tray.WaitForExit(10000)) { throw 'Tray did not quit' }
        }
    }
}
