<#
  Installs NaRa, uses it, upgrades it and removes it again. Meant for throwaway machines (see .github/workflows/build.yml):
  it presses keys, takes screenshots of the whole screen and deletes the NaRa settings at the end.
#>
param([Parameter(Mandatory)][string]$Setup, [string]$Out = 'result', [string]$Culture, [string]$Other)
$ErrorActionPreference = 'Stop'
if (-not $env:CI) { throw 'This is for throwaway machines only.' }

. "$PSScriptRoot\trial.ps1"
if ($Culture) { Set-Culture $Culture; "Region: $Culture" }

Clear-Way
if ($Other) {
    # The NaRa in C#, for people who have both. Neither may touch what belongs to the other.
    Use-Name 'NaRa'
    Invoke-Setup 'the-other-nara' $Other
    $otherApp = $app; $otherFiles = { (Get-ChildItem $otherApp -Recurse -File | Get-FileHash | ForEach-Object { "$($_.Path) $($_.Hash)" }) -join "`n" }
    Start-Process $exe
    Check 'the other NaRa runs' (Wait-Until { (Read-Log) -match 'Scan .*total [1-9]' } 90)
    $otherLink = $startMenu; $otherData = $data; $before = & $otherFiles
    # Only one can have Alt+Space, and the windows for it have the same name.
    $otherExe = $exe; Start-Process $otherExe '--quit'; [void](Wait-Until { -not (Get-Process NaRa -ErrorAction SilentlyContinue) } 20)
    Use-Name 'NaRa Rust'
}
Invoke-Setup 'install'
Check 'program is there' (Test-Path $exe)
Check 'Start Menu shortcut' (Test-Path $startMenu)
Check 'desktop shortcut' (Test-Path $desktop)

Start-Process $exe
Check 'finds apps' (Wait-Until { (Read-Log) -match 'Scan .*total [1-9]' } 90) ((Read-Log) -match 'Scan |Started' -join ' / ')
Check 'window appears' (Wait-Until { Get-Window 'NaRa Rust' } 30)
Start-Sleep 4
Save-Screen '1-home'
$main = Get-Window 'NaRa Rust'
if ($main) { Get-Names $main ([System.Windows.Automation.ControlType]::ListItem) | Set-Content "$Out\apps.txt" -Encoding UTF8 }

Start-Process $exe '--settings'; Start-Sleep 3; Save-Screen '2-settings'

# The way everybody will use it: call the search, type, Enter.
Clear-Way
[System.Windows.Forms.SendKeys]::SendWait('% ') # Alt+Space
Check 'Alt+Space opens quick search' (Wait-Until { Get-Window 'NaRa quick search' } 15)
Start-Sleep 1
[System.Windows.Forms.SendKeys]::SendWait('charmap'); Start-Sleep 2; Save-Screen '3-search'
[System.Windows.Forms.SendKeys]::SendWait('{ENTER}')
Check 'Enter opens the app' (Wait-Until { Get-Process charmap -ErrorAction SilentlyContinue } 15)
$library = Join-Path $data 'library.json'
Check 'and it was NaRa that opened it' (Wait-Until { (Test-Path $library) -and (Get-Content $library -Raw) -match '"launchCount":\s*1' } 15)
Get-Process charmap -ErrorAction SilentlyContinue | Stop-Process -Force

$p = Get-Process 'NaRa Rust' -ErrorAction SilentlyContinue
Check 'still running' ($null -ne $p) "$([int]($p.WorkingSet64 / 1MB)) MB"
Check 'nothing went wrong in the log' (-not ((Read-Log) -match ' ERR ')) ((Read-Log) -match ' ERR ' -join ' / ')

