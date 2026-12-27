<#
.SYNOPSIS
  E2E on the real SNV PC (self-hosted runner `snv-wall-bridge`, session 1 of `Resolume`):
  installs the CI bundle over the production install and checks that the wall comes back.
.EXAMPLE
  e2e/snv/verify.ps1 -Bundle snv-bundle
#>
param(
    [Parameter(Mandatory)] [string]$Bundle,
    [int]$OkWithinS = 180,
    [string]$Root = 'C:\ProgramData\WallBridge'
)
Set-StrictMode -Version Latest
$ErrorActionPreference = 'Stop'

function Step([string]$m) { Write-Host ('{0:HH:mm:ss} {1}' -f (Get-Date), $m) }

# 1. The bundle as the updater sees it: zip + SHA256SUMS.
$sums = (Get-Content (Join-Path $Bundle 'SHA256SUMS') -Raw).Trim()
$hash, $name = $sums -split '\s+'
$zip = Join-Path $Bundle $name
$got = (Get-FileHash $zip -Algorithm SHA256).Hash.ToLower()
if ($got -ne $hash) { throw "SHA256 mismatch for ${name}: $got, SHA256SUMS $hash" }
$dir = Join-Path $env:RUNNER_TEMP ([IO.Path]::GetFileNameWithoutExtension($name))
if (Test-Path $dir) { Remove-Item $dir -Recurse -Force }
Expand-Archive $zip -DestinationPath $dir
$version = (Get-Content (Join-Path $dir 'VERSION') -Raw).Trim()
Step "bundle $name, version $version, sha ok"

# 2. Install over production (the real install path: tasks, rollback copy, restart).
# A tray since 1.0.2 ends when the installer asks it to, so Windows keeps no dead icon (#57).
# Without this check a broken '--end' stays unseen: Stop-Engines stops the process anyway.
$installLog = Join-Path $Root 'logs\install.log'
$logLines = if (Test-Path $installLog) { @(Get-Content $installLog).Count } else { 0 }
$endsItself = @(Get-Process wall-bridge-tray -ErrorAction SilentlyContinue | Where-Object {
        $_.Path -and (Split-Path (Split-Path $_.Path) -Leaf) -match '^v?(\d+\.\d+\.\d+)$' -and [version]$Matches[1] -ge [version]'1.0.2'
    }).Count -gt 0
$installedMs = [DateTimeOffset]::UtcNow.ToUnixTimeMilliseconds()
& (Join-Path $dir 'install.ps1') -Source $dir
Step 'installed'
if ($endsItself) {
    $trayLines = @(Get-Content $installLog | Select-Object -Skip $logLines | Where-Object { $_ -match 'tray ' })
    if (-not ($trayLines -match 'tray ended by itself')) {
        throw "the tray of the version before did not end when asked: $($trayLines -join ' | ')"
    }
    Step 'the tray of the version before ended by itself'
}

# 3. The installed engine reports this version and a healthy wall.
$deadline = (Get-Date).AddSeconds($OkWithinS)
$s = $null
while ((Get-Date) -lt $deadline) {
    try { $s = Invoke-RestMethod 'http://127.0.0.1:8930/api/status' -TimeoutSec 3 } catch { $s = $null }
    if ($s -and $s.version -eq $version -and $s.state -eq 'ok') { break }
    Start-Sleep -Seconds 3
}
if (-not $s -or $s.version -ne $version -or $s.state -ne 'ok') {
    throw "wall not ok within $OkWithinS s after install: $($s | ConvertTo-Json -Depth 6 -Compress)"
}
if (-not $s.display.specialized -or $s.display.width -ne 7680 -or -not $s.sender.connected) {
    throw "status ok but the wall is not live: $($s | ConvertTo-Json -Depth 6 -Compress)"
}
Step "status ok: version $($s.version), specialized, 7680, sender $($s.sender.name) connected"

# 3b. /api/windows serves the new engine's 10 s pacing windows (#36, songplayer's wall gate).
$deadline = (Get-Date).AddSeconds(30)
$w = @()
$wErr = 'none'
while ((Get-Date) -lt $deadline) {
    try {
        $w = @((Invoke-RestMethod "http://127.0.0.1:8930/api/windows?since_ms=$installedMs" -TimeoutSec 3).windows)
        $wErr = 'none'
    } catch { $w = @(); $wErr = "$_" }
    if ($w.Count -ge 1) { break }
    Start-Sleep -Seconds 2
}
if ($w.Count -lt 1) { throw "no /api/windows window since the install within 30 s (last request error: $wErr)" }
$last = $w[-1]
if ($last.vblanks -lt 1 -or $last.start_ms -lt $installedMs -or $last.end_ms -le $last.start_ms) {
    throw "bad /api/windows window: $($last | ConvertTo-Json -Compress)"
}
Step "api/windows: $($w.Count) window(s) since the install, last vblanks=$($last.vblanks) new=$($last.new) runs=$($last.runs -join ',')"

