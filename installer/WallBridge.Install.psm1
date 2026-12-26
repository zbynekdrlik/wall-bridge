# wall-bridge install logic. install.ps1 is the entry point; the functions live here so
# Pester tests them on the CI Windows runner.
Set-StrictMode -Version Latest
$ErrorActionPreference = 'Stop'

$script:EngineTask = 'WallBridge Engine'
$script:WatchdogTask = 'WallBridge Watchdog'
$script:TrayTask = 'WallBridge Tray'
$script:TrayEndTask = 'WallBridge Tray End'
$script:UpdateTask = 'WallBridge Update'
$script:TaskPath = '\WallBridge\'

function Write-InstallLog([string]$Root, [string]$Message) {
    $line = '{0:yyyy-MM-ddTHH:mm:ss} {1}' -f (Get-Date), $Message
    Write-Host $line
    New-Item -ItemType Directory -Force (Join-Path $Root 'logs') | Out-Null
    Add-Content -Path (Join-Path $Root 'logs\install.log') -Value $line
}

# Versions to delete: everything except the current one and the rollback target (the
# version installed before, else the newest other one).
function Get-PrunableVersions([string[]]$Versions, [string]$Current, [string]$Previous = '') {
    $rollback = if ($Previous -and $Previous -ne $Current -and $Versions -contains $Previous) {
        $Previous
    } else {
        $Versions | Where-Object { $_ -ne $Current } | Sort-Object { [version]$_ } -Descending | Select-Object -First 1
    }
    $keep = @($Current, $rollback) | Where-Object { $_ }
    @($Versions | Where-Object { $keep -notcontains $_ })
}

function Get-DefaultConfig {
@'
# wall-bridge configuration. Every key is optional; these are the defaults.
# [api]
# port = 8930
# [sender]
# name = "Arena - Screen 2"
# [wall]
# monitor = "GSM779465795"
# width = 7680
# height = 1080
# [pacing]
# guard_us = 3500
# ring = 5
'@
}

