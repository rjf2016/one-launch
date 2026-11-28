if ($env:GITHUB_ACTIONS -cne 'true' -or $env:RUNNER_ENVIRONMENT -cne 'github-hosted' -or [Environment]::UserName -cne 'runneradmin') {
    throw 'InstallerChecks.psm1 runs installers, uninstallers and the app and writes the registry: it loads on a GitHub-hosted runner only, and this is not one.'
}

$ErrorActionPreference = 'Stop'

if (-not ('OneLaunchChecks.Native' -as [type])) {
    Add-Type -TypeDefinition @'
using System;
using System.Runtime.InteropServices;
using System.Text;

namespace OneLaunchChecks
{
    public static class Native
    {
        const uint LoadAsDataFile = 0x00000002;
        const uint LoadAsImageResource = 0x00000020;
        const uint AskToQuitMessage = 0x8003;
        static readonly IntPtr MessageOnlyParent = new IntPtr(-3);

        [DllImport("kernel32.dll", SetLastError = true, CharSet = CharSet.Unicode)]
        static extern IntPtr LoadLibraryExW(string file, IntPtr reserved, uint flags);

        [DllImport("kernel32.dll", SetLastError = true)]
        static extern bool FreeLibrary(IntPtr module);

        [DllImport("kernel32.dll", SetLastError = true)]
        static extern IntPtr FindResourceW(IntPtr module, IntPtr name, IntPtr type);

        [DllImport("kernel32.dll", SetLastError = true)]
        static extern IntPtr LoadResource(IntPtr module, IntPtr info);

        [DllImport("kernel32.dll", SetLastError = true)]
        static extern IntPtr LockResource(IntPtr data);

        [DllImport("kernel32.dll", SetLastError = true)]
        static extern uint SizeofResource(IntPtr module, IntPtr info);

        [DllImport("shell32.dll", CharSet = CharSet.Unicode)]
        static extern uint ExtractIconExW(string file, int index, IntPtr large, IntPtr small, uint count);

        [DllImport("user32.dll", CharSet = CharSet.Unicode)]
        static extern IntPtr FindWindowExW(IntPtr parent, IntPtr after, string className, string title);

        [DllImport("user32.dll", SetLastError = true)]
        static extern bool PostMessageW(IntPtr window, uint message, UIntPtr wParam, IntPtr lParam);

        public static string Manifest(string path)
        {
            IntPtr module = LoadLibraryExW(path, IntPtr.Zero, LoadAsDataFile | LoadAsImageResource);
            if (module == IntPtr.Zero) throw new InvalidOperationException("LoadLibraryExW failed with " + Marshal.GetLastWin32Error());
            try
            {
                for (int id = 1; id <= 16; id++)
                {
                    IntPtr info = FindResourceW(module, new IntPtr(id), new IntPtr(24));
                    if (info == IntPtr.Zero) continue;
                    uint size = SizeofResource(module, info);
                    IntPtr data = LockResource(LoadResource(module, info));
                    if (data == IntPtr.Zero || size == 0) continue;
                    byte[] bytes = new byte[size];
                    Marshal.Copy(data, bytes, 0, (int)size);
                    return Encoding.UTF8.GetString(bytes).TrimStart((char)0xFEFF);
                }
                return null;
            }
            finally
            {
                FreeLibrary(module);
            }
        }

        public static uint IconCount(string path)
        {
            return ExtractIconExW(path, -1, IntPtr.Zero, IntPtr.Zero, 0);
        }

        public static int AskToQuit()
        {
            int asked = 0;
            IntPtr after = IntPtr.Zero;
            for (int seen = 0; seen < 64; seen++)
            {
                IntPtr found = FindWindowExW(MessageOnlyParent, after, "OneLaunch.Instance", null);
                if (found == IntPtr.Zero) break;
                if (PostMessageW(found, AskToQuitMessage, UIntPtr.Zero, IntPtr.Zero)) asked++;
                after = found;
            }
            return asked;
        }
    }
}
'@
}

$guid = '37275e3e-77ba-54aa-bc32-31551d28dc0d'
$programs = Join-Path $env:LOCALAPPDATA 'Programs'
$updaterDir = Join-Path $env:LOCALAPPDATA 'one-launch-updater'

