# Load only the parameters and summary functions, without reading live processes or writing a capture.
$ErrorActionPreference = 'Stop'
$source = Get-Content -Raw -LiteralPath (Join-Path $PSScriptRoot 'measure-memory.ps1')
[void][scriptblock]::Create($source)
if ($source -match 'Get-FileHash|config\.json|CfgHash') { throw 'Measurement must never open the settings file' }
if ($source -match '(?im)-Property[^\r\n]*\bCommandLine\b|\$p\.CommandLine') { throw 'Do not collect raw process command lines' }
$parameters = [scriptblock]::Create($source.Substring(0, $source.IndexOf('$exe =')) + '$IntervalSeconds')
if ((& $parameters -Mode capture) -ne 30) { throw 'Unexpected default capture interval' }
if ((& $parameters -Mode capture -IntervalSeconds 5) -ne 5) { throw 'Custom interval ignored' }
foreach ($invalid in 0, -1) {
  try {
    & $parameters -Mode capture -IntervalSeconds $invalid
    throw 'Nonpositive capture interval accepted'
  } catch [System.Management.Automation.ParameterBindingException] {}
}

$start = $source.IndexOf('function Update-CapturePeaks')
. ([scriptblock]::Create($source.Substring($start, $source.IndexOf('$script:samples = @()') - $start)))

$peaks = @{ Samples = 0; CacheSamples = 0 }
Update-CapturePeaks $peaks @{ Time = '23:59:55'; Elapsed = [TimeSpan]::Zero; TotalPriv = 300; TotalCommit = 400 } $null
if ((Get-CaptureSummary $peaks) -notmatch 'media usedBytes=unavailable capacityBytes=unavailable gapBytes=unavailable') { throw 'Missing cache data counted as zero' }

# The largest media gap is 55 - 10, not the difference between the two peak values.
Update-CapturePeaks $peaks @{ Time = '00:00:00'; Elapsed = [TimeSpan]::FromSeconds(5); TotalPriv = 200; TotalCommit = 500 } ([uint64[]]@(1,30,40,500, 0,50,0,700, 1,50,80,900, 60,0,80))
Update-CapturePeaks $peaks @{ Time = '00:00:05'; Elapsed = [TimeSpan]::FromSeconds(10); TotalPriv = 300; TotalCommit = 350 } ([uint64[]]@(1,30,10,500, 0,50,0,700, 1,50,60,900, 55,0,70))
$summary = Get-CaptureSummary $peaks
foreach ($expected in 'samples=3, cache samples=2', 'RAM=300 MiB at 23:59:55 (OBS unavailable, capture +00:00:00) | private commit=500 MiB at 00:00:00 (OBS unavailable, capture +00:00:05)',
    'media usedBytes=40 at 00:00:00 (OBS unavailable, capture +00:00:05) capacityBytes=60 at 00:00:00 (OBS unavailable, capture +00:00:05) gapBytes=45 at 00:00:05 (OBS unavailable, capture +00:00:10)', 'audio usedBytes=0 at 00:00:00 (OBS unavailable, capture +00:00:05) capacityBytes=0 at 00:00:00 (OBS unavailable, capture +00:00:05) gapBytes=0 at 00:00:00 (OBS unavailable, capture +00:00:05)',
    'artwork usedBytes=80 at 00:00:00 (OBS unavailable, capture +00:00:05) capacityBytes=80 at 00:00:00 (OBS unavailable, capture +00:00:05) gapBytes=10 at 00:00:05 (OBS unavailable, capture +00:00:10)') {
  if (!$summary.Contains($expected)) { throw "Missing peak summary entry: $expected" }
}

Update-CapturePeaks $peaks @{ Time = '01:01:58'; Elapsed = [TimeSpan]::new(1, 1, 2, 3); TotalPriv = 301; TotalCommit = 350 } $null
if (!(Get-CaptureSummary $peaks).Contains('RAM=301 MiB at 01:01:58 (OBS unavailable, capture +25:02:03)')) { throw 'Elapsed hours wrapped after a day' }

