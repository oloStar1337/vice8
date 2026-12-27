param(
    [switch]$Intro,
    [switch]$SeriesX,
    [switch]$CloseChrome,
    [switch]$SkipVramPrompt,
    [switch]$PickProfile,
    [string]$Profile = 'current',
    [string]$OptionsFile = (Join-Path $PSScriptRoot 'dev-options-4.7.ini'),
    [ValidateSet('6','8')][string]$ABThreads,
    [switch]$PrepareOnly,
    [switch]$WarmAB,
    [switch]$LauncherUI,
    [switch]$WarmMain,
    [switch]$FsrResetKeep,
    [switch]$GpuProfile,
    [ValidateSet('auto','always','silent','off')][string]$AdvisorMode
)
$ErrorActionPreference = 'Stop'

$devRoot = $PSScriptRoot
$stableRoot = Join-Path (Split-Path -Parent $devRoot) 'vice8'
if ($PrepareOnly -and !$ABThreads) { throw 'PrepareOnly requires ABThreads 8 or 6.' }
if ($WarmAB -and (!$ABThreads -or $PrepareOnly)) { throw 'WarmAB requires ABThreads without PrepareOnly.' }
if ($WarmMain -and (!$LauncherUI -or $ABThreads -or $Profile -ne 'current' -or $PickProfile)) { throw 'Invalid warmup mode.' }
function Get-ActiveRunnerProcs {
    @(Get-Process vice8 -ErrorAction SilentlyContinue | Where-Object { $_.Path -and $_.Path -like '*\bin\vice8.exe' })
}
if ($ABThreads) {
    if ((Get-ActiveRunnerProcs) -or (Get-Process llama-server -ErrorAction SilentlyContinue)) { throw 'Close the runner and local model before A/B.' }
    if ($PickProfile -or $SeriesX -or $CloseChrome -or $Intro) { throw 'A/B uses fixed settings.' }
    $SkipVramPrompt = $true
    $Profile = 'current'
    $lab = Join-Path $devRoot 'ab-thin-4.7'
    if (!(Test-Path -LiteralPath $lab)) {
        New-Item -ItemType Directory -Path $lab | Out-Null
        # Snapshot both arms together. No links, production cache or rolling backups.
        foreach ($arm in '8','6') {
            $dest = Join-Path $lab $arm
            & robocopy.exe $stableRoot $dest /E /XJ /R:1 /W:1 /NFL /NDL /NJH /NJS /NP /XD cache logs
            if ($LASTEXITCODE -ge 8) { throw "Copy failed for arm $arm. Inspect $lab." }
            Copy-Item -LiteralPath $OptionsFile -Destination (Join-Path $dest 'experiment.ini')
            New-Item -ItemType Directory -Force -Path (Join-Path $dest 'logs') | Out-Null
        }
        foreach ($part in 'bin\vice8.exe','experiment.ini','data\7952987A\settings.ini') {
            if ((Get-FileHash "$lab\8\$part").Hash -ne (Get-FileHash "$lab\6\$part").Hash) {
                throw "A/B mismatch: $part"
            }
        }
        Set-Content -LiteralPath "$lab\ready.txt" -Value 'thin-4.7' -Encoding ascii
    }
    if ((Get-Content -LiteralPath "$lab\ready.txt" -Raw).Trim() -ne 'thin-4.7') { throw 'Incomplete A/B snapshot.' }
    $stableRoot = Join-Path $lab $ABThreads
    $OptionsFile = Join-Path $stableRoot 'experiment.ini'
    foreach ($part in 'bin\vice8.exe','experiment.ini','data\7952987A\settings.ini') {
        if ((Get-FileHash "$lab\8\$part").Hash -ne (Get-FileHash "$lab\6\$part").Hash) {
            throw "A/B configuration changed: $part"
        }
    }
    Write-Host "Isolated run: $stableRoot | VICE8_THIN_THREADS=$ABThreads"
}
New-Item -ItemType Directory -Force (Join-Path $stableRoot 'logs') | Out-Null
$runtimeBin = Join-Path $stableRoot 'bin'
$runnerBin = Join-Path $devRoot 'runner-bin-4.7'
$larpExe = Join-Path $runtimeBin 'vice8.exe'
$stagedExe = Join-Path $runnerBin 'vice8.exe'
$larpNext = Join-Path $runnerBin 'vice8-next.exe'
$profilesDir = Join-Path $devRoot 'profiles'

