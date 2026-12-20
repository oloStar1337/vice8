function Get-RadeonUsage {
    $gpu = @(Get-ChildItem 'HKLM:\SOFTWARE\Microsoft\DirectX' | ForEach-Object {
        Get-ItemProperty -LiteralPath $_.PSPath
    } | Where-Object { $_.Description -like '*RX 6600 XT*' -and $_.AdapterLuid })
    $adapters = Get-CimInstance Win32_PerfFormattedData_GPUPerformanceCounters_GPUAdapterMemory
    foreach ($g in $gpu) {
        $id = '{0:x16}' -f [uint64]$g.AdapterLuid
        $name = 'luid_0x' + $id.Substring(0,8) + '_0x' + $id.Substring(8) + '_phys_0'
        $card = $adapters | Where-Object { $_.Name -eq $name } | Select-Object -First 1
        if ($card) {
            return [pscustomobject]@{Id=$name; Used=[math]::Round($card.DedicatedUsage/1MB)
                Shared=[math]::Round($card.SharedUsage/1MB); Total=[math]::Round($g.DedicatedVideoMemory/1MB)}
        }
    }
    throw 'Нет данных RX 6600 XT от Windows. Повтори замер.'
}