if ($Other) { Start-Process $otherExe; Check 'both run at the same time' (Wait-Until { (Get-Process NaRa -ErrorAction SilentlyContinue) -and (Get-Process 'NaRa Rust' -ErrorAction SilentlyContinue) } 30); Start-Sleep 5 }
Invoke-Setup 'upgrade'
if ($Other) { Check 'the setup leaves the other NaRa open' ($null -ne (Get-Process NaRa -ErrorAction SilentlyContinue)) }
Check 'upgrade closed the running copy' (-not (Get-Process 'NaRa Rust' -ErrorAction SilentlyContinue))
$settings = Join-Path $data 'settings.json'
Check 'settings survive an upgrade' (Test-Path $settings)
# From here on with chosen label colors: readable in the light theme, gone in a contrast theme, and back afterwards.
$chosen = Get-Content $settings -Raw -Encoding UTF8 | ConvertFrom-Json
foreach ($c in @{ theme = 'Light'; sidebarColor = '#22B8DB'; headingColor = '#E9A23B' }.GetEnumerator()) { $chosen | Add-Member $c.Key $c.Value -Force }
[IO.File]::WriteAllText($settings, ($chosen | ConvertTo-Json -Depth 10))
Start-Process $exe
Check 'starts again after the upgrade' (Wait-Until { @((Read-Log) -match 'Rust [\d.]+ started').Count -ge 2 } 60)
Start-Sleep 3; Save-Screen '4-second-start'

# What many people have and this machine does not: a contrast theme, a light theme with Windows colours, and a laptop's 150 % scaling.
$themes = "$env:SystemRoot\Resources\Ease of Access Themes"
$white = Join-Path $themes 'hcwhite.theme'
if (Test-Path $white) {
    Start-Process $white; Start-Sleep 6
    Get-Process SystemSettings, ApplicationFrameHost -ErrorAction SilentlyContinue | Stop-Process -Force
    Start-Process $exe '--settings'; Start-Sleep 3; Save-Screen '5-contrast'
    [System.Windows.Forms.SendKeys]::SendWait('% '); Start-Sleep 2
    [System.Windows.Forms.SendKeys]::SendWait('co'); Start-Sleep 2; Save-Screen '5-contrast-search'
    [System.Windows.Forms.SendKeys]::SendWait('{ESC}'); Start-Sleep 1
    Start-Process "$env:SystemRoot\Resources\Themes\aero.theme"; Start-Sleep 6
    Get-Process SystemSettings, ApplicationFrameHost -ErrorAction SilentlyContinue | Stop-Process -Force
    Start-Process $exe '--settings'; Start-Sleep 3; Save-Screen '5-contrast-off'
}
if (Get-Command Set-DisplayResolution -ErrorAction SilentlyContinue) { try { Set-DisplayResolution 1920 1080 -Force } catch { "Resolution: $_" } }
Start-Sleep 2
[void][Native.Win]::SystemParametersInfo(0x9F, 2, [IntPtr]::Zero, 1) # two steps above the recommended scaling
Start-Sleep 4
Start-Process $exe; Start-Sleep 3
$window = Get-Process 'NaRa Rust' -ErrorAction SilentlyContinue | Select-Object -First 1 -ExpandProperty MainWindowHandle
if ($window) {
    $dpi = [Native.Win]::GetDpiForWindow($window)
    "Scaling: $($dpi / 96 * 100) %, screen $([System.Windows.Forms.Screen]::PrimaryScreen.Bounds.Size)"
    Save-Screen '6-scaled'
    $rect = New-Object Native.Win+Rect
    [void][Native.Win]::MoveWindow($window, 20, 20, 100, 100, $true); Start-Sleep 1
    [void][Native.Win]::GetWindowRect($window, [ref]$rect)
    $size = "$($rect.Right - $rect.Left) x $($rect.Bottom - $rect.Top)"
    "note  another program made it $size"
    Start-Process $exe '--quit'; [void](Wait-Until { -not (Get-Process 'NaRa Rust' -ErrorAction SilentlyContinue) } 20)
    Start-Process $exe; Start-Sleep 6
    $window = Get-Process 'NaRa Rust' | Select-Object -First 1 -ExpandProperty MainWindowHandle
    [void][Native.Win]::GetWindowRect($window, [ref]$rect)
    $size = "$($rect.Right - $rect.Left) x $($rect.Bottom - $rect.Top)"
    Check 'however small something made it, it opens in a size that can be used' (($rect.Right - $rect.Left) -ge [Math]::Min(620 * $dpi / 96, 1000) - 20) $size
    Save-Screen '7-smallest'
}
# In Arabic, where everything runs from right to left. The setting asks for a restart, so this starts a new copy.
Start-Process $exe '--quit'; [void](Wait-Until { -not (Get-Process 'NaRa Rust' -ErrorAction SilentlyContinue) } 20)
$chosen = Get-Content $settings -Raw -Encoding UTF8 | ConvertFrom-Json
$chosen | Add-Member language 'Arabic' -Force
$chosen | Add-Member backdrop 'Acrylic' -Force # for the pictures: words have to be readable on this one as well
[IO.File]::WriteAllText($settings, ($chosen | ConvertTo-Json -Depth 10))
$starts = @((Read-Log) -match 'Rust [\d.]+ started').Count
Start-Process $exe
Check 'starts in Arabic' (Wait-Until { @((Read-Log) -match 'Rust [\d.]+ started').Count -gt $starts } 60)
Start-Sleep 4; Save-Screen '8-arabic'
Start-Process $exe '--settings'; Start-Sleep 3; Save-Screen '8-arabic-settings'
$main = Get-Process 'NaRa Rust' -ErrorAction SilentlyContinue | Select-Object -First 1 -ExpandProperty MainWindowHandle
# The first question only wakes the part of a page that answers such questions.
[void](Wait-Until { $script:letters = if ($main) { @([System.Windows.Automation.AutomationElement]::FromHandle($main).FindAll('Descendants', [System.Windows.Automation.Condition]::TrueCondition) | Where-Object { $_.Current.Name -match "[\u0600-\u06FF]" }).Count } else { 0 }; $script:letters -gt 20 } 20)
Check 'and its texts are Arabic' ($letters -gt 20) "$letters texts"
Check 'nothing went wrong after that either' (-not ((Read-Log) -match ' ERR ')) ((Read-Log) -match ' ERR ' -join ' / ')
Copy-Item $log "$Out\nexus.log"

