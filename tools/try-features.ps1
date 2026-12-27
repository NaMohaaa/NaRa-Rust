<#
  Updates NaRa, downloads apps with it one by one and as a pack, force uninstalls sample apps, one by one and several at once, and reads the diary, by clicking through its windows like a user would. Meant for throwaway
  machines (see .github/workflows/build.yml): it stands in for GitHub on this machine, installs a certificate and removes programs.
#>
param([Parameter(Mandatory)][string]$Setup, [Parameter(Mandatory)][string]$NextSetup, [string]$Previous, [string]$Out = 'features')
$ErrorActionPreference = 'Stop'
if (-not $env:CI) { throw 'This is for throwaway machines only.' }
. "$PSScriptRoot\trial.ps1"

$next = [regex]::Match($NextSetup, 'NaRa-Rust-Setup-(.+)\.exe$').Groups[1].Value
$ct = [System.Windows.Automation.ControlType]
$ae = [System.Windows.Automation.AutomationElement]

# ---- Clicking ------------------------------------------------------------------------------------

# Menus are windows of their own, so everything that belongs to NaRa is searched. A trailing * matches the rest.
function Find-Element([string]$name, $type) {
    $ids = @(Get-Process 'NaRa Rust' -ErrorAction SilentlyContinue | ForEach-Object Id)
    foreach ($id in $ids) {
        $own = New-Object System.Windows.Automation.PropertyCondition $ae::ProcessIdProperty, $id
        $kind = New-Object System.Windows.Automation.PropertyCondition $ae::ControlTypeProperty, $type
        foreach ($window in $ae::RootElement.FindAll('Children', $own)) {
            foreach ($e in $window.FindAll('Descendants', $kind)) { if ($e.Current.Name -like $name) { return $e } }
        }
    }
}
function Wait-Element([string]$name, $type, [int]$seconds = 20) {
    $script:element = $null
    [void](Wait-Until { $script:element = try { Find-Element $name $type } catch { $null }; $script:element } $seconds)
    $script:element
}
function Invoke-Element([string]$name, $type = $ct::Button, [int]$seconds = 20) {
    $e = Wait-Element $name $type $seconds
    Check "press '$name'" ($null -ne $e)
    if (-not $e) { Save-Screen ('missing-' + ($name -replace '\W', '')); throw "'$name' is not there" }
    $e.GetCurrentPattern([System.Windows.Automation.InvokePattern]::Pattern).Invoke()
}
function Test-Text([string]$text, [int]$seconds = 20) { $null -ne (Wait-Element $text $ct::Text $seconds) }

# ---- Update --------------------------------------------------------------------------------------

function Get-AppVersion { (Get-Item $exe).VersionInfo.ProductVersion -replace '\+.*' }
function Get-Settings { Get-Content (Join-Path $data 'settings.json') -Raw -Encoding UTF8 | ConvertFrom-Json }

# Not everybody's desktop folder has a name in Latin letters. This one is in Arabic.
Set-Desktop (Join-Path $env:USERPROFILE (-join [char[]](0x633, 0x637, 0x62D, 0x20, 0x627, 0x644, 0x645, 0x643, 0x62A, 0x628)))