$OL = [pscustomobject]@{
    Guid             = $guid
    InstallKey       = "Software\$guid"
    UninstallKey     = "Software\Microsoft\Windows\CurrentVersion\Uninstall\$guid"
    RunKey           = 'Software\Microsoft\Windows\CurrentVersion\Run'
    ApprovedKey      = 'Software\Microsoft\Windows\CurrentVersion\Explorer\StartupApproved\Run'
    RunName          = 'OneLaunch'
    ProductName      = 'One Launch'
    Publisher        = 'rjf2016'
    Description      = 'Launch any game, from any launcher, on any account.'
    Aumid            = 'dev.onelaunch.app'
    ExeName          = 'OneLaunch.exe'
    UninstallerName  = 'Uninstall OneLaunch.exe'
    ShortcutFile     = 'One Launch.lnk'
    InstallDir       = Join-Path $programs 'OneLaunch'
    Exe              = Join-Path (Join-Path $programs 'OneLaunch') 'OneLaunch.exe'
    ElectronVersion  = '1.0.0-beta.2'
    ElectronExeName  = 'One Launch.exe'
    ElectronUninstallerName = 'Uninstall One Launch.exe'
    ElectronInstallDir = Join-Path $programs 'One Launch'
    ElectronExe      = Join-Path (Join-Path $programs 'One Launch') 'One Launch.exe'
    DataDir          = Join-Path $env:APPDATA 'OneLaunch'
    UpdaterDir       = $updaterDir
    PendingDir       = Join-Path $updaterDir 'pending'
    StoredInstaller  = Join-Path $updaterDir 'installer.exe'
    StartMenuLink    = Join-Path ([Environment]::GetFolderPath('Programs')) 'One Launch.lnk'
    DesktopLink      = Join-Path ([Environment]::GetFolderPath('Desktop')) 'One Launch.lnk'
    # What the first runs on GitHub showed in the Rust install folder; anything more or less there fails.
    ExactInstallSet  = @('OneLaunch.exe', 'THIRD-PARTY-NOTICES.txt', 'Uninstall OneLaunch.exe')
}

function Write-Pass {
    param([string]$Id, [string]$What)
    Write-Host "$Id $What ... ok"
}

function Write-Note {
    param([string]$Text)
    Write-Host "     $Text"
}

function Stop-Check {
    param([string]$Id, [string]$What, [string]$Detail)
    $text = "$Id $What ... FAILED"
    if ($Detail) { $text += ": $Detail" }
    Write-Host $text
    throw $text
}

function Assert-True {
    param([string]$Id, [string]$What, [object]$Condition, [string]$Detail)
    if ($Condition) { Write-Pass $Id $What } else { Stop-Check $Id $What $Detail }
}

function Format-Shown {
    param($Value)
    if ($null -eq $Value) { return '(none)' }
    if ($Value -is [byte[]]) { return ($Value | ForEach-Object { $_.ToString('x2') }) -join ' ' }
    "'$Value'"
}

function Assert-Equal {
    param([string]$Id, [string]$What, $Expected, $Actual, [switch]$IgnoreCase)
    $same = if ($null -eq $Expected -or $null -eq $Actual) {
        $null -eq $Expected -and $null -eq $Actual
    } elseif ($IgnoreCase) {
        [string]$Expected -ieq [string]$Actual
    } else {
        [string]$Expected -ceq [string]$Actual
    }
    if ($same) {
        Write-Pass $Id "$What $(Format-Shown $Expected)"
    } else {
        Stop-Check $Id $What "expected $(Format-Shown $Expected), found $(Format-Shown $Actual)"
    }
}

function Wait-Until {
    param([string]$What, [int]$Seconds, [scriptblock]$Condition, [int]$EveryMs = 500, [switch]$Quiet)
    $deadline = [DateTime]::UtcNow.AddSeconds($Seconds)
    while ($true) {
        $result = & $Condition
        if ($result) { return $result }
        if ([DateTime]::UtcNow -ge $deadline) {
            if ($Quiet) { return $null }
            $text = "timed out after $Seconds s waiting for $What"
            Write-Host "wait ... FAILED: $text"
            throw $text
        }
        Start-Sleep -Milliseconds $EveryMs
    }
}

function Read-ScriptArguments {
    param([object[]]$Given, [string[]]$Names)
    $usage = 'usage: ' + (($Names | ForEach-Object { "-$_ <path>" }) -join ' ')
    $values = @{}
    for ($i = 0; $i -lt $Given.Count; $i += 2) {
        $flag = [string]$Given[$i]
        $name = $flag.TrimStart('-')
        if (-not $flag.StartsWith('-') -or $Names -notcontains $name -or $i + 1 -ge $Given.Count) { throw $usage }
        $values[$name] = [string]$Given[$i + 1]
    }
    foreach ($name in $Names) {
        if (-not $values.ContainsKey($name) -or -not $values[$name]) { throw "-$name is missing; $usage" }
        if (-not (Test-Path -LiteralPath $values[$name] -PathType Leaf)) { throw "-${name}: no file at $($values[$name])" }
        $values[$name] = (Resolve-Path -LiteralPath $values[$name]).ProviderPath
    }
    $values
}

function Get-SetupVersion {
    param([string]$Installer)
    $name = Split-Path -Leaf $Installer
    if ($name -cnotmatch '^OneLaunch-(\d+\.\d+\.\d+(?:-[0-9A-Za-z.]+)?)-setup\.exe$') {
        throw "the installer's file name $name is not OneLaunch-<version>-setup.exe"
    }
    $Matches[1]
}

function Get-Sha256 {
    param([string]$Path)
    if (-not (Test-Path -LiteralPath $Path -PathType Leaf)) { return $null }
    (Get-FileHash -LiteralPath $Path -Algorithm SHA256).Hash
}

function Start-Tracked {
    param([string]$Path, [string]$Arguments, [string]$WorkingDirectory)
    $options = @{ FilePath = $Path; PassThru = $true }
    if ($Arguments) { $options.ArgumentList = $Arguments }
    if ($WorkingDirectory) { $options.WorkingDirectory = $WorkingDirectory }
    $process = Start-Process @options
    $null = $process.Handle
    $process
}

