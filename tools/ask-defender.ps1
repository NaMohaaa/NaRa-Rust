<#
  Lets Windows Defender look at everything in a folder with its newest knowledge, and stops the build if it finds anything: a warning
  belongs in front of whoever builds NaRa, not in front of whoever downloads it. It changes no setting and removes nothing.
#>
param([Parameter(Mandatory)][string]$Folder)
$ErrorActionPreference = 'Stop'
$folder = (Get-Item $Folder).FullName
$tool = Get-ChildItem "$env:ProgramData\Microsoft\Windows Defender\Platform\*\MpCmdRun.exe" -ErrorAction SilentlyContinue |
    Sort-Object LastWriteTime | Select-Object -Last 1 -ExpandProperty FullName
if (-not $tool) { $tool = Get-Item "$env:ProgramFiles\Windows Defender\MpCmdRun.exe" | Select-Object -ExpandProperty FullName }
& $tool -SignatureUpdate | Select-Object -Last 1
$status = Get-MpComputerStatus -ErrorAction SilentlyContinue
"Defender $($status.AMEngineVersion), knowledge $($status.AntivirusSignatureVersion) from $($status.AntivirusSignatureLastUpdated)"
$said = & $tool -Scan -ScanType 3 -File $folder -DisableRemediation
$code = $LASTEXITCODE
$said
if ($code -ne 0 -or -not ($said -match 'found no threats')) { throw "Windows Defender did not say that $folder is clean (exit $code)" }
'Windows Defender finds nothing.'