Clear-Way
# What everybody has now becomes this version, the way its own update does it.
if ($Previous) {
    Invoke-Setup 'previous' $Previous
    Start-Process $exe
    Check 'the published version runs' (Wait-Until { (Read-Log) -match 'Scan .*total [1-9]' } 90) (Get-AppVersion)
    $starts = @((Read-Log) -match 'Rust [\d.]+ started').Count
    $p = Start-Process $Setup "/SILENT /SUPPRESSMSGBOXES /NORESTART /UPDATE=1 `"/DIR=$app`"" -PassThru; $null = $p.Handle
    Check 'it can be updated to this one' ($p.WaitForExit(120000) -and $p.ExitCode -eq 0) "exit $($p.ExitCode)"
    Check 'which opens by itself' (Wait-Until { @((Read-Log) -match 'Rust [\d.]+ started').Count -gt $starts } 60)
    Check 'and is complete' ((Get-AppVersion) -eq [regex]::Match($Setup, 'NaRa-Rust-Setup-(.+)\.exe$').Groups[1].Value -and -not (Test-Path (Join-Path $app 'nara-rust-previous'))) (Get-AppVersion)
    Check 'the shortcuts lead to it' ((Test-Path $startMenu) -and (Test-Path $desktop))
    Save-Screen 'from-previous'
    Clear-Way
}
Invoke-Setup 'install'
$first = Get-AppVersion
Start-Process $exe
Check 'finds apps' (Wait-Until { (Read-Log) -match 'Scan .*total [1-9]' } 90)
Remove-Item $desktop # an update must respect that

function Test-Update {

# GitHub, as far as this machine is concerned.
$hosts = "$env:SystemRoot\System32\drivers\etc\hosts"
$before = [IO.File]::ReadAllText($hosts)
$certificate = New-SelfSignedCertificate -DnsName 'api.github.com', 'github.com' -CertStoreLocation Cert:\LocalMachine\My
$store = New-Object System.Security.Cryptography.X509Certificates.X509Store 'Root', 'LocalMachine'
$store.Open('ReadWrite'); $store.Add($certificate); $store.Close()
netsh http add sslcert ipport=0.0.0.0:443 "certhash=$($certificate.Thumbprint)" 'appid={6E7B1C52-3B0E-4C57-9D0B-2F0A6C1E9A42}' | Out-Null
$served = Join-Path $env:TEMP 'served.exe'; Copy-Item $NextSetup $served
$address = "https://github.com/NaMohaaa/NaRa-Rust/releases/download/v$next/NaRa-Rust-Setup-$next.exe"
$release = @{
    tag_name = "v$next"; draft = $false; prerelease = $false; body = "- **Something new.** Only for this trial`n`n## Install`n`nNot for this window"
    assets = @(@{ name = "NaRa-Rust-Setup-$next.exe"; browser_download_url = $address; size = (Get-Item $served).Length; digest = 'sha256:' + (Get-FileHash $served).Hash.ToLower() })
} | ConvertTo-Json -Depth 5
$server = Start-Job -ArgumentList $release, $served {
    param($release, $served)
    $listener = New-Object System.Net.HttpListener
    $listener.Prefixes.Add('https://api.github.com:443/'); $listener.Prefixes.Add('https://github.com:443/'); $listener.Start()
    while ($true) {
        $context = $listener.GetContext()
        "$($context.Request.Url) $($context.Request.UserAgent)"
        $bytes = if ($context.Request.Url.AbsolutePath -like '*.exe') { [IO.File]::ReadAllBytes($served) } else { [Text.Encoding]::UTF8.GetBytes($release) }
        try { $context.Response.ContentLength64 = $bytes.Length; $context.Response.OutputStream.Write($bytes, 0, $bytes.Length); $context.Response.Close() } catch { "$_" }
    }
}
try {
    [IO.File]::AppendAllText($hosts, "`r`n127.0.0.1 api.github.com`r`n127.0.0.1 github.com`r`n"); ipconfig /flushdns | Out-Null
    Start-Sleep 3

    Clear-Way; Start-Process $exe '--settings'; Start-Sleep 3
    Invoke-Element 'Check for updates now'
    Check 'NaRa asks for the new version by itself' (Test-Text 'Update NaRa to go on using it*')
    Check 'and offers no way around it' ($null -eq (Find-Element 'Later' $ct::Button) -and $null -ne (Find-Element 'Quit NaRa' $ct::Button))
    Save-Screen 'update-1-found'

    # As the desktop NaRa lies behind the other windows, where nobody would see the question.
    Set-Setting @{ desktopMode = 'Replace' }
    Start-Process $exe
    Check 'the desktop asks for it too' (Test-Text 'Update NaRa to go on using it*')
    $other = Start-Process notepad -PassThru -WindowStyle Maximized; Start-Sleep 3
    Start-Process $exe '--search'
    Check 'a message says why there is no quick search' (Wait-Until { (Read-Log) -match "Announcing $next next to the clock" } 20)
    Start-Sleep 1; Save-Screen 'update-1-desktop'
    Check 'which stays away' ($null -eq (Find-Element 'Open an app' $ct::Edit) -and $null -eq (Find-Element 'Open an app' $ct::ComboBox))
    $focus = try { $ae::FocusedElement.Current.ProcessId } catch { 0 }
    Check 'and the keyboard does not go to a window that nobody sees' ($focus -notin @(Get-Process 'NaRa Rust' | ForEach-Object Id)) "process $focus"
    Stop-Process $other -ErrorAction SilentlyContinue
    Set-Setting @{ desktopMode = 'Supplement' }
    Start-Process $exe
    Check 'the next start asks again' (Test-Text 'Update NaRa to go on using it*')

    # First with something in the way of a file, so that the setup fails in the middle: this must end with the old version, not with none.
    $blocker = Start-Job -ArgumentList $app { param($app)
        $file = Join-Path $app 'Microsoft.Management.Deployment.winmd'; $aside = Join-Path $app 'nara-rust-previous'
        $firstFile = Join-Path $aside (Get-Content (Join-Path $app 'nara-files.txt') -TotalCount 1)
        'ready'
        while (-not (Test-Path "$aside\nara-files.txt")) { Start-Sleep -Milliseconds 5 }
        New-Item -ItemType Directory $file | Out-Null; Set-Content "$file\in-the-way" ''
        'blocked'
        while (Test-Path $firstFile) { Start-Sleep -Milliseconds 20 } # until the old version starts to come back
        # The setup may be quicker and clear the emptied folder away itself.
        Remove-Item $file -Recurse -Force -ErrorAction SilentlyContinue
        'free again'
    }
    [void](Wait-Until { (Receive-Job $blocker -Keep) -contains 'ready' } 30)
    $starts = @((Read-Log) -match 'Rust [\d.]+ started').Count
    Check 'the window says what is new' (Test-Text '*Something new*')
    Invoke-Element 'Update now'
    Check 'a failed update brings the old version back' (Wait-Until { @((Read-Log) -match 'Rust [\d.]+ started').Count -gt $starts } 120) ((Receive-Job $blocker -Keep) -join ', ')
    Check 'and it is the old one' ((Get-AppVersion) -eq $first) (Get-AppVersion)
    Check 'with nothing left lying around' (-not (Test-Path (Join-Path $app 'nara-rust-previous')))
    Check 'and NaRa says so' (Test-Text "The update didn't finish*")
    Check 'it can be used without the update that failed' ($null -ne (Wait-Element "Update to $next" $ct::Button) -and -not (Find-Element 'Update now' $ct::Button))
    Save-Screen 'update-3-failed'

    $starts = @((Read-Log) -match 'Rust [\d.]+ started').Count
    Invoke-Element "Update to $next"
    Invoke-Element 'Update now'
    Check 'the update installs and opens NaRa again' (Wait-Until { @((Read-Log) -match 'Rust [\d.]+ started').Count -gt $starts } 120)
    Check 'it says that it was updated' (Test-Text "NaRa was updated to version $next*")
    Save-Screen 'update-4-done'
    Check 'the new version is there' ((Get-AppVersion) -eq $next) (Get-AppVersion)
    Check 'the old one is gone' (-not (Test-Path (Join-Path $app 'nara-rust-previous')))
    Check 'the desktop shortcut stays away' (-not (Test-Path $desktop))
    Check 'settings survive' ((Get-Settings).firstRunDone -eq $true)
    Check 'nothing is offered any more' ($null -eq (Find-Element 'Update to *' $ct::Button))
}
finally {
    [IO.File]::WriteAllText($hosts, $before); ipconfig /flushdns | Out-Null
    Receive-Job $server | Select-Object -Unique; Stop-Job $server
    netsh http delete sslcert ipport=0.0.0.0:443 | Out-Null
}

}

# ---- Force uninstall -----------------------------------------------------------------------------

# A program with a window that keeps running, and an uninstaller that leaves most things behind.
function New-Program([string]$file, [string]$body) {
    Add-Type -OutputType WindowsApplication -OutputAssembly $file -ReferencedAssemblies System.Windows.Forms -TypeDefinition "
        using System.Windows.Forms; using System.IO; using Microsoft.Win32;
        static class P$([guid]::NewGuid().ToString('N')) { [System.STAThread] static void Main() { $body } }"
}
function New-SampleApp([string]$name, [string]$folder, [string]$hive, [string]$uninstall) {
    New-Item -ItemType Directory -Force "$folder\parts" | Out-Null
    Set-Content "$folder\parts\library.txt" 'part of the program'
    New-Program "$folder\$($name -replace ' ').exe" "Application.Run(new Form { Text = `"$name window`" });"
    if ($uninstall) { New-Program "$folder\unins.exe" $uninstall }
    $menu = Join-Path ([Environment]::GetFolderPath($(if ($hive -eq 'HKLM') { 'CommonPrograms' } else { 'Programs' }))) "$name.lnk"
    $shell = New-Object -ComObject WScript.Shell
    $link = $shell.CreateShortcut($menu); $link.TargetPath = "$folder\$($name -replace ' ').exe"; $link.WorkingDirectory = $folder; $link.Save()
    $key = "${hive}:\Software\Microsoft\Windows\CurrentVersion\Uninstall\$($name -replace ' ')"
    New-Item $key -Force | Out-Null
    $values = @{ DisplayName = $name; Publisher = 'Sample Works'; InstallLocation = $folder; DisplayIcon = "$folder\$($name -replace ' ').exe"; UninstallString = "`"$folder\unins.exe`"" }
    foreach ($v in $values.Keys) { Set-ItemProperty $key $v $values[$v] }
    $run = "${hive}:\Software\Microsoft\Windows\CurrentVersion\Run"
    if (-not (Test-Path $run)) { New-Item $run | Out-Null } # a new account has none until a program wants to start with Windows
    Set-ItemProperty $run ($name -replace ' ') "`"$folder\$($name -replace ' ').exe`" --tray"
    [pscustomobject]@{ Name = $name; Folder = $folder; Program = "$folder\$($name -replace ' ').exe"; Shortcut = $menu; Key = $key; Run = $run }
}
function Open-ForceUninstall($sample) {
    # Straight from the list, with the menu key: that works at any size of the window.
    Clear-Way; Start-Process $exe; Start-Sleep 2
    Invoke-Element 'All apps, *' # elsewhere the search looks for something else
    Search-App $sample.Name; Start-Sleep 1
    # Its name says more: "Sample Notes, New".
    $row = $null; [void](Wait-Until { $script:row = Find-Element $sample.Name $ct::ListItem; foreach ($more in ', *', ' Sample Works*') { if (-not $script:row) { $script:row = Find-Element "$($sample.Name)$more" $ct::ListItem } }; $script:row } 60); $row = $script:row
    Check "$($sample.Name) is in the list" ($null -ne $row)
    $row.SetFocus(); Start-Sleep 1
    [System.Windows.Forms.SendKeys]::SendWait('+{F10}'); Start-Sleep 1
    Save-Screen ("uninstall-$($sample.Name -replace ' ')-1-menu")
    Invoke-Element 'Burn it*' $ct::MenuItem
}
function Test-Gone($sample) {
    Check 'its folder is gone' (-not (Test-Path $sample.Folder))
    Check 'its shortcut is gone' (-not (Test-Path $sample.Shortcut))
    Check 'Windows no longer lists it' (-not (Test-Path $sample.Key))
    Check 'it no longer starts with Windows' ($null -eq (Get-ItemProperty $sample.Run).($sample.Name -replace ' '))
    $bin = (New-Object -ComObject Shell.Application).Namespace(10).Items() | ForEach-Object Name
    Check 'its folder is in the Recycle Bin' ($bin -contains (Split-Path $sample.Folder -Leaf)) ($bin -join ', ')
}

