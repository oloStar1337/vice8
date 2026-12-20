param([switch]$Check,[switch]$ProfileNext,[switch]$PreviewRC,[switch]$Maximized,[string]$Preview,[int]$PreviewWidth=1120,[int]$PreviewHeight=720)
$ErrorActionPreference='Stop'
$env:PSModulePath="$PSHOME\Modules;$env:PSModulePath"
Import-Module "$PSHOME\Modules\Microsoft.PowerShell.Utility\Microsoft.PowerShell.Utility.psd1" -Force
Add-Type -AssemblyName PresentationFramework, PresentationCore, WindowsBase
[Windows.Media.RenderOptions]::ProcessRenderMode='SoftwareOnly'
. "$PSScriptRoot\gpu.ps1"
$dev=Split-Path $PSScriptRoot
$main=Join-Path (Split-Path $dev) 'vice8'
$history=Join-Path $dev 'runs'
$backup=Join-Path $PSScriptRoot 'recovery'
$py=Join-Path $env:LOCALAPPDATA 'Programs\Python\Python314\python.exe'
if(!(Test-Path $py)){$py='py.exe'}
$pwshExe=Join-Path $PSHOME 'powershell.exe'
[xml]$x=Get-Content "$PSScriptRoot\window.xaml" -Raw -Encoding UTF8
$win=[Windows.Markup.XamlReader]::Load([Xml.XmlNodeReader]::new($x))
$ui=@{}
foreach($node in $x.SelectNodes('//*[@*[local-name()="Name"]]')){
    $key=$node.GetAttribute('Name','http://schemas.microsoft.com/winfx/2006/xaml')
    if($key){$ui[$key]=$win.FindName($key)}
}
$win.Icon=[Windows.Media.Imaging.BitmapFrame]::Create([uri]"$dev\larp-8gb.ico")
$ui.Art.ImageSource=[Windows.Media.Imaging.BitmapImage]::new([uri]"$PSScriptRoot\coast.png")
$win.Height=[Math]::Min($win.Height,[Windows.SystemParameters]::WorkArea.Height)

