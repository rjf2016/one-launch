if ($env:GITHUB_ACTIONS -cne 'true' -or $env:RUNNER_ENVIRONMENT -cne 'github-hosted' -or [Environment]::UserName -cne 'runneradmin') {
    throw 'uninstall.ps1 runs an installer, an uninstaller and the app and writes the registry: it runs on a GitHub-hosted runner only, and this is not one.'
}

$ErrorActionPreference = 'Stop'
Import-Module (Join-Path $PSScriptRoot 'InstallerChecks.psm1') -Force

$given = Read-ScriptArguments $args @('Installer')
$installer = $given.Installer
$version = Get-SetupVersion $installer
Write-Host "== uninstall of One Launch $version through its registered QuietUninstallString"

Assert-CleanStart

try {
    $code = Invoke-Setup -Path $installer -Arguments '/S' -What 'the Rust installer'
    Assert-Equal 'setup' 'the install exits with' 0 $code
    Set-RunValue
    $null = Start-App ''
    $database = Join-Path $OL.DataDir 'onelaunch.db'
    $null = Wait-Until -What "$database to exist" -Seconds 120 -Condition { Test-Path -LiteralPath $database -PathType Leaf }
    Start-Sleep -Seconds 5
    Stop-RustApp 'the data folder is made'
    Assert-True 'setup' "the data folder $($OL.DataDir) holds onelaunch.db" (Test-Path -LiteralPath $database -PathType Leaf)
    Assert-True 'setup' 'both shortcuts exist' ((Test-Path -LiteralPath $OL.StartMenuLink) -and (Test-Path -LiteralPath $OL.DesktopLink))

    $ran = Invoke-RegisteredUninstall
    Assert-True 'I8.1' 'a QuietUninstallString is registered' ($null -ne $ran)
    Assert-Equal 'I8.1' 'the uninstaller exits with' 0 $ran.ExitCode
    $done = Wait-Until -What 'the uninstall to finish' -Seconds 180 -Quiet -Condition {
        (Test-Uninstalled) -and $null -eq (Get-RegistryValue $OL.RunKey $OL.RunName) -and $null -eq (Get-RegistryValue $OL.ApprovedKey $OL.RunName)
    }
    if (-not $done) { Write-Note 'the uninstall had not finished every step after 180 s; the checks below say which' }

    Assert-True 'I8.1' "the install folder $($OL.InstallDir) is gone" (-not (Test-Path -LiteralPath $OL.InstallDir))
    Assert-True 'I3.6' "HKCU\$($OL.UninstallKey) is gone" (-not (Test-RegistryKey $OL.UninstallKey))
    Assert-True 'I3.6' "HKCU\$($OL.InstallKey) is gone" (-not (Test-RegistryKey $OL.InstallKey))
    Assert-True 'I3.6' "the Start-menu shortcut $($OL.StartMenuLink) is gone" (-not (Test-Path -LiteralPath $OL.StartMenuLink))
    Assert-True 'I3.6' "the desktop shortcut $($OL.DesktopLink) is gone" (-not (Test-Path -LiteralPath $OL.DesktopLink))
    Assert-Equal 'I6.3' 'the Run value is gone:' $null (Get-RegistryValue $OL.RunKey $OL.RunName)
    Assert-Equal 'I6.3' 'the StartupApproved value is gone:' $null (Get-RegistryValue $OL.ApprovedKey $OL.RunName)
    Assert-True 'I3.5' "the data folder $($OL.DataDir) is still there, with onelaunch.db" (Test-Path -LiteralPath $database -PathType Leaf)
    Write-Note "$($OL.UpdaterDir) holds: $((Get-FolderListing $OL.UpdaterDir) -join ', ')"
} finally {
    Invoke-Cleanup
}

Write-Host "== uninstall: every check passed"