# 1. Check for already running vice8.exe (ignore standalone VICE8.exe launcher)
$existingLarp = Get-ActiveRunnerProcs
if ($existingLarp) {
    throw "Another runner is active (PID: $($existingLarp.Id -join ', ')). Exit it normally before restarting."
}

# Validate options before applying a profile or rotating save backups.
$opt = @{
    frame_rate = '60'
    stream_budget = '2200'
    card_budget = 'default'
    wave_lanes = 'default'
    darner_mouse = 'off'
    fsr_version = 'default'
    fsr_fg_version = '3.1'
    large_pages = 'off'
    not_zeroed = 'on'
    pipeline_claim_direct = 'on'
    gpu_debug = 'off'
    heap_first_lane = 'default'
    pipeline_wait = '8'
    cpu_cores = 'fast'
    compile_threads = 'max'
    leave_out = 'none'
    fg_hudless = 'on'
    heap_nonuniform = 'default'
    no_live_quads = 'default'
    amd_leave_out = 'default'
    defer_discards = 'off'
    pipeline_hold = 'drawn'
    fg_proxy = 'off'
    fg_car_fix = 'on'
    fg_edge_fix = 'off'
    record_priority = 'on'
    join_wake = 'off'
    antilag2 = 'menu'
    xess_fg = 'off'
    game_taa = 'auto'
    bindings_only = 'off'
    prompts = 'auto'
    defer_lists = 'on'
    list_priority = 'demand'
    thin_boost = 'above'
    dstorage_yield_ms = '4'
    heap_pass_helpers = 'auto'
    dstorage_priority = 'below'
    perf_overlay = 'off'
    anisotropy = '16'
    dstorage_workers = 'default'
    audio_reverb = 'on'
    keep_srv_layout = 'off'
    wait_spin_us = '50'
    rt_fast_trace = 'tlasonly'
    submit_ahead = 'on'
    rt_defer_unmap = '4'
    present_at_largest = 'off'
    keep_compute = 'default'
    pipeline_bg_threads = '4'
    keep_world_load = 'off'
    even_pacing = 'on'
    audio_lock = 'on'
    mmcss_relay = 'on'
    alias_tiled = 'on'
    fsr_fg_async = 'off'
}

if (!(Test-Path -LiteralPath $OptionsFile -PathType Leaf)) { throw "Missing launch options: $OptionsFile" }
foreach ($line in Get-Content -LiteralPath $OptionsFile) {
    $t = ($line -replace '[;#].*$', '').Trim()
    if (-not $t) { continue }
    $k, $v = $t -split '=', 2 | ForEach-Object { $_.Trim().ToLowerInvariant() }
    if ($null -eq $v -or -not $opt.ContainsKey($k)) { throw "${OptionsFile}: unknown option: $line" }
    $opt[$k] = $v
}

# Promote vice8-next.exe if staged while a prior session was running
if ($LauncherUI -and !$ABThreads -and ((Test-Path $larpNext) -or !(Test-Path $larpExe))) { throw 'Check staged build before starting.' }
if (!$ABThreads -and (Test-Path $larpNext) -and -not (Get-ActiveRunnerProcs)) {
    Move-Item $larpNext $stagedExe -Force
    Copy-Item $stagedExe $larpExe -Force
    Write-Host "Promoted vice8-next.exe -> vice8.exe (runner-bin-4.7 & vice8\bin)" -ForegroundColor DarkGray
}

if (-not (Test-Path $larpExe)) {
    if ($ABThreads) { throw 'Missing A/B binary.' }
    if (Test-Path $stagedExe) {
        Copy-Item $stagedExe $larpExe -Force
    } else {
        throw "VICE8 runner not found at $larpExe"
    }
}

$gameFile = Join-Path $stableRoot 'game-dir.txt'
if (-not (Test-Path $gameFile)) { throw "Missing $gameFile" }
$gameDir = (Get-Content -LiteralPath $gameFile -Encoding UTF8 -TotalCount 1).Trim()
$title = Join-Path $gameDir 'game_scarlett_master.exe'
if (-not (Test-Path -LiteralPath $title)) { throw "Missing game executable at $title" }