$script:worker=$null
$script:pending=$false
$script:warming=$false
$script:tab=0
$script:lastCard=$null
$script:loaded=$false
$fields=[ordered]@{
'frame_rate'='Лимит FPS|30|40|60|default'
'frame_generation'='Генерация кадров|off|2x'
'upscaler_mode'='Качество FSR|native|quality|balanced|performance'
'upscaler_sharpening'='Резкость|off|0.2|0.4|0.5|0.6|0.8'
'texture_detail'='Детализация текстур|1 level down|2 levels down'
'motion_blur'='Размытие движения|off|on'
'stream_budget'='Стриминг, МиБ|2000|2200'
'anisotropy'='Анизотропная фильтрация|4|8|16'
'rt_fast_trace'='Трассировка лучей|tlasonly|all|default'
'list_priority'='Приоритет трансляторов|demand|above|normal'
'thin_boost'='Ускорение при ожидании|above|highest'
'dstorage_yield_ms'='DirectStorage, мс|0|4|8'
'alias_tiled'='Тайловый пул памяти|on|off'
'even_pacing'='Ровный вывод кадров|on|off'
'perf_overlay'='Оверлей F9|off|mini|large'
}
$gameKeys=@('frame_generation','upscaler_mode','upscaler_sharpening','texture_detail','motion_blur')
$boxes=@{}
$fieldLabels=@{}
$langFile=Join-Path $PSScriptRoot 'lang.txt'
$script:lang=if(Test-Path -LiteralPath $langFile){([IO.File]::ReadAllText($langFile)).Trim().ToLowerInvariant()}else{'ru'}
if($script:lang -notin 'ru','en'){$script:lang='ru'}
$namesRu=@{'1 level down'='На уровень ниже';'2 levels down'='На два уровня ниже';'off'='Выкл.';'on'='Вкл.';'quality'='Качество';'native'='Нативное';'balanced'='Баланс';'performance'='Производительность';'demand'='По запросу';'normal'='Обычный';'above'='Выше обычного';'highest'='Максимальный';'default'='По умолчанию';'tlasonly'='Только TLAS';'all'='Все структуры';'mini'='Компактный';'large'='Полный'}
$namesEn=@{'1 level down'='1 level down';'2 levels down'='2 levels down';'off'='Off';'on'='On';'quality'='Quality';'native'='Native';'balanced'='Balanced';'performance'='Performance';'demand'='On demand';'normal'='Normal';'above'='Above normal';'highest'='Highest';'default'='Default';'tlasonly'='TLAS only';'all'='All structures';'mini'='Compact';'large'='Full'}
$fieldLabelsEn=@{
'frame_rate'='FPS Limit';'frame_generation'='Frame Generation';'upscaler_mode'='FSR Quality';'upscaler_sharpening'='Sharpening';
'texture_detail'='Texture Detail';'motion_blur'='Motion Blur';'stream_budget'='Streaming, MiB';'anisotropy'='Anisotropy';
'rt_fast_trace'='Ray Tracing';'list_priority'='Translator Priority';'thin_boost'='Wait Boost';'dstorage_yield_ms'='DirectStorage, ms';
'alias_tiled'='Tiled Alias Pool';'even_pacing'='Even Frame Pacing';'perf_overlay'='F9 Overlay'
}
$names=if($script:lang -eq 'en'){$namesEn}else{$namesRu}
function Add-Choice($c,$v){
    $item=[Windows.Controls.ComboBoxItem]::new()
    $item.Tag=$v
    $item.Content=if($names.ContainsKey($v)){$names[$v]}else{$v}
    $null=$c.Items.Add($item)
}
foreach($key in $fields.Keys){
    $items=$fields[$key].Split('|')
    $p=[Windows.Controls.StackPanel]::new()
    $p.Margin='8,5'
    $lbl=[Windows.Controls.TextBlock]::new()
    $lbl.Text=$items[0];$lbl.Margin='0,0,0,6';$lbl.Foreground='#CFD3E5'
    $c=[Windows.Controls.ComboBox]::new()
    $c.Height=34
    $c.SelectedValuePath='Tag'
    foreach($v in $items[1..($items.Count-1)]){Add-Choice $c $v}
    $c.Add_SelectionChanged({if($script:loaded){$script:pending=$true;$ui.Status.Text='Есть несохранённые изменения.'}})
    $boxes[$key]=$c
    $fieldLabels[$key]=$lbl
    $null=$p.Children.Add($lbl);$null=$p.Children.Add($c);$null=$ui.Fields.Children.Add($p)
}
$advisorRu=@('Авто  ·  только предупреждения','Всегда показывать','Тихо  ·  только отчёт','Выключен')
$advisorEn=@('Auto  ·  warnings only','Always show','Silent  ·  report only','Off')
foreach($a in $advisorRu){$null=$ui.Advisor.Items.Add($a)}
$ui.Advisor.SelectedIndex=0
function Read-Values($file){
    $map=@{}
    foreach($line in Get-Content -LiteralPath $file -Encoding UTF8){
        if($line -match '^\s*([\w_]+)\s*=\s*([^#;]+)'){$map[$Matches[1]]=$Matches[2].Trim()}
    }
    return $map
}
function Test-Busy {
    return (($script:worker -and !$script:worker.HasExited) -or [bool](Get-Process vice8,larp -ErrorAction SilentlyContinue))
}
function Confirm-Action($message){
    if($Check){throw 'Interactive action during check'}
    return [Windows.MessageBox]::Show($win,$message,'VICE8','YesNo','Question','No') -eq 'Yes'
}
function Show-Failure($ex){
    $ui.Status.Text=$ex.Exception.Message
    if($Check){throw $ex}
}
function Read-Profile {
    $script:loaded=$false
    $script:values=Read-Values $script:opt
    $gameValues=Read-Values $script:gset
    foreach($k in ($gameKeys+@('resolution','upscaler'))){$script:values[$k]=$gameValues[$k]}
    $script:sourceHash=@((Get-FileHash -LiteralPath @($script:opt,$script:gset)).Hash)
    foreach($k in $fields.Keys){
        $v=$script:values[$k]
        if(!$v){throw "Нет параметра $k"}
        if($v -notin $boxes[$k].Items.Tag){Add-Choice $boxes[$k] $v}
        $boxes[$k].SelectedValue=$v
    }
    $v=$script:values
    $limitWord=if($script:lang -eq 'en'){'Limit'}else{'Лимит'}
    $ui.Summary.Text="$($v.resolution)   /   $($v.upscaler.ToUpper()) $($v.upscaler_mode)   /   FG $($v.frame_generation)   /   $limitWord $($v.frame_rate)"
    $script:pending=$false
    $script:loaded=$true
    $ui.Status.Text="Профиль загружен   ·   Стриминг $($v.stream_budget) МиБ"
    if(Test-Path $script:log){
        $line=Get-Content $script:log -Tail 12 | Where-Object {$_ -match 'prepared\s+\d+/'} | Select-Object -Last 1
        if($line -match 'prepared\s+(\d+)/\d+ shaders'){$ui.Status.Text+="   ·   Прогрето шейдеров: $($Matches[1])"}
    }
}
function Get-Edit($file,$keys){
    $text=[IO.File]::ReadAllText($file)
    foreach($k in $keys){
        $val=$boxes[$k].SelectedValue
        if(!$val){throw "Выбери значение $k"}
        if($val -eq $script:values[$k]){continue}
        $re=[regex]("(?m)^([ \t]*"+$k+"[ \t]*=[ \t]*)[^;\r\n#]*?(?=[ \t]*(?:[;#]|\r?$))")
        if($re.Matches($text).Count -ne 1){throw "Проверь $k в $file"}
        $text=$re.Replace($text,('$'+'{1}'+$val))
    }
    return $text
}
function Save-Profile([bool]$undo){
    if((Test-Busy) -or !$script:loaded){throw 'Профиль сейчас недоступен для записи.'}
    $files=@($script:opt,$script:gset)
    if((@( (Get-FileHash -LiteralPath $files).Hash ) -join '') -ne ($script:sourceHash -join '')){throw 'Файлы изменились. Сначала сбрось правки и перечитай профиль.'}
    if($undo){
        $last=Get-ChildItem $backup -Directory | Sort-Object Name -Descending | Select-Object -First 1
        if(!$last){throw 'Нет резервных копий.'}
        $data=@([IO.File]::ReadAllText("$($last.FullName)\options.ini"),[IO.File]::ReadAllText("$($last.FullName)\settings.ini"))
        $prompt="Вернуть основной профиль из копии $($last.Name)?"
    }else{
        $data=@((Get-Edit $script:opt ($fields.Keys|Where-Object {$_ -notin $gameKeys})),(Get-Edit $script:gset $gameKeys))
        if(!$script:pending){$ui.Status.Text='Профиль уже сохранён.';return}
        $prompt='Сохранить изменённые параметры основного профиля? Текущие файлы будут скопированы для отката.'
    }
    if(!($data[0] -match '(?m)^keep_srv_layout\s*=\s*off\b') -and $data[1] -match '(?m)^frame_generation\s*=\s*2x'){throw 'Для FG 2x требуется keep_srv_layout = off.'}
    if($Check){
        if(!$fixture -or (Split-Path $script:opt) -ne $fixture -or (Split-Path $script:gset) -ne $fixture -or (Split-Path $backup) -ne $fixture){throw 'Not a fixture'}
    }elseif(!(Confirm-Action $prompt) -or (Test-Busy)){return}
    # The file can change while the confirmation dialog is open.
    if((@( (Get-FileHash -LiteralPath $files).Hash ) -join '') -ne ($script:sourceHash -join '')){throw 'Файлы изменились. Сначала сбрось правки и перечитай профиль.'}
    $target=Join-Path $backup (Get-Date -Format 'yyyyMMdd-HHmmssfff')
    $null=New-Item -ItemType Directory -Path $target -Force
    $copies=@("$target\options.ini","$target\settings.ini")
    foreach($i in 0,1){[IO.File]::Copy($files[$i],$copies[$i])}
    try {
        foreach($i in 0,1){
            if($data[$i] -ceq [IO.File]::ReadAllText($files[$i])){continue}
            $tmp="$target\$i.tmp"
            [IO.File]::WriteAllText($tmp,$data[$i],[Text.UTF8Encoding]::new($false))
            [IO.File]::Replace($tmp,$files[$i],"$target\$i.original")
        }
    } catch {foreach($i in 0,1){if(Test-Path "$target\$i.original"){[IO.File]::Copy($copies[$i],$files[$i],$true)}};throw}
    Read-Profile
    $ui.Status.Text='Основной профиль сохранён. Предыдущая версия доступна для отката.'
    $ui.Restore.IsEnabled=$true
}
function Get-RecentPeak {
    $files=@(Get-ChildItem -LiteralPath $history -Directory | Sort-Object Name -Descending | Select-Object -First 12)
    foreach($d in $files){
        $csv=Join-Path $d.FullName 'vram-telemetry.csv'
        if(!(Test-Path -LiteralPath $csv)){continue}
        $stamp="$csv|$((Get-Item -LiteralPath $csv).LastWriteTimeUtc.Ticks)"
        if($stamp -eq $script:peakStamp){return $script:peak}
        $peak=0
        foreach($row in [IO.File]::ReadLines($csv)){
            $cols=$row.Split(',')
            if($cols.Count -eq 13){$cols=@($cols[0],($cols[1]+'.'+$cols[2]),($cols[3]+'.'+$cols[4]),0,0,0,0)}
            if($cols.Count -ne 7 -or $cols[1] -notmatch '^\d+(\.\d+)?$' -or $cols[2] -notmatch '^\d+(\.\d+)?$'){continue}
            if([double]$cols[1] -gt 45){$peak=[Math]::Max([double]$peak,[double]$cols[2])}
        }
        if($peak -gt 1000){
            $script:peakStamp=$stamp
            $script:peak=[int][Math]::Ceiling($peak)
            return $script:peak
        }
    }
    return 0
}
function Update-Card {
    try{
        $card=Get-RadeonUsage
        $script:lastCard=$card
        $free=$card.Total-$card.Used
        $en=($script:lang -eq 'en')
        $unit=if($en){'MiB'}else{'МиБ'}
        $ui.Vram.Text=if($en){"Free $free $unit"}else{"Свободно $free $unit"}
        Update-Gauge
        $peak=if(Test-Busy){0}else{Get-RecentPeak}
        $ui.Bar.Background=if($free -lt $peak){$win.Resources['VramWarn']}else{$win.Resources['VramGood']}
        $usedTxt=if($en){"Used $($card.Used) / $($card.Total) $unit"}else{"Занято $($card.Used) / $($card.Total) $unit"}
        $ui.Hint.Text=$usedTxt+$(if(!$peak){''}elseif($free -lt $peak){if($en){"  ·  Need $($peak-$free) $unit"}else{"  ·  Не хватает $($peak-$free) $unit"}}else{if($en){"  ·  Headroom +$($free-$peak) $unit"}else{"  ·  Запас +$($free-$peak) $unit"}})
        if((Get-Process llama-server -ErrorAction SilentlyContinue) -and $free -lt $peak){
            $ui.Hint.Text=if($en){"Local LLM active · Need $($peak-$free) $unit"}else{"Работает локальная модель · Не хватает $($peak-$free) $unit"}
        }
    }catch{$script:lastCard=$null;$ui.Vram.Text=if($script:lang -eq 'en'){'No data'}else{'Нет данных'};$ui.Hint.Text=$_.Exception.Message;$ui.Bar.Width=0}
}
function Initialize-Launcher {
    $installed=if(Test-Path "$main\bin\vice8.exe"){(Get-FileHash "$main\bin\vice8.exe").Hash}
    $version=$null
    foreach($tag in 'vice8-1.0.0','4.8.0-rc7','4.8.0-rc6','4.8.0-rc5','4.8.0-rc4','4.8.0-rc3','4.8.0-rc2','4.8.0-rc1'){
        $candidate=if($tag -ne '4.8.0-rc1'){"$dev\releases\$tag\bin\vice8.exe"}else{"$dev\releases\$tag\larp.exe"}
        if($installed -and (Test-Path $candidate) -and (Get-FileHash $candidate).Hash -eq $installed){$version=$tag;break}
    }
    $script:isRC=[bool]$version
    $ui.Build.Text=if($version -eq 'vice8-1.0.0'){'v1.0.0'}elseif($version){$version}else{'v1.0.0'}
    $ui.ResetKeep.Visibility=if($script:isRC){'Visible'}else{'Collapsed'}
    $script:root=$main
    $script:opt="$dev\dev-options-4.7.ini"
    $script:gset="$main\data\7952987A\settings.ini"
    $script:log="$main\logs\prepare-shaders.log"
    $ui.HeroTag.Text='SERIES S'
    $ui.EditNote.Text='Перед сохранением настроек создаётся резервная копия.'
    $ui.Restore.IsEnabled=Test-Path $backup
    $ui.Play.IsEnabled=$false
    $ui.Warm.IsEnabled=$false
    $script:loaded=$false
    if(!(Test-Path "$script:root\bin\vice8.exe")){$ui.Status.Text='Сборка не найдена. Проверь папку режима.';$ui.Summary.Text='Нет сборки';return}
    Read-Profile
    $ui.Play.IsEnabled=!(Test-Busy)
    $ui.Warm.IsEnabled=$ui.Play.IsEnabled
}
function Get-Analysis([string[]]$paramsList){
    $result=& $py -B -X utf8 "$dev\analyze_runs.py" @paramsList 2>&1
    if($LASTEXITCODE){throw 'Не удалось прочитать лог.'}
    return ($result -join [Environment]::NewLine)
}
function Update-Report {
    if(!$ui.Runs.SelectedItem){return}
    $dir=$ui.Runs.SelectedItem.Tag
    if(!$dir){return}
    $ui.Metrics.Visibility='Visible'
    $m=& $py -B -X utf8 "$PSScriptRoot\metrics.py" $dir | ConvertFrom-Json
    if(!$m){throw 'Не удалось прочитать показатели.'}
    $ui.Native.Text=$m.native
    $ui.Shown.Text=$m.shown
    $ui.Peak.Text=$m.vram
    $ui.P99.Text=$m.p99
    $ui.Curve.Points.Clear()
    $ui.Range.Text='Нет данных'
    if($m.count -gt 1){
        $r=$m.fps|Measure-Object -Minimum -Maximum
        $ui.Range.Text="$($r.Minimum) – $($r.Maximum) FPS"
        $top=[Math]::Max(1.0,$r.Maximum)
        for($i=0;$i -lt $m.count;$i++){
            $ui.Curve.Points.Add([Windows.Point]::new(598*$i/($m.count-1),86-81*$m.fps[$i]/$top))
        }
    }
    $text="$($m.pressure)`n`nПодготовка CPU   $($m.prep) мс       ·       Общая память   $($m.shared) МиБ       ·       Фризы   $($m.hitches)`nИнтервалы >25 мс   $($m.late)       ·       WARN   $($m.warnings)       ·       ERROR   $($m.errors)`n`n"
    if($m.gpu){$text+="$($m.gpu)`n`n"}
    if(Test-Path "$dir\advisor.md"){
        $body=Get-Content "$dir\advisor.md" -Raw -Encoding UTF8
        $body=$body.Replace("`r`n","`n").Replace([string]$m.pressure,'')
        if($m.gpu){$body=$body.Replace([string]$m.gpu,'')}
        $body=$body -replace '(?s)^.*?## Ограничения во время заезда','Ограничения во время заезда'
        $ui.Report.Text=$text+($body -replace '(?m)^\|[|:-]+\|\r?\n','' -replace '(?m)^\| | \|\r?$|## |\*\*','' -replace ' \| ','    ·    ').Trim()
    }else{$ui.Report.Text=$text+(Get-Analysis @('--run',$dir))}
    $ui.Report.ScrollToHome()
}
function Update-Runs {
    $ui.Runs.Items.Clear()
    $script:dirs=@(Get-ChildItem $history -Directory |Where-Object {Test-Path "$($_.FullName)\play.log.err"} |Sort-Object Name -Descending)
    foreach($d in $script:dirs){
        $item=[Windows.Controls.ListBoxItem]::new()
        $item.Tag=$d.FullName
        $item.Content=$d.Name -replace '^\d{4}-(\d\d)-(\d\d)_(\d\d)(\d\d)\d\d_', '$2.$1   $3:$4     ' -replace 'ab-thin-[68]','Архив тестов'
        $item.ToolTip=$d.Name
        $null=$ui.Runs.Items.Add($item)
    }
    if($ui.Runs.Items.Count){$ui.Runs.SelectedIndex=0}else{
        $ui.Metrics.Visibility='Collapsed'
        $ui.Report.Text='Пока нет заездов с логами.'
    }

}
function Select-Tab([int]$index){
    $script:tab=$index
    foreach($i in 0..2){
        $ui["Page$i"].Visibility=if($index -eq $i){'Visible'}else{'Collapsed'}
        $ui["Nav$i"].Background=if($index -eq $i){$win.Resources['AccentSoft']}else{'Transparent'}
        $ui["Nav$i"].Foreground=if($index -eq $i){'#FFFFFF'}else{'#9AA5C2'}
    }
    if($index -eq 2){Update-Runs}
}
$themeFile=Join-Path $PSScriptRoot 'theme.txt'
$themes=@{
    'vice'=@{canvas='#07090F';side='#0B0F1A';card='#111625';soft='#0D1220';b1='#20283E';b2='#2D3856';accent='#FF4D88';asoft='#24FF4D88';a0='#FF3B7F';a1='#FF7A59';h0='#FF5892';h1='#FF9073'}
    'obsidian'=@{canvas='#08090C';side='#0D0F14';card='#131720';soft='#0F1219';b1='#222836';b2='#313A4E';accent='#38BDF8';asoft='#2238BDF8';a0='#38BDF8';a1='#6366F1';h0='#56CCF9';h1='#7B7EF4'}
    'leonida'=@{canvas='#0B0812';side='#120D1E';card='#191328';soft='#130E20';b1='#2A2142';b2='#3B2E5C';accent='#FF6E61';asoft='#26FF6E61';a0='#FF5E62';a1='#FF9966';h0='#FF7A7E';h1='#FFAE82'}
    'ocean'=@{canvas='#060D12';side='#09151D';card='#0E1F2A';soft='#0B1821';b1='#1B3544';b2='#284E64';accent='#2DD4BF';asoft='#242DD4BF';a0='#14B8A6';a1='#38BDF8';h0='#2ED1BE';h1='#57C8FA'}
}
$themeOrder=@('vice','obsidian','leonida','ocean')
function Make-Grad([string]$c0,[string]$c1){
    $g=[Windows.Media.LinearGradientBrush]::new()
    $g.StartPoint=[Windows.Point]::new(0,0);$g.EndPoint=[Windows.Point]::new(1,0)
    $null=$g.GradientStops.Add([Windows.Media.GradientStop]::new([Windows.Media.ColorConverter]::ConvertFromString($c0),0))
    $null=$g.GradientStops.Add([Windows.Media.GradientStop]::new([Windows.Media.ColorConverter]::ConvertFromString($c1),1))
    return $g
}
function Set-Theme([string]$name,[switch]$Save){
    if(!$themes.ContainsKey($name)){$name='vice'}
    $t=$themes[$name]
    $conv={param($h) [Windows.Media.SolidColorBrush]::new([Windows.Media.ColorConverter]::ConvertFromString($h))}
    $win.Resources['BgCanvas']=& $conv $t.canvas
    $win.Resources['BgSidebar']=& $conv $t.side
    $win.Resources['BgCard']=& $conv $t.card
    $win.Resources['BgCardSoft']=& $conv $t.soft
    $win.Resources['BorderSubtle']=& $conv $t.b1
    $win.Resources['BorderStrong']=& $conv $t.b2
    $win.Resources['AccentSolid']=& $conv $t.accent
    $win.Resources['AccentSoft']=& $conv $t.asoft
    $win.Resources['AccentBrush']=Make-Grad $t.a0 $t.a1
    $win.Resources['AccentHover']=Make-Grad $t.h0 $t.h1
    for($i=0;$i -lt $themeOrder.Count;$i++){
        $active=($themeOrder[$i] -eq $name)
        $ui["Theme$i"].Background=if($active){$win.Resources['AccentSoft']}else{& $conv '#131929'}
        $ui["Theme$i"].Foreground=if($active){'#FFFFFF'}else{'#A8B2CD'}
        $ui["Theme$i"].BorderBrush=if($active){$win.Resources['AccentSolid']}else{$win.Resources['BorderSubtle']}
    }
    Select-Tab $script:tab
    if($Save -and !$Check){[IO.File]::WriteAllText($themeFile,$name,[Text.UTF8Encoding]::new($false))}
}
$script:currentVersion='1.0.0'
$script:repoSlug='oloStar1337/vice8'
function Test-GitHubUpdate {
    $ui.UpdateState.Text='Проверка GitHub…'
    try {
        [Net.ServicePointManager]::SecurityProtocol=[Net.SecurityProtocolType]::Tls12
        $resp=Invoke-RestMethod -Uri "https://api.github.com/repos/$($script:repoSlug)/releases/latest" -Headers @{'User-Agent'='VICE8-Launcher'} -TimeoutSec 5
        $latest=([string]$resp.tag_name).Trim()
        $clean=$latest -replace '^v',''
        if(!$clean){throw 'Пустой тег'}
        if($clean -eq $script:currentVersion){
            $ui.UpdateState.Text="Актуально · v$($script:currentVersion)"
            $ui.UpdateState.Foreground=[Windows.Media.SolidColorBrush]::new([Windows.Media.ColorConverter]::ConvertFromString('#38E4C6'))
            $ui.Status.Text="Установлена актуальная версия VICE8 v$($script:currentVersion)."
        }else{
            $ui.UpdateState.Text="Доступна $latest"
            $ui.UpdateState.Foreground=[Windows.Media.SolidColorBrush]::new([Windows.Media.ColorConverter]::ConvertFromString('#FF7BA8'))
            if(Confirm-Action "Доступна новая версия $latest. Открыть страницу релиза на GitHub?"){
                Start-Process ([string]$resp.html_url)
            }
        }
    }catch{
        $ui.UpdateState.Text='Нет связи с GitHub'
        $ui.UpdateState.Foreground=[Windows.Media.SolidColorBrush]::new([Windows.Media.ColorConverter]::ConvertFromString('#FFB17A'))
    }
}
$ui.CheckUpdate.Add_Click({if(!$Check){Test-GitHubUpdate}})
function Set-Language([string]$lang,[switch]$Save){
    if($lang -notin 'ru','en'){$lang='ru'}
    $script:lang=$lang
    $en=($lang -eq 'en')
    $script:names=if($en){$namesEn}else{$namesRu}
    $ui.TxtNavHead.Text=if($en){'NAVIGATION'}else{'НАВИГАЦИЯ'}
    $ui.TxtNav0.Text=if($en){'Home'}else{'Главная'}
    $ui.TxtNav1.Text=if($en){'Settings'}else{'Настройки'}
    $ui.TxtSaves.Text=if($en){'Saves'}else{'Сохранения'}
    $ui.TxtNav2.Text=if($en){'Telemetry'}else{'Телеметрия'}
    $ui.Play.Content=if($en){'▶    PLAY'}else{'▶    ИГРАТЬ'}
    $ui.Warm.Content=if($en){'Pre-warm cache'}else{'Прогреть кэш'}
    $ui.Clean.Content=if($en){'Free VRAM'}else{'Очистить VRAM'}
    $ui.CheckUpdate.Content=if($en){'Check updates'}else{'Обновить с GitHub'}
    $ui.TxtSettingsTitle.Text=if($en){'Graphics & Performance'}else{'Графика и производительность'}
    $ui.EditNote.Text=if($en){'A backup copy is created before saving settings.'}else{'Перед сохранением настроек создаётся резервная копия.'}
    $ui.TxtAdvisor.Text=if($en){'Advisor'}else{'Советник'}
    $ui.GpuProfile.Content=if($en){'GPU profiling'}else{'Профилирование GPU'}
    $ui.ResetKeep.Content=if($en){'FSR 2x · no repeat on reset'}else{'FSR 2x · без повтора при сбросе'}
    $ui.Reload.Content=if($en){'Reset changes'}else{'Сбросить правки'}
    $ui.Restore.Content=if($en){'Restore previous'}else{'Вернуть прошлые настройки'}
    $ui.Save.Content=if($en){'Save settings'}else{'Сохранить настройки'}
    $ui.TxtTelemetryTitle.Text=if($en){'Run History'}else{'Журнал заездов'}
    $ui.OpenRuns.Content=if($en){'Open folder'}else{'Открыть папку'}
    $ui.TxtNativeFps.Text=if($en){'Native FPS'}else{'Нативный FPS'}
    $ui.TxtShownFps.Text=if($en){'Presented FPS'}else{'Вывод FPS'}
    $ui.TxtP99.Text=if($en){'Window P99, ms'}else{'P99 окон, мс'}
    $ui.TxtPeakVram.Text=if($en){'Peak VRAM, MiB'}else{'Пик VRAM, МиБ'}
    $ui.TxtChartTitle.Text=if($en){'Native FPS   /   active windows'}else{'Нативный FPS   /   активные окна'}
    $ui.ShowRun.Content=if($en){'Run files'}else{'Файлы заезда'}
    $ui.Rescan.Content=if($en){'Refresh list'}else{'Обновить журнал'}
    $prevLoaded=$script:loaded; $script:loaded=$false
    foreach($k in $fields.Keys){
        $ruLabel=$fields[$k].Split('|')[0]
        $fieldLabels[$k].Text=if($en -and $fieldLabelsEn.ContainsKey($k)){$fieldLabelsEn[$k]}else{$ruLabel}
        foreach($it in $boxes[$k].Items){
            $tag=[string]$it.Tag
            $it.Content=if($script:names.ContainsKey($tag)){$script:names[$tag]}else{$tag}
        }
    }
    $advIdx=$ui.Advisor.SelectedIndex
    $ui.Advisor.Items.Clear()
    foreach($a in $(if($en){$advisorEn}else{$advisorRu})){$null=$ui.Advisor.Items.Add($a)}
    $ui.Advisor.SelectedIndex=if($advIdx -ge 0){$advIdx}else{0}
    $script:loaded=$prevLoaded
    $ui.LangRu.Background=if(!$en){$win.Resources['AccentSoft']}else{[Windows.Media.SolidColorBrush]::new([Windows.Media.ColorConverter]::ConvertFromString('#131929'))}
    $ui.LangRu.Foreground=if(!$en){'#FFFFFF'}else{'#A8B2CD'}
    $ui.LangRu.BorderBrush=if(!$en){$win.Resources['AccentSolid']}else{$win.Resources['BorderSubtle']}
    $ui.LangEn.Background=if($en){$win.Resources['AccentSoft']}else{[Windows.Media.SolidColorBrush]::new([Windows.Media.ColorConverter]::ConvertFromString('#131929'))}
    $ui.LangEn.Foreground=if($en){'#FFFFFF'}else{'#A8B2CD'}
    $ui.LangEn.BorderBrush=if($en){$win.Resources['AccentSolid']}else{$win.Resources['BorderSubtle']}
    if($script:values){
        $v=$script:values
        $limitWord=if($en){'Limit'}else{'Лимит'}
        $ui.Summary.Text="$($v.resolution)   /   $($v.upscaler.ToUpper()) $($v.upscaler_mode)   /   FG $($v.frame_generation)   /   $limitWord $($v.frame_rate)"
    }
    if($script:lastCard){Update-Card}
    if($Save -and !$Check){[IO.File]::WriteAllText($langFile,$lang,[Text.UTF8Encoding]::new($false))}
}
$ui.LangRu.Add_Click({Set-Language 'ru' -Save})
$ui.LangEn.Add_Click({Set-Language 'en' -Save})
$ui.WinMin.Add_Click({$win.WindowState='Minimized'})
$ui.WinMax.Add_Click({$win.WindowState=if($win.WindowState -eq 'Maximized'){'Normal'}else{'Maximized'}})
$ui.WinClose.Add_Click({$win.Close()})
for($ti=0;$ti -lt $themeOrder.Count;$ti++){
    $ui["Theme$ti"].Tag=$themeOrder[$ti]
    $ui["Theme$ti"].Add_Click({Set-Theme ([string]$this.Tag) -Save})
}
function Get-Arguments([bool]$warm){
    $argv=@('-NoProfile','-ExecutionPolicy','Bypass','-File',('"'+$dev+'\launch-dev-4.7.ps1"'),'-LauncherUI','-Profile','current','-SkipVramPrompt')
    if($warm){$argv+='-WarmMain'}
    else{$argv+=@('-AdvisorMode',@('auto','always','silent','off')[$ui.Advisor.SelectedIndex])}
    if(!$warm -and $script:isRC -and $ui.ResetKeep.IsChecked){$argv+='-FsrResetKeep'}
    if(!$warm -and $ui.GpuProfile.IsChecked){$argv+='-GpuProfile'}
    return $argv
}
function Start-Session([bool]$warm){
    if($Check){throw 'Check mode'}
    if(Test-Busy){throw 'Раннер уже работает.'}
    if($script:pending){throw 'Сначала сохрани настройки или сбрось правки.'}
    if(!$script:loaded){throw 'Проверь профиль.'}
    if($warm -and !(Confirm-Action "Прогреть кэш выбранного режима? Игра не запустится. Папка: $script:root\cache")){return}
    if((@( (Get-FileHash -LiteralPath @($script:opt,$script:gset)).Hash ) -join '') -ne ($script:sourceHash -join '')){
        Read-Profile
        throw 'Профиль изменился на диске. Настройки перечитаны. Проверь их перед повторным запуском.'
    }
    if((Test-Path "$dev\runner-bin-4.7\vice8-next.exe")){throw 'Есть отложенная сборка. Сначала проверь её.'}
    if((Get-Process llama-server -ErrorAction SilentlyContinue) -and !(Confirm-Action 'Работает локальная модель. Она может занимать видеопамять. Продолжить без её остановки?')){return}
    $opts=Get-Arguments $warm
    $script:previousState=$win.WindowState
    $script:warming=$warm
    $script:worker=Start-Process -FilePath $pwshExe -ArgumentList $opts -WorkingDirectory $dev -WindowStyle Hidden -PassThru -RedirectStandardOutput "$PSScriptRoot\last.log" -RedirectStandardError "$PSScriptRoot\last.err"
    $null=$script:worker.Handle
    if($ProfileNext -and !$warm){$ui.GpuProfile.IsChecked=$false}
    $ui.Status.Text=if($warm){'Запускаю прогрев…'}else{'Подготовка к запуску…'}
    $ui.Play.IsEnabled=$false;$ui.Warm.IsEnabled=$false
    if(!$warm){$win.WindowState='Minimized'}
}
function Open-Folder($dir){
    if(!$dir -or !(Test-Path -LiteralPath $dir)){throw 'Папка не найдена.'}
    Start-Process explorer.exe -ArgumentList ('"'+$dir+'"')
}
foreach($i in 0..2){$ui["Nav$i"].Add_Click({try{Select-Tab ([int]$this.Name.Substring(3))}catch{Show-Failure $_}})}
$ui.Config.Add_Click({Select-Tab 1})
$ui.Reload.Add_Click({try{Read-Profile}catch{Show-Failure $_}})
$ui.Save.Add_Click({try{Save-Profile $false}catch{Show-Failure $_}})
$ui.Restore.Add_Click({try{Save-Profile $true}catch{Show-Failure $_}})
$ui.Refresh.Add_Click({Update-Card})
$ui.Clean.Add_Click({try{Start-Process $pwshExe -WindowStyle Hidden -ArgumentList @('-NoProfile','-STA','-ExecutionPolicy','Bypass','-File',('"'+$dev+'\vram-cleaner.ps1"'))}catch{Show-Failure $_}})
$ui.Saves.Add_Click({try{Open-Folder "$script:root\data\7952987A\saves"}catch{Show-Failure $_}})
$ui.OpenRuns.Add_Click({try{Open-Folder $history}catch{Show-Failure $_}})
$ui.ShowRun.Add_Click({try{Open-Folder $ui.Runs.SelectedItem.Tag}catch{Show-Failure $_}})
$ui.Rescan.Add_Click({try{Update-Runs}catch{Show-Failure $_}})
$ui.Runs.Add_SelectionChanged({try{Update-Report}catch{Show-Failure $_}})
$ui.Play.Add_Click({try{Start-Session $false}catch{Show-Failure $_}})
$ui.Warm.Add_Click({try{Start-Session $true}catch{Show-Failure $_}})
$timer=[Windows.Threading.DispatcherTimer]::new()
$timer.Interval=[timespan]::FromSeconds(2)
$timer.Add_Tick({
    try{
        if($script:worker){
            if($script:worker.HasExited){
                $exitCode=$script:worker.ExitCode
                $script:worker=$null
                if(!$script:warming){$win.WindowState=$script:previousState}
                if(!$script:pending){Read-Profile}
                Update-Card
                $ui.Status.Text=if($exitCode){ "Ошибка $exitCode. Подробности в dev\launcher\last.err и last.log" }elseif($script:warming){Get-Content $script:log -Tail 1}else{'Сессия завершена. Отчёт доступен во вкладке «Телеметрия».'}
            }elseif($script:warming -and (Test-Path $script:log)){$ui.Status.Text='Прогрев  ·  '+(Get-Content $script:log -Tail 1)}
        }
        $busy=Test-Busy
        $ui.Play.IsEnabled=$script:loaded -and !$busy
        $ui.Warm.IsEnabled=$ui.Play.IsEnabled
    }catch{Show-Failure $_}
})
$win.Add_Closing({if($script:pending -and !$Check -and !(Confirm-Action 'Закрыть без сохранения изменений?')){$_.Cancel=$true}})
$win.Add_Closed({$timer.Stop()})
function Update-Gauge {
    if($script:lastCard -and $script:lastCard.Total -gt 0){
        $ui.Bar.Width=[Math]::Round($ui.Track.ActualWidth*[Math]::Min(1.0,$script:lastCard.Used/$script:lastCard.Total))
    }
}
# Scale original dimensions, not a rendered text surface. The chart stays vector.
$layout=[Collections.Generic.List[object]]::new()
function Register-Layout($node) {
    if($node -isnot [Windows.FrameworkElement] -or $node -is [Windows.Controls.Viewbox]){return}
    $font=if($node -is [Windows.Controls.Control] -or $node -is [Windows.Controls.TextBlock]){$node.FontSize}else{0}
    $pad=if($node -is [Windows.Controls.Control] -or $node -is [Windows.Controls.Border]){$node.Padding}
    $layout.Add(@{el=$node; font=$font; w=$node.Width; h=$node.Height; m=$node.Margin; pad=$pad})
    if($node -is [Windows.Controls.Grid]){
        foreach($row in $node.RowDefinitions){if($row.Height.IsAbsolute){$layout.Add(@{row=$row; size=$row.Height.Value})}}
        foreach($col in $node.ColumnDefinitions){if($col.Width.IsAbsolute){$layout.Add(@{col=$col; size=$col.Width.Value})}}
    }
    foreach($child in [Windows.LogicalTreeHelper]::GetChildren($node)){Register-Layout $child}
}
function Resize-Launcher($width,$height){
    if($width -lt 1 -or $height -lt 1){return}
    Update-Gauge
}
$savedTheme=if(Test-Path -LiteralPath $themeFile){([IO.File]::ReadAllText($themeFile)).Trim()}else{'vice'}
Set-Theme $savedTheme
Set-Language $script:lang
$ui.Track.Add_SizeChanged({Update-Gauge})
$win.Content.Add_SizeChanged({param($sender,$eventArgs) Resize-Launcher $eventArgs.NewSize.Width $eventArgs.NewSize.Height})

