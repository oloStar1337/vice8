param([switch]$Check)
$ErrorActionPreference = 'Stop'
Add-Type -AssemblyName PresentationFramework
$sessionId = (Get-Process -Id $PID).SessionId
$allowed = @('chrome','msedge','firefox','brave','opera','vivaldi','yandex','Obsidian','Telegram','Discord','Spotify','RadeonSoftware','steam','vlc','mpv','Signal','WhatsApp','Slack','ms-teams')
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
function Get-ApplicationUsage($card) {
    $processes = @{}
    $groups = @{}
    foreach ($p in Get-Process) {
        $processes[$p.Id] = $p
    }
    foreach ($row in Get-CimInstance Win32_PerfFormattedData_GPUPerformanceCounters_GPUProcessMemory) {
        if ($row.Name -notmatch '^pid_(\d+)_(.+)$' -or $Matches[2] -ne $card.Id) { continue }
        $proc = $processes[[int]$Matches[1]]
        if (!$proc -or !$row.DedicatedUsage) { continue }
        $app = $proc.ProcessName
        if (!$groups.ContainsKey($app)) {
            $groups[$app] = [pscustomobject]@{Name=$app; MB=0.0; Windows=@(); Allowed=$false}
        }
        $groups[$app].MB += $row.DedicatedUsage/1MB
    }
    foreach ($group in $groups.Values) {
        $group.MB = [math]::Round($group.MB)
        if ($group.MB -lt 1) { continue }
        if ($group.Name -in $allowed) {
            $group.Windows = @($processes.Values | Where-Object {
                $_.ProcessName -eq $group.Name -and $_.SessionId -eq $sessionId -and $_.MainWindowHandle -ne 0
            } | ForEach-Object { [pscustomobject]@{Id=$_.Id; Started=$_.StartTime.Ticks} })
            $group.Allowed = $group.Windows.Count -gt 0
        }
        $group
    }
}
function Test-ActiveRunner {
    return [bool](Get-Process -Name vice8,larp -ErrorAction SilentlyContinue)
}
[xml]$layout = @'
<Window xmlns="http://schemas.microsoft.com/winfx/2006/xaml/presentation" Title="VRAM • RX 6600 XT" Width="590" Height="630" MinHeight="480" MinWidth="525" WindowStartupLocation="CenterScreen" Background="#10141E" Foreground="#EFF5FF" FontFamily="Segoe UI" FontSize="14">
<Window.Resources>
 <Style TargetType="Button"><Setter Property="Padding" Value="15,8"/><Setter Property="BorderThickness" Value="0"/><Setter Property="FontWeight" Value="SemiBold"/><Setter Property="Cursor" Value="Hand"/></Style>
</Window.Resources>
<Grid Margin="24">
 <Grid.RowDefinitions><RowDefinition Height="Auto"/><RowDefinition Height="*"/><RowDefinition Height="Auto"/></Grid.RowDefinitions>
 <StackPanel>
  <TextBlock Text="RX 6600 XT    /    ПЕРЕД ЗАЕЗДОМ" Foreground="#5EDAE7" FontWeight="SemiBold"/>
  <TextBlock Name="Usage" FontSize="24" FontWeight="SemiBold" Margin="0,6,0,10" Text="Замер видеопамяти…"/>
  <ProgressBar Name="Gauge" Height="7" Foreground="#57DEBD" Background="#2A344B" BorderThickness="0"/>
  <TextBlock Name="Detail" Foreground="#B4C3D7" Margin="0,8,0,16"/>
  <TextBlock Text="Приложения по расходу VRAM" FontWeight="SemiBold" Margin="0,0,0,6"/>
 </StackPanel>
 <Border Grid.Row="1" Background="#1B2232" CornerRadius="8" Padding="12,6">
  <ScrollViewer VerticalScrollBarVisibility="Auto" HorizontalScrollBarVisibility="Disabled"><StackPanel Name="Apps"/></ScrollViewer>
 </Border>
 <StackPanel Grid.Row="2" Margin="0,12,0,0">
  <TextBlock Text="Серые строки доступны только для просмотра. Общие ресурсы могут учитываться у нескольких процессов." TextWrapping="Wrap" Foreground="#AABAD1" FontSize="13"/>
  <TextBlock Name="Result" TextWrapping="Wrap" Foreground="#70EACF" MinHeight="46" Margin="0,10,0,4"/>
  <DockPanel LastChildFill="False">
   <Button Name="Refresh" Background="#CED8E6" Content="Обновить"/>
   <Button DockPanel.Dock="Right" Name="Release" Background="#5CE1CC" Content="Закрыть выбранные"/>
  </DockPanel>
 </StackPanel>
