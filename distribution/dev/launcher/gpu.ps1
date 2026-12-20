function Test-Vice8Rdna2([int]$Vendor,[int]$Device) {
    return ($Vendor -eq 0x1002 -and (($Device -ge 0x73a0 -and $Device -le 0x73ff) -or ($Device -ge 0x7420 -and $Device -le 0x743f)))
}
function Get-RadeonUsage {
    $gpu = @(Get-ChildItem 'HKLM:\SOFTWARE\Microsoft\DirectX' | ForEach-Object {
        Get-ItemProperty -LiteralPath $_.PSPath
    } | Where-Object { $_.AdapterLuid -and (Test-Vice8Rdna2 $_.VendorId $_.DeviceId) } | Sort-Object DedicatedVideoMemory -Descending)
    $adapters = Get-CimInstance Win32_PerfFormattedData_GPUPerformanceCounters_GPUAdapterMemory
    foreach ($g in $gpu) {
        $id = '{0:x16}' -f [uint64]$g.AdapterLuid
        $name = 'luid_0x' + $id.Substring(0,8) + '_0x' + $id.Substring(8) + '_phys_0'
        $card = $adapters | Where-Object { $_.Name -eq $name } | Select-Object -First 1
        if ($card) {
            return [pscustomobject]@{Id=$name; Model=$g.Description; Used=[math]::Round($card.DedicatedUsage/1MB)
                Shared=[math]::Round($card.SharedUsage/1MB); Total=[math]::Round($g.DedicatedVideoMemory/1MB)}
        }
    }
    throw 'No discrete RDNA 2 adapter with Windows VRAM counters detected.'
}
