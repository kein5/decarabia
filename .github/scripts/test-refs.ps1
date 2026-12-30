# Run on a disposable Windows runner with the Storage module and administrator rights.
$ErrorActionPreference = 'Stop'

function Invoke-ReFSTests {
    param(
        [string]$Name,
        [string[]]$CargoArgs,
        [string[]]$Expected,
        [switch]$Ignored,
        [switch]$NoCapture
    )
    $testArgs = @('--format', 'pretty', '--color', 'never', '--show-output')
    if ($Ignored) { $testArgs += @('--ignored', '--exact') + $Expected }
    if ($NoCapture) { $testArgs += '--nocapture' }
    cargo test --locked @CargoArgs -- @testArgs | Tee-Object -Variable output
    if ($LASTEXITCODE) { throw "$Name failed ($LASTEXITCODE)" }

    # Child processes can interrupt progress lines. Check the final list of successes.
    $successes = [Array]::LastIndexOf($output, 'successes:')
    foreach ($test in $Expected) {
        if ($successes -lt 0 -or [Array]::IndexOf($output, "    $test", $successes + 1) -lt 0) {
            throw "Expected a passing result for $test"
        }
    }
}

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
    Invoke-ReFSTests 'clone probe' '--lib' -Ignored -NoCapture -Expected 'offline::clone::probe_block_clone'
    Invoke-ReFSTests 'offline tests' @('--test', 'offline') -Expected 'large_view_preserves_tail_and_isolates_writes'
    Invoke-ReFSTests 'GC link tests' @('--test', 'offline') -Ignored -Expected @(
        'gc_rejects_a_dangling_database_link'
        'gc_rejects_a_dangling_lock'
        'gc_preview_rejects_linked_database_sidecars'
    )
    Invoke-ReFSTests 'sync lock test' @('--features', 'hub', '--test', 'offline') -Ignored `
        -Expected 'sync_rejects_a_dangling_job_lock'
    Invoke-ReFSTests 'transfer recovery' @('--features', 'hub', '--lib', 'offline::transfer::') -NoCapture `
        -Expected 'offline::transfer::tests::resume_after_process_exit'
    Invoke-ReFSTests 'partial link test' @('--features', 'hub', '--lib') -Ignored `
        -Expected 'offline::transfer::tests::resume_rejects_a_dangling_partial_link'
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
