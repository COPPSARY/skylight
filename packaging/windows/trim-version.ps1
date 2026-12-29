# Takes the spaces off the end of the version texts of a setup. Inno Setup fills them up with
# spaces, and SignPath only signs a file whose product name and version are exactly ours.
# Nothing moves in the file, as the setup finds its own data by where it is.
param([Parameter(Mandatory)][string]$File)
$ErrorActionPreference = 'Stop'
$path = (Resolve-Path $File).Path
$bytes = [IO.File]::ReadAllBytes($path)
$latin = [Text.Encoding]::GetEncoding(28591)
$text = $latin.GetString($bytes)
foreach ($key in 'Comments', 'CompanyName', 'FileDescription', 'FileVersion', 'LegalCopyright', 'OriginalFileName', 'ProductName', 'ProductVersion') {
    $name = [Text.Encoding]::Unicode.GetBytes("$key`0")
    $find = $latin.GetString($name)
    for ($at = $text.IndexOf($find, [StringComparison]::Ordinal); $at -ge 0; $at = $text.IndexOf($find, $at + 1, [StringComparison]::Ordinal)) {
        # Before the name: the length of all of it, the length of the text in characters, and 1 for text.
        if ($at -lt 6) { continue }
        $start = $at - 6
        $whole = [BitConverter]::ToUInt16($bytes, $start)
        $length = [BitConverter]::ToUInt16($bytes, $start + 2)
        $kind = [BitConverter]::ToUInt16($bytes, $start + 4)
        $value = $start + ((6 + $name.Length + 3) -band -bnot 3)
        if ($kind -ne 1 -or $length -eq 0 -or $value + $length * 2 -gt $start + $whole + 3) { continue }
        $old = [Text.Encoding]::Unicode.GetString($bytes, $value, $length * 2)
        $new = $old.TrimEnd([char]0, ' ')
        if ($new.Length + 1 -ge $length) { continue }
        [Array]::Clear($bytes, $value, $length * 2)
        $put = [Text.Encoding]::Unicode.GetBytes($new)
        [Array]::Copy($put, 0, $bytes, $value, $put.Length)
        [Array]::Copy([BitConverter]::GetBytes([uint16]($new.Length + 1)), 0, $bytes, $start + 2, 2)
    }
}
[IO.File]::WriteAllBytes($path, $bytes)