if ($Other) { Copy-Item (Join-Path $otherData 'logs\nexus.log') "$Out\the-other-nara-log.log"; Start-Process $otherExe; Check 'both run at the same time again' (Wait-Until { (Get-Process NaRa -ErrorAction SilentlyContinue) -and (Get-Process 'NaRa Rust' -ErrorAction SilentlyContinue) } 30); Start-Sleep 5; Save-Screen '9-both' }
$p = Start-Process (Join-Path $app 'unins000.exe') '/VERYSILENT /SUPPRESSMSGBOXES' -PassThru -Wait
Check 'uninstall leaves no program files' (Wait-Until { -not (Test-Path $app) } 20)
Check 'uninstall forgets pack files' (-not (Test-Path HKCU:\Software\Classes\NaRaRust.Pack))
Check 'uninstall removes the shortcuts' (-not (Test-Path $startMenu) -and -not (Test-Path $desktop))
Check 'and the pages it kept' (-not (Test-Path (Join-Path $data 'WebView')))
Check 'but not your settings' (Test-Path $settings)
if ($Other) {
    Check 'the other NaRa still runs' ($null -ne (Get-Process NaRa -ErrorAction SilentlyContinue))
    Check 'and is complete' ((& $otherFiles) -eq $before -and (Test-Path $otherLink) -and (Test-Path (Join-Path $otherData 'settings.json')))
    Check 'and still opens packs' (Test-Path HKCU:\Software\Classes\NaRa.Pack)
}
Remove-Item $data -Recurse -Force -ErrorAction SilentlyContinue

if ($failed) { throw "$failed checks failed" }
'Everything works.'
