<#
  Builds NaRa in Rust.
    .\build.ps1            run the tests, build, and put the program into dist\app
    .\build.ps1 -Installer the same, then make dist\NaRa-Rust-Setup-<version>.exe (needs Inno Setup 6 and Node)
    .\build.ps1 -SkipTests leave the tests out
  It installs nothing. Build files go to %USERPROFILE%\.nara-build, or where CARGO_TARGET_DIR and NARA_DIST say.
#>
param([switch]$Installer, [switch]$SkipTests)
$ErrorActionPreference = 'Stop'
Set-Location $PSScriptRoot
if (-not $env:CARGO_TARGET_DIR) { $env:CARGO_TARGET_DIR = Join-Path $env:USERPROFILE '.nara-build\target' }
$dist = if ($env:NARA_DIST) { $env:NARA_DIST } else { Join-Path $env:USERPROFILE '.nara-build\dist' }
if (-not (Get-Command cargo -ErrorAction SilentlyContinue)) { $env:PATH = "$env:USERPROFILE\.cargo\bin;$env:PATH" }

function Invoke-Tool([string]$Tool) { & $Tool @args; if ($LASTEXITCODE) { throw "$Tool $($args[0]) failed" } }

if (-not $SkipTests) {
    Invoke-Tool cargo test --workspace --locked
    Invoke-Tool node --test 'app/ui-tests/*.test.mjs'
}
# The compiler writes the paths of its sources into the program. They must not tell the name of whoever builds it.
$env:CARGO_ENCODED_RUSTFLAGS = "--remap-path-prefix=$PSScriptRoot=nara$([char]0x1F)--remap-path-prefix=$env:USERPROFILE=home"
Invoke-Tool cargo build --release --locked -p nara
$env:CARGO_ENCODED_RUSTFLAGS = $null

# Only these files. The setup of the next version reads the list to know which files in the folder are NaRa's to replace.
$app = Join-Path $dist 'app'
New-Item -ItemType Directory -Force $app | Out-Null
$release = Join-Path $env:CARGO_TARGET_DIR 'release'
Copy-Item (Join-Path $release 'nara-rust.exe') (Join-Path $app 'NaRa Rust.exe')
Copy-Item 'windows\winget\Microsoft.Management.Deployment.winmd' $app
Copy-Item LICENSE (Join-Path $app 'LICENSE.txt')
Invoke-Tool node tools/notices.mjs (Join-Path $app 'THIRD-PARTY-NOTICES.txt')
$text = [Text.Encoding]::GetEncoding(28591).GetString([IO.File]::ReadAllBytes((Join-Path $app 'NaRa Rust.exe')))
if ($text.IndexOf($env:USERPROFILE, [StringComparison]::OrdinalIgnoreCase) -ge 0 -or $text.IndexOf($env:USERPROFILE.Replace('\', '/'), [StringComparison]::OrdinalIgnoreCase) -ge 0) {
    throw 'The program holds the path of your user folder'
}
$files = 'NaRa Rust.exe', 'Microsoft.Management.Deployment.winmd', 'THIRD-PARTY-NOTICES.txt', 'LICENSE.txt'
[IO.File]::WriteAllLines((Join-Path $app 'nara-files.txt'), $files)
$others = Get-ChildItem $app | Where-Object { $_.Name -notin ($files + 'nara-files.txt') }
if ($others) { throw "Something else is in ${app}: $($others.Name -join ', ')" }
"The program is in $app"

if ($Installer) {
    $iscc = @("$env:LOCALAPPDATA\Programs\Inno Setup 6\ISCC.exe", "${env:ProgramFiles(x86)}\Inno Setup 6\ISCC.exe", "$env:ProgramFiles\Inno Setup 6\ISCC.exe") |
        Where-Object { Test-Path $_ } | Select-Object -First 1
    if (-not $iscc) { throw 'Inno Setup 6 is needed for the installer: https://jrsoftware.org/isdl.php' }
    $version = [regex]::Match([IO.File]::ReadAllText("$PSScriptRoot\app\Cargo.toml"), '(?m)^version = "([\d.]+)"').Groups[1].Value
    Invoke-Tool $iscc /Qp "/DAppVersion=$version" "/DSourceDir=$app" "/DOutputDir=$dist" installer\nara-rust.iss
    "The setup is $(Join-Path $dist "NaRa-Rust-Setup-$version.exe")"
}
