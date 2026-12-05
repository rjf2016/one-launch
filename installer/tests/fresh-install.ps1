if ($env:GITHUB_ACTIONS -cne 'true' -or $env:RUNNER_ENVIRONMENT -cne 'github-hosted' -or [Environment]::UserName -cne 'runneradmin') {
    throw 'fresh-install.ps1 runs an installer and the app and writes the registry: it runs on a GitHub-hosted runner only, and this is not one.'
}

$ErrorActionPreference = 'Stop'
Import-Module (Join-Path $PSScriptRoot 'InstallerChecks.psm1') -Force

$given = Read-ScriptArguments $args @('Installer')
$installer = $given.Installer
$version = Get-SetupVersion $installer
Write-Host "== fresh install of One Launch $version"

Assert-CleanStart
Reset-DataFolder
if (Test-Path -LiteralPath $OL.StoredInstaller) {
    Remove-Item -LiteralPath $OL.StoredInstaller -Force
    Write-Note "removed $($OL.StoredInstaller), which an earlier scenario left, so I4.10 shows this run's copy"
}

try {
    $code = Invoke-Setup -Path $installer -Arguments '/S' -What 'the Rust installer'
    Assert-Equal 'I1.6' 'the installer run with /S exits with' 0 $code
    Assert-NotStarted 'I7.1'

    Assert-Equal 'I1.4' 'the per-user install folder is %LOCALAPPDATA%\Programs\OneLaunch:' $OL.InstallDir (Get-RegistryValue $OL.InstallKey 'InstallLocation') -IgnoreCase
    Assert-RustFolder $version
    Assert-RustRegistration $version -Id 'I4.4'

    Assert-True 'I4.10' "the installer left its copy at $($OL.StoredInstaller)" (Test-Path -LiteralPath $OL.StoredInstaller -PathType Leaf)
    Assert-True 'I4.10' 'the copy has the bytes of the installer that ran' ((Get-Sha256 $OL.StoredInstaller) -ceq (Get-Sha256 $installer)) 'its SHA-256 differs'

    $null = Assert-Shortcut 'I5.2' $OL.StartMenuLink
    $null = Assert-Shortcut 'I5.2' $OL.DesktopLink

    Assert-Equal 'I6.2' 'the installer wrote no Run value:' $null (Get-RegistryValue $OL.RunKey $OL.RunName)
    Assert-Equal 'I6.2' 'the installer wrote no StartupApproved value:' $null (Get-RegistryValue $OL.ApprovedKey $OL.RunName)

    $app = Start-App ''
    $database = Join-Path $OL.DataDir 'onelaunch.db'
    $kept = Join-Path $OL.DataDir 'backups\takeover'
    $null = Wait-Until -What "$database to exist" -Seconds 120 -Condition { Test-Path -LiteralPath $database -PathType Leaf }
    Write-Pass 'A' "the installed app started without arguments opens the data folder $($OL.DataDir)"
    $null = Wait-Until -What "$kept to exist" -Seconds 60 -Condition { Test-Path -LiteralPath $kept -PathType Container }
    $copies = @(Get-ChildItem -LiteralPath $kept -Force)
    Assert-True 'takeover-copy' 'backups\takeover exists and is empty (there was no copy before this one)' ($copies.Count -eq 0) "it holds: $(($copies | ForEach-Object Name) -join ', ')"
    $painted = Wait-Until -What 'a copy of the database under backups\db' -Seconds 60 -Quiet -Condition {
        @(Get-ChildItem -LiteralPath (Join-Path $OL.DataDir 'backups\db') -File -ErrorAction SilentlyContinue).Count -gt 0
    }
    if ($painted) { Write-Note 'the app copied the database to backups\db, which it does after its first paint' } else { Write-Note 'no copy under backups\db within 60 s: the window may not have painted on this runner' }
    Assert-True 'A' 'the app still runs' (-not $app.HasExited) "it exited with $(if ($app.HasExited) { $app.ExitCode })"
    Stop-RustApp 'the checks of the running app are done'

    $report = Invoke-Doctor
    Assert-DoctorOk $report
} finally {
    Invoke-Cleanup
}

Write-Host "== fresh install: every check passed"
