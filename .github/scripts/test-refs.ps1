# Run on a disposable Windows runner with the Storage module and administrator rights.
$ErrorActionPreference = 'Stop'
$work = New-Item -ItemType Directory -Path (Join-Path $env:RUNNER_TEMP ([guid]::NewGuid()))
$image = Join-Path $work 'store.vhdx'
$script = Join-Path $work 'create.txt'
$originalTmp = $env:TMP
$originalTemp = $env:TEMP
try {
    @"
create vdisk file="$image" maximum=4096 type=expandable
attach vdisk
"@ | Set-Content -Path $script -Encoding Unicode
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
    cargo test --locked --test offline
    if ($LASTEXITCODE) { throw "offline tests failed ($LASTEXITCODE)" }
} finally {
    $env:TMP = $originalTmp
    $env:TEMP = $originalTemp
    if (Test-Path $image) {
        if ((Get-DiskImage -ImagePath $image).Attached) {
            Dismount-DiskImage -ImagePath $image
        }
        Remove-Item -LiteralPath $image
    }
    Remove-Item -LiteralPath $script
    Remove-Item -LiteralPath $work.FullName
}