# 2. Resolve and apply RAGE9 settings.ini profile
$profilePath = $null
if ($PickProfile -and (Test-Path $profilesDir)) {
    $avail = @(Get-ChildItem $profilesDir -Filter '*.ini' | Sort-Object Name)
    if ($avail.Count -gt 0) {
        Write-Host "`n=== Select RAGE9 Graphics Profile (VICE8 8 GB tuned) ===" -ForegroundColor Cyan
        Write-Host "  0. [Current] Use vice8\data\7952987A\settings.ini"
        for ($i = 0; $i -lt $avail.Count; $i++) {
            $base = [System.IO.Path]::GetFileNameWithoutExtension($avail[$i].Name)
            Write-Host ("  {0}. {1}" -f ($i + 1), $base)
        }
        $pick = Read-Host "Choose profile number [0-$($avail.Count), Enter=0]"
        if ($pick -eq '') { $pick = '0' }
        $idx = 0
        if ([int]::TryParse($pick, [ref]$idx) -and $idx -ge 1 -and $idx -le $avail.Count) {
            $Profile = [System.IO.Path]::GetFileNameWithoutExtension($avail[$idx - 1].Name)
        } elseif ($idx -eq 0) {
            $Profile = ''
        }
    }
}

$gameSettings = Join-Path $stableRoot 'data\7952987A\settings.ini'
if ($Profile -eq 'current') { $Profile = '' }
function Assert-FrameGenerationProfile([string]$SettingsPath, [string]$KeepLayout) {
    if ($KeepLayout -notin 'on','off') { throw "Invalid keep_srv_layout: $KeepLayout" }
    if ($KeepLayout -eq 'off') { return }
    foreach ($line in Get-Content -LiteralPath $SettingsPath) {
        if ($line -match '^\s*frame_generation\s*=\s*2x\s*(?:[;#]|$)') {
            throw 'FSR FG 2x requires keep_srv_layout = off.'
        }
    }
}
if ($Profile) {
    $candidate = if (Test-Path $Profile) { $Profile } else { Join-Path $profilesDir "$Profile.ini" }
    if (-not (Test-Path $candidate)) {
        throw "Profile not found: $candidate"
    }
    $profilePath = (Resolve-Path -LiteralPath $candidate).Path
    Assert-FrameGenerationProfile $profilePath $opt['keep_srv_layout']
    $Profile = [System.IO.Path]::GetFileNameWithoutExtension($profilePath)
    New-Item -ItemType Directory -Force (Split-Path -Parent $gameSettings) | Out-Null
    Copy-Item $profilePath $gameSettings -Force
    Write-Host "Applied RAGE9 profile [$Profile] -> $gameSettings" -ForegroundColor Green
} else {
    Assert-FrameGenerationProfile $gameSettings $opt['keep_srv_layout']
}

# 3. VRAM Guard: inspect Dedicated VRAM consumers (RDNA 2)
Write-Host "`n=== VRAM Guard (RDNA 2) ===" -ForegroundColor Cyan
$vramRows = @()
try {
    $samples = Get-Counter '\GPU Process Memory(*)\Dedicated Usage' -ErrorAction SilentlyContinue |
        Select-Object -ExpandProperty CounterSamples |
        Where-Object { $_.CookedValue -gt 40MB }
    foreach ($s in ($samples | Sort-Object CookedValue -Descending)) {
        $pid_ = if ($s.InstanceName -match 'pid_(\d+)') { [int]$Matches[1] } else { 0 }
        $pname = (Get-Process -Id $pid_ -ErrorAction SilentlyContinue).ProcessName
        if (-not $pname) { $pname = "pid_$pid_" }
        $vramRows += [PSCustomObject]@{
            PID = $pid_
            Process = $pname
            DedicatedMB = [math]::Round($s.CookedValue / 1MB, 1)
        }
    }
} catch { }

if ($vramRows.Count -gt 0) {
    $vramRows | Format-Table -AutoSize
    $totalBg = [math]::Round(($vramRows | Measure-Object -Property DedicatedMB -Sum).Sum, 1)
    Write-Host ("Total background Dedicated VRAM (>40 MB): {0} MB" -f $totalBg) -ForegroundColor $(if ($totalBg -gt 1100) { 'Yellow' } else { 'Green' })
    $chromeProcs = Get-Process chrome -ErrorAction SilentlyContinue
    $chromeMb = [math]::Round((($vramRows | Where-Object { $_.Process -eq 'chrome' } | Measure-Object -Property DedicatedMB -Sum).Sum), 1)
    if ($chromeProcs -and ($CloseChrome -or $chromeMb -gt 300)) {
        if ($CloseChrome) {
            Write-Host "Closing Chrome ($chromeMb MB Dedicated VRAM)..." -ForegroundColor Yellow
            $chromeProcs | Stop-Process -Force -ErrorAction SilentlyContinue
            Start-Sleep -Seconds 1
        } elseif (-not $SkipVramPrompt) {
            $ans = Read-Host "Chrome is holding $chromeMb MB VRAM. Close Chrome? [y/N]"
            if ($ans -match '^[yYdD]') {
                $chromeProcs | Stop-Process -Force -ErrorAction SilentlyContinue
                Start-Sleep -Seconds 1
            }
        }
    }
} else {
    Write-Host "No processes > 40 MB Dedicated VRAM found." -ForegroundColor Green
}

