if ($env:GITHUB_ACTIONS -cne 'true' -or $env:RUNNER_ENVIRONMENT -cne 'github-hosted' -or [Environment]::UserName -cne 'runneradmin') {
    throw 'takeover.ps1 runs installers and the app and writes the registry: it runs on a GitHub-hosted runner only, and this is not one.'
}

$ErrorActionPreference = 'Stop'
Import-Module (Join-Path $PSScriptRoot 'InstallerChecks.psm1') -Force

$given = Read-ScriptArguments $args @('Installer', 'ElectronInstaller')
$installer = $given.Installer
$electronInstaller = $given.ElectronInstaller
$version = Get-SetupVersion $installer
$electronName = Split-Path -Leaf $electronInstaller
if ($electronName -cne "OneLaunch-$($OL.ElectronVersion)-setup.exe") { throw "-ElectronInstaller is $electronName, not OneLaunch-$($OL.ElectronVersion)-setup.exe" }
Write-Host "== takeover: the Electron copy $($OL.ElectronVersion) updates to One Launch $version through its own updater's hand-off"

Assert-CleanStart
Reset-DataFolder
if (Test-Path -LiteralPath $OL.PendingDir) {
    Remove-Item -LiteralPath $OL.PendingDir -Recurse -Force
    Write-Note "removed $($OL.PendingDir), which an earlier scenario left"
}
$made = @($OL.PendingDir)
$database = Join-Path $OL.DataDir 'onelaunch.db'
$wal = Join-Path $OL.DataDir 'onelaunch.db-wal'
$localState = Join-Path $OL.DataDir 'chromium\Local State'
$log = Join-Path $OL.DataDir 'logs\onelaunch.log'
$kept = Join-Path $OL.DataDir 'backups\takeover'

