# Measures the memory of Relay and of the WebView2 processes it owns, in MB.
#   priv   = private working set (the Memory column of Task Manager)
#   commit = private bytes; ws = working set, shared pages included
# Modes:
#   sample  one reading of the running Relay, including cache entries, payload bytes vs limits and buffer capacity
#           (unavailable on older builds or during a cache write); starts and stops nothing
#   capture  sample every -IntervalSeconds (default 30) until Ctrl+C, Relay exits or -Runs N is reached
#            uses OBS stream time when available, otherwise labels the capture time
#            writes readings and peak summary to a new relay-memory-*.txt file in Documents
#   short   -Runs N times: startup, idle, panel open, panel closed; prints medians
#   cycles  five panel open/close cycles, then quiet readings at the -Quiet minutes
# short and cycles start the release build of this repository and quit it at the end;
# they refuse to run while Relay is already running. Reads no setting and prints no URL.
param(
  [ValidateSet('sample', 'capture', 'short', 'cycles')][string]$Mode = 'sample',
  [int]$Runs = 3,
  [string]$Quiet = '2,5,10,20',
  # Start-Sleep accepts a signed 32-bit millisecond delay.
  [ValidateRange(1, 2147483)][int]$IntervalSeconds = 30
)
$exe = Join-Path $PSScriptRoot '..\src-tauri\target\release\relay.exe'
if (-not ('RelayWin' -as [type])) {
Add-Type @"
using System; using System.Text; using System.Collections.Generic; using System.Runtime.InteropServices;
public static class RelayWin {
  [DllImport("kernel32.dll")] public static extern bool GetNamedPipeServerProcessId(SafeHandle pipe, out uint pid);
  public delegate bool EnumProc(IntPtr h, IntPtr l);
  public struct RECT { public int L, T, R, B; }
  [DllImport("user32.dll")] static extern bool EnumWindows(EnumProc f, IntPtr l);
  [DllImport("user32.dll")] static extern uint GetWindowThreadProcessId(IntPtr h, out uint pid);
  [DllImport("user32.dll", CharSet=CharSet.Unicode)] static extern int GetWindowText(IntPtr h, StringBuilder s, int n);
  [DllImport("user32.dll")] static extern bool IsWindowVisible(IntPtr h);
  [DllImport("user32.dll")] static extern bool GetWindowRect(IntPtr h, out RECT r);
  [DllImport("user32.dll")] public static extern bool PostMessage(IntPtr h, uint m, IntPtr w, IntPtr l);
  public static List<string> List(uint pid) {
    var found = new List<string>();
    EnumWindows((h, l) => {
      uint owner; GetWindowThreadProcessId(h, out owner);
      if (owner != pid) return true;
      var title = new StringBuilder(256); GetWindowText(h, title, 256);
      if (title.Length == 0) return true;
      RECT r; GetWindowRect(h, out r);
      found.Add(h.ToInt64() + "\t" + IsWindowVisible(h) + "\t" + (r.R - r.L) + "\t" + (r.B - r.T) + "\t" + title);
      return true;
    }, IntPtr.Zero);
    return found;
  }
}
"@
}
function Read-RelaySnapshot([uint32]$processId, $kind, $size, $timeoutMs) {
  $pipe = $null
  try {
    $pipe = [IO.Pipes.NamedPipeClientStream]::new('.', "Relay.$kind.v1.$processId",
      [IO.Pipes.PipeDirection]::In, [IO.Pipes.PipeOptions]::Asynchronous,
      [Security.Principal.TokenImpersonationLevel]::Anonymous)
    $pipe.Connect(200)
    [uint32]$owner = 0
    if (-not [RelayWin]::GetNamedPipeServerProcessId($pipe.SafePipeHandle, [ref]$owner) -or $owner -ne $processId) { return }
    $data = [byte[]]::new($size)
    $offset = 0
    $clock = [Diagnostics.Stopwatch]::StartNew()
    while ($offset -lt $data.Length) {
      $read = $pipe.ReadAsync($data, $offset, $data.Length - $offset)
      if (-not $read.Wait([Math]::Max(0, $timeoutMs - [int]$clock.ElapsedMilliseconds))) { return }
      if (!$read.Result) { break }
      $offset += $read.Result
    }
    if ($offset -eq $size) { return ,$data }
    if ($offset -gt 0) { return ,([byte[]]$data[0..($offset - 1)]) }
  } catch { return } finally { if ($pipe) { $pipe.Dispose() } }
}
function CacheUsage([uint32]$processId, $reading) {
  # Four little-endian u64s per cache, optionally followed by three capacities.
  $data = Read-RelaySnapshot $processId 'CacheUsage' 120 250
  $offset = $data.Length
  if ($offset -notin 96, 120) { return 'unavailable' }
  $values = for ($i = 0; $i -lt $offset; $i += 8) { [BitConverter]::ToUInt64($data, $i) }
  if ($reading) { $reading.CacheValues = $values }
  if ($offset -eq 96) { $values += @('unavailable', 'unavailable', 'unavailable') }
  'media={0}/{1} items {2}/{3} B capacityBytes={12} | audio={4}/{5} items {6}/{7} B capacityBytes={13} | artwork={8}/{9} items {10}/{11} B capacityBytes={14}' -f $values
}
function Core { Get-CimInstance Win32_Process -Filter "Name='relay.exe'" -Property ProcessId,CreationDate | Sort-Object CreationDate | Select-Object -First 1 }
function Windows($label) {
  $core = Core; if (-not $core) { return }
  "  windows [$label]:"
  foreach ($line in [RelayWin]::List([uint32]$core.ProcessId)) {
    $f = $line -split "`t"
    if ($f[4] -cnotin 'Relay','Relay - Tray','Relay - Widget','Relay - Notifications','Relay reaction audio') { continue }
    "    visible=$($f[1]) size=$($f[2])x$($f[3]) title=$($f[4])"
  }
}
function CloseMain {
  $core = Core; if (-not $core) { return $false }
  foreach ($line in [RelayWin]::List([uint32]$core.ProcessId)) {
    $f = $line -split "`t"
    # The control panel: the visible "Relay" window at least as wide as its minimum size.
    if ($f[4] -eq 'Relay' -and $f[1] -eq 'True' -and [int]$f[2] -ge 800) { return [RelayWin]::PostMessage([IntPtr][int64]$f[0], 0x0010, [IntPtr]::Zero, [IntPtr]::Zero) }
  }
  return $false
}
function Update-CapturePeaks($peaks, $sample, $values) {
  $live = $null -ne $sample.ObsMs -and $sample.ObsMs -ge 0
  $elapsed = if ($live) { [TimeSpan]::FromMilliseconds($sample.ObsMs) } else { $sample.Elapsed }
  $offset = '{0:00}:{1:00}:{2:00}' -f [Math]::Floor($elapsed.TotalHours), $elapsed.Minutes, $elapsed.Seconds
  $source = if ($live) { 'OBS' } elseif ($sample.ObsMs -eq -1) { 'OBS offline, capture' } else { 'OBS unavailable, capture' }
  $when = "$($sample.Time) ($source +$offset)"
  $metrics = @{ PrivateMiB = $sample.TotalPriv; CommitMiB = $sample.TotalCommit }
  if ($values) {
    for ($i = 0; $i -lt 3; $i++) {
      $name = @('media', 'audio', 'artwork')[$i]
      $used = $values[4 * $i + 2]
      $metrics["$name.used"] = $used
      if ($values.Count -eq 15) {
        $capacity = $values[12 + $i]
        $metrics["$name.capacity"] = $capacity
        # The largest gap can occur between the two independent peaks.
        $metrics["$name.gap"] = $capacity - $used
      }
    }
  }
  # A high reading before going live must not mask a peak in the VOD.
  $targets = @($peaks)
  if ($live) {
    if (!$peaks.Live) { $peaks.Live = @{ Samples = 0; CacheSamples = 0 } }
    $targets += $peaks.Live
  }
  foreach ($target in $targets) {
    foreach ($key in $metrics.Keys) {
      if (!$target.ContainsKey($key) -or $metrics[$key] -gt $target[$key].Value) {
        $target[$key] = @{ Value = $metrics[$key]; Time = $when }
      }
    }
    if ($values) { $target.CacheSamples++ }
    $target.Samples++
  }
}
function Get-CaptureSummary($peaks, $title = 'Observed peaks') {
  $summary = "--- $title (samples=$($peaks.Samples), cache samples=$($peaks.CacheSamples))"
  if (!$peaks.Samples) { return "$summary`nNo Relay samples recorded." }
  $summary += "`nRelay private RAM=$($peaks.PrivateMiB.Value) MiB at $($peaks.PrivateMiB.Time) | private commit=$($peaks.CommitMiB.Value) MiB at $($peaks.CommitMiB.Time)"
  foreach ($name in 'media', 'audio', 'artwork') {
    $summary += "`n$name"
    foreach ($metric in 'used', 'capacity', 'gap') {
      $key = "$name.$metric"
      $peak = $peaks[$key]
      $value = if ($peak) { "$($peak.Value) at $($peak.Time)" } else { 'unavailable' }
      $summary += " ${metric}Bytes=$value"
    }
  }
  if ($peaks.Live -and $peaks.Live.Samples -lt $peaks.Samples) {
    $summary += "`n" + (Get-CaptureSummary $peaks.Live 'OBS live peaks')
  }
  $summary
}
$script:samples = @()
function Sample($state, $run, $peaks) {
  $all = Get-CimInstance Win32_Process -Property ProcessId,ParentProcessId,Name,WorkingSetSize,PrivatePageCount,CreationDate
  $core = $all | Where-Object { $_.Name -eq 'relay.exe' } | Sort-Object CreationDate | Select-Object -First 1
  if (-not $core) { "$state run=$run relay.exe not running"; return }
  $ids = @($core.ProcessId); $added = $true
  while ($added) { $added = $false; foreach ($p in $all) { if (($ids -contains $p.ParentProcessId) -and -not ($ids -contains $p.ProcessId)) { $ids += $p.ProcessId; $added = $true } } }
  # Let WMI classify only Relay's WebView2 children. Return process IDs, never command lines.
  $webviews = @($all | Where-Object { $_.Name -eq 'msedgewebview2.exe' -and $ids -contains $_.ProcessId } |
    ForEach-Object { "ProcessId=$([uint32]$_.ProcessId)" })
  $renderers = @(); $gpu = @()
  if ($webviews.Count) {
    $filter = '(' + ($webviews -join ' OR ') + ') AND CommandLine LIKE '
    $renderers = @(Get-CimInstance Win32_Process -Filter ($filter + "'%--type=renderer%'") -Property ProcessId | Select-Object -ExpandProperty ProcessId)
    $gpu = @(Get-CimInstance Win32_Process -Filter ($filter + "'%--type=gpu-process%'") -Property ProcessId | Select-Object -ExpandProperty ProcessId)
  }
  $perf = Get-CimInstance Win32_PerfRawData_PerfProc_Process -Property IDProcess,WorkingSetPrivate | Where-Object { $ids -contains $_.IDProcess }
  $rows = foreach ($p in ($all | Where-Object { $ids -contains $_.ProcessId })) {
    $type = 'fixed'
    if ($p.ProcessId -eq $core.ProcessId) { $type = 'core' }
    elseif ($p.Name -eq 'relay.exe') { $type = 'worker' }
    elseif ($renderers -contains $p.ProcessId) { $type = 'renderer' }
    elseif ($gpu -contains $p.ProcessId) { $type = 'gpu' }
    $pw = ($perf | Where-Object { $_.IDProcess -eq $p.ProcessId }).WorkingSetPrivate
    [pscustomobject]@{ Pid = $p.ProcessId; Born = $p.CreationDate; Type = $type; Priv = $pw/1MB; Commit = $p.PrivatePageCount/1MB; WS = $p.WorkingSetSize/1MB }
  }
  function Sum($types, $field) { [math]::Round((($rows | Where-Object { $types -contains $_.Type }) | Measure-Object $field -Sum).Sum, 1) }
  $rend = @($rows | Where-Object { $_.Type -eq 'renderer' } | Sort-Object Born | ForEach-Object { '{0}:{1}/{2}' -f $_.Pid, [math]::Round($_.Priv, 1), [math]::Round($_.Commit, 1) })
  $obsMs = $null
  if ($peaks -and ($all.Name -contains 'obs64.exe' -or $all.Name -contains 'obs32.exe')) {
    $clock = Read-RelaySnapshot $core.ProcessId 'StreamClock' 8 800
    if ($clock.Length -eq 8) {
      $ms = [BitConverter]::ToInt64($clock, 0)
      if ($ms -ge -1 -and $ms -lt [TimeSpan]::MaxValue.TotalMilliseconds) { $obsMs = $ms }
    }
  }
  $elapsed = if ($peaks) { $peaks.Clock.Elapsed }
  $s = [pscustomobject]@{
    Time = Get-Date -Format HH:mm:ss
    Elapsed = $elapsed; ObsMs = $obsMs
    State = $state; Run = $run; CacheValues = $null; Procs = @($rows).Count; Renderers = $rend.Count
    CorePriv = Sum @('core') 'Priv'; CoreCommit = Sum @('core') 'Commit'
    FixedPriv = Sum @('fixed','gpu') 'Priv'; FixedCommit = Sum @('fixed','gpu') 'Commit'; GpuCommit = Sum @('gpu') 'Commit'
    RendPriv = Sum @('renderer') 'Priv'; RendCommit = Sum @('renderer') 'Commit'
    TotalPriv = [math]::Round(($rows | Measure-Object Priv -Sum).Sum, 1); TotalCommit = [math]::Round(($rows | Measure-Object Commit -Sum).Sum, 1); TotalWS = [math]::Round(($rows | Measure-Object WS -Sum).Sum, 1)
  }
  if ($state -ne 'live') { $script:samples += $s }
  $line = '{0} run={1} {2} procs={3} | core {4}/{5} | fixed {6}/{7} (gpu commit {8}) | renderers n={9} {10}/{11} [{12}] | total priv={13} commit={14} ws={15}' -f $state, $run, $s.Time, $s.Procs, $s.CorePriv, $s.CoreCommit, $s.FixedPriv, $s.FixedCommit, $s.GpuCommit, $s.Renderers, $s.RendPriv, $s.RendCommit, ($rend -join ' '), $s.TotalPriv, $s.TotalCommit, $s.TotalWS
  if ($state -eq 'live') {
    $line += " | caches $(CacheUsage $core.ProcessId $s)"
    if ($peaks) {
      Update-CapturePeaks $peaks $s $s.CacheValues
      $status = if ($null -eq $obsMs) { 'unavailable' } elseif ($obsMs -eq -1) { 'offline' } else { "${obsMs}ms" }
      $line += " | OBS=$status"
    }
  }
  $line
}
function Median($values) { $v = @($values | Sort-Object); if ($v.Count -eq 0) { return 0 }; $v[[int][math]::Floor(($v.Count - 1) / 2)] }
function Quit { & $exe --quit; $n = 0; while ((Get-Process relay -ErrorAction SilentlyContinue) -and $n -lt 30) { Start-Sleep 1; $n++ }; if (Get-Process relay -ErrorAction SilentlyContinue) { 'WARNING: relay.exe still running after --quit' } }
# Other programs of a stream, by name: OBS browser sources include sources that are not Relay's.
function Others {
  $found = Get-CimInstance Win32_PerfRawData_PerfProc_Process -Property Name,WorkingSetPrivate,PrivateBytes |
    Where-Object { $_.Name -match '^(obs64|obs-browser-page|ffmpeg|ffprobe|yt-dlp)(#\d+)?$' }
  foreach ($group in ($found | Group-Object { $_.Name -replace '#\d+$', '' })) {
    '  {0} n={1} priv={2} commit={3}' -f $group.Name, $group.Count, [math]::Round(($group.Group | Measure-Object WorkingSetPrivate -Sum).Sum / 1MB, 1), [math]::Round(($group.Group | Measure-Object PrivateBytes -Sum).Sum / 1MB, 1)
  }
}
if ($Mode -eq 'capture') {
  $ErrorActionPreference = 'Stop'
  $log = Join-Path ([Environment]::GetFolderPath('MyDocuments')) "relay-memory-$(Get-Date -Format 'yyyy-MM-dd_HH-mm-ss').txt"
  $peaks = @{ Samples = 0; CacheSamples = 0 }
  $writer = [IO.StreamWriter]::new([IO.File]::Open($log, 'CreateNew', 'Write', 'Read'))
  try {
    $writer.AutoFlush = $true
    "Logging to $log every $IntervalSeconds s (Ctrl+C to finish)"
    $peaks.Clock = [Diagnostics.Stopwatch]::StartNew()
    do {
      $started = $peaks.Clock.ElapsedMilliseconds
      $run = $peaks.Samples + 1
      $line = Sample 'live' $run $peaks
      $writer.WriteLine($line)
      $line
      if ($peaks.Samples -lt $run) { break }
      foreach ($other in (Others)) {
        $writer.WriteLine($other)
        $other
      }
      if ($PSBoundParameters.ContainsKey('Runs') -and $run -ge $Runs) { break }
      $remaining = $IntervalSeconds * 1000 - ($peaks.Clock.ElapsedMilliseconds - $started)
      if ($remaining -gt 0) { Start-Sleep -Milliseconds $remaining }
    } while ($true)
  } finally {
    # Ctrl+C stops pipeline output. Write the summary directly to both destinations.
    try {
      $summary = Get-CaptureSummary $peaks
      $writer.WriteLine($summary)
      $Host.UI.WriteLine($summary)
    } finally { $writer.Dispose() }
  }
  exit 0
}
if ($Mode -eq 'sample') { Sample 'live' 1; Windows 'live'; Others; exit 0 }
if (Get-Process relay -ErrorAction SilentlyContinue) { 'relay.exe already running: aborted, nothing started or stopped'; exit 1 }
if ($Mode -eq 'cycles') {
  # Renderers are listed oldest first as pid:private/commit, to follow each one across samples.
  Start-Process $exe -ArgumentList '--startup'
  Start-Sleep 180; Sample 'idle+180s' 1
  foreach ($cycle in 1..5) {
    Start-Process $exe; Start-Sleep 12
    if ($cycle -eq 1) { Sample 'panel-open' 1 }
    "  close sent: $(CloseMain)"; Start-Sleep 15
    Sample "closed-after-cycle-$cycle" 1
  }
  $closed = Get-Date
  foreach ($minute in ($Quiet -split ',' | ForEach-Object { [int]$_ })) {
    $wait = ($closed.AddMinutes($minute) - (Get-Date)).TotalSeconds; if ($wait -gt 0) { Start-Sleep ([int]$wait) }
    Sample "quiet+${minute}min" 1
  }
  Windows 'end'
  Quit
} else {
  for ($run = 1; $run -le $Runs; $run++) {
    Start-Process $exe -ArgumentList '--startup'
    $start = Get-Date
    Start-Sleep 20; Sample 'startup+20s' $run
    $wait = ($start.AddSeconds(180) - (Get-Date)).TotalSeconds; if ($wait -gt 0) { Start-Sleep ([int]$wait) }
    Sample 'idle+180s' $run
    if ($run -eq 1) { Windows 'idle, panel released' }
    Start-Process $exe
    Start-Sleep 20; Sample 'panel-open+20s' $run
    if ($run -eq 1) { Windows 'panel open' }
    "  close sent: $(CloseMain)"
    Start-Sleep 15; Sample 'panel-closed+15s' $run
    if ($run -eq 1) {
      Windows 'panel closed'
      foreach ($cycle in 2, 3) { Start-Process $exe; Start-Sleep 12; "  close sent: $(CloseMain)"; Start-Sleep 12 }
      Sample 'after-3-open-close' $run
    }
    Quit
    Start-Sleep 4
  }
  '--- medians over runs (MB)'
  foreach ($group in ($script:samples | Group-Object State)) {
    $g = $group.Group
    '{0} n={1} renderers={2} | core priv={3} | fixed priv={4} | renderers priv={5} | total priv={6} commit={7} ws={8} | priv range {9}..{10}' -f $group.Name, $g.Count, (Median $g.Renderers), (Median $g.CorePriv), (Median $g.FixedPriv), (Median $g.RendPriv), (Median $g.TotalPriv), (Median $g.TotalCommit), (Median $g.TotalWS), ($g.TotalPriv | Measure-Object -Minimum).Minimum, ($g.TotalPriv | Measure-Object -Maximum).Maximum
  }
}