# 4. Rolling Save Backup (keep last 10)
$savesSrc = Join-Path $stableRoot 'data\7952987A\saves'
$bakRoot = Join-Path $devRoot 'backups'
if (!$ABThreads -and !$WarmMain -and (Test-Path $savesSrc)) {
    $ts = Get-Date -Format 'yyyy-MM-dd_HHmmss'
    $bakDst = Join-Path $bakRoot "saves47_$ts"
    New-Item -ItemType Directory -Force $bakDst | Out-Null
    Copy-Item $savesSrc $bakDst -Recurse -Force
    $oldBaks = Get-ChildItem $bakRoot -Directory -Filter 'saves47_*' | Sort-Object Name -Descending | Select-Object -Skip 10
    foreach ($ob in $oldBaks) {
        Remove-Item $ob.FullName -Recurse -Force -ErrorAction SilentlyContinue
    }
    Write-Host "Save backup created: $bakDst" -ForegroundColor DarkGray
}

# Preserve only launcher choices while clearing inherited tuning variables.
$disabledMods = $env:VICE8_NO_MODS -eq '1'
$bridgePort = if($env:VICE8_LIVE_BRIDGE_PORT){$env:VICE8_LIVE_BRIDGE_PORT}else{$env:LARP_LIVE_BRIDGE_PORT}
$requestedTheme = $env:VICE8_OVERLAY_THEME
Get-ChildItem env:VICE8_* -ErrorAction SilentlyContinue | ForEach-Object { Remove-Item "env:$($_.Name)" }
if($bridgePort -and $bridgePort.Trim() -match '^[0-9]{1,5}$' -and [int]$bridgePort -gt 0 -and [int]$bridgePort -le 65535){$env:VICE8_LIVE_BRIDGE_PORT=$bridgePort.Trim()}
if($disabledMods){$env:VICE8_NO_MODS='1'}
if($requestedTheme -in 'vice','obsidian','leonida','ocean'){$env:VICE8_OVERLAY_THEME=$requestedTheme}
# Let the runner choose 2..8 translators based on available logical processors.
if($GpuProfile -and !$ABThreads -and !$WarmMain){$env:VICE8_CARD_TIMES='1'}
if($FsrResetKeep -and !$ABThreads -and !$WarmMain){$env:VICE8_FSR_RESET_KEEP='1'}
$env:VICE8_CACHE_DIR = Join-Path $stableRoot 'cache'
$env:VICE8_DATA_DIR = Join-Path $stableRoot 'data'
$env:VICE8_DLSS_PATH = Join-Path $runtimeBin 'dlss'
$env:VICE8_FSR_PATH = Join-Path $runtimeBin 'fsr'
New-Item -ItemType Directory -Force $env:VICE8_CACHE_DIR, $env:VICE8_DATA_DIR | Out-Null

