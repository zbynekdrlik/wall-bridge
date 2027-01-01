# What there is to install, for the scripts of wstack-install that lie beside this. ASCII only.
@{
    Name = 'wall-bridge'
    Folder = 'WallBridge'
    Programs = @(
        @{ Task = 'wall'; Exe = 'wall-bridge.exe'; Arguments = '--root "{root}"'; Listens = 'LocalSubnet'; GraceS = 15 }
        @{ Task = 'icon'; Exe = 'wall-bridge-tray.exe'; Arguments = '--root "{root}"'; Always = $false; End = '--end' }
    )
    Port = @{ File = 'config.toml'; Default = 8930 }
    # In tls: the certificate with its key and the token, sealed for the user who runs the program.
    Folders = @{ 'logs' = 'Users'; 'wall' = 'Users'; 'tls' = 'User'; 'config.toml' = 'Users' }
    Files = @{ 'config.toml' = 'config.toml'; 'wall' = 'wall' }
    # ffmpeg 9. Before version 8 it writes films that cannot be read.
    Fetch = @(@{
        File = 'imageio_ffmpeg-0.8.2.zip'
        Url = 'https://files.pythonhosted.org/packages/d9/07/73b19acba7237928a8199c5526d9370b842bf51db457c4cbe835d7d2b9cd/imageio_ffmpeg-0.8.2-py3-none-win_amd64.whl'
        Size = 38893844
        Sha256 = 'c5d528e1daa9c17c71d7a600c31e1a0983ca739a20dd014159b2b7431b0b1ea7'
    })
    Update = @{ Release = 'https://api.github.com/repos/zbynekdrlik/wall-bridge/releases/latest'; File = 'wall-bridge-{version}.zip' }
    BeforeStop = { param($App) Invoke-RestMethod (Get-Address $App '/api/v1/stop') -Method Post -TimeoutSec 3 }
    # The one file of it that is used. In `fetched` the installer keeps only what it has fetched itself.
    Prepare = {
        param($App)
        $folder = Join-Path $App.Root 'ffmpeg'
        Protect-Folder $folder "*S-1-5-32-545:(OI)(CI)RX"
        Add-Type -AssemblyName System.IO.Compression.FileSystem
        $zip = [IO.Compression.ZipFile]::OpenRead((Join-Path $App.Root "fetched\$($App.Fetch[0].File)"))
        try {
            $ffmpeg = @($zip.Entries | Where-Object { $_.Name -like 'ffmpeg-*.exe' })
            if ($ffmpeg.Count -ne 1) { throw "there are $($ffmpeg.Count) of ffmpeg in $($App.Fetch[0].File)" }
            [IO.Compression.ZipFileExtensions]::ExtractToFile($ffmpeg[0], (Join-Path $folder 'ffmpeg.exe'), $true)
        } finally {
            $zip.Dispose()
        }
    }
    Works = { param($App, $Status) if ($Status.health -eq 'bad') { $Status.problems -join ', ' } }
}