# A capture can start long before OBS, or join an already running output.
$peaks = @{ Samples = 0; CacheSamples = 0 }
Update-CapturePeaks $peaks @{Time='20:00:00'; Elapsed=[TimeSpan]::Zero; ObsMs=-1; TotalPriv=500; TotalCommit=550} $null
Update-CapturePeaks $peaks @{Time='20:05:07'; Elapsed=[TimeSpan]::FromSeconds(307); ObsMs=2450; TotalPriv=200; TotalCommit=650} ([uint64[]]@(1,30,7,500, 0,50,0,700, 1,50,10,900, 12,0,11))
Update-CapturePeaks $peaks @{Time='20:05:12'; Elapsed=[TimeSpan]::FromSeconds(312); ObsMs=7450; TotalPriv=240; TotalCommit=650} ([uint64[]]@(1,30,4,500, 0,50,0,700, 1,50,10,900, 11,0,11))
Update-CapturePeaks $peaks @{Time='20:05:17'; Elapsed=[TimeSpan]::FromSeconds(317); ObsMs=$null; TotalPriv=400; TotalCommit=500} $null
$summary = Get-CaptureSummary $peaks
foreach ($expected in '500 MiB at 20:00:00 (OBS offline, capture +00:00:00)', 'OBS live peaks (samples=2, cache samples=2)',
    '240 MiB at 20:05:12 (OBS +00:00:07)', '650 MiB at 20:05:07 (OBS +00:00:02)',
    'gapBytes=7 at 20:05:12 (OBS +00:00:07)') {
  if (!$summary.Contains($expected)) { throw "Missing stream peak: $expected" }
}
$peaks = @{ Samples = 0; CacheSamples = 0 }
Update-CapturePeaks $peaks @{Time='21:00:00'; Elapsed=[TimeSpan]::Zero; ObsMs=3723450; TotalPriv=250; TotalCommit=400} $null
Update-CapturePeaks $peaks @{Time='21:10:00'; Elapsed=[TimeSpan]::FromMinutes(10); ObsMs=0; TotalPriv=260; TotalCommit=390} $null
$summary = Get-CaptureSummary $peaks
if (!$summary.Contains('21:00:00 (OBS +01:02:03)') -or !$summary.Contains('21:10:00 (OBS +00:00:00)') -or $summary.Contains('OBS live peaks')) {
  throw 'OBS clock did not follow an existing or restarted stream'
}

# Run the sampler with a synthetic process tree and a second app's WebView2.
& {
  function Get-CimInstance($ClassName, $Property, $Filter) {
    if ($ClassName -eq 'Win32_PerfRawData_PerfProc_Process') {
      foreach ($id in 11, 12, 13, 14) { [pscustomobject]@{ IDProcess = $id; WorkingSetPrivate = 1MB } }
    } elseif ($Filter) {
      if ($Property -ne 'ProcessId' -or $Filter -notmatch '^\(ProcessId=12 OR ProcessId=13\) AND CommandLine LIKE ') {
        throw 'Type lookup must be scoped to Relay WebView2 children and return only IDs'
      }
      if ($Filter -like '*--type=renderer*') { [pscustomobject]@{ProcessId = 12} }
      elseif ($Filter -like '*--type=gpu-process*') { [pscustomobject]@{ProcessId = 13} }
      else { throw 'Unexpected type filter' }
    } else {
      if ($Property -contains 'CommandLine') { throw 'Unexpected command-line inventory' }
      foreach ($id in 11, 12, 13, 14) {
        [pscustomobject]@{
          Name = if ($id -eq 11) { 'relay.exe' } else { 'msedgewebview2.exe' }
          ParentProcessId = if ($id -in 12, 13) { 11 } else { 0 }
          ProcessId = $id; PrivatePageCount = $id * 1MB; WorkingSetSize = 1MB; CreationDate = $id
        }
      }
    }
  }
  $start = $source.IndexOf('$script:samples = @()')
  . ([scriptblock]::Create($source.Substring($start, $source.IndexOf('function Median') - $start)))
  $null = Sample 'test' 1
  $row = $script:samples[0]
  if ($row.Procs -ne 3 -or $row.RendCommit -ne 12 -or $row.GpuCommit -ne 13 -or $row.TotalCommit -ne 36) {
    throw 'Wrong process attribution'
  }
}
