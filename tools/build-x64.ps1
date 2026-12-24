$ErrorActionPreference='Stop'
$root=Split-Path -Parent $PSScriptRoot
Set-Location $root
$env:CARGO_ENCODED_RUSTFLAGS=$null
$env:RUSTFLAGS='-C target-cpu=x86-64 -C link-arg=/OPT:REF -C link-arg=/OPT:ICF'
$env:CARGO_ENCODED_RUSTFLAGS=($env:RUSTFLAGS.Split(' ') + "--remap-path-prefix=$HOME=USER") -join [char]31
$env:RUSTFLAGS=$null
$env:CARGO_PROFILE_RELEASE_DEBUG='0'
$env:CC_x86_64_pc_windows_msvc='clang-cl.exe'
$env:CXX_x86_64_pc_windows_msvc='clang-cl.exe'
$env:AR_x86_64_pc_windows_msvc='llvm-lib.exe'
$env:CFLAGS_x86_64_pc_windows_msvc='/clang:-march=x86-64'
$env:CXXFLAGS_x86_64_pc_windows_msvc='/EHsc /clang:-march=x86-64 -Wno-unused-command-line-argument'
$env:CARGO_TARGET_X86_64_PC_WINDOWS_MSVC_LINKER='lld-link.exe'
$env:VICE8_RELEASE_VERSION='1.8.1'
$env:VICE8_BUILD_ID='v1.8.1-x64-rdna2'
$target=Join-Path $root 'target'
$out=Join-Path $target 'release-package'
if (Test-Path -LiteralPath $out) {throw 'Move the previous target/release-package out of the source tree first.'}
$env:CARGO_TARGET_DIR=Join-Path $target 'runner-x64'
cargo +1.98.1-x86_64-pc-windows-msvc build --release --locked -p vice8
if ($LASTEXITCODE) {throw 'Runner build failed'}
$runner=Join-Path $env:CARGO_TARGET_DIR 'release\vice8.exe'
$env:CARGO_TARGET_DIR=Join-Path $target 'launcher-x64'
cargo +1.98.1-x86_64-pc-windows-msvc build --release --locked --manifest-path vice8-launcher/Cargo.toml
if ($LASTEXITCODE) {throw 'Launcher build failed'}
Copy-Item -LiteralPath distribution -Destination $out -Recurse
New-Item -ItemType Directory -Path "$out\vice8\bin" | Out-Null
Copy-Item -LiteralPath $runner -Destination "$out\vice8\bin"
Copy-Item -LiteralPath "$env:CARGO_TARGET_DIR\release\vice8-launcher.exe" -Destination "$out\vice8"
$wv2 = Get-ChildItem -Recurse -Filter 'WebView2Loader.dll' "$env:CARGO_TARGET_DIR\release\build" | Where-Object { $_.Directory.Name -eq 'x64' } | Select-Object -First 1 -ExpandProperty FullName
if (-not $wv2) { throw 'WebView2Loader.dll (x64) not found in launcher build output' }
Copy-Item -LiteralPath $wv2 -Destination "$out\vice8\WebView2Loader.dll"
Copy-Item -LiteralPath README.md,LICENSE,CHANGELOG.md -Destination $out
$hash=(Get-FileHash -LiteralPath $runner).Hash
$file=Join-Path $out 'vice8\BUILD.txt'
(Get-Content -LiteralPath $file) -replace '^SHA256 .*$',"SHA256 $hash" | Set-Content -LiteralPath $file -Encoding ASCII
Write-Host "Built $out"