function Get-ChildProcessTree {
    param([int]$ParentId, [datetime]$After)
    foreach ($child in @(Get-CimInstance -ClassName Win32_Process -Filter "ParentProcessId = $ParentId")) {
        # A process whose parent died keeps its ParentProcessId, which a later process can reuse.
        if ($child.CreationDate -lt $After) { continue }
        $child
        Get-ChildProcessTree -ParentId $child.ProcessId -After $child.CreationDate
    }
}

function Stop-StartedProcess {
    param($Process, [string]$What)
    $tree = @(Get-ChildProcessTree -ParentId $Process.Id -After $Process.StartTime)
    $shown = ($tree | ForEach-Object { "$($_.Name) $($_.ProcessId)" }) -join ', '
    Write-Note "ending $What (process $($Process.Id)) by force$(if ($tree.Count -gt 0) { ", and the processes it started: $shown" })"
    Stop-Process -Id $Process.Id -Force -ErrorAction SilentlyContinue
    foreach ($child in $tree) { Stop-Process -Id $child.ProcessId -Force -ErrorAction SilentlyContinue }
    if (-not $Process.WaitForExit(60000)) { Write-Warning "$What (process $($Process.Id)) still runs 60 s after it was ended by force" }
    $ids = @($tree | ForEach-Object { [int]$_.ProcessId })
    if ($ids.Count -gt 0) {
        $ended = Wait-Until -What 'the processes it started to end' -Seconds 60 -Quiet -Condition {
            @(Get-Process -Id $ids -ErrorAction SilentlyContinue).Count -eq 0
        }
        if (-not $ended) { Write-Warning "processes $($ids -join ', ') still run 60 s after they were ended by force" }
    }
}

function Wait-Exit {
    param($Process, [int]$Seconds, [string]$What)
    if (-not $Process.WaitForExit($Seconds * 1000)) {
        $text = "timed out after $Seconds s waiting for $What (process $($Process.Id)) to exit"
        Write-Host "wait ... FAILED: $text"
        Stop-StartedProcess $Process $What
        throw $text
    }
    $Process.WaitForExit()
    $Process.ExitCode
}

