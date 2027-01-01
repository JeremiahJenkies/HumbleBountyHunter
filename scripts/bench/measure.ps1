# Private working set (what Task Manager shows) of a process and everything it started, as JSON.
param([int]$Root)
$all = Get-CimInstance Win32_Process | Select-Object ProcessId, ParentProcessId, Name, CommandLine
$ids = New-Object System.Collections.Generic.HashSet[int]; [void]$ids.Add($Root)
do { $n = $ids.Count; foreach ($p in $all) { if ($ids.Contains([int]$p.ParentProcessId)) { [void]$ids.Add([int]$p.ProcessId) } } } while ($ids.Count -ne $n)
$perf = @{}; Get-CimInstance Win32_PerfFormattedData_PerfProc_Process | ForEach-Object { $perf[[int]$_.IDProcess] = $_ }
$out = foreach ($i in $ids) { $q = $perf[$i]; if ($q) {
  $cl = ($all | Where-Object ProcessId -eq $i).CommandLine
  $type = if ($i -eq $Root) { 'app' } elseif ($cl -match '--type=([\w-]+)') { if ($cl -match '--utility-sub-type=([\w\.]+)') { $Matches[1] } else { [void]($cl -match '--type=([\w-]+)'); $Matches[1] } } else { 'browser' }
  [pscustomobject]@{ type = $type; mb = [math]::Round($q.WorkingSetPrivate / 1MB, 1); cpu = [int]$q.PercentProcessorTime } } }
ConvertTo-Json @($out) -Compress
