param([Parameter(Mandatory=$true)][string]$VideoPath, [long]$StartMs = 0, [ValidateSet('en','es')][string]$Language = 'es')
$ErrorActionPreference = 'Stop'
Add-Type -AssemblyName PresentationFramework,PresentationCore,WindowsBase
$window = New-Object Windows.Window
$window.Title = if ($Language -eq 'en') {'Meeting review'} else {'Revisión de reunión'}
$pauseText = if ($Language -eq 'en') {'Pause'} else {'Pausar'}
$resumeText = if ($Language -eq 'en') {'Resume'} else {'Reanudar'}
$window.Width = 960; $window.Height = 640
$root = New-Object Windows.Controls.DockPanel
$window.Background = '#101116'
$window.Foreground = '#F2F2F7'
$window.MinWidth = 420
$window.FontFamily = 'Inter, Segoe UI'
$bar = New-Object Windows.Controls.DockPanel
$bar.Background = '#1C1D27'

[Windows.Controls.DockPanel]::SetDock($bar, [Windows.Controls.Dock]::Bottom)
$play = New-Object Windows.Controls.Button; $play.Content = $pauseText; $play.Margin = 8
$slider = New-Object Windows.Controls.Slider; $slider.VerticalAlignment = "Center"; $slider.Foreground="#8585FF"; $slider.IsMoveToPointEnabled=$true; $slider.Margin = 8; $slider.Minimum = 0
$play.Background='#8585FF'
$play.Foreground='#101116'
$play.Padding='14,6'
$play.BorderThickness=0
$play.FontWeight='SemiBold'
$timecode=New-Object Windows.Controls.TextBlock
$timecode.Foreground='#F2F2F7'
$timecode.VerticalAlignment='Center'
$timecode.Margin='8,0,16,0'
$timecode.FontFamily='Consolas'
[Windows.Controls.DockPanel]::SetDock($timecode, [Windows.Controls.Dock]::Right)
$bar.Children.Add($timecode) | Out-Null
$bar.Children.Add($play) | Out-Null; $bar.Children.Add($slider) | Out-Null
$player = New-Object Windows.Controls.MediaElement
$player.LoadedBehavior = 'Manual'; $player.UnloadedBehavior = 'Manual'; $player.Stretch = 'Uniform'
$root.Children.Add($bar) | Out-Null; $root.Children.Add($player) | Out-Null; $window.Content = $root
$script:paused = $false; $script:dragging = $false
$play.Add_Click({ if ($script:paused) { $player.Play(); $play.Content=$pauseText; $script:paused=$false } else { $player.Pause(); $play.Content=$resumeText; $script:paused=$true } })
$slider.Add_PreviewMouseDown({ $script:dragging=$true })
$slider.Add_PreviewMouseUp({ if ($player.NaturalDuration.HasTimeSpan) { $player.Position=[TimeSpan]::FromMilliseconds($slider.Value) }; $script:dragging=$false })
$slider.Add_KeyUp({ if ($player.NaturalDuration.HasTimeSpan) { $player.Position=[TimeSpan]::FromMilliseconds($slider.Value) } })
$player.Add_MediaOpened({ if ($player.NaturalDuration.HasTimeSpan) { $slider.Maximum=$player.NaturalDuration.TimeSpan.TotalMilliseconds; $player.Position=[TimeSpan]::FromMilliseconds([Math]::Min([double]$StartMs,[double]$slider.Maximum)); $player.Play() } })
$player.Add_MediaFailed({ [Console]::Out.WriteLine('ERROR'); [Console]::Out.Flush(); $window.Close() })
$timer = New-Object Windows.Threading.DispatcherTimer
$timer.Interval = [TimeSpan]::FromMilliseconds(250)
$timer.Add_Tick({ if ($player.NaturalDuration.HasTimeSpan) { $ms=[long][Math]::Floor($player.Position.TotalMilliseconds); if (!$script:dragging) { $slider.Value=$ms }; $timecode.Text = "{0:00}:{1:00} / {2:00}:{3:00}" -f [math]::Floor($player.Position.TotalMinutes), $player.Position.Seconds, [math]::Floor($player.NaturalDuration.TimeSpan.TotalMinutes), $player.NaturalDuration.TimeSpan.Seconds; [Console]::Out.WriteLine($ms); [Console]::Out.Flush() } })
$window.Add_Closed({ $timer.Stop(); $player.Close() })
$window.Add_ContentRendered({ $player.Play() })
$player.Source = [Uri]::new((Resolve-Path -LiteralPath $VideoPath).Path)
$timer.Start(); $window.ShowDialog() | Out-Null
