# Builds the programs and packs them for others, as target\SkylightSetup.exe and
# target\skylight.zip. The setup needs the compiler for setup.iss: in PATH, in
# target\tools\inno, or installed.
$ErrorActionPreference = 'Stop'
$root = (Resolve-Path (Join-Path $PSScriptRoot '..\..')).Path
$cargo = if ($env:CARGO_HOME) { $env:CARGO_HOME } else { Join-Path $env:USERPROFILE '.cargo' }
# The remaps keep the folders of whoever built the programs out of them. The C
# runtime goes inside them, as a new PC does not have Microsoft's.
$sep = [string][char]0x1f
$env:CARGO_ENCODED_RUSTFLAGS = "-Ctarget-feature=+crt-static$sep--remap-path-prefix=$cargo=cargo$sep--remap-path-prefix=$root=src$sep--remap-path-prefix=$env:USERPROFILE=home"
Push-Location $root
try { cargo build --release --workspace } finally { Pop-Location; Remove-Item Env:CARGO_ENCODED_RUSTFLAGS }
if ($LASTEXITCODE) { throw 'The build failed.' }
$built = Join-Path $root 'target\release'
$files = @('skylight.exe', 'skylight-hook.exe', 'sky.exe' | ForEach-Object { Join-Path $built $_ })
foreach ($f in $files) {
    $bytes = [IO.File]::ReadAllBytes($f)
    $text = [Text.Encoding]::GetEncoding(28591).GetString($bytes)
    if ($text.Contains($env:USERPROFILE)) { throw "$f still contains $env:USERPROFILE" }
    if ($text.Contains('VCRUNTIME140')) { throw "$f needs the Visual C++ runtime, which a new PC does not have." }
    $wide = [Text.Encoding]::Unicode.GetString($bytes)
    if (-not $wide.Contains('ProductName') -or -not $wide.Contains('Skylight')) {
        throw "$f has no version resource. Windows treats an unsigned program without one as unfinished."
    }
    if (-not $text.Contains('requestedExecutionLevel')) {
        throw "$f has no manifest that says it runs as the user who opened it."
    }
}
$files += 'Install.cmd', 'install.ps1', 'uninstall.ps1', 'path.ps1', 'old-name.ps1' | ForEach-Object { Join-Path $PSScriptRoot $_ }
$files += (Join-Path $root 'README.md'), (Join-Path $root 'LICENSE'), (Join-Path $root 'crates\skylight\assets\ui-font-license.txt'), (Join-Path $root 'crates\skylight\assets\khmer-font-license.txt')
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
"Packed $(Join-Path $root 'target\SkylightSetup.exe'), version $version"