# Like "Restore" there.
function Restore-FromBin([string]$name) {
    foreach ($item in @((New-Object -ComObject Shell.Application).Namespace(10).Items())) { if ($item.Name -like "$name*" -and $item.Name -notlike '*Editor*') { $item.InvokeVerb('undelete') } }
}

function Test-ForceUninstall {
# For everybody, with an uninstaller that only takes the program itself along.
$tidy = New-SampleApp 'Sample Notes' "$env:ProgramFiles\Sample Notes" 'HKLM' @"
    foreach (var f in Directory.GetFiles(Path.GetDirectoryName(Application.ExecutablePath), "SampleNotes.exe")) File.Delete(f);
    Registry.LocalMachine.DeleteSubKeyTree(@"Software\Microsoft\Windows\CurrentVersion\Uninstall\SampleNotes", false);
"@
# Only for this user, running, without an uninstaller. Its data and its neighbour have to survive.
$broken = New-SampleApp 'Sample Drums' "$env:LOCALAPPDATA\Programs\Sample Drums" 'HKCU'
$userData = Join-Path $env:APPDATA 'Sample Drums'
New-Item -ItemType Directory -Force $userData | Out-Null; Set-Content "$userData\songs.txt" 'my songs'
# A door from the program folder to files of the user. Only the door may go.
$songs = Join-Path $env:USERPROFILE 'My recordings'
New-Item -ItemType Directory -Force $songs | Out-Null; Set-Content "$songs\first.txt" 'my first recording'
New-Item -ItemType Junction -Path "$($broken.Folder)\recordings" -Value $songs | Out-Null
$script:neighbour = New-SampleApp 'Sample Drums Editor' "$env:LOCALAPPDATA\Programs\Sample Drums Editor" 'HKCU'
Start-Process $broken.Program

$begun = Get-Date
Open-ForceUninstall $tidy
# Something new for the new app, even if it is only the note that it has no icon.
Check 'icons are still being made' (Wait-Until { Get-ChildItem "$data\icons" | Where-Object LastWriteTime -gt $begun } 30) "$(@(Get-ChildItem "$data\icons").Count) files"
Check 'it asks first' (Test-Text 'Uninstall Sample Notes[?]')
Save-Screen 'uninstall-SampleNotes-2-ask'
Invoke-Element 'Uninstall'
Check 'its own uninstaller ran, and the leftovers are listed' (Test-Text 'What is left of Sample Notes' 60)
Check 'the program itself was gone by then' (-not (Test-Path $tidy.Program))
Start-Sleep 1; Save-Screen 'uninstall-SampleNotes-3-list'
Invoke-Element 'Remove * item*'
Check 'it reports what it did' (Test-Text '* of Sample Notes removed' 60)
Check 'and how much room that made' (Test-Text '* KB burned*')
Save-Screen 'uninstall-SampleNotes-4-report'
Test-Gone $tidy
$backup = Join-Path ([Environment]::GetFolderPath('MyDocuments')) 'NaRa Rust\Removed apps'
$saved = @(Get-ChildItem $backup -Recurse -Filter *.reg -ErrorAction SilentlyContinue)
Check 'the registry entries are saved' ($saved.Count -gt 0) ($saved.FullName -join ', ')
[System.Windows.Forms.SendKeys]::SendWait('{ESC}') # closes the report
Start-Sleep 2

Open-ForceUninstall $broken
Invoke-Element 'Look for its files'
Check 'the files are listed' (Test-Text 'What is left of Sample Drums' 60)
Start-Sleep 1; Save-Screen 'uninstall-SampleDrums-3-list'
Invoke-Element 'Remove * item*'
Check 'it asks before it closes the running program' (Test-Text 'Close these programs first[?]')
Save-Screen 'uninstall-SampleDrums-4-running'
Invoke-Element 'Close and remove'
Check 'it reports what it did' (Test-Text '* of Sample Drums removed' 60)
Save-Screen 'uninstall-SampleDrums-5-report'
Check 'the program was closed' ($null -eq (Get-Process SampleDrums -ErrorAction SilentlyContinue))
Test-Gone $broken
Check 'its data was left alone' (Test-Path "$userData\songs.txt")
Check 'and what a link in its folder leads to' ((Get-Content "$songs\first.txt" -ErrorAction SilentlyContinue) -eq 'my first recording')
Check 'so was its neighbour' ((Test-Path $neighbour.Program) -and (Test-Path $neighbour.Shortcut) -and (Test-Path $neighbour.Key))

# What NaRa saved must bring the entries back.
$saved = @(Get-ChildItem $backup -Recurse -Filter *.reg)
foreach ($file in $saved) { Start-Process reg.exe "import `"$($file.FullName)`"" -WindowStyle Hidden -Wait }
Check 'the saved entries can be put back' ((Test-Path $broken.Key) -and (Get-ItemProperty $broken.Key).DisplayName -eq 'Sample Drums')
[System.Windows.Forms.SendKeys]::SendWait('{ESC}') # closes the report
Start-Sleep 2
Restore-FromBin 'Sample Drums'
Check 'the folder and the shortcut come back from the Recycle Bin' (Wait-Until { (Test-Path $broken.Program) -and (Test-Path $broken.Shortcut) } 20)
$again = Start-Process $broken.Program -PassThru
Check 'and the program starts as before' (Wait-Until { $again.Refresh(); $again.MainWindowTitle -eq 'Sample Drums window' } 20) $again.MainWindowTitle
Stop-Process $again -Force

}

# Four at once: one that is slow, one whose uninstaller can work alone, one that cancels, and one with nothing but the ordinary command.
function Test-UninstallMany([string]$hive = 'HKLM', [string]$root = $env:ProgramFiles) {
    $body = {
        param($name, $first)
        $id = $name -replace ' '; $class = if ($hive -eq 'HKLM') { 'LocalMachine' } else { 'CurrentUser' }
        "$first File.Delete(Path.Combine(Path.GetDirectoryName(Application.ExecutablePath), `"$id.exe`")); Registry.$class.DeleteSubKeyTree(@`"Software\Microsoft\Windows\CurrentVersion\Uninstall\$id`", false);"
    }
    $bells = New-SampleApp 'Sample Bells' "$root\Sample Bells" $hive (& $body 'Sample Bells' 'System.Threading.Thread.Sleep(8000);')
    $chess = New-SampleApp 'Sample Chess' "$root\Sample Chess" $hive (& $body 'Sample Chess' 'if (System.Environment.GetCommandLineArgs().Length < 2) { MessageBox.Show("It was not told to be quiet"); return; }')
    Set-ItemProperty $chess.Key 'QuietUninstallString' "`"$($chess.Folder)\unins.exe`" /quiet"
    $clock = New-SampleApp 'Sample Clock' "$root\Sample Clock" $hive 'return;'
    $radio = New-SampleApp 'Sample Radio' "$root\Sample Radio" $hive (& $body 'Sample Radio' '')

    Clear-Way; Start-Process $exe; Start-Sleep 2
    Invoke-Element 'Uninstall'
    foreach ($app in $bells, $chess, $clock, $radio) { # searching for the next one must not lose the ticks
        Search-App $app.Name
        $box = Wait-Element "Choose $($app.Name)" $ct::CheckBox 60
        Check "$($app.Name) can be chosen" ($null -ne $box)
        $box.GetCurrentPattern([System.Windows.Automation.TogglePattern]::Pattern).Toggle()
    }
    Save-Screen 'many-1-chosen'
    Invoke-Element 'Burn 4 apps'
    Check 'it asks once' (Test-Text 'Burn 4 apps[?]')
    Check 'nothing has happened yet' ((Test-Path $chess.Key) -and (Test-Path $radio.Key))
    Save-Screen 'many-2-ask'
    Invoke-Element 'Burn'
    Check 'the first one is slow' (Test-Text 'Follow the steps in its window.' 40)
    Invoke-Element 'Next app'
    Check 'the third one waits for the user' ((Test-Text '3 of 4: Sample Clock' 40) -and (Test-Text 'Follow the steps in its window.' 40))
    Start-Sleep 1
    Check 'the second went by itself' (-not (Test-Path $chess.Program))
    Save-Screen 'many-3-running'
    Check 'the slow one is done meanwhile' (Wait-Until { -not (Test-Path $bells.Key) } 30)
    Invoke-Element 'Next app'
    Check 'one list of what is left' (Test-Text 'What is left of them' 60)
    Start-Sleep 1; Save-Screen 'many-4-list'
    Check 'nothing of the one that stayed is in it' ($null -eq (Find-Element 'Sample Clock' $ct::Text))
    Invoke-Element 'Remove * item*'
    Check 'the report says what is gone' (Test-Text '3 of 4 apps are gone' 60)
    Check 'and how much room that made' (Test-Text '* KB burned*')
    Save-Screen 'many-5-report'
    Test-Gone $bells; Test-Gone $chess; Test-Gone $radio
    Check 'the other one is still complete' ((Test-Path $clock.Program) -and (Test-Path $clock.Shortcut) -and (Test-Path $clock.Key))
    [System.Windows.Forms.SendKeys]::SendWait('{ESC}') # closes the report
    Start-Sleep 2
    Check 'nothing is chosen any more but what stayed' ($null -eq (Find-Element 'Burn 4 apps' $ct::Button))
}

# Its uninstaller takes it off the list of Windows and leaves the program, like one that finds it running.
function Test-ProgramStays {
    $flute = New-SampleApp 'Sample Flute' "$env:LOCALAPPDATA\Programs\Sample Flute" 'HKCU' @"
        Registry.CurrentUser.DeleteSubKeyTree(@"Software\Microsoft\Windows\CurrentVersion\Uninstall\SampleFlute", false);
"@
    $viola = New-SampleApp 'Sample Viola' "$env:LOCALAPPDATA\Programs\Sample Viola" 'HKCU' @"
        File.Delete(Path.Combine(Path.GetDirectoryName(Application.ExecutablePath), "SampleViola.exe"));
        Registry.CurrentUser.DeleteSubKeyTree(@"Software\Microsoft\Windows\CurrentVersion\Uninstall\SampleViola", false);
"@
    Select-Apps $flute, $viola
    Invoke-Element 'Uninstall 2 apps'
    Check 'it asks first' (Test-Text 'Uninstall 2 apps[?]')
    Start-Sleep 1; Invoke-Element 'Uninstall'
    Check 'only one of them counts as gone' (Test-Text '1 of 2 apps are gone' 60)
    Check 'and the other one is named' (Test-Text 'Windows no longer lists it, but its program is still there')
    Save-Screen 'stays-1-report'
    Check 'nothing else was removed' ((Test-Path $flute.Program) -and (Test-Path $flute.Shortcut) -and (Test-Path $viola.Folder))
    [System.Windows.Forms.SendKeys]::SendWait('{ESC}'); Start-Sleep 2
}

# ---- Quitting meanwhile --------------------------------------------------------------------------

function Test-Menu { $null -ne (Get-Process 'NaRa Rust' -ErrorAction SilentlyContinue | ForEach-Object { [Native.Win]::WindowsOf($_.Id) } | Where-Object { [Native.Win]::ClassOf($_) -eq '#32768' }) }
# What Windows sends for a right click on the icon next to the clock. Where that icon is differs from Windows to Windows.
function Send-TrayClick {
    foreach ($p in Get-Process 'NaRa Rust' -ErrorAction SilentlyContinue) {
        foreach ($window in [Native.Win]::WindowsOf($p.Id)) {
            if ([Native.Win]::ClassOf($window) -eq 'tray_icon_app') { [void][Native.Win]::PostMessage($window, 6002, [IntPtr]::Zero, [IntPtr]0x205) }
        }
    }
}
function Open-TrayMenu {
    Send-TrayClick
    if (Wait-Until { Test-Menu } 3) { return }
    # Older ones only know where an icon is while it can be seen. So the place for the hidden ones is opened first, as a user has to.
    $more = [Native.Win]::Inside([Native.Win]::Inside([Native.Win]::Inside([IntPtr]::Zero, 'Shell_TrayWnd'), 'TrayNotifyWnd'), 'Button')
    if ($more -ne [IntPtr]::Zero) { [void][Native.Win]::PostMessage($more, 0xF5, [IntPtr]::Zero, [IntPtr]::Zero); Start-Sleep 1; Save-Screen 'quit-3-hidden-icons' }
    Send-TrayClick
    [void](Wait-Until { Test-Menu } 5)
}
# A menu of Windows is no part of the window, so it is used with its keys. They go to NaRa alone.
function Select-LastInMenu {
    foreach ($window in Get-Process 'NaRa Rust' -ErrorAction SilentlyContinue | ForEach-Object { [Native.Win]::WindowsOf($_.Id) }) {
        if ([Native.Win]::ClassOf($window) -ne 'tray_icon_app') { continue }
        foreach ($key in 0x26, 0x0D) { [void][Native.Win]::PostMessage($window, 0x100, [IntPtr]$key, [IntPtr]1); Start-Sleep -Milliseconds 300 }
    }
}
function Test-Runs { $null -ne (Get-Process 'NaRa Rust' -ErrorAction SilentlyContinue) }
function Test-Asks([int]$seconds = 15) { Test-Text 'NaRa is still uninstalling apps.*' $seconds }
function Set-Setting([hashtable]$values) {
    Start-Process $exe '--quit'; [void](Wait-Until { -not (Test-Runs) } 20)
    $file = Join-Path $data 'settings.json'; $now = Get-Content $file -Raw -Encoding UTF8 | ConvertFrom-Json
    foreach ($v in $values.Keys) { $now | Add-Member $v $values[$v] -Force }
    [IO.File]::WriteAllText($file, ($now | ConvertTo-Json -Depth 10))
}
# The button in the title bar.
function Close-Main {
    $window = Get-Process 'NaRa Rust' | ForEach-Object { [Native.Win]::WindowsOf($_.Id) } | Where-Object { [Native.Win]::ClassOf($_) -eq 'Tauri Window' -and $ae::FromHandle($_).Current.Name -eq 'NaRa Rust' } | Select-Object -First 1
    Check 'the window can be closed' ($null -ne $window)
    [void][Native.Win]::PostMessage($window, 0x10, [IntPtr]::Zero, [IntPtr]::Zero)
}
# Its uninstaller has a window and goes on once `$go is there, like one that waits for a click.
function New-PatientApp([string]$name, [string]$go) {
    $id = $name -replace ' '
    New-SampleApp $name "$env:ProgramFiles\$name" 'HKLM' @"
        var form = new Form { Text = "$name goes" }; var timer = new Timer { Interval = 200, Enabled = true };
        timer.Tick += (s, e) => { if (File.Exists(@"$go")) form.Close(); };
        Application.Run(form);
        File.Delete(Path.Combine(Path.GetDirectoryName(Application.ExecutablePath), "$id.exe"));
        Registry.LocalMachine.DeleteSubKeyTree(@"Software\Microsoft\Windows\CurrentVersion\Uninstall\$id", false);
"@
}
function Select-Apps($samples) {
    Clear-Way; Start-Process $exe; Start-Sleep 2
    Invoke-Element 'Uninstall'
    # What stayed the last time is still ticked.
    if (Find-Element '* 1 app' $ct::Button) { Invoke-Element 'Clear' }
    foreach ($app in $samples) {
        Search-App $app.Name
        $box = Wait-Element "Choose $($app.Name)" $ct::CheckBox 60
        Check "$($app.Name) can be chosen" ($null -ne $box)
        $box.GetCurrentPattern([System.Windows.Automation.TogglePattern]::Pattern).Toggle()
    }
}
function Test-Whole($sample) { (Test-Path $sample.Program) -and (Test-Path $sample.Shortcut) -and (Test-Path $sample.Key) }

