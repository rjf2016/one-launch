if ($env:GITHUB_ACTIONS -cne 'true' -or $env:RUNNER_ENVIRONMENT -cne 'github-hosted' -or [Environment]::UserName -cne 'runneradmin') {
    throw 'update-over-rust.ps1 runs installers and the app and writes the registry: it runs on a GitHub-hosted runner only, and this is not one.'
}

$ErrorActionPreference = 'Stop'
Import-Module (Join-Path $PSScriptRoot 'InstallerChecks.psm1') -Force

$given = Read-ScriptArguments $args @('Installer')
$installer = $given.Installer
$version = Get-SetupVersion $installer
Write-Host "== update over Rust: the next Rust installer drives the installed Rust uninstaller ($version over $version)"

Assert-CleanStart
if (Test-Path -LiteralPath $OL.PendingDir) {
    Remove-Item -LiteralPath $OL.PendingDir -Recurse -Force
    Write-Note "removed $($OL.PendingDir), which an earlier scenario left"
}
$made = @($OL.PendingDir)

function Assert-AsInstalled {
    param([string]$Label, $StartBefore, $DesktopBefore, $RunBefore)
    Write-Host "-- $Label"
    Assert-RustFolder $version
    Assert-RustRegistration $version -Id 'I4.9'
    $start = Assert-Shortcut 'I5.1' $OL.StartMenuLink
    Assert-True 'I5.1' 'the Start-menu shortcut was kept (the same bytes)' ($start.Sha256 -ceq $StartBefore.Sha256) 'the file changed'
    $desktop = Assert-Shortcut 'I5.1' $OL.DesktopLink
    Assert-True 'I5.1' 'the desktop shortcut was kept (the same bytes)' ($desktop.Sha256 -ceq $DesktopBefore.Sha256) 'the file changed'
    Assert-Equal 'I6.1' 'the Run value is unchanged:' $RunBefore (Get-RegistryValue $OL.RunKey $OL.RunName)
    Assert-True 'I6.1' 'the StartupApproved value is still there' ($null -ne (Get-RegistryValue $OL.ApprovedKey $OL.RunName))
}

try {
    $code = Invoke-Setup -Path $installer -Arguments '/S' -What 'the Rust installer, for the first install'
    Assert-Equal 'setup' 'the first install exits with' 0 $code
    Set-RunValue
    $runBefore = Get-RegistryValue $OL.RunKey $OL.RunName
    $startBefore = Read-Shortcut $OL.StartMenuLink
    $desktopBefore = Read-Shortcut $OL.DesktopLink

    $null = New-Item -ItemType Directory -Path $OL.PendingDir -Force
    $pending = Join-Path $OL.PendingDir (Split-Path -Leaf $installer)
    Copy-Item -LiteralPath $installer -Destination $pending
    Assert-True 'U4' "the installer waits at $pending" (Test-Path -LiteralPath $pending -PathType Leaf)

    Write-Host '-- an update left for the next start: --updated /S, no app running'
    # The Rust updater starts the installer in the folder that holds it.
    $code = Invoke-Setup -Path $pending -Arguments '--updated /S' -What 'the Rust installer, as an update at quit' -WorkingDirectory $OL.PendingDir
    Assert-Equal 'I8.1' 'the installer, which ran the installed Rust uninstaller, exits with' 0 $code
    Assert-NotStarted 'I7.1'
    Assert-AsInstalled 'after --updated /S' $startBefore $desktopBefore $runBefore

    Write-Host '-- Restart to update with the app running: --updated /S --force-run'
    $app = Start-App ''
    $database = Join-Path $OL.DataDir 'onelaunch.db'
    $null = Wait-Until -What "$database to exist" -Seconds 120 -Condition { Test-Path -LiteralPath $database -PathType Leaf }
    Start-Sleep -Seconds 10
    Assert-True 'setup' "the app runs (process $($app.Id))" (-not $app.HasExited) "it exited with $(if ($app.HasExited) { $app.ExitCode })"
    $installerStarted = Get-Date
    $code = Invoke-Setup -Path $pending -Arguments '--updated /S --force-run' -What 'the Rust installer, as Restart to update starts it' -WorkingDirectory $OL.PendingDir
    Assert-Equal 'I8.1' 'the installer exits with' 0 $code
    # The installer asks the copy to quit and ends it by force about 1.3 s later, so its exit code may be 0 (it quit) or 1 (it was ended).
    Assert-True 'I2.5' "the installer ended the running copy (process $($app.Id))" $app.HasExited 'it still runs'
    $went = ($app.ExitTime - $installerStarted).TotalSeconds
    Write-Note ("running-app-check: the running copy exited with {0}, {1:N1} s after the installer started" -f $app.ExitCode, $went)
    $relaunched = Wait-Until -What "a new OneLaunch.exe from $($OL.InstallDir) with --updated on its command line" -Seconds 120 -Condition {
        $found = Find-UpdatedApp
        if ($found -and $found.ProcessId -ne $app.Id) { $found }
    }
    Write-Pass 'I7.1' "the installer started the app again with --updated (process $($relaunched.ProcessId))"
    Stop-RustApp 'the checks of the running app are done'
    Assert-AsInstalled 'after --updated /S --force-run' $startBefore $desktopBefore $runBefore
} finally {
    Invoke-Cleanup -MadeFolders $made
}

Write-Host "== update over Rust: every check passed"
