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

Assert-True 'A4' "PowerShell's [semver] orders prerelease labels by SemVer 2.0 precedence (1.0.0-beta.10 > 1.0.0-beta.2, 1.0.0 > 1.0.0-beta.10)" (([semver]'1.0.0-beta.10' -gt [semver]'1.0.0-beta.2') -and ([semver]'1.0.0' -gt [semver]'1.0.0-beta.10')) 'it does not, so the next line cannot be trusted'
Assert-True 'A4' "the Rust candidate $version is above the Electron release $($OL.ElectronVersion) by SemVer precedence, so the Electron updater takes it (U8)" ([semver]$version -gt [semver]$OL.ElectronVersion) "$version is not above $($OL.ElectronVersion)"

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
$oldDir = $OL.ElectronInstallDir
$oldUninstaller = Join-Path $oldDir $OL.ElectronUninstallerName

try {
    $code = Invoke-Setup -Path $electronInstaller -Arguments '/S' -What 'the Electron installer'
    Assert-Equal 'setup' 'the Electron installer run with /S exits with' 0 $code
    Write-Note "$oldDir holds, at the top: $((Get-ChildItem -LiteralPath $oldDir -Force -ErrorAction SilentlyContinue | ForEach-Object Name) -join ', ')"
    Assert-True 'setup' "the Electron app is $($OL.ElectronExe), beside resources\app.asar" ((Test-Path -LiteralPath $OL.ElectronExe -PathType Leaf) -and (Test-Path -LiteralPath (Join-Path $oldDir 'resources\app.asar') -PathType Leaf))
    Assert-True 'setup' "its uninstaller is $oldUninstaller" (Test-Path -LiteralPath $oldUninstaller -PathType Leaf)
    Assert-True 'setup' "nothing was installed at $($OL.InstallDir)" (-not (Test-Path -LiteralPath $OL.InstallDir))
    Write-Note "$($OL.ElectronExeName) ProductVersion is $([Diagnostics.FileVersionInfo]::GetVersionInfo($OL.ElectronExe).ProductVersion)"
    $electronInstall = Get-RegistryValues $OL.InstallKey
    $electronUninstall = Get-RegistryValues $OL.UninstallKey
    Write-Note "the Electron install key holds: $(($electronInstall.Keys | ForEach-Object { "$_ = $(Format-Shown $electronInstall[$_].Value)" }) -join '; ')"
    Write-Note "the Electron uninstall key holds: $(($electronUninstall.Keys | ForEach-Object { "$_ = $(Format-Shown $electronUninstall[$_].Value)" }) -join '; ')"
    Assert-Equal 'setup' 'the Electron install records InstallLocation' $oldDir (Get-RegistryValue $OL.InstallKey 'InstallLocation') -IgnoreCase
    Assert-Equal 'setup' 'the Electron install records KeepShortcuts' 'true' (Get-RegistryValue $OL.InstallKey 'KeepShortcuts')
    Assert-Equal 'setup' 'the Electron uninstall key says DisplayVersion' $OL.ElectronVersion (Get-RegistryValue $OL.UninstallKey 'DisplayVersion')
    Assert-Equal 'setup' 'the Electron uninstall key says DisplayName' "One Launch $($OL.ElectronVersion)" (Get-RegistryValue $OL.UninstallKey 'DisplayName')
    Assert-Equal 'setup' 'the Electron uninstall key says UninstallString' "`"$oldUninstaller`" /currentuser" (Get-RegistryValue $OL.UninstallKey 'UninstallString') -IgnoreCase
    $startBefore = Read-Shortcut $OL.StartMenuLink
    $desktopBefore = Read-Shortcut $OL.DesktopLink
    foreach ($link in $startBefore, $desktopBefore) {
        Write-Note "before: $($link.Path) -> $($link.Target) (icon $($link.IconPath),$($link.IconIndex); AUMID $(Format-Shown $link.Aumid))"
    }
    Assert-Equal 'setup' 'the Electron Start-menu shortcut targets' $OL.ElectronExe $startBefore.Target -IgnoreCase
    Assert-Equal 'setup' 'the Electron desktop shortcut targets' $OL.ElectronExe $desktopBefore.Target -IgnoreCase

    $electron = Start-App -Arguments '' -Exe $OL.ElectronExe
    $null = Wait-Until -What "$database and $localState to exist" -Seconds 180 -Condition {
        (Test-Path -LiteralPath $database -PathType Leaf) -and (Test-Path -LiteralPath $localState -PathType Leaf)
    }
    Write-Pass 'setup' 'the Electron app made onelaunch.db and chromium\Local State in the data folder'
    $null = Wait-Until -What 'the Electron log to say "vault probe stored"' -Seconds 120 -Condition { (Read-LogFrom $log) -match 'vault probe stored' }
    Write-Pass 'setup' 'the Electron app stored its vault probe, a value encrypted with the key in chromium\Local State'
    # The Electron app writes its key, the probe and its first database copy over some seconds after start; a fixed margin lets every one reach the disk before the app is ended.
    Start-Sleep -Seconds 20
    Assert-True 'setup' 'the Electron app still runs' (-not $electron.HasExited) "it exited with $(if ($electron.HasExited) { $electron.ExitCode })"
    Stop-AppProcesses 'the Electron copy has no window to ask, and is ended where its updater would start the installer at quit' -Name $OL.ElectronExeName

    $before = @{
        Database   = Get-Sha256 $database
        LocalState = Get-Sha256 $localState
        Wal        = Get-Sha256 $wal
    }
    Write-Note "recorded the SHA-256 of onelaunch.db and chromium\Local State$(if ($before.Wal) { ', and of the onelaunch.db-wal the Electron app left' })"

    Assert-Equal 'setup' "$($OL.ElectronVersion) has no Start with Windows: the Run value OneLaunch is" $null (Get-RegistryValue $OL.RunKey $OL.RunName)
    Set-RunValue -Exe $OL.ElectronExe -Why "for the Electron exe; $($OL.ElectronVersion) writes none, so this is only to see customInstall remove a value left for another exe (I6.1)"

    $null = New-Item -ItemType Directory -Path $OL.PendingDir -Force
    $pending = Join-Path $OL.PendingDir (Split-Path -Leaf $installer)
    Copy-Item -LiteralPath $installer -Destination $pending
    Assert-True 'U4' "the installer waits at $pending" (Test-Path -LiteralPath $pending -PathType Leaf)
    Assert-Equal 'I2' "$($OL.ExeName) and $($OL.ElectronExeName) processes running as the installer starts (the Electron copy has quit):" 0 (@(Get-AppProcesses).Count)

    # The Electron app inherits the working folder of its Start-menu shortcut, the install folder, and its updater passes it on to the installer.
    $code = Invoke-Setup -Path $pending -Arguments '--updated /S --force-run' -What 'the Rust installer, as the Electron updater starts it (U2: --updated /S --force-run, in that order; U5: no /D=)' -WorkingDirectory $oldDir
    Assert-Equal 'I3.3' 'the Rust installer, which ran the Electron uninstaller through UninstallString, exits with' 0 $code
    $oldLeft = Test-Path -LiteralPath $oldDir
    $oldListing = @(Get-FolderListing $oldDir)
    if ($oldLeft) {
        Write-Note "$oldDir is still there after the installer exited and holds $($oldListing.Count) entries$(if ($oldListing.Count -gt 0) { ": $($oldListing -join ', ')" })"
    } else {
        Write-Note "$oldDir is gone"
    }

    $relaunched = Wait-Until -What "a $($OL.ExeName) from $($OL.InstallDir) with --updated on its command line" -Seconds 120 -Condition { Find-UpdatedApp }
    Write-Pass 'I7.1' "the installer started the new app at $($OL.Exe) with --updated (process $($relaunched.ProcessId))"

    Assert-Equal 'I1.5' "the Rust install left the folder named by the old product name for its sibling OneLaunch: InstallLocation is" $OL.InstallDir (Get-RegistryValue $OL.InstallKey 'InstallLocation') -IgnoreCase
    $electronLeft = @($oldListing | Where-Object { $_ -ieq $OL.ElectronExeName -or $_ -ieq $OL.ElectronUninstallerName -or $_ -ieq 'resources\app.asar' -or $_ -ieq 'LICENSES.chromium.html' })
    Assert-True 'I3.6' "the Electron uninstaller removed the Electron files from $oldDir (no $($OL.ElectronExeName), $($OL.ElectronUninstallerName), resources\app.asar or LICENSES.chromium.html)" ($electronLeft.Count -eq 0) "still there: $($electronLeft -join ', ')"
    Assert-RustFolder $version
    $strays = @(Get-FolderListing $OL.InstallDir | Where-Object { $_ -ieq $OL.ElectronExeName -or $_ -ieq $OL.ElectronUninstallerName })
    Assert-True 'I3.6' "no $($OL.ElectronExeName) or $($OL.ElectronUninstallerName) is in $($OL.InstallDir)" ($strays.Count -eq 0) "found: $($strays -join ', ')"
    Assert-RustRegistration $version -Id 'I4.9'

    $startAfter = Assert-Shortcut 'I5.2' $OL.StartMenuLink
    $desktopAfter = Assert-Shortcut 'I5.2' $OL.DesktopLink
    foreach ($pair in @(@($startBefore, $startAfter), @($desktopBefore, $desktopAfter))) {
        $how = if ($pair[1].Sha256 -ceq $pair[0].Sha256) { 'kept byte for byte' } else { 'made again' }
        Write-Note "$($pair[1].Path) was $how (read from the templates: made again, because $($OL.ExeName) was not in $($OL.InstallDir) when the installer chose whether to keep shortcuts)"
    }

    Assert-Equal 'I6.1' "the Run value OneLaunch left for $($OL.ElectronExeName) was removed by customInstall:" $null (Get-RegistryValue $OL.RunKey $OL.RunName)
    Assert-Equal 'I6.1' 'its StartupApproved value was removed with it:' $null (Get-RegistryValue $OL.ApprovedKey $OL.RunName)

    $null = Wait-Until -What "the copies in $kept" -Seconds 120 -Condition {
        (Test-Path -LiteralPath (Join-Path $kept 'onelaunch.db') -PathType Leaf) -and
            (Test-Path -LiteralPath (Join-Path $kept 'Local State') -PathType Leaf) -and
            @(Get-ChildItem -LiteralPath $kept -Filter '*.partial' -Force).Count -eq 0
    }
    Write-Note "backups\takeover holds: $((Get-FolderListing $kept) -join ', ')"
    Assert-True 'takeover-copy' 'backups\takeover\onelaunch.db holds what the Electron app left (the same SHA-256)' ((Get-Sha256 (Join-Path $kept 'onelaunch.db')) -ceq $before.Database) 'its SHA-256 differs'
    Assert-True 'takeover-copy' 'backups\takeover\Local State holds what the Electron app left (the same SHA-256)' ((Get-Sha256 (Join-Path $kept 'Local State')) -ceq $before.LocalState) 'its SHA-256 differs'
    if ($before.Wal) {
        Assert-True 'takeover-copy' 'backups\takeover\onelaunch.db-wal holds the journal the Electron app left (the same SHA-256)' ((Get-Sha256 (Join-Path $kept 'onelaunch.db-wal')) -ceq $before.Wal) 'missing, or its SHA-256 differs'
    }

    Start-Sleep -Seconds 10
    $still = @(Get-AppProcesses -Name $OL.ExeName | Where-Object { $_.ProcessId -eq $relaunched.ProcessId })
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

    $oldNow = Test-Path -LiteralPath $oldDir
    $nowListing = @(Get-FolderListing $oldDir)
    Assert-True 'I3.6' "the folder $oldDir is gone after the takeover (read from the templates: the old uninstaller removes `$INSTDIR, and the Rust install went to $($OL.InstallDir))" (-not $oldNow) "it is still there, holding $($nowListing.Count) entries$(if ($nowListing.Count -gt 0) { ": $($nowListing -join ', ')" }); when the installer exited it was $(if ($oldLeft) { "there, holding $($oldListing.Count)" } else { 'gone' })"
} finally {
    Invoke-Cleanup -MadeFolders $made
}

Write-Host "== takeover: every check passed"
