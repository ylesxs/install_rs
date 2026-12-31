# Exercise both NSIS layouts with unique test identities. No real uninstaller is invoked.
[CmdletBinding()]
param(
    [Parameter(Mandatory)][string]$Cli,
    [string]$PreviousCli,
    [string]$AppDirectory,
    [string]$OldAppDirectory,
    [string]$Executable = 'Chat.exe',
    [switch]$MoveDirectory,
    [switch]$LaunchOnFinish,
    [switch]$Machine
)
$ErrorActionPreference = 'Stop'
Add-Type -AssemblyName UIAutomationClient,UIAutomationTypes
$Cli = (Resolve-Path -LiteralPath $Cli).Path
if ($PreviousCli) { $PreviousCli = (Resolve-Path -LiteralPath $PreviousCli).Path }
if ($Machine -and (-not [Environment]::Is64BitProcess -or
    -not [Security.Principal.WindowsPrincipal]::new([Security.Principal.WindowsIdentity]::GetCurrent()).IsInRole([Security.Principal.WindowsBuiltInRole]::Administrator))) {
    throw 'Use elevated x64 PowerShell for the optional HKLM fixture.'
}
if ($Executable -ne [IO.Path]::GetFileName($Executable) -or $Executable -notmatch '\.exe$') {
    throw 'Expected the name of the application EXE.'
}
if (-not ('UpgradeUI' -as [type])) {
    Add-Type -TypeDefinition @'
using System;
using System.Text;
using System.Runtime.InteropServices;
public static class UpgradeUI {
    [DllImport("user32.dll")] public static extern IntPtr GetDlgItem(IntPtr w, int id);
    [DllImport("user32.dll")] public static extern bool IsWindowVisible(IntPtr w);
    [DllImport("user32.dll")] public static extern uint GetDpiForWindow(IntPtr w);
    [DllImport("user32.dll")] public static extern IntPtr GetLastActivePopup(IntPtr w);
    [DllImport("user32.dll")] public static extern bool IsWindowEnabled(IntPtr w);
    [DllImport("user32.dll", CharSet=CharSet.Unicode)] public static extern IntPtr FindWindow(string cls, string title);
    [DllImport("user32.dll", CharSet=CharSet.Unicode)] static extern IntPtr SendMessageTimeout(
        IntPtr w, uint msg, UIntPtr size, StringBuilder text, uint flags, uint timeout, out UIntPtr result);
    [DllImport("user32.dll", CharSet=CharSet.Unicode)] static extern IntPtr SendMessageTimeout(
        IntPtr w, uint msg, UIntPtr key, IntPtr data, uint flags, uint timeout, out UIntPtr result);
    [DllImport("user32.dll")] static extern bool PostMessageW(IntPtr w, uint message, IntPtr key, IntPtr data);
    [DllImport("user32.dll")] static extern int GetWindowLongW(IntPtr w, int index);
    [StructLayout(LayoutKind.Sequential)]
    struct Rect { public int left, top, right, bottom; }
    [DllImport("user32.dll")] static extern bool GetWindowRect(IntPtr w, out Rect area);
    public static void CheckDirectoryLayout(IntPtr w) {
        Rect edit, change, start, window;
        if (!GetWindowRect(GetDlgItem(w,108), out edit) || !GetWindowRect(GetDlgItem(w,107), out change) ||
            !GetWindowRect(GetDlgItem(w,103), out start) || !GetWindowRect(w, out window) ||
            edit.right >= change.left || edit.top < change.top || edit.bottom > change.bottom ||
            change.bottom >= start.top || start.bottom >= window.bottom ||
            window.bottom - start.bottom > start.bottom - start.top ||
            Math.Abs(start.left + start.right - window.left - window.right) > 2)
            throw new InvalidOperationException("Expected folder controls above the bottom center action button.");
    }
    [DllImport("user32.dll", CharSet=CharSet.Unicode)] static extern IntPtr SendMessageTimeout(
        IntPtr w, uint msg, UIntPtr key, string data, uint flags, uint timeout, out UIntPtr result);
    public static void Directory(IntPtr w, string path) {
        IntPtr edit = GetDlgItem(w,108);
        UIntPtr result;
        if (!IsWindowVisible(edit) || (GetWindowLongW(edit,-16) & 0x800) != 0 ||
            !IsWindowVisible(GetDlgItem(w,107)) ||
            SendMessageTimeout(edit, 12, UIntPtr.Zero, path, 2, 3000, out result) == IntPtr.Zero ||
            Text(w,108) != path) throw new InvalidOperationException("Cannot edit the update folder");
    }
    public static void Close(IntPtr w) {
        if (w == IntPtr.Zero || !PostMessageW(w, 16, IntPtr.Zero, IntPtr.Zero))
            throw new InvalidOperationException("Could not close test window");
    }
    public static void Click(IntPtr w, int id) {
        IntPtr button = GetDlgItem(w, id);
        if (!IsWindowVisible(button) || !PostMessageW(button, 245, IntPtr.Zero, IntPtr.Zero))
            throw new InvalidOperationException("Cannot click folder picker button");
    }
    public static string Text(IntPtr w, int id) {
        IntPtr c = GetDlgItem(w,id);
        if (!IsWindowVisible(c)) return "";
        var text = new StringBuilder(32768);
        UIntPtr count;
        SendMessageTimeout(c, 13, (UIntPtr)32768, text, 2, 1500, out count);
        return text.ToString();
    }
    public static void Activate(IntPtr w) {
        // Send BN_CLICKED directly so foreground changes do not swallow simulated keystrokes.
        UIntPtr result;
        if (SendMessageTimeout(w, 273, (UIntPtr)103, GetDlgItem(w,103), 2, 10000, out result) == IntPtr.Zero)
            throw new InvalidOperationException("Cannot activate primary button");
    }
}
'@
}