</Grid>
</Window>
'@
$window = [Windows.Markup.XamlReader]::Load([Xml.XmlNodeReader]::new($layout))
foreach ($key in 'Apps','Gauge','Usage','Detail','Refresh','Release','Result') {
    Set-Variable -Name "ui$key" -Value $window.FindName($key)
}
function Update-UsageView {
    $uiRelease.IsEnabled=$false
    $uiApps.Children.Clear()
    $script:checks = @()
    try {
        $card = Get-RadeonUsage
        $script:lastCard = $card
        $uiUsage.Text = "Занято $($card.Used) из $($card.Total) МиБ"
        $uiGauge.Maximum=$card.Total
        $uiGauge.Value=$card.Used
        $uiDetail.Text="Свободно около $($card.Total-$card.Used) МиБ    ·    Общая память $($card.Shared) МиБ"
        $active = Test-ActiveRunner
        foreach ($app in (Get-ApplicationUsage $card | Sort-Object MB -Descending)) {
            $line = [Windows.Controls.DockPanel]::new()
            $line.Margin='0,6'
            $value = [Windows.Controls.TextBlock]::new()
            $value.Text="$($app.MB) МиБ"
            $value.Foreground='#C6D9EE'
            [Windows.Controls.DockPanel]::SetDock($value,'Right')
            $null=$line.Children.Add($value)
            $box=[Windows.Controls.CheckBox]::new()
            $box.Content=$app.Name
            $box.Tag=$app
            $box.IsEnabled=$app.Allowed -and !$active
            $box.Foreground=if($box.IsEnabled){'#F0F6FF'}else{'#A1AEC4'}
            $box.VerticalContentAlignment='Center'
            $box.Add_Click({$uiRelease.IsEnabled = @($script:checks | Where-Object IsChecked).Count -gt 0})
            $script:checks += $box
            $null=$line.Children.Add($box)
            $null=$uiApps.Children.Add($line)
        }
        $uiResult.Text=if($active){'Идёт заезд. Доступен только мониторинг.'}else{'Выбери приложения. Закрытие потребует подтверждения.'}
    } catch { $uiResult.Text=$_.Exception.Message; $script:lastCard=$null }
}
$timer=[Windows.Threading.DispatcherTimer]::new()
$timer.Interval=[TimeSpan]::FromSeconds(5)
$timer.Add_Tick({
    $timer.Stop()
    $uiRefresh.IsEnabled=$true
    $uiApps.IsEnabled=$true
    Update-UsageView
    if($script:lastCard){
        $delta=$script:before-$script:lastCard.Used
        $change=if($delta -gt 0){"занято на $delta МиБ меньше"}elseif($delta -lt 0){"занято на $(-$delta) МиБ больше"}else{'без изменения'}
        $uiResult.Text="Запросов на закрытие: $script:sent. По всей карте сейчас $change. Фоновые процессы могут остаться."
    }
})
$uiRefresh.Add_Click({ Update-UsageView })
$uiRelease.Add_Click({
    $chosen=@($script:checks | Where-Object {$_.IsEnabled -and $_.IsChecked} | ForEach-Object {$_.Tag})
    if(!$chosen.Count){return}
    $question="Запросить закрытие окон: $($chosen.Name -join ', ')? Сначала сохрани работу. Браузер может закрыть несколько вкладок."
    if([Windows.MessageBox]::Show($window,$question,'Освобождение VRAM','YesNo','Question','No') -ne 'Yes'){return}
    if(Test-ActiveRunner){Update-UsageView;return}
    try {$script:before=(Get-RadeonUsage).Used} catch {$uiResult.Text=$_.Exception.Message;return}
    $script:sent=0
    foreach($app in $chosen) {
        if($app.Name -notin $allowed){continue}
        foreach($w in $app.Windows) {
            try {
                $proc=Get-Process -Id $w.Id
                if($proc.ProcessName -eq $app.Name -and $proc.SessionId -eq $sessionId -and
                    $proc.StartTime.Ticks -eq $w.Started -and $proc.MainWindowHandle -ne 0 -and $proc.CloseMainWindow()){
                    $script:sent++
                }
            } catch {continue}
        }
    }
    $uiRelease.IsEnabled=$false
    $uiRefresh.IsEnabled=$false
    $uiApps.IsEnabled=$false
    $uiResult.Text='Повторный замер через 5 секунд…'
    $timer.Start()
})
$window.Add_Closed({$timer.Stop()})
if($Check){
    Update-UsageView
    if(!$script:lastCard -or !$script:checks.Count){throw $uiResult.Text}
    $uiUsage.Text
    $script:checks | ForEach-Object {$_.Tag} | Format-Table Name,MB,Allowed
    if($uiRelease.IsEnabled){throw 'Unexpected selection'}
    if($script:checks | Where-Object {$_.IsEnabled -and $_.Tag.Name -notin $allowed}){throw 'Protected process'}
    $item=$script:checks | Where-Object {$_.IsEnabled} | Select-Object -First 1
    if($item){
        foreach($state in $true,$false){
            $item.IsChecked=$state
            $item.RaiseEvent([Windows.RoutedEventArgs]::new([Windows.Controls.Primitives.ButtonBase]::ClickEvent))
            if($uiRelease.IsEnabled -ne $state){throw 'Selection state mismatch'}
        }
    }
    function Test-ActiveRunner { return $true }
    Update-UsageView
    if(!$script:lastCard -or ($script:checks | Where-Object {$_.IsEnabled})){throw 'Read-only mode failed'}
    'Read-only mode OK'
    $window.Close()
    exit 0
}
$window.Add_ContentRendered({Update-UsageView})
$null=$window.ShowDialog()