if ($opt['frame_rate'] -ne 'default') { $env:VICE8_FRAME_RATE = $opt['frame_rate'] }
if ($opt['wave_lanes'] -ne 'default') { $env:VICE8_HOST_MAX_WAVE = $opt['wave_lanes'] }
if ($opt['darner_mouse'] -eq 'on') { $env:VICE8_MNK = '1' }
if ($opt['fsr_version'] -and $opt['fsr_version'] -ne 'default') { $env:VICE8_FSR_VERSION = $opt['fsr_version'] }
if ($opt['fsr_fg_version'] -ne 'default') { $env:VICE8_FSR_FG_VERSION = $opt['fsr_fg_version'] }
if ($opt['large_pages'] -eq 'on') { $env:VICE8_LARGE_PAGES = '1' }
if ($opt['not_zeroed'] -eq 'off') { $env:VICE8_NOT_ZEROED = '0' }
if ($opt['pipeline_claim_direct'] -eq 'off') { $env:VICE8_PIPELINE_CLAIM_DIRECT = '0' }
if ($opt['gpu_debug'] -eq 'on') { $env:VICE8_D3D12_DRED = '1' }
if ($opt['pipeline_wait'] -ne 'full') { $env:VICE8_PIPELINE_WAIT_MS = $opt['pipeline_wait'] }
if ($opt['cpu_cores'] -ne 'fast') { $env:VICE8_CORES = $opt['cpu_cores'] }
if ($opt['compile_threads'] -ne 'default') { $env:VICE8_PRELOAD_THREADS = $opt['compile_threads'] }
if ($opt['leave_out'] -ne 'none') { $env:VICE8_LEAVE_OUT = $opt['leave_out'] }
if ($opt['fg_hudless'] -eq 'off') { $env:VICE8_FG_HUDLESS = '0' }
if ($opt['heap_nonuniform'] -ne 'default') { $env:VICE8_HEAP_NONUNIFORM = $opt['heap_nonuniform'] }
if ($opt['no_live_quads'] -eq 'off') { $env:VICE8_NO_LIVE_QUADS = '0' }
elseif ($opt['no_live_quads'] -ne 'default') { $env:VICE8_NO_LIVE_QUADS = $opt['no_live_quads'] }
if ($opt['amd_leave_out'] -ne 'default') { $env:VICE8_AMD_LEAVE_OUT = $opt['amd_leave_out'] }
if ($opt['defer_discards'] -eq 'on') { $env:VICE8_DEFER_DISCARDS = '1' }
if ($opt['pipeline_hold'] -eq 'drawn') { $env:VICE8_PIPELINE_HOLD = 'drawn' }
if ($opt['fg_proxy'] -eq 'on') { $env:VICE8_FSR_FG_PROXY = '1' }
if ($opt['fg_car_fix'] -eq 'off') { $env:VICE8_FG_CAR_FIX = '0' }
if ($opt['fg_edge_fix'] -eq 'off') { $env:VICE8_FG_EDGE_FIX = '0' }
$env:VICE8_RECORD_PRIORITY = $opt['record_priority']
if ($opt['join_wake'] -ne 'off') { $env:VICE8_JOIN_WAKE = $(if ($opt['join_wake'] -eq 'on') { '1' } else { $opt['join_wake'] }) }
if ($opt['xess_fg'] -ne 'off') { $env:VICE8_XESS_FG = $opt['xess_fg']; $env:VICE8_XESS_PATH = Join-Path $runtimeBin 'xess' }
if ($opt['game_taa'] -eq 'keep') { $env:VICE8_KEEP_GAME_TAA = '1' }
if ($opt['bindings_only'] -eq 'on') { $env:VICE8_BINDINGS_ONLY = '1' }
if ($opt['prompts'] -ne 'auto') { $env:VICE8_PROMPTS = $opt['prompts'] }
if ($opt['antilag2'] -eq 'on') { $env:VICE8_ANTILAG2 = '1' }
if ($opt['antilag2'] -eq 'off') { $env:VICE8_ANTILAG2 = '0' }
if ($opt['heap_first_lane'] -eq 'on') { $env:VICE8_HEAP_FIRST_LANE = '1' }
if ($opt['heap_first_lane'] -eq 'off') { $env:VICE8_HEAP_FIRST_LANE = '0' }
if ($opt['defer_lists'] -eq 'on') { $env:VICE8_DEFER_LISTS = '1' } elseif ($opt['defer_lists'] -eq 'off') { $env:VICE8_DEFER_LISTS = '0' }
if ($opt['list_priority'] -ne 'demand') { $env:VICE8_THIN_PRIORITY = $opt['list_priority'] }
if ($opt['thin_boost'] -notin 'above', 'default') { $env:VICE8_THIN_BOOST = $opt['thin_boost'] }
if ($opt['dstorage_yield_ms'] -eq 'off') { $env:VICE8_DSTORAGE_YIELD_MS = '0' } elseif ($opt['dstorage_yield_ms'] -match '^[0-9]+$' -and $opt['dstorage_yield_ms'] -ne '4') { $env:VICE8_DSTORAGE_YIELD_MS = $opt['dstorage_yield_ms'] }
if ($opt['heap_pass_helpers'] -notin 'auto', 'default') { $env:VICE8_HEAP_PASS_HELPERS = $opt['heap_pass_helpers'] }
if ($opt['dstorage_priority'] -ne 'default') { $env:VICE8_DSTORAGE_PRIORITY = $opt['dstorage_priority'] }
if ($opt['perf_overlay'] -in 'on', 'large') { $env:VICE8_PERF_OVERLAY = '1' } elseif ($opt['perf_overlay'] -in 'small', 'mini') { $env:VICE8_PERF_OVERLAY = 'mini' }
if ($opt['anisotropy'] -match '^[0-9]+$' -and [int]$opt['anisotropy'] -ge 2) { $env:VICE8_ANISOTROPY = $opt['anisotropy'] }
if ($opt['dstorage_workers'] -match '^[1-9][0-9]*$') { $env:VICE8_DSTORAGE_WORKERS = $opt['dstorage_workers'] }
if ($opt['audio_reverb'] -eq 'off') { $env:VICE8_DSP_CONVOLVE = '0' }
if ($opt['keep_srv_layout'] -eq 'on') { $env:VICE8_KEEP_SRV_LAYOUT = '1' }
if ($opt['wait_spin_us'] -match '^[1-9][0-9]*$') { $env:VICE8_WAIT_SPIN_US = $opt['wait_spin_us'] }
if ($opt['rt_fast_trace'] -ne 'default') { $env:VICE8_RT_FAST_TRACE = $opt['rt_fast_trace'] }
if ($opt['submit_ahead'] -eq 'on') { $env:VICE8_SUBMIT_AHEAD = '1' }
if ($opt['rt_defer_unmap'] -ne 'default') { $env:VICE8_RT_DEFER_UNMAP = $opt['rt_defer_unmap'] }
if ($opt['present_at_largest'] -eq 'on') { $env:VICE8_PRESENT_AT_LARGEST = '1' }
if ($opt['keep_compute'] -ne 'default') { $env:VICE8_KEEP_COMPUTE = $opt['keep_compute'] }
if ($opt['pipeline_bg_threads'] -match '^[1-9][0-9]*$') { $env:VICE8_PIPELINE_BACKGROUND_THREADS = $opt['pipeline_bg_threads'] }
if ($opt['keep_world_load'] -eq 'on') { $env:VICE8_KEEP_WORLD_LOAD = '1' } elseif ($opt['keep_world_load'] -eq 'off') { $env:VICE8_KEEP_WORLD_LOAD = '0' }
if ($opt['even_pacing'] -eq 'on') { $env:VICE8_EVEN_PACING = '1' }
if ($opt['audio_lock'] -eq 'on') { $env:VICE8_AUDIO_LOCK = '1' }
if ($opt['mmcss_relay'] -eq 'on') { $env:VICE8_MMCSS_RELAY = '1' }
if ($opt['alias_tiled'] -eq 'on') { $env:VICE8_ALIAS_TILED = '1' } elseif ($opt['alias_tiled'] -eq 'off') { $env:VICE8_ALIAS_TILED = '0' }
if ($opt['fsr_fg_async'] -eq 'on') { $env:VICE8_FSR_FG_ASYNC = '1' }
if ($ABThreads -or $WarmMain) {
    if ($ABThreads) { $env:VICE8_THIN_THREADS = $ABThreads }
    if ($WarmAB -or $WarmMain) {
        $logsDir = Join-Path $stableRoot 'logs'
        New-Item -ItemType Directory -Force $logsDir | Out-Null
        $log = Join-Path $logsDir 'prepare-shaders.log'
        Write-Host "Offline preparation: $env:VICE8_CACHE_DIR"
        $warm = Start-Process -FilePath $larpExe -WorkingDirectory $runtimeBin -WindowStyle Hidden -PassThru `
            -ArgumentList @('prepare-shaders', "`"$gameDir`"", '--pipelines') `
            -RedirectStandardOutput $log -RedirectStandardError "$log.err"
        $null = $warm.Handle
        $warm.WaitForExit()
        Write-Host "Warmup exit: $($warm.ExitCode)"
        if ($warm.ExitCode -ne 0 -and (Test-Path -LiteralPath "$log.err")) {
            $errTail = (Get-Content -LiteralPath "$log.err" -Tail 8 -ErrorAction SilentlyContinue) -join "`n"
            if ($errTail) { [Console]::Error.WriteLine($errTail) }
        }
        exit $warm.ExitCode
    }
    if ($PrepareOnly) {
        Write-Host "Ready without starting game. Cache: $env:VICE8_CACHE_DIR | Data: $env:VICE8_DATA_DIR"
        exit 0
    }
}