function Wait-UpgradeButton($Process, [string]$Label) {
    $end = [DateTime]::UtcNow.AddSeconds(90)
    do {
        $Process.Refresh()
        if ($Process.HasExited) { throw "Unexpected exit with code $($Process.ExitCode)" }
        $window = $Process.MainWindowHandle
        $actual = [UpgradeUI]::Text($window, 103)
        if ($actual -eq $Label) { return $window }
        if ($actual -in 'Back','Retry','Update','Install','Finish') { throw "Expected '$Label', found '$actual'." }
        Start-Sleep -Milliseconds 60
    } while ([DateTime]::UtcNow -lt $end)
    throw "Expected '$Label', found '$actual' in '$($Process.MainWindowTitle)'"
}

function Complete-UpgradeWizard($Process, [string]$FixtureDirectory) {
    $window = Wait-UpgradeButton $Process 'Finish'
    $dpi = [UpgradeUI]::GetDpiForWindow($window)
    if ($FixtureDirectory) {
        $log = Join-Path $FixtureDirectory 'finish-launch.txt'
        Start-Sleep -Milliseconds 300
        if (Test-Path -LiteralPath $log) { throw 'Application started before Finish.' }
        if ([UpgradeUI]::FindWindow('InstallRsWizard', $product) -ne $window) {
            throw 'Could not identify the test wizard before Finish.'
        }
    }
    [UpgradeUI]::Activate($window)
    if (-not $Process.WaitForExit(15000)) {
        $popup = [UpgradeUI]::GetLastActivePopup($window)
        throw "Wizard $($Process.Id) timed out. Window $window popup $popup enabled $([UpgradeUI]::IsWindowEnabled($window))"
    }
    if ($Process.ExitCode) { throw "Wizard exited with $($Process.ExitCode)" }
    if ($FixtureDirectory) {
        if ($LaunchOnFinish) {
            $end = [DateTime]::UtcNow.AddSeconds(10)
            while (-not (Test-Path -LiteralPath $log) -and [DateTime]::UtcNow -lt $end) {
                Start-Sleep -Milliseconds 60
            }
        }
        Start-Sleep -Milliseconds 350
        if ($LaunchOnFinish) {
            $expected = "$FixtureDirectory\$Executable|$FixtureDirectory|closed" + [Environment]::NewLine
            if (-not (Test-Path -LiteralPath $log) -or [IO.File]::ReadAllText($log) -ne $expected) {
                throw "Expected one application launch from $FixtureDirectory after the wizard closed."
            }
            Remove-Item -LiteralPath $log
            Write-Host "PASS wizard closed before launching the fixture once from $FixtureDirectory"
        } elseif (Test-Path -LiteralPath $log) {
            throw 'Unexpected launch with the default configuration.'
        }
    }
    return $dpi
}