function Get-CpuArch([string]$rawCpu){
    if(!$rawCpu){return 'X86-64'}
    if($rawCpu -match 'Ryzen.*\b9\d{3}'){return 'ZEN 5'}
    if($rawCpu -match 'Ryzen.*\b[78]\d{3}'){return 'ZEN 4'}
    if($rawCpu -match 'Ryzen.*\b[56]\d{3}'){return 'ZEN 3'}
    if($rawCpu -match 'Ryzen.*\b[34]\d{3}'){return 'ZEN 2'}
    if($rawCpu -match 'Ryzen.*\b2\d{3}'){return 'ZEN+'}
    if($rawCpu -match 'Ryzen.*\b1\d{3}'){return 'ZEN'}
    if($rawCpu -match 'AMD'){return 'AMD64'}
    if($rawCpu -match 'Core\s+Ultra.*\b2\d{2}'){return 'ARROW LAKE'}
    if($rawCpu -match 'Core\s+Ultra.*\b1\d{2}'){return 'METEOR LAKE'}
    if($rawCpu -match 'i[3579]-1[34]\d{3}'){return 'RAPTOR LAKE'}
    if($rawCpu -match 'i[3579]-12\d{3}'){return 'ALDER LAKE'}
    if($rawCpu -match 'i[3579]-11\d{3}'){return 'ROCKET LAKE'}
    if($rawCpu -match 'i[3579]-10\d{3}'){return 'COMET LAKE'}
    if($rawCpu -match 'i[3579]-\d{4,5}'){return 'INTEL CORE'}
    return 'X86-64'
}
function Get-HardwareInfo {
    $cpuShort='CPU'; $cpuArch='X86-64'; $gpuShort='GPU'; $vendor='GPU'; $vramGb=0; $ramGb=0
    try{
        $cpu=(Get-CimInstance Win32_Processor -ErrorAction Stop | Select-Object -First 1).Name
        if($cpu){
            $cpuArch=Get-CpuArch $cpu
            $c=($cpu -replace '\(R\)|\(TM\)|Processor|CPU|\b\d+-Core\b|with Radeon Graphics','' -replace '\s+',' ').Trim()
            $c=$c -replace '^AMD\s+','' -replace '^Intel\s+Core\s+','Core '
            if($c){$cpuShort=$c}
        }
    }catch{}
    try{
        $mem=(Get-CimInstance Win32_ComputerSystem -ErrorAction Stop).TotalPhysicalMemory
        if($mem -and $mem -gt 0){$ramGb=[int][Math]::Round($mem/1GB)}
    }catch{}
    try{
        $gpus=@(Get-CimInstance Win32_VideoController -ErrorAction Stop | Where-Object { $_.Name -and $_.Name -notmatch 'Microsoft Basic|Virtual|Parsec|Citrix|Meta|IddSample' })
        $pick=$gpus | Sort-Object @{Expression={if($_.Name -match 'RX |RTX |GTX |Arc '){0}elseif($_.Name -match 'AMD|NVIDIA|Intel'){1}else{2}}}, @{Expression={if($_.AdapterRAM){-[int64]$_.AdapterRAM}else{0}}} | Select-Object -First 1
        if($pick -and $pick.Name){
            $raw=$pick.Name.Trim()
            $vendor=if($raw -match 'AMD|Radeon'){'AMD'}elseif($raw -match 'NVIDIA|GeForce|RTX|GTX'){'NVIDIA'}elseif($raw -match 'Intel|Arc'){'INTEL'}else{'GPU'}
            $g=($raw -replace '\(R\)|\(TM\)','' -replace 'AMD\s+Radeon\s+','' -replace 'NVIDIA\s+GeForce\s+','' -replace 'Intel\s+Arc\s+','Arc ' -replace '\s+Graphics$','' -replace '\s+',' ').Trim()
            if($g){$gpuShort=$g}
            if($pick.AdapterRAM -and $pick.AdapterRAM -gt 0){$vramGb=[int][Math]::Round($pick.AdapterRAM/1GB)}
        }
    }catch{}
    try{
        $card=Get-RadeonUsage
        if($card -and $card.Total -gt 512){$vramGb=[int][Math]::Round($card.Total/1024.0)}
    }catch{}
    return @{Cpu=$cpuShort;CpuArch=$cpuArch;Gpu=$gpuShort;Vendor=$vendor;VramGb=$vramGb;RamGb=$ramGb}
}
function Update-Hardware {
    $hw=Get-HardwareInfo
    $script:hw=$hw
    $ui.GpuBadge.Text=$hw.Gpu
}
Update-Hardware
$win.Add_Activated({if(!$script:worker){Update-Card}})
Select-Tab 0
Initialize-Launcher
if($ProfileNext -and $script:isRC){$ui.GpuProfile.IsChecked=$true}
if($Check){
    Write-Output $ui.Build.Text
    if($ProfileNext -and (Get-Arguments $false) -notcontains "-GpuProfile"){throw "GPU profile missing"}
    Update-Card
    if(!$script:loaded){throw 'Profile failed'}
    if((Get-Arguments $false) -match 'ABThreads|WarmAB'){throw 'Unexpected test launch'}
    $oldRC=$script:isRC
    $script:isRC=$true
    $ui.ResetKeep.IsChecked=$true
    $ui.GpuProfile.IsChecked=$true
    $testArgs=Get-Arguments $false
    if($testArgs -notcontains '-GpuProfile' -or $testArgs -notcontains '-FsrResetKeep'){throw 'RC switches missing'}
    if((Get-Arguments $true) -match 'GpuProfile|FsrResetKeep'){throw 'Warmup received profiling flags'}
    $ui.ResetKeep.IsChecked=$false
    $ui.GpuProfile.IsChecked=$false
    Initialize-Launcher
    if($script:isRC -ne $oldRC){throw 'Build selection changed'}
    if(!(Test-Busy)){
        $fixture=Join-Path $PSScriptRoot ('check-'+[guid]::NewGuid().ToString('N'))
        $oldBackup=$backup
        $null=New-Item -ItemType Directory -Path $fixture
        try {
            $backup=Join-Path $fixture 'recovery'
            Copy-Item -LiteralPath $script:opt -Destination "$fixture\options.ini"
            Copy-Item -LiteralPath $script:gset -Destination "$fixture\settings.ini"
            $script:opt=Join-Path $fixture 'options.ini'
            $script:gset=Join-Path $fixture 'settings.ini'
            Read-Profile
            $baseline=$script:sourceHash -join ''
            $newFps=if($script:values.frame_rate -eq '40'){'60'}else{'40'}
            $newFg=if($script:values.frame_generation -eq 'off'){'2x'}else{'off'}
            $boxes['frame_rate'].SelectedValue=$newFps
            $boxes['frame_generation'].SelectedValue=$newFg
            Save-Profile $false
            if($script:values.frame_rate -ne $newFps -or $script:values.frame_generation -ne $newFg){throw 'Write check failed'}
            Save-Profile $true
            if(($script:sourceHash -join '') -ne $baseline){throw 'Undo check failed'}
            Write-Output 'Profile save/undo OK'
        }finally{
            $backup=$oldBackup
            if((Split-Path $fixture) -eq $PSScriptRoot -and (Split-Path $fixture -Leaf) -match '^check-[0-9a-f]{32}$'){
                Remove-Item -LiteralPath $fixture -Recurse -Force
            }
        }
        Initialize-Launcher
    }
    if($Preview -and $PreviewRC){
        $ui.Build.Text='v1.0.0'
        $ui.ResetKeep.Visibility='Visible'
    }
    foreach($page in 0,1,2){
        $ui["Nav$page"].RaiseEvent([Windows.RoutedEventArgs]::new([Windows.Controls.Primitives.ButtonBase]::ClickEvent))
        if($script:tab -ne $page){throw 'Navigation failed'}
        if($Preview){
            $view=$win.Content; Resize-Launcher $PreviewWidth $PreviewHeight
            $view.Measure([Windows.Size]::new($PreviewWidth,$PreviewHeight))
            $view.Arrange([Windows.Rect]::new(0,0,$PreviewWidth,$PreviewHeight))
            $view.UpdateLayout()
            $bmp=[Windows.Media.Imaging.RenderTargetBitmap]::new($PreviewWidth,$PreviewHeight,96,96,[Windows.Media.PixelFormats]::Pbgra32)
            $bmp.Render($view)
            $encoder=[Windows.Media.Imaging.PngBitmapEncoder]::new()
            $encoder.Frames.Add([Windows.Media.Imaging.BitmapFrame]::Create($bmp))
            $file=[IO.File]::Create("$Preview$page.png")
            try{$encoder.Save($file)}finally{$file.Dispose()}
        }
    }
    Write-Output "$($ui.Runs.Items.Count) runs, $($boxes.Count) settings, $($ui.Report.Text.Length) chars"
    $win.Close()
    exit 0
}
if($Maximized){$win.WindowState="Maximized"}
$timer.Start()
$null=$win.ShowDialog()
