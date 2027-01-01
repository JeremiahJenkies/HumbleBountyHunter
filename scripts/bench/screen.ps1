# Is the loading screen see-through? Compares the desktop before and while the app starts: at some
# moment the middle (animation) must differ while points inside the window, away from it, don't.
param([string]$Exe)
Add-Type -AssemblyName System.Windows.Forms, System.Drawing
$b = [System.Windows.Forms.Screen]::PrimaryScreen.Bounds
$cx = [int]($b.Width / 2); $cy = [int]($b.Height / 2)
$far = @(@(-300,-240),@(300,-240),@(-300,240),@(300,240),@(-340,0),@(340,0))
function Shot { $i = New-Object System.Drawing.Bitmap $b.Width, $b.Height; $g = [System.Drawing.Graphics]::FromImage($i); $g.CopyFromScreen($b.Location, [System.Drawing.Point]::Empty, $b.Size); $g.Dispose(); $i }
function Differs($a, $c, $x, $y) { $a.GetPixel($x, $y).ToArgb() -ne $c.GetPixel($x, $y).ToArgb() }
# A warm start with default settings (an earlier test may have left a theme with a solid loader).
$w = Start-Process $Exe -PassThru; Start-Sleep 25; taskkill /PID $w.Id /T /F | Out-Null; Start-Sleep 3
foreach ($d in $env:APPDATA, $env:LOCALAPPDATA) { Remove-Item "$d\app.sonora.player" -Recurse -Force -ErrorAction SilentlyContinue }
$before = Shot
$t0 = Get-Date
$p = Start-Process $Exe -PassThru
$seen = @(); $when = @()
for ($k = 0; $k -lt 120; $k++) {
  Start-Sleep -Milliseconds 30
  $now = Shot
  $mid = 0; for ($d = -40; $d -le 40; $d += 8) { if (Differs $before $now ($cx + $d) ($cy + $d)) { $mid++ } }
  $out = 0; foreach ($f in $far) { if (Differs $before $now ($cx + $f[0]) ($cy + $f[1])) { $out++ } }
  $seen += "$mid/$out"; $when += [int]((Get-Date) - $t0).TotalMilliseconds
  $now.Dispose()
}
taskkill /PID $p.Id /T /F | Out-Null
"SCREEN $($b.Width)x$($b.Height) middle/away changed: $($seen -join ' ')"
"TIMES ms: $($when -join ' ')"
$ok = $seen | Where-Object { $m, $o = $_ -split '/'; [int]$m -ge 5 -and [int]$o -eq 0 }
"SEE-THROUGH LOADER: $(if ($ok) { 'yes, in ' + @($ok).Count + ' pictures' } else { 'NO' })"