function Confirm-UpdateFolder($Process, $Current, $Destination, [switch]$PickParent) {
    $window = Wait-UpgradeButton $Process 'Update'
    [UpgradeUI]::CheckDirectoryLayout($window)
    if ([UpgradeUI]::Text($window,107) -ne ('Change' + [char]0x2026)) { throw 'Missing Change folder button.' }
    if ([UpgradeUI]::Text($window,108) -ne $Current) { throw "Wrong default location. Expected $Current" }
    if ($Current -ne $Destination) {
        # A nonempty unrelated location must be rejected before asking the application to exit.
        [UpgradeUI]::Directory($window, $work)
        [UpgradeUI]::Activate($window)
        $end = [DateTime]::UtcNow.AddSeconds(10)
        do {
            Start-Sleep -Milliseconds 80
            $popup = [UpgradeUI]::GetLastActivePopup($window)
            if ($popup -ne $window -and [UpgradeUI]::IsWindowVisible($popup)) { break }
        } while ([DateTime]::UtcNow -lt $end)
        $actual = [UpgradeUI]::Text($window,108)
        if ($popup -eq $window -or $actual -ne $work) {
            throw "Invalid folder not preserved. Expected '$work', got '$actual'. Popup $popup, window $window."
        }
        [UpgradeUI]::Close($popup)
        while (-not [UpgradeUI]::IsWindowEnabled($window) -and [DateTime]::UtcNow -lt $end) {
            Start-Sleep -Milliseconds 60
        }
        if (-not [UpgradeUI]::IsWindowEnabled($window)) { throw 'Folder warning still open.' }
    }
    if ($PickParent) {
        # Start the real Windows folder picker in a nonempty parent. Confirming it
        # should fill in the app subfolder without writing files or starting setup.
        [UpgradeUI]::Directory($window, (Split-Path -Parent $Destination))
        [UpgradeUI]::Click($window, 107)
        $end = [DateTime]::UtcNow.AddSeconds(15)
        do {
            Start-Sleep -Milliseconds 80
            $picker = [UpgradeUI]::GetLastActivePopup($window)
            $ok = [UpgradeUI]::GetDlgItem($picker, 1)
        } until (($picker -ne $window -and [UpgradeUI]::IsWindowVisible($ok) -and
            [UpgradeUI]::IsWindowEnabled($ok)) -or [DateTime]::UtcNow -ge $end)
        if ($picker -eq $window -or [DateTime]::UtcNow -ge $end) { throw 'Folder picker did not open.' }
        [UpgradeUI]::Click($picker, 1)
        do {
            Start-Sleep -Milliseconds 80
        } until (([UpgradeUI]::IsWindowEnabled($window) -and [UpgradeUI]::Text($window,108) -eq $Destination) -or
            [DateTime]::UtcNow -ge $end)
        if ([UpgradeUI]::Text($window,108) -ne $Destination -or (Test-Path -LiteralPath $Destination)) {
            throw 'Expected the proposed app subfolder before confirming the update.'
        }
        Write-Output 'PASS folder picker proposed a dedicated application directory'
    } else {
        [UpgradeUI]::Directory($window, $Destination)
    }
    [UpgradeUI]::Activate($window)
}

