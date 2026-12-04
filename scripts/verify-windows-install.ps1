<#
.SYNOPSIS
  Installs a CP Coach Windows installer silently, launches the app, checks that it
  stays running and creates its local database, then uninstalls it.

.DESCRIPTION
  Used by .github/workflows/windows-release.yml on a clean windows-latest runner.
  It can also be run by hand on a Windows 10/11 machine:
    pwsh scripts/verify-windows-install.ps1 -Kind nsis -InstallerDir path\to\installers
  Note: it deletes %APPDATA%\com.cpcoach.desktop first, so do not run it on a machine
  whose CP Coach data you want to keep.
#>
param(
  [Parameter(Mandatory)] [ValidateSet("nsis", "msi")] [string] $Kind,
  [Parameter(Mandatory)] [string] $InstallerDir,
  [int] $RunSeconds = 25
)

$ErrorActionPreference = "Stop"
$logs = Join-Path (Get-Location) "verify-logs"
New-Item -ItemType Directory -Force $logs | Out-Null
$identifier = "com.cpcoach.desktop"
$dataDir = Join-Path $env:APPDATA $identifier
$dbPath = Join-Path $dataDir "coach.db"

function Step($msg) { Write-Host "`n==> $msg" -ForegroundColor Cyan }
function Fail($msg) { Write-Host "FAILED: $msg" -ForegroundColor Red; exit 1 }

if (Test-Path $dataDir) { Remove-Item -Recurse -Force $dataDir }

# ---------------------------------------------------------------- install
if ($Kind -eq "nsis") {
  $installer = Get-ChildItem $InstallerDir -Filter *-setup.exe | Select-Object -First 1
  if (-not $installer) { Fail "no NSIS installer in $InstallerDir" }
  Step "Installing $($installer.Name) silently (per-user)"
  $p = Start-Process $installer.FullName -ArgumentList "/S" -Wait -PassThru
  if ($p.ExitCode -ne 0) { Fail "NSIS installer exited with $($p.ExitCode)" }
  $candidates = @("$env:LOCALAPPDATA\CP Coach", "$env:LOCALAPPDATA\Programs\CP Coach", "$env:ProgramFiles\CP Coach")
} else {
  $installer = Get-ChildItem $InstallerDir -Filter *.msi | Select-Object -First 1
  if (-not $installer) { Fail "no MSI in $InstallerDir" }
  Step "Installing $($installer.Name) silently"
  $msiLog = Join-Path $logs "msi-install.log"
  $p = Start-Process msiexec.exe -ArgumentList "/i `"$($installer.FullName)`" /qn /norestart /l*v `"$msiLog`"" -Wait -PassThru
  if ($p.ExitCode -ne 0) { Fail "msiexec exited with $($p.ExitCode) (see $msiLog)" }
  $candidates = @("$env:ProgramFiles\CP Coach", "${env:ProgramFiles(x86)}\CP Coach", "$env:LOCALAPPDATA\CP Coach")
}

$installDir = $candidates | Where-Object { Test-Path $_ } | Select-Object -First 1
if (-not $installDir) { Fail "install folder not found in: $($candidates -join ', ')" }
$exe = Get-ChildItem $installDir -Filter *.exe | Where-Object { $_.Name -notmatch "^unins" } | Select-Object -First 1
if (-not $exe) { Fail "no application executable in $installDir" }
Write-Host "Installed to $installDir"
Get-ChildItem $installDir | Format-Table Name, Length | Out-String | Write-Host

$shortcut = Get-ChildItem "$env:APPDATA\Microsoft\Windows\Start Menu\Programs", "$env:ProgramData\Microsoft\Windows\Start Menu\Programs" -Recurse -Filter "CP Coach*.lnk" -ErrorAction SilentlyContinue | Select-Object -First 1
if ($shortcut) { Write-Host "Start menu shortcut: $($shortcut.FullName)" } else { Write-Host "warning: no Start menu shortcut found" -ForegroundColor Yellow }

# ---------------------------------------------------------------- launch
Step "Launching $($exe.Name)"
$proc = Start-Process $exe.FullName -PassThru
$deadline = (Get-Date).AddSeconds($RunSeconds)
$dbSeen = $false
while ((Get-Date) -lt $deadline) {
  Start-Sleep -Seconds 1
  if ($proc.HasExited) { Fail "the app exited after start (exit code $($proc.ExitCode))" }
  if (-not $dbSeen -and (Test-Path $dbPath)) { $dbSeen = $true; Write-Host "Database created: $dbPath" }
}
if (-not $dbSeen) { Fail "the app did not create its database at $dbPath" }
$proc.Refresh()
Write-Host ("Still running after {0}s: pid {1}, responding={2}, working set {3:N0} MB" -f $RunSeconds, $proc.Id, $proc.Responding, ($proc.WorkingSet64 / 1MB))

# Evidence: a screenshot of the desktop (best effort; runners may have no visible desktop).
try {
  Add-Type -AssemblyName System.Windows.Forms, System.Drawing
  $b = [System.Windows.Forms.Screen]::PrimaryScreen.Bounds
  $bmp = New-Object System.Drawing.Bitmap $b.Width, $b.Height
  [System.Drawing.Graphics]::FromImage($bmp).CopyFromScreen($b.Location, [System.Drawing.Point]::Empty, $b.Size)
  $bmp.Save((Join-Path $logs "running-$Kind.png"))
} catch { Write-Host "screenshot skipped: $_" }

# A second launch must not start a second instance (single-instance plugin).
$second = Start-Process $exe.FullName -PassThru
Start-Sleep -Seconds 5
$running = @(Get-Process -Name $exe.BaseName -ErrorAction SilentlyContinue)
Write-Host "Processes named $($exe.BaseName) after a second launch: $($running.Count)"
if ($running.Count -gt 1) { Fail "a second instance kept running" }

Copy-Item $dbPath (Join-Path $logs "coach-$Kind.db") -ErrorAction SilentlyContinue
Get-ChildItem "$env:LOCALAPPDATA\$identifier\logs", "$dataDir\logs" -Filter *.log -ErrorAction SilentlyContinue | Copy-Item -Destination $logs

Step "Stopping the app"
Stop-Process -Id $proc.Id -Force
Start-Sleep -Seconds 2

# ---------------------------------------------------------------- uninstall
Step "Uninstalling"
if ($Kind -eq "nsis") {
  $un = Get-ChildItem $installDir -Filter "unins*.exe" | Select-Object -First 1
  if (-not $un) { Fail "no uninstaller in $installDir" }
  Start-Process $un.FullName -ArgumentList "/S" -Wait | Out-Null
  # The NSIS uninstaller copies itself to %TEMP% and returns early; wait for removal.
  for ($i = 0; $i -lt 30 -and (Test-Path $exe.FullName); $i++) { Start-Sleep -Seconds 1 }
} else {
  $p = Start-Process msiexec.exe -ArgumentList "/x `"$($installer.FullName)`" /qn /norestart /l*v `"$(Join-Path $logs 'msi-uninstall.log')`"" -Wait -PassThru
  if ($p.ExitCode -ne 0) { Fail "msiexec /x exited with $($p.ExitCode)" }
}
if (Test-Path $exe.FullName) { Fail "application files remain after uninstall: $($exe.FullName)" }
Write-Host "Uninstalled. User data is kept in $dataDir (by design)."

Write-Host "`nVERIFIED: $Kind installer installs, launches, creates its database, and uninstalls." -ForegroundColor Green
