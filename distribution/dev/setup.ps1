param([string]$GameDirectory)
$ErrorActionPreference='Stop'
$vice=Join-Path (Split-Path -Parent $PSScriptRoot) 'vice8'
if (!$GameDirectory) {
    Add-Type -AssemblyName System.Windows.Forms
    $dialog=New-Object Windows.Forms.OpenFileDialog
    $dialog.Filter='Game executable|game_scarlett_master.exe'
    if ($dialog.ShowDialog() -ne 'OK') {exit 1}
    $GameDirectory=Split-Path -Parent $dialog.FileName
}
if (!(Test-Path -LiteralPath (Join-Path $GameDirectory 'game_scarlett_master.exe') -PathType Leaf)) {throw 'Invalid game folder'}
$runner=Join-Path $vice 'bin\vice8.exe'
$expected='F34556C0AF0560FC79698A493C56921F8F04EFC434083A6A47610525B282926D'
function Confirm-RunnerFile([string]$FileName) {
    if ((Get-FileHash -LiteralPath $FileName -Algorithm SHA256).Hash -ne $expected) {
        throw 'Unexpected runner hash. No existing runner was replaced. Use a separate folder for this release.'
    }
}
if (Test-Path -LiteralPath $runner) {
    Confirm-RunnerFile $runner
} else {
    $source=Join-Path (Split-Path -Parent $PSScriptRoot) 'bin\vice8.exe'
    $temp=Join-Path ([IO.Path]::GetTempPath()) ([guid]::NewGuid().ToString())
    try {
        if (!(Test-Path -LiteralPath $source)) {
            if ((Read-Host 'Download the unchanged Zen 4 runner from the VICE8 v1.2.0 GitHub release? [y/N]') -ne 'y') { throw 'Runner required. Setup cancelled.' }
            [void][IO.Directory]::CreateDirectory($temp)
            $zip=Join-Path $temp 'runner.zip'
            [Net.ServicePointManager]::SecurityProtocol=[Net.SecurityProtocolType]::Tls12
            Invoke-WebRequest -UseBasicParsing -Uri 'https://github.com/oloStar1337/vice8/releases/download/v1.2.0/VICE8-v1.2.0-win64-zen4.zip' -OutFile $zip
            if ((Get-FileHash -LiteralPath $zip).Hash -ne '2A943BBA0B0DD61424BB2B78A0EB97911CF9F15E99418CA1EE74F7004EB462C7') { throw 'Download checksum failed.' }
            Expand-Archive -LiteralPath $zip -DestinationPath $temp -Force
            $source=Join-Path $temp 'bin\vice8.exe'
        }
        Confirm-RunnerFile $source
        [void][IO.Directory]::CreateDirectory((Split-Path -Parent $runner))
        [IO.File]::Copy($source,$runner)
    } finally {
        if (Test-Path -LiteralPath $temp) { Remove-Item -LiteralPath $temp -Recurse -Force }
    }
}
$options=Join-Path $PSScriptRoot 'dev-options-4.7.ini'
if (!(Test-Path -LiteralPath $options)) { [IO.File]::Copy((Join-Path $PSScriptRoot 'options-default.ini'),$options) }
[IO.File]::WriteAllText((Join-Path $vice 'game-dir.txt'),(Resolve-Path -LiteralPath $GameDirectory).Path)
Write-Host 'Ready. Open vice8\vice8-launcher.exe.'
