# Stopgap for wall-bridge#39 until the engine keeps Arena's crash folders itself.
#
# BugSplat makes a session folder %TEMP%\BugSplat\Arena-<ver>\<guid>\ at every Arena start, adds the
# dump at a crash, and posts + deletes that folder at the next start (~30 s after the crash on
# 19.12.2026). This loop mirrors %TEMP%\BugSplat every 2 s into C:\ProgramData\WallBridge\crashes\interim\
# (robocopy without /PURGE keeps the copy after BugSplat deletes the source), and copies Arena's log
# (rewritten by the relaunch) at the first sight of any new crash file.
#
# Runs as Resolume in session 1: task \WallBridge\ArenaCrashKeepInterim, logon trigger, through
# `conhost.exe --headless` so no window shows. Remove the task and this script once the engine
# release with the crash-keep thread is live.
#
# The parameters exist for a test run against a scratch folder (never the real BugSplat folder:
# BugSplat would post a fake crash at Arena's next start). -Passes 0 loops forever.
param(
    [string]$Source = (Join-Path $env:TEMP 'BugSplat'),
    [string]$Dest = 'C:\ProgramData\WallBridge\crashes\interim',
    [string]$ArenaLog = (Join-Path $env:LOCALAPPDATA 'Resolume Arena\Resolume Arena log.txt'),
    [int]$Passes = 0
)
$ErrorActionPreference = 'Stop'

$src = $Source
$dst = $Dest
$arenaLog = $ArenaLog
# Files BugSplat writes into every session folder at Arena's start; anything else is a crash.
$sessionFiles = @('BugSplat.log', 'BugSplatCrashData.json')

New-Item -ItemType Directory -Force -Path $dst | Out-Null
$log = Join-Path $dst 'interim.log'

function Write-Note([string]$Message) {
    Add-Content -Path $log -Value ('{0} {1}' -f (Get-Date).ToUniversalTime().ToString('yyyy-MM-ddTHH:mm:ss.fffZ'), $Message)
}

# Arena keeps its log open for writing, so open it with share read/write/delete.
function Copy-Shared([string]$From, [string]$To) {
    $in = [IO.File]::Open($From, 'Open', 'Read', 'ReadWrite, Delete')
    try {
        $out = [IO.File]::Create($To)
        try { $in.CopyTo($out) } finally { $out.Dispose() }
    } finally { $in.Dispose() }
}

$seen = @{}
$lastError = ''
$pass = 0
Write-Note "started pid $PID src $src"
while ($Passes -eq 0 -or $pass -lt $Passes) {
    $pass++
    try {
        if (Test-Path $src) {
            $null = robocopy $src (Join-Path $dst 'bugsplat') /E /R:0 /W:0 /NP /NFL /NDL /NJH /NJS
            # 0-7 = copied or nothing to copy; 8+ = some file failed (a dump still locked): next pass.
            if ($LASTEXITCODE -ge 8) { Write-Note "robocopy exit $LASTEXITCODE" }
            foreach ($f in Get-ChildItem $src -Recurse -File) {
                if ($sessionFiles -contains $f.Name -or $seen.ContainsKey($f.FullName)) { continue }
                $seen[$f.FullName] = $true
                Write-Note "crash file $($f.FullName) $($f.Length) B written $($f.LastWriteTimeUtc.ToString('o'))"
                if (Test-Path $arenaLog) {
                    $to = Join-Path $dst ('arena-log-{0}.txt' -f (Get-Date).ToUniversalTime().ToString('yyyyMMddTHHmmssZ'))
                    Copy-Shared $arenaLog $to
                    Write-Note "arena log copied to $to"
                }
            }
        }
        $lastError = ''
    } catch {
        # Log each distinct error once, not every 2 s.
        if ($_.Exception.Message -ne $lastError) {
            $lastError = $_.Exception.Message
            Write-Note "error: $lastError"
        }
    }
    if ($Passes -eq 0 -or $pass -lt $Passes) { Start-Sleep -Seconds 2 }
}
