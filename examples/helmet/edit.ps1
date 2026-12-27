$ErrorActionPreference = 'Stop'
Push-Location (Join-Path $PSScriptRoot '../..')
try {
    $work = Join-Path ([IO.Path]::GetTempPath()) ([Guid]::NewGuid().ToString('N'))
    $project = Join-Path $work 'hero.forge.json'
    $batch = Join-Path $PSScriptRoot 'scale.json'
    $inputs = Join-Path $work 'input'
    New-Item -ItemType Directory -Path $work | Out-Null
    Write-Output "Working directory $work"
    cargo xtask fixtures $inputs
    if ($LASTEXITCODE -ne 0) { throw 'Fixture generation failed' }

    function Invoke-RoninForgeCli {
        cargo run --quiet --locked -p ronin-cli -- @args --json
        if ($LASTEXITCODE -ne 0) { throw "Forge command failed with exit code $LASTEXITCODE" }
    }
    function Get-RoninProjectRevision {
        (Get-Content -Raw -LiteralPath $project | ConvertFrom-Json).revision
    }

    Invoke-RoninForgeCli import (Join-Path $inputs 'hero.glb') --out $project
    Invoke-RoninForgeCli inspect $project
    $initial = Get-RoninProjectRevision
    Invoke-RoninForgeCli plan $project --batch $batch
    if ((Get-RoninProjectRevision) -ne $initial) { throw 'Planning modified the project revision' }
    Invoke-RoninForgeCli apply $project --batch $batch
    Invoke-RoninForgeCli inspect $project
    Invoke-RoninForgeCli undo $project --expected-revision (Get-RoninProjectRevision)
    Invoke-RoninForgeCli inspect $project
    Invoke-RoninForgeCli redo $project --expected-revision (Get-RoninProjectRevision)
    Invoke-RoninForgeCli inspect $project
}
finally {
    Pop-Location
}
