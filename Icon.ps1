$ErrorActionPreference='Stop'
Set-Location -LiteralPath $PSScriptRoot
New-Item -ItemType Directory -Force -Path .\assets | Out-Null
Add-Type -AssemblyName System.Drawing
$stream=[IO.File]::Create((Join-Path $PSScriptRoot 'assets\Silicon.ico'))
$writer=[IO.BinaryWriter]::new($stream)
$sizes=@(16,20,24,32,40,48,64,96,128,256)
$writer.Write([uint16]0);$writer.Write([uint16]1);$writer.Write([uint16]$sizes.Count)
$buffers=[Collections.Generic.List[byte[]]]::new()
$offset=6+16*$sizes.Count
function Write-SiliconShape {
    param([string]$Color,[int[]]$Coordinates)
    $brush=[Drawing.SolidBrush]::new([Drawing.ColorTranslator]::FromHtml($Color))
    [Drawing.PointF[]]$pts=for($i=0;$i -lt $Coordinates.Count;$i+=2){[Drawing.PointF]::new($Coordinates[$i],$Coordinates[$i+1])}
    $g.FillPolygon($brush,$pts);$brush.Dispose()
}
foreach($sz in $sizes) {
    $b=[Drawing.Bitmap]::new($sz,$sz);$g=[Drawing.Graphics]::FromImage($b)
    $g.SmoothingMode='AntiAlias';$g.ScaleTransform($sz/64.0,$sz/64.0)
    Write-SiliconShape '#181B20' @(10,1,55,1,63,9,63,54,54,63,9,63,1,55,1,10)
    Write-SiliconShape '#FFFFFF' @(10,14,14,10,33,10,29,18,18,18,18,30,10,30)
    Write-SiliconShape '#FFFFFF' @(54,50,50,54,31,54,35,46,46,46,46,34,54,34)
    Write-SiliconShape '#FF640D' @(36,10,49,10,28,54,15,54)
    if ($sz -ge 40) {Write-SiliconShape '#FF640D' @(52,10,55,10,47,27,44,27)}
    $ms=[IO.MemoryStream]::new();$b.Save($ms,[Drawing.Imaging.ImageFormat]::Png);$buffers.Add($ms.ToArray())
    $writer.Write([byte]($sz%256));$writer.Write([byte]($sz%256));$writer.Write([uint16]0);$writer.Write([uint16]1);$writer.Write([uint16]32)
    $writer.Write([int]$ms.Length);$writer.Write([int]$offset);$offset+=$ms.Length
    $ms.Dispose();$g.Dispose();$b.Dispose()
}
foreach($buf in $buffers){$writer.Write($buf)}
$writer.Dispose()