function Invoke-Setup {
    param([string]$Path, [string]$Arguments, [string]$What, [string]$WorkingDirectory, [int]$Seconds = 600)
    Write-Note "running $What`: `"$Path`" $Arguments"
    $process = Start-Tracked -Path $Path -Arguments $Arguments -WorkingDirectory $WorkingDirectory
    $code = Wait-Exit $process $Seconds $What
    Write-Note "$What exited with $code"
    $code
}

function Test-RegistryKey {
    param([string]$Key)
    $open = [Microsoft.Win32.Registry]::CurrentUser.OpenSubKey($Key)
    if ($null -eq $open) { return $false }
    $open.Dispose()
    $true
}

function Get-RegistryValues {
    param([string]$Key)
    $open = [Microsoft.Win32.Registry]::CurrentUser.OpenSubKey($Key)
    if ($null -eq $open) { return $null }
    try {
        $values = [ordered]@{}
        foreach ($name in $open.GetValueNames()) {
            $values[$name] = [pscustomobject]@{
                Kind  = [string]$open.GetValueKind($name)
                Value = $open.GetValue($name, $null, [Microsoft.Win32.RegistryValueOptions]::DoNotExpandEnvironmentNames)
            }
        }
        $values
    } finally {
        $open.Dispose()
    }
}

function Get-RegistryValue {
    param([string]$Key, [string]$Name)
    $open = [Microsoft.Win32.Registry]::CurrentUser.OpenSubKey($Key)
    if ($null -eq $open) { return $null }
    try { $open.GetValue($Name, $null, [Microsoft.Win32.RegistryValueOptions]::DoNotExpandEnvironmentNames) } finally { $open.Dispose() }
}

function Get-RegistryKind {
    param([string]$Key, [string]$Name)
    $open = [Microsoft.Win32.Registry]::CurrentUser.OpenSubKey($Key)
    if ($null -eq $open) { return $null }
    try {
        if ($open.GetValueNames() -notcontains $Name) { return $null }
        [string]$open.GetValueKind($Name)
    } finally {
        $open.Dispose()
    }
}

function Set-RunValue {
    param([string]$Exe = $OL.Exe, [string]$Why = 'as Start with Windows leaves them')
    $run = [Microsoft.Win32.Registry]::CurrentUser.CreateSubKey($OL.RunKey)
    try { $run.SetValue($OL.RunName, "`"$Exe`" --start-hidden", [Microsoft.Win32.RegistryValueKind]::String) } finally { $run.Dispose() }
    $approved = [Microsoft.Win32.Registry]::CurrentUser.CreateSubKey($OL.ApprovedKey)
    try { $approved.SetValue($OL.RunName, [byte[]](2, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0), [Microsoft.Win32.RegistryValueKind]::Binary) } finally { $approved.Dispose() }
    Write-Note "wrote the Run value OneLaunch = `"$Exe`" --start-hidden (REG_SZ) and its StartupApproved value (02, on), $Why"
}

function Remove-RunValue {
    foreach ($key in $OL.RunKey, $OL.ApprovedKey) {
        $open = [Microsoft.Win32.Registry]::CurrentUser.OpenSubKey($key, $true)
        if ($null -ne $open) {
            try { $open.DeleteValue($OL.RunName, $false) } finally { $open.Dispose() }
        }
    }
}

function Get-AppProcesses {
    param([string[]]$Name = @($OL.ExeName, $OL.ElectronExeName))
    foreach ($image in $Name) {
        if ($image -cne $OL.ExeName -and $image -cne $OL.ElectronExeName) { throw "these checks look only for $($OL.ExeName) and $($OL.ElectronExeName), not $image" }
    }
    $filter = (@($Name) | ForEach-Object { "Name = '$_'" }) -join ' OR '
    @(Get-CimInstance -ClassName Win32_Process -Filter $filter)
}

function Get-InstallProcesses {
    param([string[]]$Name = @($OL.ExeName, $OL.ElectronExeName))
    $folders = @($OL.InstallDir, $OL.ElectronInstallDir)
    $found = @(Get-AppProcesses -Name $Name)
    foreach ($process in $found) {
        $path = [string]$process.ExecutablePath
        $inside = @($folders | Where-Object { $path.StartsWith($_ + '\', [StringComparison]::OrdinalIgnoreCase) })
        if ($path -and $inside.Count -eq 0) {
            throw "a $($process.Name) outside $($folders -join ' and ') runs ($path); these checks end only the copies they started"
        }
    }
    $found
}

function Stop-AppProcesses {
    param([string]$Why, [string[]]$Name = @($OL.ExeName, $OL.ElectronExeName))
    $found = @(Get-InstallProcesses -Name $Name)
    foreach ($process in $found) {
        Write-Note "ending $($process.Name) by force, process $($process.ProcessId) at $($process.ExecutablePath) ($Why)"
        Stop-Process -Id $process.ProcessId -Force -ErrorAction SilentlyContinue
    }
    if ($found.Count -gt 0) {
        $null = Wait-Until -What "every $($Name -join ' and ') process to end" -Seconds 60 -Condition { @(Get-AppProcesses -Name $Name).Count -eq 0 }
    }
}

function Request-AppQuit {
    param([string]$Why, [int]$Seconds = 20)
    $running = @(Get-InstallProcesses -Name $OL.ExeName)
    $result = [pscustomobject]@{ Running = $running.Count; Asked = 0; Quit = $false }
    if ($running.Count -eq 0) {
        Write-Note "no $($OL.ExeName) runs ($Why)"
        return $result
    }
    $result.Asked = [OneLaunchChecks.Native]::AskToQuit()
    Write-Note "posted WM_APP + 3 to $($result.Asked) OneLaunch.Instance window(s) to ask $($running.Count) $($OL.ExeName) process(es) ($(($running | ForEach-Object ProcessId) -join ', ')) to quit ($Why)"
    $gone = Wait-Until -What "$($OL.ExeName) to quit" -Seconds $Seconds -Quiet -Condition { @(Get-AppProcesses -Name $OL.ExeName).Count -eq 0 }
    if ($gone) {
        Write-Note "$($OL.ExeName) quit when asked"
        $result.Quit = $true
        return $result
    }
    Write-Warning "the clean quit did not work: $($OL.ExeName) still ran $Seconds s after it was asked to quit, so it is ended by force"
    Stop-AppProcesses 'it did not quit when asked' -Name $OL.ExeName
    $result
}

function Stop-RustApp {
    param([string]$Why, [string]$Id = 'A')
    $result = Request-AppQuit $Why
    Assert-True $Id "a Rust app ran to be asked to quit ($($result.Running) $($OL.ExeName) process(es))" ($result.Running -gt 0) "no $($OL.ExeName) ran under $($OL.InstallDir)"
    Assert-True $Id "the quit request (WM_APP + 3) was posted to $($result.Asked) OneLaunch.Instance window(s)" ($result.Asked -gt 0) 'no OneLaunch.Instance window took the message'
    Assert-True $Id 'the Rust app quit when asked through its OneLaunch.Instance window' $result.Quit "it still ran 20 s after the request and was ended by force"
}

function Find-UpdatedApp {
    @(Get-AppProcesses) |
        Where-Object { $_.ExecutablePath -and ([string]$_.ExecutablePath -ieq $OL.Exe) -and ([string]$_.CommandLine -match '(^|\s)--updated(\s|$)') } |
        Select-Object -First 1
}

function Assert-NotStarted {
    param([string]$Id, [int]$Seconds = 20)
    $deadline = [DateTime]::UtcNow.AddSeconds($Seconds)
    while ([DateTime]::UtcNow -lt $deadline) {
        $running = @(Get-AppProcesses)
        if ($running.Count -gt 0) {
            Stop-Check $Id 'the app was not started' "it runs: $(($running | ForEach-Object { $_.CommandLine }) -join ' | ')"
        }
        Start-Sleep -Seconds 1
    }
    Write-Pass $Id "the app was not started (no $($OL.ExeName) or $($OL.ElectronExeName) within $Seconds s of the installer's exit)"
}

function Start-App {
    param([string]$Arguments, [string]$Exe = $OL.Exe)
    $folder = Split-Path -Parent $Exe
    if ($folder -ine $OL.InstallDir -and $folder -ine $OL.ElectronInstallDir) { throw "these checks start only a copy in $($OL.InstallDir) or $($OL.ElectronInstallDir), not $Exe" }
    Write-Note "starting `"$Exe`" $Arguments"
    Start-Tracked -Path $Exe -Arguments $Arguments -WorkingDirectory $folder
}

