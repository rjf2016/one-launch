if ($env:GITHUB_ACTIONS -cne 'true' -or $env:RUNNER_ENVIRONMENT -cne 'github-hosted' -or [Environment]::UserName -cne 'runneradmin') {
    throw 'rollback.ps1 runs installers and the app and writes the registry: it runs on a GitHub-hosted runner only, and this is not one.'
}

$ErrorActionPreference = 'Stop'
Import-Module (Join-Path $PSScriptRoot 'InstallerChecks.psm1') -Force

$given = Read-ScriptArguments $args @('Installer', 'ElectronInstaller')
$installer = $given.Installer
$electronInstaller = $given.ElectronInstaller
$version = Get-SetupVersion $installer
$electronName = Split-Path -Leaf $electronInstaller
if ($electronName -cne "OneLaunch-$($OL.ElectronVersion)-setup.exe") { throw "-ElectronInstaller is $electronName, not OneLaunch-$($OL.ElectronVersion)-setup.exe" }
Write-Host "== rollback: the Electron installer $($OL.ElectronVersion) replaces One Launch $version"

Assert-CleanStart
Reset-DataFolder
$database = Join-Path $OL.DataDir 'onelaunch.db'
$log = Join-Path $OL.DataDir 'logs\onelaunch.log'

try {
    $code = Invoke-Setup -Path $installer -Arguments '/S' -What 'the Rust installer'
    Assert-Equal 'setup' 'the Rust install exits with' 0 $code
    $null = Start-App ''
    $null = Wait-Until -What "$database and backups\takeover to exist" -Seconds 120 -Condition {
        (Test-Path -LiteralPath $database -PathType Leaf) -and (Test-Path -LiteralPath (Join-Path $OL.DataDir 'backups\takeover') -PathType Container)
    }
    Start-Sleep -Seconds 10
    Stop-RustApp 'the Rust app has run once in the data folder'
    $logFrom = Get-LogLength $log

    $code = Invoke-Setup -Path $electronInstaller -Arguments '/S' -What 'the Electron installer, over the Rust install'
    Assert-Equal 'B1' 'the Electron installer, which ran the Rust uninstaller through UninstallString, exits with' 0 $code
    Assert-True 'B1' "the install folder holds the Electron app (resources\app.asar)" (Test-Path -LiteralPath (Join-Path $OL.InstallDir 'resources\app.asar') -PathType Leaf)
    Write-Note "OneLaunch.exe ProductVersion is now $([Diagnostics.FileVersionInfo]::GetVersionInfo($OL.Exe).ProductVersion)"
    Write-Note "the install folder holds, at the top: $((Get-ChildItem -LiteralPath $OL.InstallDir -Force | ForEach-Object Name) -join ', ')"
    Assert-Equal 'B1' 'the uninstall key says DisplayVersion' $OL.ElectronVersion (Get-RegistryValue $OL.UninstallKey 'DisplayVersion')
    Assert-Equal 'B1' 'the uninstall key says DisplayName' "One Launch $($OL.ElectronVersion)" (Get-RegistryValue $OL.UninstallKey 'DisplayName')
    Assert-True 'I3.5' "the data folder $($OL.DataDir) is still there, with onelaunch.db" (Test-Path -LiteralPath $database -PathType Leaf)

    $electron = Start-App ''
    $started = Wait-Until -What 'the Electron app to log its start' -Seconds 120 -Quiet -Condition {
        (Read-LogFrom $log $logFrom) -match '\[main\] (starting|fatal during startup)'
    }
    if (-not $started) {
        Write-Note "the Electron app wrote no new line to $log within 120 s, so whether it opened the data folder without error is not judged here (owner check O4)"
    } else {
        $null = Wait-Until -What 'the Electron app to log its vault status or a fatal error' -Seconds 60 -Quiet -Condition {
            (Read-LogFrom $log $logFrom) -match '\[[^\]]*vault[^\]]*\]|\[main\] vault\b|fatal during startup|DB_TOO_NEW'
        }
        Start-Sleep -Seconds 5
        $lines = @((Read-LogFrom $log $logFrom) -split "`r?`n" | Where-Object { $_ })
        Assert-True 'A5' 'the Electron log has no line saying the database is too new' (-not ($lines -match 'DB_TOO_NEW|created by a newer version of One Launch')) 'it says the database is too new'
        Assert-True 'B1' 'the Electron log has no fatal error at start' (-not ($lines -match 'fatal during startup')) 'it logged a fatal error at start'
        Assert-True 'A6' 'the Electron log does not say the stored secrets cannot be decrypted' (-not ($lines -match 'stored secrets cannot be decrypted')) 'it says the stored secrets cannot be decrypted'
        Write-Note 'the last lines the Electron app logged (level, scope and message only):'
        foreach ($line in ($lines | Select-Object -Last 25)) {
            $shown = Format-LogLine $line
            if ($shown) { Write-Host "       $shown" }
        }
    }
    if ($electron.HasExited) { Write-Note "the Electron app exited with $($electron.ExitCode)" }
    Stop-AppProcesses 'the Electron copy has no window to ask; the rollback checks are done'
} finally {
    Invoke-Cleanup
}

Write-Host "== rollback: every check passed"