function Test-Quitting {
    $go = Join-Path $env:PUBLIC 'go.txt'; Remove-Item $go -ErrorAction SilentlyContinue
    $harp = New-PatientApp 'Sample Harp' $go; $horn = New-PatientApp 'Sample Horn' $go
    Set-Setting @{ closeToTray = $false }

    # As long as nothing has begun, nothing is lost: no question.
    Select-Apps $harp, $horn
    Invoke-Element 'Burn 2 apps'
    Check 'it asks before it begins' (Test-Text 'Burn 2 apps[?]')
    Close-Main
    Check 'closing the window then quits at once' (Wait-Until { -not (Test-Runs) } 20)
    Check 'and nothing was touched' ((Test-Whole $harp) -and (Test-Whole $horn) -and -not (Get-Process unins -ErrorAction SilentlyContinue))
    Get-Process 'NaRa Rust' -ErrorAction SilentlyContinue | Stop-Process -Force

    Select-Apps $harp, $horn
    Invoke-Element 'Burn 2 apps'; Invoke-Element 'Burn'
    Check 'the first uninstaller is open' (Wait-Until { Get-Process unins -ErrorAction SilentlyContinue } 40)
    Check 'and NaRa waits for it' (Test-Text 'Follow the steps in its window.' 40)

    Close-Main
    Check 'closing the window asks first' (Test-Asks)
    Save-Screen 'quit-1-window'
    Start-Sleep 1; Close-Main; Start-Sleep 2 # impatient people
    Invoke-Element 'Keep uninstalling'
    Check 'and only once' (Wait-Until { $null -eq (Find-Element 'NaRa is still uninstalling apps.*' $ct::Text) } 10)
    Start-Sleep 2
    Check '"Keep uninstalling" keeps NaRa' (Test-Runs)
    Check 'and the uninstalling' ((Get-Process unins -ErrorAction SilentlyContinue) -and (Test-Text '1 of 2: Sample Harp' 10))
    Save-Screen 'quit-2-goes-on'

    Open-TrayMenu; Start-Sleep 1; Save-Screen 'quit-3-menu'
    Select-LastInMenu # "Quit NaRa"
    Check 'the menu next to the clock asks too' (Test-Asks)
    Save-Screen 'quit-4-ask-again'
    Invoke-Element 'Quit NaRa'
    Check '"Quit NaRa" quits' (Wait-Until { -not (Test-Runs) } 20)
    Check 'the open uninstaller stays' ($null -ne (Get-Process unins -ErrorAction SilentlyContinue))
    New-Item $go -ItemType File | Out-Null
    Check 'and finishes by itself' (Wait-Until { -not (Test-Path $harp.Key) } 20)
    Start-Sleep 5
    Check 'the app after it was not touched' (Test-Whole $horn)
    Check 'what the first one left is still there' (Test-Path $harp.Folder)
    Remove-Item $go

    # Afterwards NaRa starts as always. The setup of a new version comes while the last app is being uninstalled: it never waits for an answer.
    Select-Apps @($horn)
    Search-App $harp.Name; Start-Sleep 1
    Check 'the one that went is no longer listed' ($null -eq (Find-Element "Choose $($harp.Name)" $ct::CheckBox))
    Invoke-Element 'Burn 1 app'
    Check 'it asks again' (Test-Text 'Uninstall Sample Horn[?]') # or the next line finds the page with that name
    Invoke-Element 'Uninstall'
    Check 'the other one can be burned later' (Test-Text 'Follow the steps in its window. NaRa notices when it is done.' 40)
    # The version from the other trial is newer than this one, and NaRa would ask for it.
    Remove-Item (Join-Path $data 'updates\release.json') -ErrorAction SilentlyContinue
    $p = Start-Process $Setup "/SILENT /SUPPRESSMSGBOXES /NORESTART /UPDATE=1 `"/DIR=$app`"" -PassThru; $null = $p.Handle
    $ended = $p.WaitForExit(120000)
    Check 'the setup does not wait for an answer' ($ended -and $p.ExitCode -eq 0) "ended $ended, exit $($p.ExitCode)"
    if (-not $ended) { Save-Screen 'quit-5-setup-waits' }
    Check 'the uninstaller survives that' ($null -ne (Get-Process unins -ErrorAction SilentlyContinue))
    Check 'NaRa is back' (Wait-Until { Test-Runs } 60)
    New-Item $go -ItemType File | Out-Null
    Check 'and the app goes' (Wait-Until { -not (Test-Path $horn.Key) } 20)
    Remove-Item $go; Start-Sleep 3
    Save-Screen 'quit-6-after-setup'

    # The uninstaller finishes while the question is open. What comes next has to wait behind it, or an Enter meant for the question goes there.
    $lute = New-PatientApp 'Sample Lute' $go
    Select-Apps @($lute)
    Invoke-Element 'Burn 1 app'
    Check 'it asks for this one as well' (Test-Text 'Uninstall Sample Lute[?]')
    Invoke-Element 'Uninstall'
    Check 'and waits' (Test-Text 'Follow the steps in its window. NaRa notices when it is done.' 40)
    Close-Main
    Check 'the question is there' (Test-Asks)
    New-Item $go -ItemType File | Out-Null
    Check 'the uninstaller finishes meanwhile' (Wait-Until { -not (Test-Path $lute.Key) } 20)
    Start-Sleep 7
    Start-Process $exe; Start-Sleep 2 # to the front
    Save-Screen 'quit-7-still-asks'
    Check 'the question is still in front' ((Test-Asks 2) -and $null -eq (Find-Element 'What is left of Sample Lute' $ct::Text))
    [System.Windows.Forms.SendKeys]::SendWait('{ENTER}')
    Check 'Enter answers the question' (Wait-Until { $null -eq (Find-Element 'NaRa is still uninstalling apps.*' $ct::Text) } 10)
    Check 'and what is left is listed after it' (Test-Text 'What is left of Sample Lute' 30)
    Check 'where nothing was pressed yet' (Test-Path $lute.Folder)
    Save-Screen 'quit-8-list'
    [System.Windows.Forms.SendKeys]::SendWait('{ESC}'); Start-Sleep 1
    Remove-Item $go
}

# ---- Asked to close from outside, and run as administrator ---------------------------------------

function Get-Copies { @(Get-Process 'NaRa Rust' -ErrorAction SilentlyContinue) }
# Without the rights of an administrator. A file, because of the quotation marks.
function Start-Normally([string]$words) {
    $file = Join-Path $env:PUBLIC 'normally.cmd'
    [IO.File]::WriteAllText($file, "@start `"`" `"$exe`" $words`r`n")
    runas /trustlevel:0x20000 $file | Out-Null
}
function Test-FromOutside {
    Set-Setting @{ closeToTray = $true }
    # "End task" and installers ask every window of a program to close, also those that nobody sees.
    Start-Process $exe
    Check 'NaRa is open' ($null -ne (Wait-Element 'All apps, *' $ct::Button 40))
    taskkill /IM 'NaRa Rust.exe' | Out-Null
    Start-Sleep 3 # the first time it does what the X does: it goes to its place next to the clock
    Check 'closing goes to the tray' (Test-Runs)
    taskkill /IM 'NaRa Rust.exe' | Out-Null
    Check 'asked to close from outside, it quits completely' (Wait-Until { -not (Test-Runs) } 20)
    Get-Copies | Stop-Process -Force
    Start-Process $exe
    Check 'and opens again as always' ($null -ne (Wait-Element 'All apps, *' $ct::Button 40))

    # This machine runs everything as administrator. People start NaRa like that once, and later the normal way.
    $rights = Join-Path $env:PUBLIC 'rights.txt'
    runas /trustlevel:0x20000 "cmd /c whoami /groups > $rights" | Out-Null
    [void](Wait-Until { (Test-Path $rights) -and (Get-Item $rights).Length } 15)
    $isNormal = [bool](Select-String $rights -Pattern 'S-1-5-32-544.*deny' -Quiet)
    "note  a normal start is $(if ($isNormal) { 'possible' } else { 'not possible' }) here; $((Select-String $rights -Pattern 'Mandatory Label').Line)"
    if (-not $isNormal) { return }
    $first = (Get-Copies)[0].Id
    Start-Normally '--settings'
    Check 'a normal start next to one as administrator opens that one' (Test-Text 'Check for updates' 20)
    Start-Sleep 3
    Check 'and there is only one' ((Get-Copies).Count -eq 1 -and (Get-Copies)[0].Id -eq $first) "$((Get-Copies).Count)"
    Save-Screen 'outside-1-one-copy'
    Start-Normally '--quit'
    Check 'the setup can ask it to quit' (Wait-Until { -not (Test-Runs) } 20)
    Get-Copies | Stop-Process -Force
}

