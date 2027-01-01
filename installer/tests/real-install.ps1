<#
.SYNOPSIS
  Installs the bundle as people do, looks whether the wall is drawn and a new film can be brought, and
  takes it away again. What the scripts do for every application is tested in wstack. For a computer
  that is thrown away afterwards, such as a CI runner.
.PARAMETER Bundle
  The zip of the release.
#>
param([Parameter(Mandatory)] [string]$Bundle)
Set-StrictMode -Version Latest
$ErrorActionPreference = 'Stop'
$ProgressPreference = 'SilentlyContinue'
$root = Join-Path $env:ProgramData 'WallBridge'
if (Test-Path $root) { throw "$root is there already" }
$user = "$env:COMPUTERNAME\$env:USERNAME"
$address = 'http://127.0.0.1:8930'
$folder = Join-Path $env:TEMP 'wall bridge bundle'
Expand-Archive $Bundle $folder
$version = "$(Get-Content "$folder\version.txt")"

function Assert([bool]$Is, [string]$What) {
    if (-not $Is) { throw "NOT TRUE: $What" }
    Write-Host "ok: $What"
}
function Wait-Until([string]$What, [scriptblock]$Is, [int]$Seconds = 30) {
    $end = (Get-Date).AddSeconds($Seconds)
    while (-not (& $Is)) {
        if ((Get-Date) -ge $end) { throw "waited in vain: $What" }
        Start-Sleep -Milliseconds 300
    }
    Write-Host "ok: $What"
}
# In a process of its own. What it says goes to the screen.
function Invoke-Script([string]$File, [string[]]$Arguments) {
    & powershell.exe -NoProfile -NonInteractive -ExecutionPolicy Bypass -File $File $Arguments | Out-Host
    $LASTEXITCODE
}
function Get-Status { try { Invoke-RestMethod "$address/api/status" -TimeoutSec 3 } catch { $null } }
# Always an array: the comma keeps PowerShell from making one thing of it.
function Get-Ours([string]$Name) { , @(Get-Process $Name -ErrorAction SilentlyContinue | Where-Object { "$($_.Path)" -like "$root\*" }) }
function Send-Command([string]$Name, [hashtable]$Given) {
    $body = @{ name = $Name; args = $Given } | ConvertTo-Json
    Invoke-RestMethod "$address/api/v1/command" -Method Post -ContentType 'application/json' -Body $body | Out-Null
}

try {
    Write-Host '=== The first installation'
    Assert ((Invoke-Script "$folder\install.ps1" '-User', $user) -eq 0) 'it is installed'
    $status = Get-Status
    Assert ($status.version -eq $version) 'it answers with its version'
    Assert ($status.state -eq 'on' -and $status.health -ne 'bad') "the wall is on: $($status.health), $($status.problems -join ', ')"
    Wait-Until 'its icon is there' { (Get-Ours 'wall-bridge-tray').Count -eq 1 }
    Assert ("$((Get-Ours 'wall-bridge')[0].PriorityClass)" -eq 'Normal') 'with the normal priority'
    Assert ((Invoke-WebRequest "$address/" -UseBasicParsing).StatusCode -eq 200) 'the page opens'

    Write-Host '=== A scene'
    Assert ((Invoke-RestMethod "$address/api/v1/state").scenes.Count -eq (Get-ChildItem "$folder\wall\scenes").Count) 'all scenes are there'
    Send-Command 'start' @{ scene = 'cierna' }
    Wait-Until 'it is on the wall' { (Get-Status).scene -eq 'cierna' }
    Wait-Until 'there is a picture of the wall' {
        try { (Invoke-WebRequest "$address/api/v1/wall.jpg" -UseBasicParsing -TimeoutSec 3).RawContentLength -gt 1000 } catch { $false }
    }

    Write-Host '=== A new film'
    $film = Join-Path $env:TEMP 'new.mp4'
    & "$root\ffmpeg\ffmpeg.exe" -v error -y -f lavfi -i 'testsrc=s=320x180:r=25:d=0.4' -pix_fmt yuv420p $film
    Assert ($LASTEXITCODE -eq 0) 'the ffmpeg that was fetched runs'
    $size = (Get-Item $film).Length
    Invoke-RestMethod "$address/api/v1/media/new.mp4/0/$size" -Method Put -ContentType 'application/octet-stream' -InFile $film | Out-Null
    Wait-Until 'the program made it into its own kind' { (Invoke-RestMethod "$address/api/v1/state").media -contains 'new.mov' } 60

    Write-Host '=== The token for the public name'
    'x' * 40 | & "$root\app\$version\wall-bridge.exe" --root $root --cloudflare-token 2>&1 | Out-Host
    Assert ($LASTEXITCODE -eq 0) 'the program without a console takes it'
    Assert (Test-Path "$root\tls\cloudflare-token.sealed") 'it is kept'
    Assert (-not ((Get-Acl "$root\tls").Access | Where-Object { "$($_.IdentityReference)" -match 'Users$' })) 'other users cannot open its folder'

    Write-Host '=== It ends by itself and comes back'
    $before = (Get-Status).run_id
    Stop-Process -InputObject (Get-Ours 'wall-bridge')[0] -Force
    Wait-Until 'it is back' { $now = Get-Status; $now -and $now.run_id -ne $before } 90
    Wait-Until 'with the scene that was on the wall' { (Get-Status).scene -eq 'cierna' }

    Write-Host '=== The installation once more, while the wall is off'
    Invoke-RestMethod "$address/api/state" -Method Put -ContentType 'application/json' -Body '{"state":"off"}' | Out-Null
    Add-Content "$root\wall\scenes\uvitanie.toml" '# mine'
    Assert ((Invoke-Script "$folder\install.ps1" '-User', $user) -eq 0) 'it is installed'
    Assert ((Get-Status).state -eq 'off') 'the wall stays off'
    Assert ((Get-Content "$root\wall\scenes\uvitanie.toml" -Raw) -match 'mine') 'what people have changed stays'
    Assert ((Get-Content "$root\logs\install.log" -Raw) -notmatch 'stopping wall-bridge') 'the program and its icon ended when they were asked'

    Write-Host '=== Away'
    Assert ((Invoke-Script "$root\app\$version\uninstall.ps1" @()) -eq 0) 'it is removed'
    Assert (-not ((Get-Ours 'wall-bridge') + (Get-Ours 'wall-bridge-tray'))) 'nothing runs any more'
    Assert (-not (Get-ScheduledTask -TaskPath '\wall-bridge\' -ErrorAction SilentlyContinue)) 'the tasks are gone'
    Assert (Test-Path "$root\wall\media\new.mov") 'the films stay'
    Write-Host '=== All is well'
} catch {
    Get-ScheduledTask -TaskPath '\wall-bridge\' -ErrorAction SilentlyContinue | Get-ScheduledTaskInfo |
        Format-Table TaskName, LastRunTime, LastTaskResult | Out-Host
    Get-Status | ConvertTo-Json -Depth 8 | Out-Host
    Get-ChildItem "$root\logs" -ErrorAction SilentlyContinue | ForEach-Object { "--- $($_.Name)"; Get-Content $_.FullName -Tail 60 } | Out-Host
    throw
}