# 6. Prepare isolated run log directory
$runTs = Get-Date -Format 'yyyy-MM-dd_HHmmss'
$installed=(Get-FileHash -LiteralPath $larpExe -Algorithm SHA256).Hash
$buildFile=Join-Path $stableRoot 'BUILD.txt'
$buildTag="vice8-$($installed.Substring(0,12).ToLowerInvariant())"
if(Test-Path -LiteralPath $buildFile -PathType Leaf){
    $info=Get-Content -LiteralPath $buildFile -Raw -Encoding UTF8
    if($info -match "(?m)^SHA256 $installed\s*$" -and $info -match '(?m)^RunTag (vice8-[0-9A-Za-z._-]+)\s*$'){
        $buildTag=$Matches[1]
    }
}
$suffix=if($ABThreads){"ab-thin-$ABThreads"}elseif($Profile){"$buildTag-$Profile"}else{$buildTag}
if ($FsrResetKeep -and !$ABThreads) { $suffix += '-reset-keep' }
if($GpuProfile -and !$ABThreads){$suffix += '-gpu'}
$runDir = Join-Path $devRoot "runs\${runTs}_${suffix}"
New-Item -ItemType Directory -Force $runDir | Out-Null
$logOut = Join-Path $runDir 'play.log'
$logErr = Join-Path $runDir 'play.log.err'
$telemCsv = Join-Path $runDir 'vram-telemetry.csv'
Copy-Item $OptionsFile (Join-Path $runDir 'dev-options.ini') -Force -ErrorAction SilentlyContinue
Copy-Item $gameSettings (Join-Path $runDir 'settings.ini') -Force -ErrorAction SilentlyContinue

