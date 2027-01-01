# Runs on an ephemeral desktop with a clean user profile. Never on a developer PC.
param([Parameter(Mandatory)][ValidateSet('Code','Calc','Excel','Discord','WebExcel')] [string]$App)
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
    'Excel' {
        # Never run as part of the default suite. Consent is per dispatch.
        if ($env:SILICON_OFFICE_TERMS -ne 'true' -or $env:SILICON_REQUIRE_EXCEL -ne '1') {
            throw 'Desktop Excel requires explicit acceptance of Office terms on this run'
        }
        $exe = Join-Path $env:ProgramFiles 'Microsoft Office\root\Office16\EXCEL.EXE'
        if (Test-Path -LiteralPath $exe) { throw 'Expected a clean Office-free hosted image' }
        # Only trust Microsoft-signed binaries from the Download Center.
        $page = (Invoke-WebRequest -Uri 'https://www.microsoft.com/en-us/download/details.aspx?id=49117' -TimeoutSec 45).Content
        $url = [regex]::Match($page,'https://download\.microsoft\.com/download/[a-zA-Z0-9/-]+/officedeploymenttool_[0-9-]+\.exe','IgnoreCase').Value
        if (!$url) {throw 'Could not locate Office Deployment Tool on the Microsoft download page'}
        Get-SiliconDownload $url "$work\odt.exe"
        Confirm-SiliconSigner "$work\odt.exe" 'Microsoft Corporation'
        $extract = Start-Process "$work\odt.exe" -ArgumentList @('/quiet',('/extract:"' + $work + '"')) -PassThru -Wait -WindowStyle Hidden
        if ($extract.ExitCode) {throw "Office Deployment Tool unpack failed $($extract.ExitCode)"}
        Confirm-SiliconSigner "$work\setup.exe" 'Microsoft Corporation'

        # Microsoft 365 Apps for enterprise, read-only Viewer Mode. No
        # account, product key, automation of Excel, or activation request.
        $key = 'HKLM:\SOFTWARE\Policies\Microsoft\Office\16.0\Common\Licensing'
        New-Item -Path $key -Force | Out-Null
        New-ItemProperty -Path $key -Name ViewerMode -PropertyType DWord -Value 1 -Force | Out-Null
        @'
<Configuration>
  <Add OfficeClientEdition="64" Channel="Current">
    <Product ID="O365ProPlusRetail">
      <Language ID="en-us" />
      <ExcludeApp ID="Access" /><ExcludeApp ID="Groove" /><ExcludeApp ID="Lync" />
      <ExcludeApp ID="OneDrive" /><ExcludeApp ID="OneNote" /><ExcludeApp ID="Outlook" />
      <ExcludeApp ID="OutlookForWindows" /><ExcludeApp ID="PowerPoint" />
      <ExcludeApp ID="Publisher" /><ExcludeApp ID="Teams" /><ExcludeApp ID="Word" />
    </Product>
  </Add>
  <Display Level="None" AcceptEULA="TRUE" />
</Configuration>
'@ | Set-Content -LiteralPath "$work\viewer.xml" -Encoding utf8
        $setup = Start-Process "$work\setup.exe" -ArgumentList @('/configure',('"' + $work + '\viewer.xml"')) -WorkingDirectory $work -PassThru -WindowStyle Hidden
        if (!$setup.WaitForExit(900000)) {throw 'Timed out installing Excel on hosted desktop'}
        if ($setup.ExitCode -ne 0) {throw "Office setup failed $($setup.ExitCode)"}
        if ((Get-ItemPropertyValue -Path $key -Name ViewerMode) -ne 1) {throw 'Viewer mode policy absent'}
        Confirm-SiliconSigner $exe 'Microsoft Corporation'
        Set-SiliconApp SILICON_EXCEL_EXE $exe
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
        if ($process.ExitCode -ne 0) { throw 'Discord setup did not finish cleanly' }
        # Scoped to this step. The subsequent field check is a normal launch.
        $env:SILICON_DISCORD_FIRST_RUN = '1'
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