try {
    $code = Invoke-Setup -Path $electronInstaller -Arguments '/S' -What 'the Electron installer'
    Assert-Equal 'setup' 'the Electron installer run with /S exits with' 0 $code
    Assert-True 'setup' "the Electron app is installed at $($OL.InstallDir)" ((Test-Path -LiteralPath $OL.Exe -PathType Leaf) -and (Test-Path -LiteralPath (Join-Path $OL.InstallDir 'resources\app.asar') -PathType Leaf))
    $electronLocation = Get-RegistryValue $OL.InstallKey 'InstallLocation'
    Assert-Equal 'setup' 'the Electron install records InstallLocation' $OL.InstallDir $electronLocation -IgnoreCase
    Assert-Equal 'setup' 'the Electron install records KeepShortcuts' 'true' (Get-RegistryValue $OL.InstallKey 'KeepShortcuts')
    Assert-Equal 'setup' 'the Electron uninstall key says DisplayVersion' $OL.ElectronVersion (Get-RegistryValue $OL.UninstallKey 'DisplayVersion')
    $startBefore = Read-Shortcut $OL.StartMenuLink
    $desktopBefore = Read-Shortcut $OL.DesktopLink
    Write-Note "the Electron shortcuts point at $($startBefore.Target) and $($desktopBefore.Target)"

    $electron = Start-App ''
    $null = Wait-Until -What "$database and $localState to exist" -Seconds 180 -Condition {
        (Test-Path -LiteralPath $database -PathType Leaf) -and (Test-Path -LiteralPath $localState -PathType Leaf)
    }
    Write-Pass 'setup' 'the Electron app made onelaunch.db and chromium\Local State in the data folder'
    $null = Wait-Until -What 'the Electron log to say "vault probe stored"' -Seconds 120 -Condition { (Read-LogFrom $log) -match 'vault probe stored' }
    Write-Pass 'setup' 'the Electron app stored its vault probe, a value encrypted with the key in chromium\Local State'
    # The Electron app writes its key, the probe and its first database copy over some seconds after start; a fixed margin lets every one reach the disk before the app is ended.
    Start-Sleep -Seconds 20
    Assert-True 'setup' 'the Electron app still runs' (-not $electron.HasExited) "it exited with $(if ($electron.HasExited) { $electron.ExitCode })"
    Stop-AppProcesses 'the Electron copy has no window to ask, and is ended where its updater would start the installer at quit'

    $before = @{
        Database   = Get-Sha256 $database
        LocalState = Get-Sha256 $localState
        Wal        = Get-Sha256 $wal
    }
    Write-Note "recorded the SHA-256 of onelaunch.db and chromium\Local State$(if ($before.Wal) { ', and of the onelaunch.db-wal the Electron app left' })"

    Set-RunValue
    $runBefore = Get-RegistryValue $OL.RunKey $OL.RunName
    $approvedBefore = Get-RegistryValue $OL.ApprovedKey $OL.RunName

    $null = New-Item -ItemType Directory -Path $OL.PendingDir -Force
    $pending = Join-Path $OL.PendingDir (Split-Path -Leaf $installer)
    Copy-Item -LiteralPath $installer -Destination $pending
    Assert-True 'U4' "the installer waits at $pending" (Test-Path -LiteralPath $pending -PathType Leaf)
    Assert-Equal 'I2' 'OneLaunch.exe processes running as the installer starts (the Electron copy has quit):' 0 (@(Get-AppProcesses).Count)

    # The Electron app inherits the working folder of its Start-menu shortcut, the install folder, and its updater passes it on to the installer.
    $code = Invoke-Setup -Path $pending -Arguments '--updated /S --force-run' -What 'the Rust installer, as the Electron updater starts it (U2: --updated /S --force-run, in that order; U5: no /D=)' -WorkingDirectory $OL.InstallDir
    Assert-Equal 'I3.3' 'the Rust installer exits with' 0 $code

    $relaunched = Wait-Until -What "a OneLaunch.exe from $($OL.InstallDir) with --updated on its command line" -Seconds 120 -Condition { Find-UpdatedApp }
    Write-Pass 'I7.1' "the installer started the new app with --updated (process $($relaunched.ProcessId))"

    Assert-True 'I3.6' 'the Electron files are gone: no resources\app.asar' (-not (Test-Path -LiteralPath (Join-Path $OL.InstallDir 'resources\app.asar')))
    Assert-True 'I3.6' 'the Electron files are gone: no LICENSES.chromium.html' (-not (Test-Path -LiteralPath (Join-Path $OL.InstallDir 'LICENSES.chromium.html')))
    Assert-RustFolder $version
    Assert-True 'I1.5' "no folder $($OL.OldProductDir) was made" (-not (Test-Path -LiteralPath $OL.OldProductDir))
    Assert-Equal 'I1.4' 'the Rust install went to the folder the Electron copy recorded:' $electronLocation (Get-RegistryValue $OL.InstallKey 'InstallLocation') -IgnoreCase
    Assert-RustRegistration $version -Id 'I4.9'

    $startAfter = Assert-Shortcut 'I5.1' $OL.StartMenuLink
    Assert-True 'I5.1' 'the Start-menu shortcut was kept, not made again (the same bytes)' ($startAfter.Sha256 -ceq $startBefore.Sha256) 'the file changed'
    $desktopAfter = Assert-Shortcut 'I5.1' $OL.DesktopLink
    Assert-True 'I5.1' 'the desktop shortcut was kept, not made again (the same bytes)' ($desktopAfter.Sha256 -ceq $desktopBefore.Sha256) 'the file changed'

    Assert-Equal 'I6.1' 'the Run value is unchanged:' $runBefore (Get-RegistryValue $OL.RunKey $OL.RunName)
    Assert-Equal 'I6.1' 'the Run value is still' 'String' (Get-RegistryKind $OL.RunKey $OL.RunName)
    Assert-Equal 'I6.1' 'the StartupApproved value is unchanged:' (Format-Shown $approvedBefore) (Format-Shown (Get-RegistryValue $OL.ApprovedKey $OL.RunName))

    $null = Wait-Until -What "the copies in $kept" -Seconds 120 -Condition {
        (Test-Path -LiteralPath (Join-Path $kept 'onelaunch.db') -PathType Leaf) -and
            (Test-Path -LiteralPath (Join-Path $kept 'Local State') -PathType Leaf) -and
            @(Get-ChildItem -LiteralPath $kept -Filter '*.partial' -Force).Count -eq 0
    }
    Write-Note "backups\takeover holds: $((Get-FolderListing $kept) -join ', ')"
    Assert-True 'X-04' 'backups\takeover\onelaunch.db holds what the Electron app left (the same SHA-256)' ((Get-Sha256 (Join-Path $kept 'onelaunch.db')) -ceq $before.Database) 'its SHA-256 differs'
    Assert-True 'X-04' 'backups\takeover\Local State holds what the Electron app left (the same SHA-256)' ((Get-Sha256 (Join-Path $kept 'Local State')) -ceq $before.LocalState) 'its SHA-256 differs'
    if ($before.Wal) {
        Assert-True 'X-04' 'backups\takeover\onelaunch.db-wal holds the journal the Electron app left (the same SHA-256)' ((Get-Sha256 (Join-Path $kept 'onelaunch.db-wal')) -ceq $before.Wal) 'missing, or its SHA-256 differs'
    }

    Start-Sleep -Seconds 10
    $still = @(Get-AppProcesses | Where-Object { $_.ProcessId -eq $relaunched.ProcessId })
    Assert-True 'I7.3' 'the Rust app started with --updated still runs 10 s after the copies were made' ($still.Count -eq 1) 'it has exited'
    Stop-RustApp 'the checks of the running app are done'

    Assert-True 'I4.10' "the Rust installer left its copy at $($OL.StoredInstaller)" ((Get-Sha256 $OL.StoredInstaller) -ceq (Get-Sha256 $installer)) 'missing, or not the bytes of the installer that ran'
    Write-Note "$($OL.PendingDir) holds: $((Get-FolderListing $OL.PendingDir) -join ', ')"

    $report = Invoke-Doctor
    Assert-DoctorOk $report -Id 'A5'
    Assert-True 'A6' "the doctor reports 'vault key: ok' (the key the Electron app wrapped unwraps)" ($report.Lines -ccontains 'vault key: ok') 'no such line'
    $encrypted = @($report.Lines | Where-Object { $_ -cmatch '^encrypted values: (\d+) of (\d+) decrypt' } | Select-Object -First 1)
    Assert-True 'A6' 'the doctor reports how many encrypted values decrypt' ($encrypted.Count -eq 1) 'no encrypted values line'
    $null = $encrypted[0] -cmatch '^encrypted values: (\d+) of (\d+) decrypt'
    $decrypted = [int]$Matches[1]
    $found = [int]$Matches[2]
    Assert-True 'A6' "every encrypted value the Electron app wrote decrypts ($decrypted of $found)" ($found -ge 1 -and $decrypted -eq $found) "$decrypted of $found decrypt"
    Assert-True 'A6' "the doctor reports 'vault probe: ok'" ($report.Lines -ccontains 'vault probe: ok') 'no such line'
} finally {
    Invoke-Cleanup -MadeFolders $made
}

Write-Host "== takeover: every check passed"
