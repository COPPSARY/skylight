# Without identity arguments this produces an unsigned local preview only.
[CmdletBinding(DefaultParameterSetName='Preview')]
param(
    [Parameter(Mandatory,ParameterSetName='Store')][string]$IdentityName,
    [Parameter(Mandatory,ParameterSetName='Store')][string]$Publisher,
    [Parameter(Mandatory,ParameterSetName='Store')][string]$PublisherDisplayName,
    [Parameter(ParameterSetName='Store')][string]$DisplayName = 'Skylight'
)
$ErrorActionPreference = 'Stop'
$root = (Resolve-Path "$PSScriptRoot\..\..").Path
$sdk = (Get-Item ('{0}\Windows Kits\10\bin\*\x64\makeappx.exe' -f ${env:ProgramFiles(x86)}) |
    Sort-Object { [version]$_.Directory.Parent.Name } -Descending | Select-Object -First 1).FullName
if (!$sdk) { throw 'Install the Windows 10 or 11 SDK with MakeAppx.' }
$previous = $env:CARGO_ENCODED_RUSTFLAGS
Push-Location $root
try {
    $sep = [char]31
    $env:CARGO_ENCODED_RUSTFLAGS = "--remap-path-prefix=$root=src$sep--remap-path-prefix=$env:USERPROFILE=home"
    # In a folder of its own, so that these never get into the other downloads.
    cargo build --workspace --release --locked --features skylight/store --target-dir target\store
    if ($LASTEXITCODE) { throw 'Release build failed.' }
    $metadata = cargo metadata --no-deps --format-version 1 --locked | ConvertFrom-Json
    $version = [version]($metadata.packages | Where-Object name -eq 'skylight').version
    $release = Join-Path $root 'target\store\release'
    $stage = (New-Item -ItemType Directory -Path (Join-Path $metadata.target_directory ("msix-" + [guid]::NewGuid()))).FullName
    $assets = New-Item -ItemType Directory -Path "$stage\Assets"
    foreach ($file in 'skylight.exe','skylight-hook.exe') {
        $path = Join-Path $release $file
        $bytes = [IO.File]::ReadAllBytes($path)
        if ([BitConverter]::ToUInt16($bytes, [BitConverter]::ToInt32($bytes,60)+4) -ne 0x8664) { throw "Expected x64 $file" }
        if ([Text.Encoding]::GetEncoding(28591).GetString($bytes).Contains($env:USERPROFILE)) { throw "$file still contains the user folder" }
        foreach ($name in 'Edgerunners','Spider-Man','Hunter x Hunter') {
            if ([Text.Encoding]::GetEncoding(28591).GetString($bytes).IndexOf($name, [StringComparison]::OrdinalIgnoreCase) -ge 0) { throw "$file still contains $name" }
        }
        Copy-Item -LiteralPath $path -Destination $stage
    }
    Copy-Item LICENSE,crates\skylight\assets\*-font-license.txt -Destination $stage
    Add-Type -AssemblyName System.Drawing
    # Read the 256px PNG in the icon directly. .NET Framework's Icon.ToBitmap
    # fails on PNG-compressed ICO entries of this size.
    $ico = [IO.File]::ReadAllBytes("$root\crates\skylight\assets\app.ico")
    $count = [BitConverter]::ToUInt16($ico,4)
    for ($i=0; $i -lt $count; $i++) {
        $entry = 6 + 16*$i
        if ($ico[$entry] -eq 0 -and $ico[$entry+1] -eq 0) { break }
    }
    if ($i -eq $count) { throw 'Missing 256px icon.' }
    $offset = [BitConverter]::ToInt32($ico,$entry+12)
    $size = [BitConverter]::ToInt32($ico,$entry+8)
    $stream = [IO.MemoryStream]::new($ico,$offset,$size,$false)
    $image = [Drawing.Image]::FromStream($stream)
    try {
        foreach ($entry in @{Small=44;Medium=150;StoreLogo=50}.GetEnumerator()) {
            $png = [Drawing.Bitmap]::new($image,[int]$entry.Value,[int]$entry.Value)
            try { $png.Save((Join-Path $assets.FullName ($entry.Key + '.png')), [Drawing.Imaging.ImageFormat]::Png) }
            finally { $png.Dispose() }
        }
    } finally { $image.Dispose(); $stream.Dispose() }
    [xml]$manifest = Get-Content "$PSScriptRoot\AppxManifest.xml" -Raw
    $package = $manifest.Package
    # Store reserves revision 0 and requires a positive major version.
    $package.Identity.Version = '{0}.{1}.{2}.0' -f ($version.Major+1),$version.Minor,$version.Build
    $kind = 'preview'
    if ($PSCmdlet.ParameterSetName -eq 'Store') {
        $kind = 'store'
        $package.Identity.Name = $IdentityName
        $package.Identity.Publisher = $Publisher
        $package.Properties.PublisherDisplayName = $PublisherDisplayName
        $package.Properties.DisplayName = $DisplayName
        foreach ($element in $manifest.SelectNodes('//*[@DisplayName]')) { $element.SetAttribute('DisplayName',$DisplayName) }
    }
    $manifest.Save("$stage\AppxManifest.xml")
    $out = (New-Item -ItemType Directory -Force -Path "$root\dist").FullName
    $file = "$out\Skylight-$version-x64-$kind.msix"
    & $sdk pack /d $stage /p $file /o
    if ($LASTEXITCODE) { throw 'MakeAppx validation or packaging failed.' }
    Get-FileHash -LiteralPath $file
} finally {
    $env:CARGO_ENCODED_RUSTFLAGS = $previous
    Pop-Location
}
