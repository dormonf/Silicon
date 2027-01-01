# Runs on an ephemeral desktop with a clean user profile. Never on a developer PC.
param([Parameter(Mandatory)][ValidateSet('Code','Calc','Discord','WebExcel')] [string]$App)
$ErrorActionPreference = 'Stop'
if ($env:GITHUB_ACTIONS -ne 'true' -or $env:RUNNER_ENVIRONMENT -ne 'github-hosted' -or
    $env:RUNNER_OS -ne 'Windows' -or $env:SILICON_HOSTED_UI -ne '1') {
    throw 'Interactive checks require an opted-in GitHub-hosted Windows runner'
}
$work = Join-Path $env:RUNNER_TEMP "silicon-app-$App"
New-Item -ItemType Directory -Path $work -Force | Out-Null
function Get-SiliconDownload([string]$url, [string]$out) {
    curl.exe --fail --location --silent --show-error --retry 2 --max-time 150 --proto '=https' -o $out $url
    if ($LASTEXITCODE) { throw "Could not download $App" }
}
function Confirm-SiliconSigner([string]$file, [string]$publisher) {
    $sig = Get-AuthenticodeSignature -LiteralPath $file
    if ($sig.Status -ne 'Valid' -or $sig.SignerCertificate.Subject -notmatch $publisher) {
        throw "Unexpected signature for $App ($($sig.Status), $($sig.SignerCertificate.Subject))"
    }
    Write-Host "$App verified signer $($sig.SignerCertificate.GetNameInfo('SimpleName',$false))"
}
function Set-SiliconApp([string]$key,[string]$exe) {
    if (!(Test-Path -LiteralPath $exe -PathType Leaf)) { throw "$App executable unavailable" }
    Write-Host "$key $((Get-Item -LiteralPath $exe).VersionInfo.ProductVersion)"
    Set-Item -LiteralPath "Env:$key" -Value $exe
}
switch ($App) {
    'Code' {
        $code = Join-Path $work 'Code.exe'
        Get-SiliconDownload 'https://update.code.visualstudio.com/latest/win32-x64-archive/stable' "$work\code.zip"
        tar.exe -xf "$work\code.zip" -C $work
        if ($LASTEXITCODE) {throw 'Could not unpack VS Code'}
        Confirm-SiliconSigner $code 'Microsoft Corporation'
        Set-SiliconApp SILICON_CODE_EXE $code
    }
    'Calc' {
        $excel = foreach ($base in @($env:ProgramFiles,[Environment]::GetFolderPath('ProgramFilesX86'))) {
            foreach ($path in @('Microsoft Office\root\Office16\EXCEL.EXE','Microsoft Office\Office16\EXCEL.EXE')) {
                $candidate = Join-Path $base $path
                if (Test-Path -LiteralPath $candidate) {$candidate}
            }
        }
        if ($excel) { Set-SiliconApp SILICON_EXCEL_EXE @($excel)[0] }
        else { Write-Host 'SKIP Excel desktop is not installed on this Windows image' }
        $root = 'https://download.documentfoundation.org/libreoffice/stable/'
        $index = (Invoke-WebRequest $root).Content
        $versions = [regex]::Matches($index,'href="(\d+\.\d+\.\d+)/"') |
            ForEach-Object { $_.Groups[1].Value } | Sort-Object { [version]$_ } -Descending
        $version = $versions | Select-Object -First 1
        if (!$version) {throw 'No stable LibreOffice MSI version found'}
        $installer = "$work\calc.msi"
        Get-SiliconDownload "$root$version/win/x86_64/LibreOffice_$($version)_Win_x86-64.msi" $installer
        Confirm-SiliconSigner $installer 'The Document Foundation'
        $setup = Start-Process msiexec.exe -ArgumentList @('/i',('"' + $installer + '"'),'/qn','/norestart','REGISTER_ALL_MSO_TYPES=0','CREATEDESKTOPLINK=0') -PassThru -Wait -WindowStyle Hidden
        if ($setup.ExitCode -notin 0,3010) { throw "LibreOffice installer failed $($setup.ExitCode)" }
        Set-SiliconApp SILICON_CALC_EXE (Join-Path $env:ProgramFiles 'LibreOffice\program\soffice.exe')
    }
    'Discord' {
        $file = "$work\DiscordSetup.exe"
        Get-SiliconDownload 'https://discord.com/api/downloads/distributions/app/installers/latest?platform=win&channel=stable&arch=x64' $file
        Confirm-SiliconSigner $file 'Discord Inc'
        $process = Start-Process $file -ArgumentList '-s' -PassThru -WindowStyle Hidden
        # Squirrel writes the executable before unpacking the remaining
        # resources. Do not race the installer to launch the Electron shell.
        if (!$process.WaitForExit(90000)) {throw 'Discord installer timed out'}
        Write-Host "Discord installer exit code $($process.ExitCode)"
        for ($i=0; $i -lt 90; $i++) {
            $binary = Get-ChildItem "$env:LOCALAPPDATA\Discord\app-*\Discord.exe" -ErrorAction SilentlyContinue |
                Sort-Object LastWriteTime -Descending | Select-Object -First 1
            if ($binary -and (Test-Path (Join-Path $binary.DirectoryName 'resources'))) { break }
            Start-Sleep -Seconds 1
        }
        if (!$binary) { throw "Discord not installed. Installer status $($process.ExitCode)" }
        Confirm-SiliconSigner $binary.FullName 'Discord Inc'
        Write-Host "Discord processes after install $(@(Get-Process -Name Discord -ErrorAction SilentlyContinue).Count)"
        Set-SiliconApp SILICON_DISCORD_EXE $binary.FullName
        $launcher = Join-Path $env:LOCALAPPDATA 'Discord\Update.exe'
        if (Test-Path -LiteralPath $launcher) {
            $sig = Get-AuthenticodeSignature -LiteralPath $launcher
            if ($sig.Status -eq 'Valid' -and $sig.SignerCertificate.Subject -match 'Discord Inc') {
                Set-SiliconApp SILICON_DISCORD_LAUNCHER $launcher
            } else { Write-Host 'Using the verified Discord.exe directly' }
        }
        "SILICON_DISCORD_EXE=$($binary.FullName)" >> $env:GITHUB_ENV
    }
    'WebExcel' {
        # Public Microsoft Learn workbook only. Never pass a private document to Office Online.
        $source = curl.exe -sSL --fail --max-time 45 --proto '=https' -o "$work\sample.xlsx" -w '%{url_effective}' 'https://go.microsoft.com/fwlink/?LinkID=521962'
        if ($LASTEXITCODE -or !$source -or $source -notmatch '(?i)^https://[^?]+\.xlsx($|\?)') { throw 'Sample workbook unavailable' }
        Write-Host "Microsoft Learn sample workbook host $(([uri]$source).Host)"
        $viewer = 'https://view.officeapps.live.com/op/view.aspx?src=' + [Uri]::EscapeDataString($source)
        $env:SILICON_OFFICE_VIEWER = $viewer
    }
}