try {
    $gpu = Get-CimInstance Win32_VideoController | Where-Object { $_.Name -notmatch 'Basic|Virtual|Remote' }
    $cpu = (Get-CimInstance Win32_Processor | Select-Object -First 1).Name
    $os = Get-CimInstance Win32_OperatingSystem
    $sys = @(
        "runner:   $buildTag ($larpExe)"
        "sha256:   $installed"
        "profile:  $suffix"
        "graphics: " + (($gpu | ForEach-Object { "$($_.Name) (driver $($_.DriverVersion))" }) -join '; ')
        "cpu:      $cpu"
        ("ram:      {0:N1} GB, commit limit {1:N1} GB" -f ($os.TotalVisibleMemorySize / 1MB), ($os.TotalVirtualMemorySize / 1MB))
        "console:  Xbox Series $(if ($SeriesX) { 'X' } else { 'S' })"
        "options:  " + (($opt.Keys | Sort-Object | ForEach-Object { "$_=$($opt[$_])" }) -join ' ')
    )
    Set-Content -Path (Join-Path $runDir 'system.log') -Value $sys -Encoding utf8
} catch { }

$args_ = @('run', "`"$title`"", '--execute')
if (-not $SeriesX) { $args_ += @('--console', 'series-s') }
if ($opt['stream_budget'] -ne 'default') { $args_ += @('--stream-budget', $opt['stream_budget']) }
if ($opt['card_budget'] -match '^[1-9][0-9]*$') { $args_ += @('--card-budget', $opt['card_budget']) }
$args_ += '--'
if (-not $Intro) { $args_ += '-skipToIIS' }

Write-Host "`nLaunching VICE8 [$suffix] (x86-64 / RDNA 2):" -ForegroundColor Green
Write-Host "  exe:     $larpExe"
Write-Host "  console: Xbox Series $(if ($SeriesX) { 'X' } else { 'S' }) | stream_budget=$($opt['stream_budget']) | anisotropy=$($opt['anisotropy'])x | gpu_debug=$($opt['gpu_debug']) | pipeline_hold=$($opt['pipeline_hold'])"
Write-Host "  logs:    $runDir"
Write-Host "  VRAM telemetry recording every 2s -> vram-telemetry.csv" -ForegroundColor DarkGray

Set-Content -Path $telemCsv -Value 'timestamp_iso,elapsed_s,larp_dedicated_mb,larp_shared_mb,bg_dedicated_mb,total_dedicated_mb,working_set_mb' -Encoding ascii

if (!$env:VICE8_OVERLAY_THEME) {
    $themeFile = Join-Path $devRoot 'launcher\theme.txt'
    if (Test-Path -LiteralPath $themeFile) {
        $tVal = ([IO.File]::ReadAllText($themeFile)).Trim().ToLowerInvariant()
        if ($tVal -in 'vice','obsidian','leonida','ocean') { $env:VICE8_OVERLAY_THEME = $tVal }
    }
}
Set-Location $runtimeBin
$sw = [System.Diagnostics.Stopwatch]::StartNew()
$p = Start-Process -FilePath $larpExe -ArgumentList $args_ -NoNewWindow -PassThru `
    -RedirectStandardOutput $logOut -RedirectStandardError $logErr
$null = $p.Handle
$larpPid = $p.Id
$pyCmd = Join-Path $env:LOCALAPPDATA 'Programs\Python\Python314\python.exe'
if (!(Test-Path $pyCmd)) { $pyCmd = (Get-Command py.exe,python.exe -ErrorAction SilentlyContinue | Select-Object -First 1).Source }
$advisor = Join-Path $devRoot 'larp-live-mcp\advisor.py'
if (!$pyCmd) { $AdvisorMode='off' }
if (!$AdvisorMode) { $AdvisorMode = if ($ABThreads) { 'auto' } else { 'off' } }
$observer = $null
if ($AdvisorMode -ne 'off') {
    try {
        $observer = Start-Process -FilePath $pyCmd -WindowStyle Hidden -PassThru `
            -ArgumentList @('-B','-X','utf8',"`"$advisor`"",'--run',"`"$runDir`"",'--watch',$larpPid,'--mode',$AdvisorMode) `
            -RedirectStandardOutput "$runDir\advisor.log" -RedirectStandardError "$runDir\advisor.err"
        $null = $observer.Handle
        Write-Host "Performance Advisor: $AdvisorMode (PID $($observer.Id))"
    } catch { Write-Warning "Advisor unavailable: $_" }
}