# 4. The engine runs from this version's folder without a window on the operator's desktop.
$app = Join-Path $Root "app\$version"
$engine = @(Get-Process wall-bridge -ErrorAction SilentlyContinue | Where-Object { $_.Path -eq (Join-Path $app 'wall-bridge.exe') })
# The engine's own child asks the driver for the sockets (#34, #47).
$child = @(Get-CimInstance Win32_Process -Filter "Name='wall-bridge.exe'" | Where-Object { $_.CommandLine -match '--sockets' })
$engine = @($engine | Where-Object { $_.Id -notin @($child | ForEach-Object { $_.ProcessId }) })
if ($engine.Count -ne 1) { throw "expected one engine from $app, found $($engine.Count)" }
if ($engine[0].MainWindowHandle -ne [IntPtr]::Zero) { throw "engine has a window: '$($engine[0].MainWindowTitle)'" }
Step "engine pid $($engine[0].Id), no window"

# 4b. Scheduling: High class, and the vblank thread at 15 (TIME_CRITICAL), above SongPlayer/obs64.
# The engine logs the vblank thread's id; another thread at 15 must not pass for it.
if ($engine[0].PriorityClass -ne 'High') { throw "engine priority class is $($engine[0].PriorityClass), expected High" }
$log = Get-ChildItem (Join-Path $Root 'logs') -Filter 'engine.*.log' | Sort-Object LastWriteTime | Select-Object -Last 1
# The log writer is asynchronous: wait for the line rather than read the file once.
$line = $null
$deadline = (Get-Date).AddSeconds(30)
while ((Get-Date) -lt $deadline) {
    $line = Select-String -Path $log.FullName -Pattern 'scheduling priority.* tid=(\d+)' | Select-Object -Last 1
    if ($line) { break }
    Start-Sleep -Seconds 2
}
if (-not $line) { throw "no 'scheduling priority' line with a tid in $($log.FullName)" }
$tid = [int]$line.Matches[0].Groups[1].Value
$vblank = @($engine[0].Threads | Where-Object { $_.Id -eq $tid })
if ($vblank.Count -ne 1) { throw "vblank thread $tid not found in engine pid $($engine[0].Id)" }
if ($vblank[0].BasePriority -ne 15) { throw "vblank thread $tid base priority is $($vblank[0].BasePriority), expected 15" }
Step "engine class High, vblank thread $tid base priority 15"

# 4c. Helper threads (keeper, api, its tokio workers, the log writer, crash-keep, scene) log their id when they
# lower themselves; each one still alive must be at 12 (BELOW_NORMAL in the High class).
$start = Select-String -Path $log.FullName -Pattern ('wall-bridge starting version="' + [regex]::Escape($version)) | Select-Object -Last 1
$lowered = @(Select-String -Path $log.FullName -Pattern 'thread lowered' | Where-Object { $_.LineNumber -gt $start.LineNumber } |
    ForEach-Object { if ($_.Line -match 'thread="?([^" ]+)"? tid=(\d+)') { [pscustomobject]@{ Name = $Matches[1]; Tid = [int]$Matches[2] } } })
foreach ($want in 'keeper', 'api', 'tracing-appender', 'crash-keep', 'scene') {
    if (-not ($lowered | Where-Object Name -eq $want)) { throw "no 'thread lowered' line for $want after the engine start" }
}
foreach ($t in $lowered) {
    $live = @($engine[0].Threads | Where-Object { $_.Id -eq $t.Tid })
    if ($live.Count -eq 1 -and $live[0].BasePriority -ne 12) { throw "$($t.Name) thread $($t.Tid) base priority is $($live[0].BasePriority), expected 12" }
}
Step "helper threads lowered: $(($lowered | ForEach-Object Name) -join ', ')"

# 4d. The crash keep (#39) watches Arena's BugSplat folder of the user the engine runs as.
$watch = Select-String -Path $log.FullName -Pattern 'arena crash keep watching' | Where-Object { $_.LineNumber -gt $start.LineNumber } | Select-Object -Last 1
if (-not $watch) { throw "no 'arena crash keep watching' line after the engine start" }
# The runner's own %TEMP% may differ from the engine's, so match the profile layout.
if ($watch.Line -match 'bugsplat=(C:\\Users\\[^\\ ]+\\AppData\\Local\\Temp\\BugSplat)(\s|$)') { $bugsplat = $Matches[1] }
else { throw "crash keep watches no user's Temp\BugSplat: $($watch.Line)" }
Step "crash keep watching $bugsplat"

# 4e. The Windows service that suspends the GPU every 10 000 refreshes is off (#38).
$gps = Get-Service GraphicsPerfSvc -ErrorAction SilentlyContinue
if ($gps -and ($gps.StartType -ne 'Disabled' -or $gps.Status -ne 'Stopped')) {
    throw "GraphicsPerfSvc is $($gps.StartType), $($gps.Status), expected Disabled, Stopped"
}
Step 'GraphicsPerfSvc off'

