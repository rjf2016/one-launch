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
$electronExe = Join-Path $OL.InstallDir $OL.ElectronExeName
$electronUninstaller = Join-Path $OL.InstallDir $OL.ElectronUninstallerName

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
    $files = @(Get-FolderListing $OL.InstallDir)
    Write-Note "$($OL.InstallDir) holds, at the top: $(($files | Where-Object { $_ -notmatch '\\.' }) -join ', ')"
    if (Test-Path -LiteralPath $OL.ElectronInstallDir) { Write-Note "$($OL.ElectronInstallDir) exists and holds: $((Get-FolderListing $OL.ElectronInstallDir) -join ', ')" }
    Assert-True 'B1' "the Electron app is $electronExe, beside resources\app.asar (read from the templates: $($OL.ElectronVersion)'s installer reuses InstallLocation and names its exe after the product)" ((Test-Path -LiteralPath $electronExe -PathType Leaf) -and (Test-Path -LiteralPath (Join-Path $OL.InstallDir 'resources\app.asar') -PathType Leaf)) "the folder holds: $($files -join ', ')"
    Assert-True 'B1' "its uninstaller is $electronUninstaller" (Test-Path -LiteralPath $electronUninstaller -PathType Leaf) "the folder holds: $($files -join ', ')"
    $rust = @($files | Where-Object { $_ -ieq $OL.ExeName -or $_ -ieq $OL.UninstallerName })
    Assert-True 'I8.1' "the Rust uninstaller removed $($OL.ExeName) and $($OL.UninstallerName) before the Electron files went in" ($rust.Count -eq 0) "still there: $($rust -join ', ')"
    Assert-True 'B1' "no folder $($OL.ElectronInstallDir) was made" (-not (Test-Path -LiteralPath $OL.ElectronInstallDir))
    Write-Note "$($OL.ElectronExeName) ProductVersion is $([Diagnostics.FileVersionInfo]::GetVersionInfo($electronExe).ProductVersion)"
    $uninstall = Get-RegistryValues $OL.UninstallKey
    Write-Note "the uninstall key holds: $(($uninstall.Keys | ForEach-Object { "$_ = $(Format-Shown $uninstall[$_].Value)" }) -join '; ')"
    Assert-Equal 'B1' 'the install key says InstallLocation' $OL.InstallDir (Get-RegistryValue $OL.InstallKey 'InstallLocation') -IgnoreCase
    Assert-Equal 'B1' 'the uninstall key says DisplayVersion' $OL.ElectronVersion (Get-RegistryValue $OL.UninstallKey 'DisplayVersion')
    Assert-Equal 'B1' 'the uninstall key says DisplayName' "One Launch $($OL.ElectronVersion)" (Get-RegistryValue $OL.UninstallKey 'DisplayName')
    Assert-Equal 'B1' 'the uninstall key says UninstallString' "`"$electronUninstaller`" /currentuser" (Get-RegistryValue $OL.UninstallKey 'UninstallString') -IgnoreCase
    Assert-Equal 'B1' 'the uninstall key says DisplayIcon' "$electronExe,0" (Get-RegistryValue $OL.UninstallKey 'DisplayIcon') -IgnoreCase
    foreach ($path in $OL.StartMenuLink, $OL.DesktopLink) {
        Assert-True 'B1' "the shortcut $path exists" (Test-Path -LiteralPath $path -PathType Leaf)
        $link = Read-Shortcut $path
        Write-Note "$path -> $($link.Target) (icon $($link.IconPath),$($link.IconIndex); AUMID $(Format-Shown $link.Aumid))"
        Assert-Equal 'B1' "$(Split-Path -Leaf (Split-Path -Parent $path))\$($OL.ShortcutFile) targets (read from the templates)" $electronExe $link.Target -IgnoreCase
        Assert-Equal 'B1' 'its System.AppUserModel.ID is' $OL.Aumid $link.Aumid
    }
    Assert-True 'I3.5' "the data folder $($OL.DataDir) is still there, with onelaunch.db" (Test-Path -LiteralPath $database -PathType Leaf)

    $electron = Start-App -Arguments '' -Exe $electronExe
    $started = Wait-Until -What 'the Electron app to log its start' -Seconds 120 -Quiet -Condition {
        (Read-LogFrom $log $logFrom) -match '\[main\] (starting|fatal during startup)'
    }
    if ($started) {
        $null = Wait-Until -What 'the Electron app to log its vault status or a fatal error' -Seconds 60 -Quiet -Condition {
            (Read-LogFrom $log $logFrom) -match '\[[^\]]*vault[^\]]*\]|\[main\] vault\b|fatal during startup|DB_TOO_NEW'
        }
        Start-Sleep -Seconds 5
        $lines = @((Read-LogFrom $log $logFrom) -split "`r?`n" | Where-Object { $_ })
        Write-Note 'the last lines the Electron app logged (level, scope and message only):'
        foreach ($line in ($lines | Select-Object -Last 25)) {
            $shown = Format-LogLine $line
            if ($shown) { Write-Host "       $shown" }
        }
    }
    if ($electron.HasExited) {
        Assert-Equal 'B1' "the Electron app (process $($electron.Id)), which exited before the checks ended, exited with" 0 $electron.ExitCode
        Write-Note 'the Electron app exited with 0 on its own before it was ended'
    }
    if ($started) {
        Assert-True 'A5' 'the Electron log has no line saying the database is too new' (-not ($lines -match 'DB_TOO_NEW|created by a newer version of One Launch')) 'it says the database is too new'
        Assert-True 'B1' 'the Electron log has no fatal error at start' (-not ($lines -match 'fatal during startup')) 'it logged a fatal error at start'
        Assert-True 'A6' 'the Electron log does not say the stored secrets cannot be decrypted' (-not ($lines -match 'stored secrets cannot be decrypted')) 'it says the stored secrets cannot be decrypted'
    } else {
        Write-Note "the Electron app wrote no new line to $log within 120 s and was not seen to fail, so whether it opened the data folder without error is not judged here (owner check O4)"
    }
    Stop-AppProcesses 'the Electron copy has no window to ask; the rollback checks are done' -Name $OL.ElectronExeName
} finally {
    Invoke-Cleanup
}

Write-Host "== rollback: every check passed"
