param([string[]]$Shell = @('pwsh'))

$ErrorActionPreference = 'Stop'
$command = "Get-FileHash -LiteralPath (Read-Host 'Blob path') -Algorithm SHA256 | Select-Object -ExpandProperty Hash"
if (!(Get-Content -Raw -LiteralPath README.md).Contains('`' + $command + '`')) {
    throw 'Update the test to match the PowerShell command in the README'
}

$intact = '{"frontend":"logmel"} '
$samples = [ordered]@{
    intact = $intact
    empty = ''
    short = $intact.TrimEnd()
    long = $intact + ' '
    sameSize = '!' + $intact.Substring(1)
}
$dir = Join-Path ([IO.Path]::GetTempPath()) ('blob $HOME O''Brien [a] ' + [guid]::NewGuid())
$digest = [Security.Cryptography.SHA256]::HashData([Text.Encoding]::ASCII.GetBytes($intact))
$name = [Convert]::ToHexString($digest).ToLowerInvariant()
$path = Join-Path $dir $name
$null = [IO.Directory]::CreateDirectory($dir)
try {
    foreach ($sample in $samples.GetEnumerator()) {
        $bytes = [Text.Encoding]::ASCII.GetBytes($sample.Value)
        $expected = [Convert]::ToHexString([Security.Cryptography.SHA256]::HashData($bytes))
        foreach ($exe in $Shell) {
            [IO.File]::WriteAllBytes($path, $bytes)
            $output = $path | & $exe -NoLogo -NoProfile -Command $command
            $hashes = @($output | Where-Object { $_ -match '^[0-9a-f]{64}$' })
            if ($LASTEXITCODE -ne 0 -or $hashes.Count -ne 1 -or $hashes[0] -ne $expected) {
                throw "$exe returned an unexpected hash for $($sample.Key): $output"
            }
            if (![Linq.Enumerable]::SequenceEqual($bytes, [IO.File]::ReadAllBytes($path))) {
                throw "$exe modified the $($sample.Key) sample"
            }
            Write-Host "$exe $($sample.Key) $($hashes[0])"
        }
    }
} finally {
    [IO.File]::Delete($path)
    [IO.Directory]::Delete($dir)
}
