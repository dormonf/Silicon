# Run in the checkout after the locked Windows release build. Read only the
# resolved registry packages, never the checkout or the whole Cargo cache.
param([Parameter(Mandatory)][string]$OutFile)
$ErrorActionPreference = 'Stop'
$target = 'x86_64-pc-windows-msvc'
$tree = & cargo tree --locked --offline --target $target --edges normal --prefix none --format '{p}' --color never
if ($LASTEXITCODE) { throw 'Cannot determine the Windows dependency tree' }
$wanted = @{}
foreach ($line in $tree) {
    if ($line -notmatch '^([\w-]+) v(\S+)') { throw 'Unexpected Cargo tree format' }
    if ($Matches[1] -ne 'silicon') { $wanted["$($Matches[1]) $($Matches[2])"] = $true }
}
$json = & cargo metadata --format-version 1 --locked --offline --filter-platform $target
if ($LASTEXITCODE) { throw 'Cannot read locked package metadata' }
$metadata = ($json -join [Environment]::NewLine) | ConvertFrom-Json -AsHashtable
$packages = @{}
foreach ($package in $metadata.packages) {
    $id = "$($package.name) $($package.version)"
    if (!$wanted.ContainsKey($id)) { continue }
    if ($package.source -ne 'registry+https://github.com/rust-lang/crates.io-index' -or $packages.ContainsKey($id)) {
        throw "Review source for $id before packaging"
    }
    $packages[$id] = $package
}
if (!$wanted.Count -or $wanted.Count -ne $packages.Count) { throw 'Incomplete package metadata' }

$output = [Text.StringBuilder]::new()
[void]$output.AppendLine('Silicon for Windows x64 — Third-party notices')
[void]$output.AppendLine('The following components are listed with their declared licenses and available notices.')
$missing = @()
foreach ($id in ($packages.Keys | Sort-Object)) {
    $package = $packages[$id]
    $dir = [IO.Path]::GetDirectoryName($package.manifest_path)
    $license = if ($package.license) { $package.license } else { 'See package license file' }
    [void]$output.AppendLine().AppendLine('=' * 72).AppendLine($id).AppendLine($license)
    [void]$output.AppendLine("https://crates.io/crates/$($package.name)/$($package.version)")

    $fonts = $package.name -eq 'epaint_default_fonts'
    if ($fonts) {
        # The TTF copyright records and upstream emoji-icon-font README
        # supplement the license texts included in the locked crate.
        if ($package.version -ne '0.31.1') { throw 'Review the changed egui font attributions' }
        foreach ($file in 'Hack-Regular.txt','OFL.txt','UFL.txt') {
            if (!(Test-Path -LiteralPath (Join-Path $dir "fonts/$file") -PathType Leaf)) {
                throw "Missing bundled font notice $file"
            }
        }
        [void]$output.AppendLine(@'
Bundled typefaces
Hack Regular — see Hack-Regular.txt for Source Foundry and Bitstream notices.
Noto Emoji — Copyright 2013 Google Inc. All Rights Reserved. See OFL.txt.
Ubuntu Light — Copyright 2011 Canonical Ltd. See UFL.txt.
Emoji Icon Font — https://github.com/jslegers/emoji-icon-font
Copyright (c) 2014 John Slegers

Permission is hereby granted, free of charge, to any person obtaining a copy of
this software and associated documentation files (the "Software"), to deal in
the Software without restriction, including without limitation the rights to
use, copy, modify, merge, publish, distribute, sublicense, and/or sell copies of
the Software, and to permit persons to whom the Software is furnished to do so,
subject to the following conditions:

The above copyright notice and this permission notice shall be included in all
copies or substantial portions of the Software.

THE SOFTWARE IS PROVIDED "AS IS", WITHOUT WARRANTY OF ANY KIND, EXPRESS OR
IMPLIED, INCLUDING BUT NOT LIMITED TO THE WARRANTIES OF MERCHANTABILITY,
FITNESS FOR A PARTICULAR PURPOSE AND NONINFRINGEMENT. IN NO EVENT SHALL THE
AUTHORS OR COPYRIGHT HOLDERS BE LIABLE FOR ANY CLAIM, DAMAGES OR OTHER
LIABILITY, WHETHER IN AN ACTION OF CONTRACT, TORT OR OTHERWISE, ARISING FROM,
OUT OF OR IN CONNECTION WITH THE SOFTWARE OR THE USE OR OTHER DEALINGS IN THE
SOFTWARE.
'@)
    }

    # Include explicitly declared license files even with nonstandard names.
    $declared = if ($package.license_file) { [IO.Path]::GetFullPath($package.license_file, $dir) }
    $count = 0
    foreach ($file in (Get-ChildItem -LiteralPath $dir -File -Recurse | Sort-Object FullName)) {
        if ($file.Attributes -band [IO.FileAttributes]::ReparsePoint) { continue }
        $relative = [IO.Path]::GetRelativePath($dir, $file.FullName).Replace('\','/')
        if ($file.FullName -ne $declared -and
            !($fonts -and $relative -like 'fonts/*.txt') -and
            $file.Name -notmatch '^(licen[cs]es?|notices?|copying|copyright|unlicense|patents)([._ -]|$)' -and
            $relative -notmatch '(^|/)licen[cs]es?/[^/]+$') { continue }
        if ($file.Extension -in '.rs','.c','.h','.cpp','.js','.json','.toml') { continue }
        $notice = [IO.File]::ReadAllText($file.FullName)
        if ([string]::IsNullOrWhiteSpace($notice) -or $notice.Contains([char]0)) { continue }
        [void]$output.AppendLine().AppendLine("--- $relative ---").AppendLine($notice.TrimEnd())
        $count++
    }
    if (!$count) { $missing += $id }
}
if ($missing.Count) { Write-Warning "No standalone license text found for $($missing -join ', '). Review the declared licenses before publishing." }
$destination = $ExecutionContext.SessionState.Path.GetUnresolvedProviderPathFromPSPath($OutFile)
[void][IO.Directory]::CreateDirectory([IO.Path]::GetDirectoryName($destination))
[IO.File]::WriteAllText($destination, $output.ToString(), [Text.UTF8Encoding]::new($false))
Write-Host "Third-party notices generated for $($packages.Count) Windows dependencies"