function Assert-CleanStart {
    $problems = @()
    if (Test-RegistryKey $OL.InstallKey) { $problems += "HKCU\$($OL.InstallKey) exists" }
    if (Test-RegistryKey $OL.UninstallKey) { $problems += "HKCU\$($OL.UninstallKey) exists" }
    if (Test-Path -LiteralPath $OL.InstallDir) { $problems += "$($OL.InstallDir) exists" }
    if (Test-Path -LiteralPath $OL.ElectronInstallDir) { $problems += "$($OL.ElectronInstallDir) exists" }
    $running = @(Get-AppProcesses)
    if ($running.Count -gt 0) { $problems += "$(($running | ForEach-Object { "$($_.Name) $($_.ProcessId)" }) -join ', ') runs" }
    if ($null -ne (Get-RegistryValue $OL.RunKey $OL.RunName)) { $problems += 'the Run value OneLaunch exists' }
    if ($null -ne (Get-RegistryValue $OL.ApprovedKey $OL.RunName)) { $problems += 'the StartupApproved value OneLaunch exists' }
    if (Test-Path -LiteralPath $OL.StartMenuLink) { $problems += "$($OL.StartMenuLink) exists" }
    if (Test-Path -LiteralPath $OL.DesktopLink) { $problems += "$($OL.DesktopLink) exists" }
    if ($problems.Count -gt 0) {
        Stop-Check 'start' 'a clean state' ($problems -join '; ')
    }
    Write-Pass 'start' "a clean state: no install key, no uninstall key, neither $($OL.InstallDir) nor $($OL.ElectronInstallDir), no $($OL.ExeName) or $($OL.ElectronExeName), no Run value, no shortcuts"
}

function Reset-DataFolder {
    if (Test-Path -LiteralPath $OL.DataDir) {
        Remove-Item -LiteralPath $OL.DataDir -Recurse -Force
        Write-Note "removed the data folder an earlier scenario left at $($OL.DataDir), so this one starts without one"
    }
    if (Test-Path -LiteralPath $OL.DataDir) { throw "the data folder $($OL.DataDir) could not be removed" }
}

function Split-CommandLine {
    param([string]$Text)
    if ($Text -notmatch '^\s*"([^"]+)"\s*(.*)$') { throw "the command line does not start with a quoted path: $Text" }
    [pscustomobject]@{ Exe = $Matches[1]; Arguments = $Matches[2] }
}

function Invoke-RegisteredUninstall {
    param([int]$Seconds = 600)
    $quiet = Get-RegistryValue $OL.UninstallKey 'QuietUninstallString'
    if (-not $quiet) { return $null }
    $command = Split-CommandLine $quiet
    Write-Note "running the registered QuietUninstallString: $quiet"
    $process = Start-Tracked -Path $command.Exe -Arguments $command.Arguments
    $code = Wait-Exit $process $Seconds 'the registered uninstaller'
    Write-Note "the uninstaller exited with $code"
    [pscustomobject]@{ Command = $quiet; ExitCode = $code; Folder = (Split-Path -Parent $command.Exe) }
}

function Test-Uninstalled {
    param([string]$Folder = $OL.InstallDir)
    -not (Test-Path -LiteralPath $Folder) -and
        -not (Test-RegistryKey $OL.InstallKey) -and
        -not (Test-RegistryKey $OL.UninstallKey) -and
        -not (Test-Path -LiteralPath $OL.StartMenuLink) -and
        -not (Test-Path -LiteralPath $OL.DesktopLink)
}

function Invoke-Cleanup {
    param([string[]]$MadeFolders = @())
    Write-Host 'cleanup:'
    try { $null = Request-AppQuit 'cleanup' } catch { Write-Warning "cleanup: $_" }
    try { Stop-AppProcesses 'cleanup' } catch { Write-Warning "cleanup: $_" }
    try {
        $ran = Invoke-RegisteredUninstall
        if ($ran) {
            $null = Wait-Until -What 'the uninstall to finish' -Seconds 180 -Quiet -Condition { Test-Uninstalled -Folder $ran.Folder }
        }
    } catch {
        Write-Warning "cleanup: the registered uninstaller: $_"
    }
    try { Stop-AppProcesses 'cleanup' } catch { Write-Warning "cleanup: $_" }
    foreach ($path in $OL.InstallDir, $OL.ElectronInstallDir, $OL.StartMenuLink, $OL.DesktopLink) {
        if (Test-Path -LiteralPath $path) {
            try {
                Remove-Item -LiteralPath $path -Recurse -Force
                Write-Warning "cleanup removed $path by hand"
            } catch {
                Write-Warning "cleanup could not remove $path`: $_"
            }
        }
    }
    foreach ($key in $OL.InstallKey, $OL.UninstallKey) {
        if (Test-RegistryKey $key) {
            [Microsoft.Win32.Registry]::CurrentUser.DeleteSubKeyTree($key, $false)
            Write-Warning "cleanup removed HKCU\$key by hand"
        }
    }
    if ($null -ne (Get-RegistryValue $OL.RunKey $OL.RunName) -or $null -ne (Get-RegistryValue $OL.ApprovedKey $OL.RunName)) {
        Remove-RunValue
        Write-Note 'cleanup removed the Run and StartupApproved values'
    }
    foreach ($folder in $MadeFolders) {
        if ($folder -and (Test-Path -LiteralPath $folder)) {
            Remove-Item -LiteralPath $folder -Recurse -Force -ErrorAction SilentlyContinue
            Write-Note "cleanup removed $folder, which this scenario made"
        }
    }
}