# 4f. The driver names the card's sockets (#47); the call for the names is undocumented.
$sockets = Invoke-RestMethod 'http://127.0.0.1:8930/api/sockets' -TimeoutSec 5
if (-not $sockets.answers) { throw '/api/sockets: the card does not answer' }
$connected = @($sockets.cards | Where-Object { $_.socket -and $_.display })
if ($sockets.sockets -ne 4) {
    throw "/api/sockets: expected 4 named sockets: $($sockets | ConvertTo-Json -Depth 6 -Compress)"
}
if ($child.Count -ne 1 -or $child[0].ParentProcessId -ne $engine[0].Id) {
    throw "expected one sockets process of engine $($engine[0].Id), found: $(@($child | ForEach-Object { $_.ProcessId }) -join ', ')"
}
Step "sockets: $($connected.Count) of $($sockets.sockets) with a display, read by pid $($child[0].ProcessId)"

# 5. The tray runs from this version's folder, once, and its icon is in the taskbar, unless the
# operator hid the one of the version before: that choice stays (#57).
$trayExe = Join-Path $app 'wall-bridge-tray.exe'
$tray = @(Get-Process wall-bridge-tray -ErrorAction SilentlyContinue | Where-Object { $_.Path -eq $trayExe })
if ($tray.Count -ne 1) { throw "expected one tray from $app, found $($tray.Count)" }
function Get-TrayIcons {
    Get-ChildItem 'HKCU:\Control Panel\NotifyIconSettings' -ErrorAction SilentlyContinue |
        ForEach-Object { Get-ItemProperty $_.PSPath } |
        Where-Object { $_.PSObject.Properties['ExecutablePath'] -and $_.ExecutablePath -like '*\wall-bridge-tray.exe' } |
        ForEach-Object {
            $folder = Split-Path (Split-Path $_.ExecutablePath) -Leaf
            [pscustomobject]@{
                Path     = $_.ExecutablePath
                Version  = if ($folder -match '^v?(\d+\.\d+\.\d+)$') { [version]$Matches[1] } else { $null }
                Promoted = if ($_.PSObject.Properties['IsPromoted']) { $_.IsPromoted } else { $null }
            }
        }
}
$icon = $null
$deadline = (Get-Date).AddSeconds(60)
while ((Get-Date) -lt $deadline) {
    $icons = @(Get-TrayIcons)
    $icon = $icons | Where-Object { $_.Path -eq $trayExe } | Select-Object -First 1
    $before = $icons | Where-Object { $icon -and $_.Version -and $_.Version -lt $icon.Version -and $null -ne $_.Promoted } |
        Sort-Object Version, Promoted | Select-Object -Last 1
    $hidden = $icon -and $icon.Promoted -ne 1 -and ($icon.Promoted -eq 0 -or ($before -and $before.Promoted -eq 0))
    if ($icon -and ($icon.Promoted -eq 1 -or $hidden)) { break }
    Start-Sleep -Seconds 3
}
if (-not $icon) { throw "Windows does not know the tray icon of $trayExe" }
if ($icon.Promoted -ne 1 -and -not $hidden) { throw "tray icon of $trayExe is not in the taskbar" }
Step "tray pid $($tray[0].Id), icon $(if ($hidden) { 'hidden by the operator' } else { 'in the taskbar' })"

# 6. The dashboard is this version's Leptos app (#31) and gets live state over /api/ws.
# The DOM itself (version, state, rows, clean console) is read by Playwright: CI dashboard-e2e
# on the same build, and a post-deploy read of the live page from dev1.
$html = (Invoke-WebRequest 'http://127.0.0.1:8930/' -UseBasicParsing -TimeoutSec 5).Content
$wasm = [regex]::Match($html, '/wb-ui-[0-9a-f]+_bg\.wasm').Value
if (-not $wasm) { throw "dashboard page has no wb-ui wasm" }
$r = Invoke-WebRequest "http://127.0.0.1:8930$wasm" -UseBasicParsing -TimeoutSec 10
if ($r.Headers['Content-Type'] -ne 'application/wasm') { throw "$wasm served as $($r.Headers['Content-Type'])" }
$bytes = $r.Content
if ($bytes -is [string]) { $bytes = [Text.Encoding]::UTF8.GetBytes($bytes) }
$text = [Text.Encoding]::ASCII.GetString($bytes)
if (-not $text.Contains($version)) { throw "dashboard wasm $wasm was not built for $version" }
$ws = New-Object System.Net.WebSockets.ClientWebSocket
$cts = New-Object System.Threading.CancellationTokenSource 5000
$ws.ConnectAsync([Uri]'ws://127.0.0.1:8930/api/ws', $cts.Token).Wait()
$buf = New-Object byte[] 65536
$frame = New-Object System.IO.MemoryStream
do {
    $got = $ws.ReceiveAsync([ArraySegment[byte]]::new($buf), $cts.Token).Result
    $frame.Write($buf, 0, $got.Count)
} until ($got.EndOfMessage)
$msg = [Text.Encoding]::UTF8.GetString($frame.ToArray()) | ConvertFrom-Json
$ws.Dispose()
if ($msg.version -ne $version) { throw "/api/ws sent version $($msg.version), expected $version" }
Step "dashboard: wb-ui $wasm built for $version, /api/ws live ($($msg.state))"
Step 'SNV E2E passed'
