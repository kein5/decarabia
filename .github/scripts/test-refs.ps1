# Run on a disposable Windows runner with the Storage module and administrator rights.
$ErrorActionPreference = 'Stop'
$work = New-Item -ItemType Directory -Path (Join-Path $env:RUNNER_TEMP ([guid]::NewGuid()))
$image = Join-Path $work 'store.vhdx'
$script = Join-Path $work 'create.txt'
$originalTmp = $env:TMP
$originalTemp = $env:TEMP
$completed = $false
try {
    # Keep the DiskPart commands BOM-free with Windows line endings.
    $commands = @(
        "create vdisk file=`"$image`" maximum=4096 type=expandable"
        'attach vdisk'
        ''
    )
    Set-Content -LiteralPath $script -Value ($commands -join "`r`n") -Encoding ascii -NoNewline
    diskpart.exe /s $script
    if ($LASTEXITCODE) { throw "diskpart failed ($LASTEXITCODE)" }

    # Only initialize the new image. Never select a disk by number or free space.
    $disk = Get-DiskImage -ImagePath $image | Get-Disk
    if ($disk.Count -ne 1 -or $disk.PartitionStyle -ne 'RAW') {
        throw 'Expected one empty virtual disk'
    }
    $partition = $disk | Initialize-Disk -PartitionStyle GPT -PassThru |
        New-Partition -UseMaximumSize -AssignDriveLetter
    $volume = $partition | Format-Volume -FileSystem ReFS -Confirm:$false
    if ($volume.FileSystem -ne 'ReFS' -or !$volume.DriveLetter) {
        throw 'ReFS volume not mounted'
    }
    $env:TMP = $env:TEMP = "$($volume.DriveLetter):\"
    Write-Host "Running offline tests on $($volume.FileSystem) at $env:TMP"
    cargo test --locked --lib offline::clone::probe_block_clone -- --ignored --nocapture
    if ($LASTEXITCODE) { throw "clone probe failed ($LASTEXITCODE)" }
    cargo test --locked --test offline
    if ($LASTEXITCODE) { throw "offline tests failed ($LASTEXITCODE)" }
    $linkTests = @(
        'gc_rejects_a_dangling_database_link'
        'gc_rejects_a_dangling_lock'
        'gc_preview_rejects_linked_database_sidecars'
    )
    cargo test --locked --test offline -- --ignored --exact @linkTests
    if ($LASTEXITCODE) { throw "GC link tests failed ($LASTEXITCODE)" }
    cargo test --locked --features hub --test offline -- --ignored --exact sync_rejects_a_dangling_job_lock
    if ($LASTEXITCODE) { throw "sync lock test failed ($LASTEXITCODE)" }
    cargo test --locked --features hub --lib offline::transfer:: -- --nocapture --format pretty --color never |
        Tee-Object -Variable transferOutput
    if ($LASTEXITCODE) { throw "transfer recovery failed ($LASTEXITCODE)" }
    if (-not ($transferOutput -cmatch '^test result: ok\. [1-9][0-9]* passed;')) {
        throw 'Expected at least one passing transfer recovery test'
    }
    $partialLinkTest = 'offline::transfer::tests::resume_rejects_a_dangling_partial_link'
    cargo test --locked --features hub --lib -- --ignored --exact $partialLinkTest --format pretty --color never |
        Tee-Object -Variable partialLinkOutput
    if ($LASTEXITCODE) { throw "partial link test failed ($LASTEXITCODE)" }
    if ($partialLinkOutput -cnotcontains "test $partialLinkTest ... ok") {
        throw "Expected a passing result for $partialLinkTest"
    }
    $completed = $true
} finally {
    $env:TMP = $originalTmp
    $env:TEMP = $originalTemp
    try {
        if ((Test-Path -LiteralPath $image) -and (Get-DiskImage -ImagePath $image).Attached) {
            Dismount-DiskImage -ImagePath $image
        }
        Remove-Item -LiteralPath $work.FullName -Recurse -Force
    } catch {
        if ($completed) { throw }
        Write-Warning "ReFS cleanup also failed: $_"
    }
}