# 7. Lightweight 2-second DXGI/WDDM GPU memory sampler while game runs
while (-not $p.HasExited) {
    Start-Sleep -Seconds 2
    if ($p.HasExited) { break }
    try {
        $p.Refresh()
        $wsMb = [math]::Round($p.WorkingSet64 / 1MB, 1)
        $larpDed = 0.0; $larpShr = 0.0; $bgDed = 0.0
        $cSamples = Get-Counter '\GPU Process Memory(*)\Dedicated Usage','\GPU Process Memory(*)\Shared Usage' -ErrorAction SilentlyContinue |
            Select-Object -ExpandProperty CounterSamples
        foreach ($cs in $cSamples) {
            $isLarp = $cs.InstanceName -match "pid_${larpPid}_"
            if ($cs.Path -like '*\Dedicated Usage') {
                $mb = $cs.CookedValue / 1MB
                if ($isLarp) { $larpDed += $mb } else { $bgDed += $mb }
            } elseif ($cs.Path -like '*\Shared Usage' -and $isLarp) {
                $larpShr += ($cs.CookedValue / 1MB)
            }
        }
        $totDed = $larpDed + $bgDed
        $inv = [System.Globalization.CultureInfo]::InvariantCulture
        $line = [string]::Format($inv, "{0},{1:F1},{2:F1},{3:F1},{4:F1},{5:F1},{6:F1}", (Get-Date -Format 'o'), $sw.Elapsed.TotalSeconds, $larpDed, $larpShr, $bgDed, $totDed, $wsMb)
        Add-Content -Path $telemCsv -Value $line -Encoding ascii
    } catch { }
}
$p.WaitForExit()
$sw.Stop()

Write-Host "`n=== Post-Run Summary (Duration: $([math]::Round($sw.Elapsed.TotalSeconds,1))s, ExitCode: $($p.ExitCode)) ===" -ForegroundColor Cyan
$analyzer = Join-Path $devRoot 'analyze_runs.py'
if ($observer) {
    if (!$observer.WaitForExit(7000) -or $observer.ExitCode -ne 0) {
        Write-Warning "Check $runDir\advisor.err"
    }
}
if ($AdvisorMode -ne 'off') {
    & $pyCmd -B -X utf8 $advisor --run $runDir | Out-Null
    if ($LASTEXITCODE) { Write-Warning "Advisor report incomplete." }
    else { Write-Host "Report: $runDir\advisor.md" }
}
if ($pyCmd -and (Test-Path $analyzer)) {
    & $pyCmd $analyzer --run $runDir
}
exit $p.ExitCode