# ---- Get apps ------------------------------------------------------------------------------------

# Keys that are pressed while a dialog closes get lost, so what arrived is compared.
function Search-App([string]$text) {
    foreach ($attempt in 1..4) {
        [System.Windows.Forms.SendKeys]::SendWait('^f'); Start-Sleep 1
        [System.Windows.Forms.SendKeys]::SendWait('^a{DEL}'); [System.Windows.Forms.SendKeys]::SendWait($text); Start-Sleep 1
        $box = Find-Element '*' $ct::Edit
        if ($box -and $box.GetCurrentPattern([System.Windows.Automation.ValuePattern]::Pattern).Current.Value -eq $text) { return }
    }
}
# Downloads can fail for reasons that have nothing to do with NaRa, so each gets a second chance, on its own button.
function Wait-Installed([string]$name) {
    foreach ($attempt in 1, 2) {
        if (Wait-Until { (Find-Element "Open, $name" $ct::Button) -or (Find-Element "Try again, $name" $ct::Button) } 240) {
            if (Find-Element "Open, $name" $ct::Button) { return $true }
        }
        Save-Screen "store-failed-$attempt"
        if ($attempt -eq 1 -and (Find-Element "Try again, $name" $ct::Button)) { Invoke-Element "Try again, $name"; Invoke-Element 'Install' $ct::Button 60 }
    }
    $false
}
function Test-GetApps {
    Clear-Way; Start-Process $exe; Start-Sleep 2
    Check 'nothing goes online before the page is opened' (-not ((Read-Log) -match 'WinGet'))
    # The internet is away, and comes back.
    $cut = Get-Command winget -ErrorAction SilentlyContinue
    if ($cut) {
        $hosts = "$env:SystemRoot\System32\drivers\etc\hosts"; $before = [IO.File]::ReadAllText($hosts)
        winget source reset --force --disable-interactivity | Out-Null
        Get-ChildItem "$env:LOCALAPPDATA\Packages\Microsoft.DesktopAppInstaller_8wekyb3d8bbwe\LocalState" -Recurse -Filter 'index.db*' -ErrorAction SilentlyContinue | Remove-Item -Force -ErrorAction SilentlyContinue
        Get-AppxPackage Microsoft.Winget.Source | Remove-AppxPackage -ErrorAction SilentlyContinue
        [IO.File]::WriteAllText($hosts, "$before`r`n127.0.0.1 cdn.winget.microsoft.com`r`n127.0.0.1 winget.azureedge.net`r`n"); ipconfig /flushdns | Out-Null
    }
    Invoke-Element 'Get apps'
    if ($cut) {
        $isAway = Test-Text 'No connection' 120
        Save-Screen 'store-0-away'
        [IO.File]::WriteAllText($hosts, $before); ipconfig /flushdns | Out-Null
        if ($isAway) {
            Check 'without a connection nothing can be installed' (-not (Find-Element 'Install *' $ct::Button).Current.IsEnabled)
            Search-App 'notepad'
            Check 'a new search is enough when it is back' (Wait-Until { ($b = Find-Element 'Install Notepad++' $ct::Button) -and $b.Current.IsEnabled } 330)
            Check 'and it no longer says that it is away' ($null -eq (Find-Element 'No connection' $ct::Text))
            Save-Screen 'store-0-back'
            Search-App ' '; [System.Windows.Forms.SendKeys]::SendWait('^a{DEL}'); Start-Sleep 2
        }
        else { Write-Host 'note  WinGet had its list all the same, so nobody noticed that the internet was away' }
    }
    # The first time, WinGet downloads its list. Then the buttons can be pressed, or the page says why not.
    $ready = { ($b = Find-Element 'Install *' $ct::Button) -and $b.Current.IsEnabled }
    [void](Wait-Until { (& $ready) -or (Find-Element 'This PC needs one more part from Microsoft' $ct::Text) -or (Find-Element 'No connection' $ct::Text) } 330)
    Start-Sleep 1; Save-Screen 'store-1-page'
    if (Find-Element 'This PC needs one more part from Microsoft' $ct::Text) {
        # Windows Server 2022 comes without WinGet, like a Windows 10 on its first day.
        "note  this Windows has no WinGet: the page explains it"
        Check 'nothing can be installed then' (-not (Find-Element 'Install *' $ct::Button).Current.IsEnabled)
        Check 'the way out is offered' ($null -ne (Find-Element 'Set it up' $ct::Button))
        return
    }
    $script:hasWinget = $true
    Check 'the page is ready' (& $ready) (@(Read-Log) -match 'WinGet' -join ' / ')

    Search-App 'whatsapp'
    Check 'what is only in the Store leads there' ($null -ne (Wait-Element 'Open the Store, WhatsApp' $ct::Button))
    Save-Screen 'store-2-search'

    Search-App 'notepad'
    Invoke-Element 'Install Notepad++' $ct::Button 30
    Check 'it asks first, with the maker' (Test-Text 'Install Notepad++[?]')
    Check 'nothing was started yet' (-not ((Read-Log) -match 'Installing '))
    Check 'the details arrive' (Wait-Until { (Find-Element 'Install' $ct::Button).Current.IsEnabled } 60)
    Save-Screen 'store-3-ask'
    Invoke-Element 'Install'
    # The second one while the first is on its way: it waits for its turn.
    Search-App 'windirstat'
    $box = Wait-Element 'Choose WinDirStat' $ct::CheckBox 30
    Check 'the second app is found' ($null -ne $box)
    $box.GetCurrentPattern([System.Windows.Automation.TogglePattern]::Pattern).Toggle()
    Invoke-Element 'Install 1 app'
    [void](Wait-Until { (Find-Element 'Install' $ct::Button).Current.IsEnabled } 120)
    Invoke-Element 'Install'; Start-Sleep 2; Save-Screen 'store-4-working'
    Check 'WinDirStat is installed' (Wait-Installed 'WinDirStat') (@(Read-Log) -match 'Installing' -join ' / ')
    Save-Screen 'store-5-done'
    Search-App 'notepad'
    Check 'Notepad++ is installed' (Wait-Installed 'Notepad++')
    Save-Screen 'store-6-done'
    # NaRa is ended for the next part. The diary looks a second time after a minute, and only then writes down who it was.
    Check 'the diary knows who it was' (Wait-Until { (Test-Path "$data\diary.json") -and (Get-Content "$data\diary.json" -Raw) -match '"byNaRa":\s*true' } 150)
    Check 'they are really there' (@("$env:ProgramFiles\Notepad++\notepad++.exe", "${env:ProgramFiles(x86)}\Notepad++\notepad++.exe", "$env:ProgramFiles\WinDirStat\WinDirStat.exe" | Where-Object { Test-Path $_ }).Count -eq 2)
}

