$ErrorActionPreference = 'Stop'
Push-Location (Join-Path $PSScriptRoot '../..')
try {
    $work = Join-Path ([IO.Path]::GetTempPath()) ([Guid]::NewGuid().ToString('N'))
    $original = Join-Path $work 'original'
    $moved = Join-Path $work 'Baú e espada'
    $inputs = Join-Path $work 'input'
    $source = Join-Path $inputs 'hero.glb'
    $reference = Join-Path $work 'reference.glb'
    $copy = Join-Path $work 'copy.glb'
    New-Item -ItemType Directory -Path $work | Out-Null
    New-Item -ItemType Directory -Path $original | Out-Null
    Write-Output "Working directory $work"
    $binaryName = if ($env:OS -eq 'Windows_NT') { 'ronin-forge.exe' } else { 'ronin-forge' }
    $binary = Join-Path (Get-Location) "bin/$binaryName"
    if (Test-Path -LiteralPath $binary -PathType Leaf) {
        New-Item -ItemType Directory -Path $inputs | Out-Null
        Copy-Item -LiteralPath 'fixtures/generated/hero.glb' -Destination $inputs
    } else {
        cargo xtask fixtures $inputs
        if ($LASTEXITCODE -ne 0) { throw 'Fixture generation failed' }
    }
    function Invoke-RoninForgeCli {
        if (Test-Path -LiteralPath $binary -PathType Leaf) {
            & $binary @args --json
        } else {
            cargo run --quiet --locked -p ronin-cli -- @args --json
        }
        if ($LASTEXITCODE -ne 0) { throw "Forge command failed with exit code $LASTEXITCODE" }
    }
    Invoke-RoninForgeCli import $source --out (Join-Path $original 'hero.forge.json')
    if ($LASTEXITCODE -ne 0) { throw 'Import failed' }
    Move-Item -LiteralPath $original -Destination $moved
    Move-Item -LiteralPath $source -Destination $reference
    Invoke-RoninForgeCli export (Join-Path $moved 'hero.forge.json') --policy exact --out $copy
    if ($LASTEXITCODE -ne 0) { throw 'Export failed' }
    if ((Get-FileHash -Algorithm SHA256 -LiteralPath $reference).Hash -ne (Get-FileHash -Algorithm SHA256 -LiteralPath $copy).Hash) {
        throw 'Export did not preserve the source bytes'
    }
    Write-Output "Exact copy verified in $work"
}
finally {
    Pop-Location
}