function Get-FolderListing {
    param([string]$Folder)
    if (-not (Test-Path -LiteralPath $Folder)) { return @() }
    $root = (Resolve-Path -LiteralPath $Folder).ProviderPath.TrimEnd('\')
    @(Get-ChildItem -LiteralPath $root -Recurse -Force | ForEach-Object {
            $relative = $_.FullName.Substring($root.Length + 1)
            if ($_.PSIsContainer) { "$relative\" } else { $relative }
        } | Sort-Object)
}

function Assert-RustFolder {
    param([string]$Version)
    $dir = $OL.InstallDir
    Assert-True 'I4.1' "the install folder $dir exists" (Test-Path -LiteralPath $dir -PathType Container)
    Assert-True 'I4.1' "$($OL.ExeName) is in the install folder" (Test-Path -LiteralPath $OL.Exe -PathType Leaf)
    Assert-True 'I4.2' "$($OL.UninstallerName) is in the install folder" (Test-Path -LiteralPath (Join-Path $dir $OL.UninstallerName) -PathType Leaf)
    $files = Get-FolderListing $dir
    $notices = @($files | Where-Object { $_ -notmatch '\\' -and $_ -match '(?i)notice|licen[cs]e' })
    Assert-True 'I4.1' "a notices file is in the install folder ($($notices -join ', '))" ($notices.Count -gt 0) "the folder holds: $($files -join ', ')"
    $electron = @($files | Where-Object {
            $_ -match '(?i)^resources\\|^locales\\|^swiftshader\\|\.pak$|\.asar$|^LICENSES\.chromium\.html$|^LICENSE\.electron\.txt$|^snapshot_blob\.bin$|^v8_context_snapshot\.bin$|^icudtl\.dat$|^chrome_\w+\.(pak|dll)$|^(ffmpeg|libEGL|libGLESv2|vk_swiftshader|vulkan-1|d3dcompiler_47|dxcompiler|dxil)\.dll$|^vk_swiftshader_icd\.json$|^elevate\.exe$'
        })
    Assert-True 'I3.6' 'nothing of Electron is in the install folder (no resources\, no *.pak, no Chromium files)' ($electron.Count -eq 0) "found: $($electron -join ', ')"
    $dlls = @($files | Where-Object { $_ -match '(?i)\.dll$' })
    if ($dlls.Count -gt 0) { Write-Note "the install folder holds DLLs: $($dlls -join ', ')" }
    if ($OL.ExactInstallSet.Count -gt 0) {
        $expected = @($OL.ExactInstallSet | Sort-Object)
        $extra = @($files | Where-Object { $expected -notcontains $_ })
        $missing = @($expected | Where-Object { $files -notcontains $_ })
        Assert-True 'I4.1' "the install folder holds exactly $($expected -join ', ')" ($extra.Count -eq 0 -and $missing.Count -eq 0) "extra: $($extra -join ', '); missing: $($missing -join ', ')"
    } else {
        Write-Note "the install folder holds: $($files -join ', ')"
    }
    $info = [Diagnostics.FileVersionInfo]::GetVersionInfo($OL.Exe)
    Assert-Equal 'A2' "$($OL.ExeName) ProductVersion is" $Version $info.ProductVersion
    Assert-Equal 'A2' "$($OL.ExeName) FileVersion is" (($Version -replace '-.*$', '') + '.0') $info.FileVersion
    Assert-Equal 'A2' "$($OL.ExeName) CompanyName is" $OL.Publisher $info.CompanyName
    Assert-Equal 'A2' "$($OL.ExeName) FileDescription is" 'One Launch' $info.FileDescription
    Assert-Equal 'A2' "$($OL.ExeName) InternalName is" 'OneLaunch' $info.InternalName
    Assert-Equal 'A2' "$($OL.ExeName) OriginalFilename is" 'OneLaunch' $info.OriginalFilename
    $icons = [OneLaunchChecks.Native]::IconCount($OL.Exe)
    if ($icons -eq [uint32]::MaxValue) { Stop-Check 'A2' "$($OL.ExeName) carries an icon at index 0" 'the icon query failed (ExtractIconExW returned UINT_MAX)' }
    Assert-True 'A2' "$($OL.ExeName) carries an icon at index 0 ($icons in all)" ($icons -gt 0) 'it holds no icon resource'
    $manifest = [OneLaunchChecks.Native]::Manifest($OL.Exe)
    Assert-True 'A2' "$($OL.ExeName) embeds a manifest" ($null -ne $manifest) 'it has no RT_MANIFEST resource'
    Assert-True 'A2' 'the manifest asks for asInvoker' ($manifest -match '(?s)requestedExecutionLevel[^>]*\blevel\s*=\s*["'']asInvoker["'']') "the manifest is: $($manifest -replace '\s+', ' ')"
}

function Assert-ValueSet {
    param([string]$Id, [string]$Key, $Values, [string[]]$Names)
    $found = @($Values.Keys | Sort-Object)
    $expected = @($Names | Sort-Object)
    $extra = @($found | Where-Object { $expected -notcontains $_ })
    $missing = @($expected | Where-Object { $found -notcontains $_ })
    Assert-True $Id "HKCU\$Key holds exactly $($expected -join ', ')" ($extra.Count -eq 0 -and $missing.Count -eq 0) "extra: $($extra -join ', '); missing: $($missing -join ', ')"
}

function Assert-Value {
    param([string]$Id, $Values, [string]$Name, [string]$Kind, $Expected, [switch]$Path)
    if (-not $Values.Contains($Name)) { Stop-Check $Id "$Name exists" 'the value is missing' }
    $entry = $Values[$Name]
    if ($entry.Kind -cne $Kind) { Stop-Check $Id "$Name is $Kind" "it is $($entry.Kind)" }
    Assert-Equal $Id "$Name ($Kind) is" $Expected $entry.Value -IgnoreCase:$Path
}

function Assert-RustRegistration {
    param([string]$Version, [string]$Id = 'I4.9')
    $dir = $OL.InstallDir
    $uninstaller = Join-Path $dir $OL.UninstallerName
    $install = Get-RegistryValues $OL.InstallKey
    Assert-True 'I4.3' "HKCU\$($OL.InstallKey) exists" ($null -ne $install)
    Assert-ValueSet $Id $OL.InstallKey $install @('InstallLocation', 'KeepShortcuts', 'ShortcutName')
    Assert-Value 'I4.3' $install 'InstallLocation' 'String' $dir -Path
    Assert-Value 'I4.3' $install 'KeepShortcuts' 'String' 'true'
    Assert-Value 'I4.3' $install 'ShortcutName' 'String' 'One Launch'
    $uninstall = Get-RegistryValues $OL.UninstallKey
    Assert-True 'I4.4' "HKCU\$($OL.UninstallKey) exists" ($null -ne $uninstall)
    Assert-ValueSet $Id $OL.UninstallKey $uninstall @('DisplayName', 'UninstallString', 'QuietUninstallString', 'DisplayVersion', 'DisplayIcon', 'Publisher', 'Comments', 'NoModify', 'NoRepair', 'EstimatedSize')
    Assert-Value 'I4.4' $uninstall 'DisplayName' 'String' "One Launch $Version"
    Assert-Value 'I4.5' $uninstall 'UninstallString' 'String' "`"$uninstaller`" /currentuser" -Path
    Assert-Value 'I4.5' $uninstall 'QuietUninstallString' 'String' "`"$uninstaller`" /currentuser /S" -Path
    $first = (Split-CommandLine $uninstall['UninstallString'].Value).Exe
    Assert-True 'I8.2' 'the first quoted string of UninstallString is the uninstaller, and it exists' (($first -ieq $uninstaller) -and (Test-Path -LiteralPath $first -PathType Leaf)) "it is $first"
    Assert-Value 'I4.6' $uninstall 'DisplayVersion' 'String' $Version
    Assert-Value 'I4.6' $uninstall 'DisplayIcon' 'String' "$($OL.Exe),0" -Path
    Assert-Value 'I4.7' $uninstall 'Publisher' 'String' $OL.Publisher
    Assert-Value 'I4.7' $uninstall 'Comments' 'String' $OL.Description
    Write-Pass 'I4.7' 'no HelpLink, URLInfoAbout, URLUpdateInfo or Readme'
    Assert-Value 'I4.8' $uninstall 'NoModify' 'DWord' 1
    Assert-Value 'I4.8' $uninstall 'NoRepair' 'DWord' 1
    $size = $uninstall['EstimatedSize']
    Assert-True 'I4.8' "EstimatedSize is a DWORD above 0 ($($size.Value) KiB)" ($size.Kind -ceq 'DWord' -and [int64]$size.Value -gt 0) "it is $($size.Kind) $($size.Value)"
}

function Read-Shortcut {
    param([string]$Path)
    $shell = New-Object -ComObject WScript.Shell
    try {
        $link = $shell.CreateShortcut($Path)
        $icon = [string]$link.IconLocation
        $comma = $icon.LastIndexOf(',')
        [pscustomobject]@{
            Path        = $Path
            Target      = [string]$link.TargetPath
            Arguments   = [string]$link.Arguments
            IconPath    = if ($comma -ge 0) { $icon.Substring(0, $comma) } else { $icon }
            IconIndex   = if ($comma -ge 0) { $icon.Substring($comma + 1).Trim() } else { '' }
            Description = [string]$link.Description
            Aumid       = Read-LinkAumid $Path
            Sha256      = Get-Sha256 $Path
        }
    } finally {
        [void][Runtime.InteropServices.Marshal]::FinalReleaseComObject($shell)
    }
}

function Read-LinkAumid {
    param([string]$Path)
    $shell = New-Object -ComObject Shell.Application
    try {
        $folder = $shell.Namespace((Split-Path -Parent $Path))
        if ($null -eq $folder) { throw "the shell cannot open the folder of $Path" }
        $item = $folder.ParseName((Split-Path -Leaf $Path))
        if ($null -eq $item) { throw "the shell cannot find $Path" }
        $id = $item.ExtendedProperty('System.AppUserModel.ID')
        if ($null -eq $id -or [string]$id -eq '') { return $null }
        [string]$id
    } finally {
        [void][Runtime.InteropServices.Marshal]::FinalReleaseComObject($shell)
    }
}

function Assert-Shortcut {
    param([string]$Id, [string]$Path)
    Assert-True $Id "the shortcut $Path exists" (Test-Path -LiteralPath $Path -PathType Leaf)
    $link = Read-Shortcut $Path
    Assert-Equal $Id "$(Split-Path -Leaf (Split-Path -Parent $Path))\$($OL.ShortcutFile) target is" $OL.Exe $link.Target -IgnoreCase
    Assert-Equal $Id 'its arguments are' '' $link.Arguments
    Assert-Equal $Id 'its icon file is' $OL.Exe $link.IconPath -IgnoreCase
    Assert-Equal $Id 'its icon index is' '0' $link.IconIndex
    Assert-Equal $Id 'its description is' $OL.Description $link.Description
    Assert-Equal $Id 'its System.AppUserModel.ID is' $OL.Aumid $link.Aumid
    $link
}

function Invoke-Doctor {
    param([int]$Seconds = 180)
    $arguments = '--doctor'
    foreach ($name in 'onelaunch.db-wal', 'onelaunch.db-journal') {
        $journal = Join-Path $OL.DataDir $name
        if ((Test-Path -LiteralPath $journal -PathType Leaf) -and (Get-Item -LiteralPath $journal).Length -gt 0) {
            Stop-Check 'A5' 'the database has no unfinished journal before --doctor runs' "$name still holds $((Get-Item -LiteralPath $journal).Length) bytes after the app quit, so its last writes never reached onelaunch.db"
        }
    }
    $stem = Join-Path $env:RUNNER_TEMP ('doctor-' + [guid]::NewGuid().ToString('N').Substring(0, 8))
    $out = "$stem.out.txt"
    $err = "$stem.err.txt"
    Write-Note "running `"$($OL.Exe)`" $arguments"
    $process = Start-Process -FilePath $OL.Exe -ArgumentList $arguments -RedirectStandardOutput $out -RedirectStandardError $err -NoNewWindow -PassThru
    $null = $process.Handle
    $code = Wait-Exit $process $Seconds 'OneLaunch.exe --doctor'
    $lines = @(if (Test-Path -LiteralPath $out) { Get-Content -LiteralPath $out })
    $errors = @(if (Test-Path -LiteralPath $err) { Get-Content -LiteralPath $err })
    Write-Note "the doctor exited with $code and printed:"
    foreach ($line in $lines) { Write-Host "       $line" }
    foreach ($line in $errors) { Write-Host "       (stderr) $line" }
    [pscustomobject]@{ ExitCode = $code; Lines = $lines }
}

function Assert-DoctorOk {
    param($Report, [string]$Id = 'A5')
    Assert-Equal $Id 'OneLaunch.exe --doctor exits with' 0 $Report.ExitCode
    Assert-True $Id "the doctor reports 'schema version: 5'" ($Report.Lines -ccontains 'schema version: 5') 'no such line'
    Assert-True $Id "the doctor reports 'result: ok'" ($Report.Lines -ccontains 'result: ok') 'no such line'
}

function Get-LogLength {
    param([string]$Path)
    if (Test-Path -LiteralPath $Path -PathType Leaf) { (Get-Item -LiteralPath $Path).Length } else { 0 }
}

function Read-LogFrom {
    param([string]$Path, [int64]$Offset = 0)
    if (-not (Test-Path -LiteralPath $Path -PathType Leaf)) { return '' }
    $stream = [IO.File]::Open($Path, [IO.FileMode]::Open, [IO.FileAccess]::Read, [IO.FileShare]::ReadWrite -bor [IO.FileShare]::Delete)
    try {
        if ($stream.Length -lt $Offset) { $Offset = 0 }
        $null = $stream.Seek($Offset, [IO.SeekOrigin]::Begin)
        $reader = New-Object IO.StreamReader($stream, [Text.Encoding]::UTF8)
        $reader.ReadToEnd()
    } finally {
        $stream.Dispose()
    }
}

function Format-LogLine {
    param([string]$Line)
    if ($Line -match '^\S+\s+(DEBUG|INFO|WARN|ERROR)\s+\[([^\]]*)\]\s?(.*)$') {
        $level = $Matches[1]
        $scope = $Matches[2]
        $message = $Matches[3] -replace '\s[\{\["].*$', ''
        "$level [$scope] $message"
    }
}

Export-ModuleMember -Function * -Variable OL