# ---- Packs ---------------------------------------------------------------------------------------

function Test-Packs {
    # As a friend would send it, opened from Explorer. The second app is here already if "Get apps" has worked.
    $file = Join-Path $env:TEMP 'Friday night.narapack'
    [IO.File]::WriteAllText($file, '{"format":"nara-pack","version":1,"name":"Friday night","description":"For this trial","apps":[{"id":"voidtools.Everything","name":"Something else"},{"id":"WinDirStat.WinDirStat","name":"WinDirStat"}]}')
    Clear-Way; Start-Process $file
    Check 'a pack file opens in NaRa' (Test-Text '*Nothing is installed until*' 30)
    Check 'an app in it has its real name' ($null -ne (Find-Element 'Everything' $ct::Text) -and $null -eq (Find-Element 'Something else' $ct::Text))
    Save-Screen 'pack-1-open'
    $started = @((Read-Log) -match 'Installing ').Count
    Invoke-Element 'Keep it'
    Check 'the pack is there' ($null -ne (Wait-Element 'Edit, Friday night' $ct::Button))
    Check 'and installs nothing by itself' (@((Read-Log) -match 'Installing ').Count -eq $started)
    if (-not $script:hasWinget) { Save-Screen 'pack-2-kept'; return }
    Check 'it knows what is installed' (Test-Text '1 of 2 installed*' 150)
    Save-Screen 'pack-2-kept'
    foreach ($attempt in 1, 2) {
        Invoke-Element 'Install Friday night'
        Save-Screen "pack-3-asking-$attempt"
        # WinGet has needed 45 to more than 80 seconds here for what takes one on a PC in use.
        $start = Get-Date
        [void](Wait-Until { (Find-Element 'Install' $ct::Button).Current.IsEnabled } 180)
        'note  the question took {0:n0} s' -f ((Get-Date) - $start).TotalSeconds
        Save-Screen "pack-3-ask-$attempt"
        Invoke-Element 'Install'
        if (Test-Text '*All installed*' 180) { break }
        Save-Screen "pack-failed-$attempt"
    }
    Check 'the rest of the pack is installed' ($null -ne (Find-Element '*All installed*' $ct::Text)) (@(Read-Log) -match 'Installing' -join ' / ')
    Check 'and has become a collection' ($null -ne (Wait-Element 'Friday night*' $ct::Button 60))
    Save-Screen 'pack-4-done'
}