function Install-AppFiles([string]$Source, [string]$Root, [string]$Version) {
    $dir = Join-Path $Root "app\$Version"
    New-Item -ItemType Directory -Force $dir | Out-Null
    $currentFile = Join-Path $Root 'current.txt'
    $previous = if (Test-Path $currentFile) { (Get-Content $currentFile -Raw).Trim() } else { '' }
    # A rollback installs from app\<version> itself: nothing to copy then.
    if ((Resolve-Path $Source).Path.TrimEnd('\') -ne (Resolve-Path $dir).Path.TrimEnd('\')) {
        Copy-Item (Join-Path $Source '*') $dir -Recurse -Force
    }
    Set-Content -Path $currentFile -Value $Version -NoNewline
    $config = Join-Path $Root 'config.toml'
    if (-not (Test-Path $config)) {
        Set-Content -Path $config -Value (Get-DefaultConfig)
        Write-InstallLog $Root "wrote default $config"
    }
    $versions = @(Get-ChildItem (Join-Path $Root 'app') -Directory | ForEach-Object Name)
    foreach ($old in Get-PrunableVersions -Versions $versions -Current $Version -Previous $previous) {
        Remove-Item (Join-Path $Root "app\$old") -Recurse -Force
        Write-InstallLog $Root "pruned app\$old"
    }
    $dir
}

# The engine runs in the desktop user's session: Spout names are session-local
# (docs/spikes/2026-10-session0.md). Priority 1 = High class (the default 7 is BelowNormal,
# below SongPlayer and obs64); the exe also raises itself.
function Register-EngineTask([string]$Exe, [string]$User) {
    $action = New-ScheduledTaskAction -Execute $Exe -WorkingDirectory (Split-Path $Exe)
    $trigger = New-ScheduledTaskTrigger -AtLogOn -User $User
    $principal = New-ScheduledTaskPrincipal -UserId $User -LogonType Interactive -RunLevel Highest
    $settings = New-ScheduledTaskSettingsSet -AllowStartIfOnBatteries -DontStopIfGoingOnBatteries `
        -StartWhenAvailable -ExecutionTimeLimit ([TimeSpan]::Zero) -MultipleInstances IgnoreNew `
        -RestartCount 9999 -RestartInterval (New-TimeSpan -Minutes 1) -Priority 1
    Register-ScheduledTask -TaskName $script:EngineTask -TaskPath $script:TaskPath -Action $action `
        -Trigger $trigger -Principal $principal -Settings $settings -Force | Out-Null
}

# A SYSTEM task that starts the engine task every minute when no engine process runs
# (covers a hang-free exit the restart settings do not see, e.g. a kill).
function Register-WatchdogTask([string]$Root) {
    $script = Join-Path $Root 'watchdog.ps1'
    Set-Content -Path $script -Value @"
`$ErrorActionPreference = 'Stop'
if (-not (Get-Process -Name 'wall-bridge' -ErrorAction SilentlyContinue)) {
    Add-Content -Path '$Root\logs\watchdog.log' -Value ('{0:yyyy-MM-ddTHH:mm:ss} engine not running, starting it' -f (Get-Date))
    Start-ScheduledTask -TaskPath '$($script:TaskPath)' -TaskName '$($script:EngineTask)'
}
"@
    $action = New-ScheduledTaskAction -Execute 'powershell.exe' `
        -Argument "-NoProfile -NonInteractive -ExecutionPolicy Bypass -File `"$script`""
    $trigger = New-ScheduledTaskTrigger -Once -At (Get-Date).AddMinutes(1) `
        -RepetitionInterval (New-TimeSpan -Minutes 1)
    $principal = New-ScheduledTaskPrincipal -UserId 'SYSTEM' -LogonType ServiceAccount -RunLevel Highest
    $settings = New-ScheduledTaskSettingsSet -AllowStartIfOnBatteries -DontStopIfGoingOnBatteries `
        -StartWhenAvailable -ExecutionTimeLimit (New-TimeSpan -Minutes 1) -MultipleInstances IgnoreNew
    Register-ScheduledTask -TaskName $script:WatchdogTask -TaskPath $script:TaskPath -Action $action `
        -Trigger $trigger -Principal $principal -Settings $settings -Force | Out-Null
}

# The tray icon starts at the desktop user's logon (airuleset house-stack, Tray). No restart
# policy: Exit in its menu is a deliberate choice.
function Register-TrayTask([string]$Exe, [string]$User) {
    $action = New-ScheduledTaskAction -Execute $Exe -WorkingDirectory (Split-Path $Exe)
    $trigger = New-ScheduledTaskTrigger -AtLogOn -User $User
    $principal = New-ScheduledTaskPrincipal -UserId $User -LogonType Interactive -RunLevel Limited
    $settings = New-ScheduledTaskSettingsSet -AllowStartIfOnBatteries -DontStopIfGoingOnBatteries `
        -ExecutionTimeLimit ([TimeSpan]::Zero) -MultipleInstances IgnoreNew
    Register-ScheduledTask -TaskName $script:TrayTask -TaskPath $script:TaskPath -Action $action `
        -Trigger $trigger -Principal $principal -Settings $settings -Force | Out-Null
}

# Autoupgrade: SYSTEM, at startup and every hour (installs only 03:00-05:00, see autoupdate.ps1).
function Register-UpdateTask([string]$AppDir, [string]$Root, [string]$User) {
    $script = Join-Path $AppDir 'autoupdate.ps1'
    $action = New-ScheduledTaskAction -Execute 'powershell.exe' `
        -Argument "-NoProfile -NonInteractive -ExecutionPolicy Bypass -File `"$script`" -Root `"$Root`" -User `"$User`""
    $hourly = New-ScheduledTaskTrigger -Once -At (Get-Date).AddMinutes(5) -RepetitionInterval (New-TimeSpan -Hours 1)
    $boot = New-ScheduledTaskTrigger -AtStartup
    $principal = New-ScheduledTaskPrincipal -UserId 'SYSTEM' -LogonType ServiceAccount -RunLevel Highest
    $settings = New-ScheduledTaskSettingsSet -AllowStartIfOnBatteries -DontStopIfGoingOnBatteries `
        -StartWhenAvailable -ExecutionTimeLimit (New-TimeSpan -Minutes 30) -MultipleInstances IgnoreNew
    Register-ScheduledTask -TaskName $script:UpdateTask -TaskPath $script:TaskPath -Action $action `
        -Trigger @($hourly, $boot) -Principal $principal -Settings $settings -Force | Out-Null
}

# Runs the install steps after Stop-Engines. When one fails, the engine and the tray that were
# stopped are started again (the watchdog restarts only the engine), then the error goes on.
function Invoke-WithEngineRestore([string]$Root, [scriptblock]$Action) {
    try {
        & $Action
    } catch {
        Write-InstallLog $Root "install failed: $($_.Exception.Message); starting the engine and the tray again"
        foreach ($t in $script:WatchdogTask, $script:EngineTask) {
            Enable-ScheduledTask -TaskPath $script:TaskPath -TaskName $t -ErrorAction SilentlyContinue | Out-Null
        }
        Start-ScheduledTask -TaskPath $script:TaskPath -TaskName $script:EngineTask -ErrorAction SilentlyContinue
        Start-ScheduledTask -TaskPath $script:TaskPath -TaskName $script:TrayTask -ErrorAction SilentlyContinue
        throw
    }
}

# wall-bridge.exe is a GUI-subsystem exe: PowerShell's '& exe --version' closes the pipe before
# it prints (os error 232), so its stdout goes to a file.
function Get-ExeVersion([string]$Exe) {
    $out = [IO.Path]::GetTempFileName()
    try {
        $p = Start-Process -FilePath $Exe -ArgumentList '--version' -NoNewWindow -Wait -PassThru -RedirectStandardOutput $out
        if ($p.ExitCode -ne 0) { throw "$Exe --version exited $($p.ExitCode)" }
        $v = (Get-Content $out -Raw).Trim()
    } finally {
        Remove-Item $out -ErrorAction SilentlyContinue
    }
    if ($v -notmatch '^\d+\.\d+\.\d+$') { throw "unexpected version output '$v' from $Exe" }
    $v
}

# Asks the running engine for a graceful stop (#20). It leaves its loop between Spout probes,
# so it never dies holding Arena's SpoutAccessMutex (a kill did on 13.11. 04:30Z; Arena kept
# the abandoned mutex and the wall stayed black). Returns $true when the engine accepted.
function Request-EngineStop([string]$Root, [int]$Port = 8930) {
    try {
        $r = Invoke-WebRequest -UseBasicParsing -Method Post -Uri "http://127.0.0.1:$Port/api/stop" -Headers @{ 'X-WallBridge-Stop' = '1' } -TimeoutSec 3
        Write-InstallLog $Root "graceful stop requested (HTTP $($r.StatusCode))"
        return $true
    } catch {
        Write-InstallLog $Root "graceful stop not possible: $($_.Exception.Message)"
        return $false
    }
}

function Stop-Engines([string]$Root, [int]$WaitS = 15, [int]$Port = 8930, [int]$GraceS = 10) {
    # The watchdog (every minute) would start an engine again after the graceful exit, and the
    # kill below could then hit that new engine inside a Spout probe (#20). Register-* enables
    # them again; Invoke-WithEngineRestore does on failure.
    foreach ($t in $script:WatchdogTask, $script:EngineTask) {
        Disable-ScheduledTask -TaskPath $script:TaskPath -TaskName $t -ErrorAction SilentlyContinue | Out-Null
    }
    if (Request-EngineStop -Root $Root -Port $Port) {
        $deadline = (Get-Date).AddSeconds($GraceS)
        while ((Get-Process -Name 'wall-bridge' -ErrorAction SilentlyContinue) -and (Get-Date) -lt $deadline) {
            Start-Sleep -Milliseconds 200
        }
        if (Get-Process -Name 'wall-bridge' -ErrorAction SilentlyContinue) {
            Write-InstallLog $Root "engine still running $GraceS s after the stop request, stopping it"
        } else {
            Write-InstallLog $Root 'engine exited gracefully'
        }
    }
    Stop-ScheduledTask -TaskPath $script:TaskPath -TaskName $script:EngineTask -ErrorAction SilentlyContinue
    foreach ($p in Get-Process -Name 'wall-bridge', 'wall-bridge-tray', 'wb2' -ErrorAction SilentlyContinue) {
        Write-InstallLog $Root "stopping $($p.ProcessName) pid $($p.Id)"
        try {
            Stop-Process -Id $p.Id -Force -ErrorAction Stop
        } catch {
            # It may exit on its own meanwhile (the single-instance exit of a second engine).
            if (Get-Process -Id $p.Id -ErrorAction SilentlyContinue) { throw }
            Write-InstallLog $Root "pid $($p.Id) already exited"
        }
        # Stop-Process returns before the process is gone; its exe stays locked until then.
        $deadline = (Get-Date).AddSeconds($WaitS)
        while ((Get-Process -Id $p.Id -ErrorAction SilentlyContinue) -and (Get-Date) -lt $deadline) {
            Start-Sleep -Milliseconds 200
        }
        if (Get-Process -Id $p.Id -ErrorAction SilentlyContinue) { throw "pid $($p.Id) did not exit within $WaitS s" }
    }
}

# Ends the installed tray through its own '--end', so Windows takes the icon away with it: after a
# kill a dead icon stays in the taskbar (#57). '--end' finds the icon only in the session of the
# desktop user, and the autoupdate runs as SYSTEM, so a short task calls it as that user. What is
# left (the tray of 1.0.1 and before does not know '--end') is stopped by Stop-Engines.
function Stop-Tray([string]$Root, [int]$WaitS = 6) {
    if (-not (Get-Process -Name 'wall-bridge-tray' -ErrorAction SilentlyContinue)) { return }
    try {
        $tray = Get-ScheduledTask -TaskPath $script:TaskPath -TaskName $script:TrayTask -ErrorAction Stop
        $action = New-ScheduledTaskAction -Execute $tray.Actions[0].Execute -Argument '--end'
        $principal = New-ScheduledTaskPrincipal -UserId $tray.Principal.UserId -LogonType Interactive -RunLevel Limited
        $settings = New-ScheduledTaskSettingsSet -AllowStartIfOnBatteries -DontStopIfGoingOnBatteries
        Register-ScheduledTask -TaskName $script:TrayEndTask -TaskPath $script:TaskPath -Action $action `
            -Principal $principal -Settings $settings -Force -ErrorAction Stop | Out-Null
        Start-ScheduledTask -TaskPath $script:TaskPath -TaskName $script:TrayEndTask -ErrorAction Stop
        # The process of '--end' has the same name: both have to be gone.
        $deadline = (Get-Date).AddSeconds($WaitS)
        while ((Get-Process -Name 'wall-bridge-tray' -ErrorAction SilentlyContinue) -and (Get-Date) -lt $deadline) {
            Start-Sleep -Milliseconds 200
        }
        if (Get-Process -Name 'wall-bridge-tray' -ErrorAction SilentlyContinue) {
            Write-InstallLog $Root "tray still running $WaitS s after it was asked to end"
        } else {
            Write-InstallLog $Root 'tray ended by itself'
        }
    } catch {
        # Never fail an install over it: Stop-Engines stops the process.
        Write-InstallLog $Root "tray could not be asked to end: $($_.Exception.Message)"
    } finally {
        Unregister-ScheduledTask -TaskPath $script:TaskPath -TaskName $script:TrayEndTask -Confirm:$false -ErrorAction SilentlyContinue
    }
}

# Windows starts GraphicsPerfSvc by itself every 10 000 refreshes (166.67 s). Its DxgKrnl trace
# session makes the kernel suspend the GPU scheduler for 8-20 ms, and the wall misses a refresh
# (#38). The hourly update task calls this too: a Windows update can restore the default.
# Undo: sc.exe config GraphicsPerfSvc start= demand
function Disable-GraphicsPerfMonitor([string]$Root) {
    $name = 'GraphicsPerfSvc'
    try {
        $svc = Get-Service -Name $name -ErrorAction SilentlyContinue
        if (-not $svc) { return }
        # Read both before the change: ServiceController reads them on first use.
        $startType, $status = "$($svc.StartType)", "$($svc.Status)"
        if ($startType -eq 'Disabled' -and $status -eq 'Stopped') { return }
        Set-Service -Name $name -StartupType Disabled
        # No wait: a service that hangs while stopping must not hold up the install.
        Stop-Service -Name $name -Force -NoWait
        Write-InstallLog $Root "$name switched off, it stalls the GPU (#38); was $startType, $status"
    } catch {
        # The wall works without this, only less smoothly: never fail an install over it.
        $why = "could not switch off ${name}: $($_.Exception.Message)"
        try { Write-InstallLog $Root $why } catch { Write-Warning "$why; log: $($_.Exception.Message)" }
    }
}

Export-ModuleMember -Function Get-ExeVersion, Invoke-WithEngineRestore, Get-PrunableVersions, Get-DefaultConfig, Install-AppFiles, `
    Register-EngineTask, Register-WatchdogTask, Register-TrayTask, Register-UpdateTask, Request-EngineStop, Stop-Tray, Stop-Engines, `
    Write-InstallLog, Disable-GraphicsPerfMonitor
