# Preflight the staged set before writing to the actual mods folder.
if (Get-Process vice8,larp -ErrorAction SilentlyContinue) { throw 'Close the runner before installing mods.' }
$plan = @()
foreach ($item in (Get-ChildItem -LiteralPath $mods -Recurse -File)) {
    $relative = $item.FullName.Substring($mods.Length + 1)
    $target = Join-Path $dest $relative
    $binary = $item.Extension -in '.dll','.asi'
    if ($binary -and (Test-Path -LiteralPath "$target.disabled")) { throw "Mod disabled: $relative" }
    $replace = Test-Path -LiteralPath $target
    if ($replace) {
        if (!$binary) { continue }
        if ($item.Name -in 'ViceHook.dll','SDL3.dll' -and $repo -ine '0x000NULL/vicehook') {
            continue
        }
    }
    $plan += [pscustomobject]@{source=$item.FullName;target=$target;relative=$relative;replace=$replace}
}
if (!$plan.Count) {
    # All binaries/configs already exist in mods folder; treat as up-to-date.
    $done = @()
} else {
try {
    foreach ($entry in $plan) {
        $folder = Split-Path -Parent $entry.target
        [void][IO.Directory]::CreateDirectory($folder)
        $previous = $null
        if ($entry.replace) {
            $previous = "$($entry.target).$([guid]::NewGuid()).bak"
        }
        $pending = "$($entry.target).$([guid]::NewGuid()).tmp"
        try {
            [IO.File]::Copy($entry.source,$pending)
            if ($previous) { [IO.File]::Replace($pending,$entry.target,$previous) }
            else { [IO.File]::Move($pending,$entry.target) }
            $done += [pscustomobject]@{target=$entry.target;previous=$previous}
        } finally {
            Remove-Item -LiteralPath $pending -ErrorAction SilentlyContinue
        }
        if (!$copied.Count) { $copied.Add($entry.relative) }
    }
} catch {
    foreach ($entry in $done) {
        if ($entry.previous) { [IO.File]::Copy($entry.previous,$entry.target,$true) }
        else { [IO.File]::Delete($entry.target) }
    }
    throw
}
foreach ($entry in $done) {
    if ($entry.previous) { Remove-Item -LiteralPath $entry.previous -ErrorAction SilentlyContinue }
}
}