# ---- PC diary ------------------------------------------------------------------------------------

function Test-Diary {
    Clear-Way; Start-Process $exe; Start-Sleep 2
    Invoke-Element 'PC diary'
    Check 'the diary has the new app' ($null -ne (Wait-Element 'Sample Drums Editor*New on this PC*' $ct::Button 150))
    if ($script:hasWinget) { Check 'and knows what NaRa has installed' ($null -ne (Find-Element 'Notepad++*Installed with NaRa*' $ct::Button)) }
    Save-Screen 'diary-1-added'
    # Removed behind NaRa's back. A second look a good minute later confirms it.
    Remove-Item $neighbour.Folder -Recurse -Force; Remove-Item $neighbour.Shortcut; Remove-Item $neighbour.Key -Recurse
    Check 'and the one that went' ($null -ne (Wait-Element 'Get Sample Drums Editor again' $ct::Button 240))
    Check 'without taking the credit' ($null -ne (Find-Element 'Removed from this PC' $ct::Text))
    Save-Screen 'diary-2-removed'
}

foreach ($part in 'Test-Update', 'Test-GetApps', 'Test-Packs', 'Test-ForceUninstall', 'Test-UninstallMany', 'Test-ProgramStays', 'Test-Quitting', 'Test-FromOutside', 'Test-Diary') {
    "---- $part"
    try { & $part }
    catch {
        $script:failed++
        Write-Host "FAIL  $part stopped: $_ $($_.InvocationInfo.PositionMessage)"
        Save-Screen "stopped-$part"
        Start-Sleep 5; Get-Process 'NaRa Rust' -ErrorAction SilentlyContinue | Stop-Process -Force
    }
}
$errors = @(@(Read-Log) -match ' ERR ')
Check 'nothing went wrong in the log' ($errors.Count -eq 0) ($errors -join ' / ')
Copy-Item $log "$Out\nexus.log"
if ($script:failed) { throw "$failed checks failed" }
'Everything works.'