function Confirm-ManualExitWarning($Window, $Product) {
    $end = [DateTime]::UtcNow.AddSeconds(10)
    do {
        Start-Sleep -Milliseconds 100
        $popup = [UpgradeUI]::GetLastActivePopup($Window)
        if ($popup -ne $Window -and [UpgradeUI]::IsWindowVisible($popup)) {
            $dialog = [Windows.Automation.AutomationElement]::FromHandle($popup)
            $controls = $dialog.FindAll([Windows.Automation.TreeScope]::Descendants, [Windows.Automation.Condition]::TrueCondition)
            $message = ($controls | ForEach-Object { $_.Current.Name }) -join ' '
            if ($message.Contains($Product) -and $message -match 'manually.*system tray.*Retry') {
                [UpgradeUI]::Close($popup)
                while (-not [UpgradeUI]::IsWindowEnabled($Window) -and [DateTime]::UtcNow -lt $end) {
                    Start-Sleep -Milliseconds 60
                }
                if ([UpgradeUI]::IsWindowEnabled($Window)) { return }
            }
        }
    } while ([DateTime]::UtcNow -lt $end)
    throw "Expected the manual exit warning, found '$message'."
}

# A disposable, hidden Electron-style top-level window. It can veto the first WM_CLOSE.
# Only this generated fixture is run. Never start a supplied application or the installed client.
function New-TrayFixture($Output, $Architecture, [guid]$Id) {
    $code = "$work\Tray-$Architecture.cs"
    [IO.File]::WriteAllText($code, @"
using System;
using System.IO;
using System.Diagnostics;
using System.Windows.Forms;
using System.Runtime.InteropServices;
class Tray {
    delegate IntPtr Proc(IntPtr hwnd, uint msg, IntPtr w, IntPtr l);
    [StructLayout(LayoutKind.Sequential, CharSet=CharSet.Unicode)]
    struct WindowClass {
        public uint style; public Proc proc; public int clsExtra, wndExtra;
        public IntPtr instance, icon, cursor, brush; public string menu, name;
    }
    [DllImport("user32.dll",CharSet=CharSet.Unicode)] static extern ushort RegisterClass(ref WindowClass wc);
    [DllImport("user32.dll",CharSet=CharSet.Unicode)] static extern IntPtr FindWindow(string cls, string title);
    [DllImport("user32.dll",CharSet=CharSet.Unicode)] static extern IntPtr CreateWindowEx(uint ex,
        string cls, string title, uint style, int x, int y, int width, int height,
        IntPtr parent, IntPtr menu, IntPtr instance, IntPtr data);
    [DllImport("user32.dll",CharSet=CharSet.Unicode)] static extern IntPtr DefWindowProc(IntPtr hwnd, uint msg, IntPtr w, IntPtr l);
    static bool refuse;
    static IntPtr OnMessage(IntPtr hwnd, uint msg, IntPtr w, IntPtr l) {
        if (msg == 16 && refuse) {
            refuse = false;
            File.WriteAllText(Path.Combine(AppDomain.CurrentDomain.BaseDirectory, "refused.txt"), "WM_CLOSE");
            return IntPtr.Zero;
        }
        if (msg == 2) Application.ExitThread();
        return DefWindowProc(hwnd, msg, w, l);
    }
    static int Main(string[] args) {
        if (args.Length == 0) {
            bool closed = FindWindow("InstallRsWizard", "Upgrade Test $Id") == IntPtr.Zero;
            File.AppendAllText(Path.Combine(Application.StartupPath, "finish-launch.txt"),
                Application.ExecutablePath + "|" + Environment.CurrentDirectory + "|" +
                (closed ? "closed" : "open") + Environment.NewLine);
            return 0;
        }
        refuse = args[0] == "--refuse";
        var wc = new WindowClass { name="Chrome_WidgetWin_1", proc=OnMessage,
            instance=Marshal.GetHINSTANCE(typeof(Tray).Module) };
        if (RegisterClass(ref wc) == 0) return 1;
        if (CreateWindowEx(0, wc.name, "InstallRsFixture-" + Process.GetCurrentProcess().Id, 0, 0, 0, 0, 0,
            IntPtr.Zero, IntPtr.Zero, wc.instance, IntPtr.Zero) == IntPtr.Zero) return 2;
        Application.Run();
        GC.KeepAlive(wc);
        return 0;
    }
}
"@)
    & "$env:WINDIR\Microsoft.NET\Framework\v4.0.30319\csc.exe" /nologo /target:winexe "/platform:$Architecture" /reference:System.Windows.Forms.dll "/out:$Output" $code
    if ($LASTEXITCODE) { throw 'Failed to compile the temporary tray fixture.' }
}

function Start-TrayFixture($File, [switch]$Refuse) {
    $options = @{ FilePath = $File; WindowStyle = 'Hidden'; PassThru = $true; ArgumentList = '--tray' }
    if ($Refuse) { $options.ArgumentList = '--refuse' }
    $process = Start-Process @options
    $end = [DateTime]::UtcNow.AddSeconds(10)
    do {
        if ($process.HasExited) { throw "Fixture exited with code $($process.ExitCode)" }
        $window = [UpgradeUI]::FindWindow('Chrome_WidgetWin_1', "InstallRsFixture-$($process.Id)")
        if ($window -ne [IntPtr]::Zero) { return $process }
        Start-Sleep -Milliseconds 60
    } while ([DateTime]::UtcNow -lt $end)
    throw 'Tray window did not appear.'
}

function Close-TrayFixture($Process, [switch]$Cleanup) {
    if ($Process -and -not $Process.HasExited) {
        $window = [UpgradeUI]::FindWindow('Chrome_WidgetWin_1', "InstallRsFixture-$($Process.Id)")
        [UpgradeUI]::Close($window)
        # An earlier assertion may have failed before the fixture vetoed its first WM_CLOSE.
        if ($Cleanup -and -not $Process.WaitForExit(800)) { [UpgradeUI]::Close($window) }
        if (-not $Process.WaitForExit(3000)) { throw 'Test app did not close.' }
    }
}

$hive = if ($Machine) { 'HKLM:' } else { 'HKCU:' }
$work = Join-Path (Split-Path $PSScriptRoot) ('target\upgrade-' + [guid]::NewGuid().ToString('N'))
$null = New-Item -ItemType Directory -Path $work
Write-Output "Test files: $work"
foreach ($arch in 'x86','x64') {
    $guid = [guid]::NewGuid().ToString()
    $product = "Upgrade Test $guid"
    $root = Join-Path $work "Previous $arch"
    $original = $root
    $source = Join-Path $work "Payload $arch"
    $legacy = "$hive\Software\$guid"
    $key = "$hive\Software\Microsoft\Windows\CurrentVersion\Uninstall\$guid"
    if ((Test-Path -LiteralPath $key) -or (Test-Path -LiteralPath $legacy)) { throw 'Fixture key collision.' }
    $generated = $arch -eq 'x86' -or -not $AppDirectory
    if (-not $generated) {
        $source = (Resolve-Path -LiteralPath $AppDirectory).Path
    } else {
        $null = New-Item -ItemType Directory -Path "$source\resources"
        New-TrayFixture "$source\$Executable" $arch $guid
        [IO.File]::WriteAllText("$source\resources\app.asar", "new-$arch")
    }
    if ($OldAppDirectory -and $arch -eq 'x64') {
        Copy-Item -LiteralPath $OldAppDirectory -Destination $root -Recurse
    } else {
        $null = New-Item -ItemType Directory -Path "$root\resources"
        if ($arch -eq 'x86') {
            Copy-Item -LiteralPath "$source\$Executable" -Destination "$root\$Executable"
        } else {
            [IO.File]::WriteAllText("$root\$Executable", 'old')
        }
        [IO.File]::WriteAllText("$root\resources\app.asar", 'old')
    }
    $mode = if ($Machine) { '/allusers' } else { '/currentuser' }
    $uninstaller = if ($arch -eq 'x64') { "$root\uninst.exe" } else { "$root\Uninstall $Executable" }
    $command = if ($arch -eq 'x64') { $uninstaller } else { '"' + $uninstaller + '" ' + $mode }
    [IO.File]::WriteAllText($uninstaller, 'fixture')
    [IO.File]::WriteAllText("$root\resources\user.txt", 'keep')
    $config = "$work\$arch.conf"
    $settings = @("product_name=$product","app_guid=$guid","app_exe=$Executable",
        "default_install_path=$work\Fresh $arch",'product_version=2.0.0','upgrade=electron-nsis','language=en-US')
    $currentSettings = $settings + 'compression=zstd'
    if ($LaunchOnFinish -and $generated) { $currentSettings += 'launch_on_finish=true' }
    [IO.File]::WriteAllLines($config, $currentSettings)
    $setup = "$work\$arch.exe"
    & $Cli --resources $source --config $config --arch $arch --output $setup
    if ($LASTEXITCODE) { throw 'Could not build fixture.' }
    $firstSetup = $setup
    $firstSource = $source
    if ($PreviousCli) {
        # Optionally migrate NSIS to the previous zlib release first, then upgrade its receipt.
        if ($OldAppDirectory -and $arch -eq 'x64') {
            $firstSource = (Resolve-Path -LiteralPath $OldAppDirectory).Path
        }
        $firstSetup = "$work\$arch-zlib.exe"
        [IO.File]::WriteAllLines("$work\$arch-zlib.conf", $settings)
        & $PreviousCli --resources $firstSource --config "$work\$arch-zlib.conf" --arch $arch --output $firstSetup
        if ($LASTEXITCODE) { throw 'Could not build zlib fixture.' }
    }
    $oldHash = (Get-FileHash -LiteralPath "$root\$Executable").Hash
    $wizard = $null
    $legacyMenu = $null
    $app = $other = $held = $null
    try {
        $null = New-Item -Path $legacy
        Set-ItemProperty -LiteralPath $legacy -Name InstallLocation -Value $root
        $null = New-Item -Path $key
        Set-ItemProperty -LiteralPath $key -Name DisplayName -Value $product
        Set-ItemProperty -LiteralPath $key -Name UninstallString -Value $command
        Set-ItemProperty -LiteralPath $key -Name QuietUninstallString -Value "$command /S"
        if ($MoveDirectory -and -not $Machine) {
            $menuPath = Join-Path ([Environment]::GetFolderPath('Programs')) "$product.lnk"
            if (Test-Path -LiteralPath $menuPath) { throw 'Test shortcut collision.' }
            $shell = New-Object -ComObject WScript.Shell
            $link = $shell.CreateShortcut($menuPath)
            $link.TargetPath = "$root\$Executable"
            $link.WorkingDirectory = $root
            $link.Save()
            $legacyMenu = $menuPath
        }
        if ($arch -eq 'x86') {
            $other = Start-TrayFixture "$source\$Executable"
        }
        foreach ($pass in 1,2) {
            $destination = $root
            $confirm = $pass -eq 2 -or -not $PreviousCli
            if ($MoveDirectory -and $confirm) {
                if ($pass -eq 1) {
                    $destination = Join-Path $work "Moved $arch"
                    $null = New-Item -ItemType Directory -Path $destination
                } else {
                    $destination = Join-Path ([IO.Path]::GetTempPath()) "InstallRs-Moved-$guid"
                    if (Test-Path -LiteralPath $destination) { throw 'Test destination collision.' }
                }
            }
            if ($arch -eq 'x86') {
                $app = Start-TrayFixture "$root\$Executable" -Refuse:($pass -eq 1)
            } elseif ($pass -eq 1) {
                $held = [IO.File]::Open("$root\resources\app.asar",'Open','Read','None')
            }
            $currentSetup = if ($pass -eq 1) { $firstSetup } else { $setup }
            $currentSource = if ($pass -eq 1) { $firstSource } else { $source }
            $wizard = Start-Process -FilePath $currentSetup -PassThru
            if ($confirm) { Confirm-UpdateFolder $wizard $root $destination }
            if ($pass -eq 1) {
                $window = Wait-UpgradeButton $wizard 'Retry'
                Confirm-ManualExitWarning $window $product
                if ([UpgradeUI]::IsWindowVisible([UpgradeUI]::GetDlgItem($window,108)) -or
                    [UpgradeUI]::IsWindowVisible([UpgradeUI]::GetDlgItem($window,107))) { throw 'Upgrade offered a directory change.' }
                if ((Get-FileHash -LiteralPath "$root\$Executable").Hash -ne $oldHash -or
                    (Get-ItemProperty -LiteralPath $key).UninstallString -ne $command -or
                    -not (Test-Path -LiteralPath $uninstaller) -or
                    (Get-ChildItem -LiteralPath $work -Filter '.install-rs-*' -Force)) { throw 'Failed rollback.' }
                if ($arch -eq 'x86') {
                    if ($app.HasExited -or $other.HasExited -or -not (Test-Path -LiteralPath "$root\refused.txt")) {
                        throw 'Expected only the installed process to receive and veto WM_CLOSE.'
                    }
                    Close-TrayFixture $app
                    $app = Start-TrayFixture "$root\$Executable"
                    Write-Output 'PASS vetoed automatic close, manual exit warning and same-name isolation'
                } else {
                    $held.Dispose()
                    $held = $null
                    Write-Output 'PASS locked app.asar, rollback and manual exit warning'
                }
                [UpgradeUI]::Activate($window)
            }
            $probe = if ($generated -and $confirm) { $destination }
            $dpi = Complete-UpgradeWizard $wizard $probe
            if ($root -ne $destination) {
                if ((Test-Path -LiteralPath "$root\$Executable") -or (Test-Path -LiteralPath "$root\Uinstall.exe") -or
                    (Test-Path -LiteralPath "$root\InstallRs.id") -or (Test-Path -LiteralPath "$root\InstallRs.receipt") -or
                    (Get-ItemProperty -LiteralPath $legacy).InstallLocation -ne $destination -or
                    [IO.File]::ReadAllText("$original\resources\user.txt") -ne 'keep') { throw 'Invalid relocation.' }
                if ($legacyMenu -and $shell.CreateShortcut($legacyMenu).TargetPath -ne "$destination\$Executable") {
                    throw 'Legacy menu did not follow the new application path.'
                }
                Write-Output "PASS updated location from $root to $destination"
                $root = $destination
            }
            if ($arch -eq 'x86' -and (-not $app.HasExited -or $app.ExitCode -ne 0 -or $other.HasExited)) {
                throw 'Expected only the installed application to exit gracefully.'
            }
            $entry = Get-ItemProperty -LiteralPath $key
            if ($entry.DisplayVersion -ne '2.0.0' -or $entry.InstallLocation -ne $root -or
                $entry.QuietUninstallString -or $entry.UninstallString -ne ('"' + $root + '\Uinstall.exe" --uninstall') -or
                (Test-Path -LiteralPath $uninstaller)) { throw 'Incorrect registration.' }
            foreach ($file in (Get-ChildItem -LiteralPath $currentSource -File -Recurse)) {
                $relative = $file.FullName.Substring($currentSource.Length + 1)
                if ((Get-FileHash -LiteralPath "$root\$relative").Hash -ne (Get-FileHash -LiteralPath $file.FullName).Hash) {
                    throw "Payload mismatch $relative"
                }
            }
            if ($pass -eq 2 -and $firstSource -ne $source) {
                foreach ($file in (Get-ChildItem -LiteralPath $firstSource -File -Recurse)) {
                    $relative = $file.FullName.Substring($firstSource.Length + 1)
                    if (-not (Test-Path -LiteralPath "$source\$relative") -and (Test-Path -LiteralPath "$root\$relative")) {
                        throw "Obsolete InstallRs payload still present: $relative"
                    }
                }
            }
            if ($pass -eq 2 -and $id -ne $entry.InstallRsId) { throw 'Installation ID changed.' }
            $id = $entry.InstallRsId
            Write-Output "PASS $hive $arch update $pass at $dpi DPI and all payload hashes"
        }
        $launcher = Start-Process -FilePath "$root\Uinstall.exe" -PassThru
        if (-not $launcher.WaitForExit(10000) -or $launcher.ExitCode) { throw 'Could not start uninstall.' }
        $wizard = Get-Process -Name "InstallRs-Uninstall-$id-*"
        $window = Wait-UpgradeButton $wizard 'Uninstall'
        [UpgradeUI]::Activate($window)
        $null = Complete-UpgradeWizard $wizard
        if ((Test-Path -LiteralPath $key) -or (Get-ItemProperty -LiteralPath $legacy).InstallLocation -or
            (Test-Path -LiteralPath "$root\$Executable") -or (Test-Path -LiteralPath "$root\Uinstall.exe") -or
            [IO.File]::ReadAllText("$original\resources\user.txt") -ne 'keep' -or
            ($legacyMenu -and (Test-Path -LiteralPath $legacyMenu)) -or
            (Get-ChildItem -LiteralPath $work -Filter '.install-rs-*' -Force)) { throw 'Cleanup check failed.' }
        Write-Output "PASS $arch uninstall and user file preservation"
        if (-not $Machine -and $generated) {
            $wizard = Start-Process -FilePath $setup -PassThru
            $window = Wait-UpgradeButton $wizard 'Install'
            [UpgradeUI]::CheckDirectoryLayout($window)
            [UpgradeUI]::Activate($window)
            $null = Complete-UpgradeWizard $wizard "$work\Fresh $arch\$product"
            $entry = Get-ItemProperty -LiteralPath $key
            $menu = Join-Path ([Environment]::GetFolderPath('Programs')) "$product.lnk"
            if (-not (Test-Path -LiteralPath $menu) -or $entry.InstallLocation -ne "$work\Fresh $arch\$product") {
                throw 'Fresh setup is missing its Start menu entry or default directory.'
            }
            $fresh = $entry.InstallLocation
            if ($MoveDirectory) {
                $wizard = Start-Process -FilePath $setup -PassThru
                $parent = "$work\Custom $arch"
                $null = New-Item -ItemType Directory -Path $parent
                [IO.File]::WriteAllText("$parent\keep.txt", 'keep')
                $new = Join-Path $parent $product
                Confirm-UpdateFolder $wizard $fresh $new -PickParent
                $null = Complete-UpgradeWizard $wizard $new
                if ((Test-Path -LiteralPath $fresh) -or $shell.CreateShortcut($menu).TargetPath -ne "$new\Uinstall.exe" -or
                    [IO.File]::ReadAllText("$parent\keep.txt") -ne 'keep') {
                    throw 'Fresh InstallRs menu relocation failed.'
                }
                $fresh = $new
            }
            # Reproduce launching the uninstaller from inside the folder it removes.
            $launcher = Start-Process -FilePath "$fresh\Uinstall.exe" -WorkingDirectory $fresh -PassThru
            if (-not $launcher.WaitForExit(10000) -or $launcher.ExitCode) { throw 'Fresh uninstall failed.' }
            $wizard = Get-Process -Name "InstallRs-Uninstall-$($entry.InstallRsId)-*"
            $window = Wait-UpgradeButton $wizard 'Uninstall'
            [UpgradeUI]::Activate($window)
            $null = Complete-UpgradeWizard $wizard
            if ((Test-Path -LiteralPath $menu) -or (Test-Path -LiteralPath $key) -or
                (Test-Path -LiteralPath $fresh)) { throw 'Fresh cleanup failed.' }
            Write-Output 'PASS fresh install, Start menu and uninstall from the installation folder'
        }
    } finally {
        if ($held) { $held.Dispose() }
        if ($legacyMenu -and (Test-Path -LiteralPath $legacyMenu) -and
            $shell.CreateShortcut($legacyMenu).TargetPath -in @("$original\$Executable","$root\$Executable","$destination\$Executable")) {
            Remove-Item -LiteralPath $legacyMenu
        }
        Close-TrayFixture $app -Cleanup
        Close-TrayFixture $other -Cleanup
        if ($wizard -and -not $wizard.HasExited) { $null = $wizard.CloseMainWindow() }
        if ((Test-Path -LiteralPath $key) -and (Get-ItemProperty -LiteralPath $key).DisplayName -eq $product) {
            Remove-Item -LiteralPath $key
        }
        if ((Test-Path -LiteralPath $legacy) -and (Get-ItemProperty -LiteralPath $legacy).InstallLocation -in @($null,$root,$destination)) {
            Remove-Item -LiteralPath $legacy
        }
    }
}
