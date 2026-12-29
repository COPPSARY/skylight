# Builds the programs and packs them for others, as target\SkylightSetup.exe and
# target\skylight.zip. The setup needs the compiler for setup.iss: in PATH, in
# target\tools\inno, or installed.
# The dock goes to target\skylight-dock.exe. It is not in them: people install it from the
# list of plugins, which takes it from the release.
#
# To sign the programs before they are packed, do it in two steps:
#   package.ps1 -Programs        only builds them, and puts them in target\programs
#   package.ps1 -From <folder>   packs the ones in that folder, and builds nothing
param([switch]$Programs, [string]$From)
$ErrorActionPreference = 'Stop'
$root = (Resolve-Path (Join-Path $PSScriptRoot '..\..')).Path
$built = if ($From) { (Resolve-Path $From).Path } else { Join-Path $root 'target\release' }
if (-not $From) {
    $cargo = if ($env:CARGO_HOME) { $env:CARGO_HOME } else { Join-Path $env:USERPROFILE '.cargo' }
    # The remaps keep the folders of whoever built the programs out of them. The C
    # runtime goes inside them, as a new PC does not have Microsoft's.
    $sep = [string][char]0x1f
    $env:CARGO_ENCODED_RUSTFLAGS = "-Ctarget-feature=+crt-static$sep--remap-path-prefix=$cargo=cargo$sep--remap-path-prefix=$root=src$sep--remap-path-prefix=$env:USERPROFILE=home"
    Push-Location $root
    try { cargo build --release --workspace } finally { Pop-Location; Remove-Item Env:CARGO_ENCODED_RUSTFLAGS }
    if ($LASTEXITCODE) { throw 'The build failed.' }
}
$files = @('skylight.exe', 'skylight-hook.exe', 'sky.exe' | ForEach-Object { Join-Path $built $_ })
$dock = Join-Path $built 'skylight-dock.exe'
function Get-PeResource([byte[]]$Bytes, [int]$Wanted) {
    $pe = [BitConverter]::ToInt32($Bytes, 0x3c)
    $sections = [BitConverter]::ToUInt16($Bytes, $pe + 6)
    $optional = [BitConverter]::ToUInt16($Bytes, $pe + 20)
    $magic = [BitConverter]::ToUInt16($Bytes, $pe + 24)
    $directory = $pe + 24 + $(if ($magic -eq 0x20b) { 112 } else { 96 })
    $rva = [BitConverter]::ToUInt32($Bytes, $directory + 16)
    if ($rva -eq 0) { return $null }
    $table = $pe + 24 + $optional
    function Offset([uint32]$At) {
        for ($i = 0; $i -lt $sections; $i++) {
            $entry = $table + $i * 40
            $va = [BitConverter]::ToUInt32($Bytes, $entry + 12)
            $raw = [BitConverter]::ToUInt32($Bytes, $entry + 20)
            $size = [BitConverter]::ToUInt32($Bytes, $entry + 16)
            if ($At -ge $va -and $At -lt ($va + $size)) { return [int]($raw + ($At - $va)) }
        }
        return -1
    }
    $root = Offset $rva
    if ($root -lt 0) { return $null }
    $named = [BitConverter]::ToUInt16($Bytes, $root + 12)
    $ids = [BitConverter]::ToUInt16($Bytes, $root + 14)
    for ($i = 0; $i -lt ($named + $ids); $i++) {
        $id = [BitConverter]::ToUInt32($Bytes, $root + 16 + $i * 8)
        $child = [BitConverter]::ToUInt32($Bytes, $root + 20 + $i * 8)
        if (($id -band 0x7fffffff) -ne $Wanted -or ($child -band 0x80000000) -eq 0) { continue }
        $branch = $root + [int]($child -band 0x7fffffff)
        $leaf = [BitConverter]::ToUInt32($Bytes, $branch + 20)
        if (($leaf -band 0x80000000) -ne 0) {
            $branch = $root + [int]($leaf -band 0x7fffffff)
            $leaf = [BitConverter]::ToUInt32($Bytes, $branch + 20)
        }
        $data = $root + [int]$leaf
        $at = Offset ([BitConverter]::ToUInt32($Bytes, $data))
        $size = [BitConverter]::ToUInt32($Bytes, $data + 4)
        if ($at -lt 0) { return $null }
        return ,$Bytes[$at..($at + $size - 1)]
    }
    return $null
}
foreach ($f in $files + $dock) {
    $bytes = [IO.File]::ReadAllBytes($f)
    $text = [Text.Encoding]::GetEncoding(28591).GetString($bytes)
    if ($text.Contains($env:USERPROFILE)) { throw "$f still contains $env:USERPROFILE" }
    if ($text.Contains('VCRUNTIME140')) { throw "$f needs the Visual C++ runtime, which a new PC does not have." }
    $info = [System.Diagnostics.FileVersionInfo]::GetVersionInfo($f)
    $version = Get-PeResource $bytes 16
    $wide = if ($version) { [Text.Encoding]::Unicode.GetString([byte[]]$version) } else { '' }
    if ($info.ProductName -ne 'Skylight' -or -not $info.FileVersion -or -not $version -or -not $wide.Contains('ProductName') -or -not $wide.Contains('FileVersion')) {
        throw "$f has no version resource. Windows treats an unsigned program without one as unfinished."
    }
    $manifest = Get-PeResource $bytes 24
    if (-not $manifest) { throw "$f has no manifest that says it runs as the user who opened it." }
    $xml = [Text.Encoding]::UTF8.GetString([byte[]]$manifest)
    if ($xml -notmatch 'requestedExecutionLevel[^>]*level="asInvoker"') {
        throw "$f has no manifest that says it runs as the user who opened it."
    }
}
if ($Programs) {
    $to = Join-Path $root 'target\programs'
    Remove-Item $to -Recurse -Force -ErrorAction SilentlyContinue
    New-Item -ItemType Directory $to | Out-Null
    Copy-Item ($files + $dock) $to
    "Built the programs in $to"
    return
}
$files += 'Install.cmd', 'install.ps1', 'uninstall.ps1', 'path.ps1', 'old-name.ps1' | ForEach-Object { Join-Path $PSScriptRoot $_ }
$files += (Join-Path $root 'README.md'), (Join-Path $root 'LICENSE'), (Join-Path $root 'crates\skylight\assets\ui-font-license.txt'), (Join-Path $root 'crates\skylight\assets\khmer-font-license.txt')
Copy-Item $dock (Join-Path $root 'target') -Force
$zip = Join-Path $root 'target\skylight.zip'
Compress-Archive $files $zip -Force
"Packed $zip"
$iscc = @((Get-Command ISCC.exe -ErrorAction SilentlyContinue).Source, (Join-Path $root 'target\tools\inno\ISCC.exe')) +
    @($env:ProgramFiles, ${env:ProgramFiles(x86)}, "$env:LOCALAPPDATA\Programs" | ForEach-Object { "$_\Inno Setup *\ISCC.exe" }) |
    Where-Object { $_ -and (Test-Path $_) } | ForEach-Object { (Resolve-Path $_).Path } | Select-Object -First 1
if (-not $iscc) { throw 'The setup was not built, because its compiler (ISCC.exe) was not found.' }
$version = [regex]::Match((Get-Content (Join-Path $root 'Cargo.toml') -Raw), '(?m)^version = "(.+?)"').Groups[1].Value
& $iscc /Q "/DVersion=$version" "/DBuilt=$built" (Join-Path $PSScriptRoot 'setup.iss')
if ($LASTEXITCODE) { throw 'The setup was not built.' }
$setup = Join-Path $root 'target\SkylightSetup.exe'
& (Join-Path $PSScriptRoot 'trim-version.ps1') $setup
$info = [System.Diagnostics.FileVersionInfo]::GetVersionInfo($setup)
if ($info.ProductName -cne 'Skylight' -or $info.ProductVersion -cne $version) {
    throw "The setup says it is '$($info.ProductName)' '$($info.ProductVersion)', which SignPath does not sign."
}
"Packed $setup, version $version"
