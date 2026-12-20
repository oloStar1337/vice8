param([string]$GameDirectory,[switch]$RuntimeOnly,[switch]$ReportOnly,[switch]$Launcher)
$ErrorActionPreference='Stop'
$vice=Join-Path (Split-Path -Parent $PSScriptRoot) 'vice8'
if (!$RuntimeOnly -and !$ReportOnly) {
if (!$GameDirectory) {
    Add-Type -AssemblyName System.Windows.Forms
    $dialog=New-Object Windows.Forms.OpenFileDialog
    $dialog.Filter='Game executable|game_scarlett_master.exe'
    if ($dialog.ShowDialog() -ne 'OK') {exit 1}
    $GameDirectory=Split-Path -Parent $dialog.FileName
}
if (!(Test-Path -LiteralPath (Join-Path $GameDirectory 'game_scarlett_master.exe') -PathType Leaf)) {throw 'Invalid game folder'}
}
$runner=Join-Path $vice 'bin\vice8.exe'
$bin=Split-Path -Parent $runner
$build=Get-Content -LiteralPath (Join-Path $vice 'BUILD.txt') -Raw
if ($build -notmatch '(?m)^SHA256 ([0-9a-f]{64})\s*$') {throw 'Invalid BUILD.txt'}
if ((Get-FileHash -LiteralPath $runner).Hash -ne $Matches[1]) {throw 'Unexpected runner. Extract the complete release in a new folder.'}
function Confirm-Checksum([string]$FileName,[string]$Hash) {
    if ((Get-FileHash -LiteralPath $FileName -Algorithm SHA256).Hash -ne $Hash) {throw "Unexpected file: $FileName. Please install into an empty folder."}
}
function Get-VerifiedFile([string]$Url,[string]$Destination,[string]$Hash) {
    Write-Host "Downloading $Url"
    & "$env:SystemRoot\System32\curl.exe" --fail --silent --show-error --location --proto '=https' --proto-redir '=https' --retry 2 --max-time 300 --output $Destination $Url
    if ($LASTEXITCODE) {throw "Download failed: $Url"}
    Confirm-Checksum $Destination $Hash
}
$amd='https://raw.githubusercontent.com/GPUOpen-LibrariesAndSDKs/FidelityFX-SDK/7539ae8b6568ad29ed78a753404351daf3b5cca7/Kits/FidelityFX/signedbin'
$files=[ordered]@{
  'D3D12\D3D12Core.dll'='70a6d47d335b4a15180544c01a35b84474522a369dc582d85fe057313a3aeaa0'
  'D3D12\d3d12SDKLayers.dll'='3140822f550003d322b0a0681e0c40af7364c561296a1d7eeb96b3258c9cd32d'
  'SDL3.dll'='66844F10251CC1C10619ED5D8E4E3224F564900EE6D69BA87D63DE782ADDAE40'
  'fsr\amd_fidelityfx_framegeneration_dx12.dll'='E6843252F58B0341A0D80F6A20BC0D840643EE95BC48C22CAC08745344577BB6'
  'fsr\amd_fidelityfx_loader_dx12.dll'='E2191D3C0828BE45EB8AFFD4E3EC0378F2293ADC345B772A7170EDCF3B021ECB'
  'fsr\amd_fidelityfx_upscaler_dx12.dll'='AAD4FCCCCB29084A655F9A4F9F613BD22C8C03FB4A0F8840148CC6543B4CCACE'
}
$missing=@()
$invalid=@()
foreach ($rel in $files.Keys) {
    $target=Join-Path $bin $rel
    if (Test-Path -LiteralPath $target) {
        if ((Get-FileHash -LiteralPath $target).Hash -ne $files[$rel]) { $invalid+=$rel }
    }
    else {$missing+=$rel}
}
if ($ReportOnly) {
    $vc=@('vcruntime140.dll','msvcp140.dll','vcruntime140_1.dll') | Where-Object {
        !(Test-Path -LiteralPath (Join-Path $bin $_)) -and !(Test-Path -LiteralPath (Join-Path "$env:SystemRoot\System32" $_))
    }
    @{missing=$missing;invalid=$invalid;total=$files.Count;vc=@($vc)} | ConvertTo-Json -Compress
    return
}
if ($invalid.Count) { throw "Checksum mismatch. Existing files preserved: $($invalid -join ', ')" }
if ($missing.Count) {
    if (!$Launcher -and (Read-Host 'Download missing Microsoft D3D12, SDL3 and AMD FidelityFX runtime files from upstream? [y/N]') -ne 'y') { throw 'Setup cancelled. See README for offline installation.' }
    $temp=Join-Path ([IO.Path]::GetTempPath()) ([guid]::NewGuid().ToString())
    New-Item -ItemType Directory -Path $temp | Out-Null
    try {
        foreach ($rel in $missing) {
            $name=Split-Path -Leaf $rel
            $stage=Join-Path $temp $name
            if ($rel.StartsWith('D3D12')) {
                $zip=Join-Path $temp 'agility.zip'
                if (!(Test-Path -LiteralPath $zip)) {
                    Get-VerifiedFile 'https://api.nuget.org/v3-flatcontainer/microsoft.direct3d.d3d12/1.620.2/microsoft.direct3d.d3d12.1.620.2.nupkg' $zip '70489669C2BBEAF318B62D72B0AC3E753D521387BFC848C9763791C4E920BFCC'
                    Expand-Archive -LiteralPath $zip -DestinationPath "$temp\agility"
                }
                [IO.File]::Copy("$temp\agility\build\native\bin\x64\$name",$stage)
            } elseif ($rel -eq 'SDL3.dll') {
                $zip=Join-Path $temp 'sdl.zip'
                Get-VerifiedFile 'https://github.com/libsdl-org/SDL/releases/download/release-3.4.20/SDL3-3.4.20-win32-x64.zip' $zip '368bed8b24e44ad9ea372990814f2343fcfb9e468abb7f8f4a3bc146c7304752'
                Expand-Archive -LiteralPath $zip -DestinationPath "$temp\sdl"
                $lib=Get-ChildItem -LiteralPath "$temp\sdl" -Filter SDL3.dll -Recurse -File | Select-Object -First 1
                [IO.File]::Copy($lib.FullName,$stage)
            } else {
                Get-VerifiedFile "$amd/$name" $stage $files[$rel]
            }
            Confirm-Checksum $stage $files[$rel]
        }
        foreach ($rel in $missing) {
            $target=Join-Path $bin $rel
            [void][IO.Directory]::CreateDirectory((Split-Path -Parent $target))
            $pending="$target.$([guid]::NewGuid()).tmp"
            try {
                [IO.File]::Copy((Join-Path $temp (Split-Path -Leaf $rel)),$pending)
                Confirm-Checksum $pending $files[$rel]
                [IO.File]::Move($pending,$target)
            } finally { Remove-Item -LiteralPath $pending -ErrorAction SilentlyContinue }
        }
    } finally {
        if ((Split-Path -Parent $temp).TrimEnd('\') -eq ([IO.Path]::GetTempPath()).TrimEnd('\')) { Remove-Item -LiteralPath $temp -Recurse -Force }
    }
}
if ($RuntimeOnly) {return}
$options=Join-Path $PSScriptRoot 'dev-options-4.7.ini'
if (!(Test-Path -LiteralPath $options)) { [IO.File]::Copy((Join-Path $PSScriptRoot 'options-default.ini'),$options) }
[IO.File]::WriteAllText((Join-Path $vice 'game-dir.txt'),(Resolve-Path -LiteralPath $GameDirectory).Path)
Write-Host 'Ready. Open vice8\vice8-launcher.exe.'
