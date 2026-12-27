# Turns on Media Foundation on GitHub's Windows machines: `core/src/media/windows` reads video and
# sound through it, and Windows Server leaves it out. That takes 3 minutes, and nothing needs it
# until what we built is packaged or run, so `start` leaves it going while the build goes on and
# `wait` waits for it to end.
param([Parameter(Mandatory)][ValidateSet('start', 'wait')][string]$Do)

$name = 'Server-Media-Foundation'
$said = Join-Path $env:RUNNER_TEMP 'media-foundation.txt'
$done = Join-Path $env:RUNNER_TEMP 'media-foundation.done'

if ($Do -eq 'start') {
    $install = "Install-WindowsFeature -Name $name *> '$said'; New-Item -Force '$done'"
    Start-Process pwsh -WindowStyle Hidden -ArgumentList '-NoProfile', '-Command', "`"$install`""
    exit 0
}

$until = (Get-Date).AddMinutes(15)
while (-not (Test-Path $done) -and (Get-Date) -lt $until) { Start-Sleep -Seconds 1 }
if (Test-Path $said) { Get-Content $said }
if (-not (Get-WindowsFeature -Name $name).Installed) {
    Write-Output "::error::Media Foundation is not on, and nothing that reads video starts without it"
    exit 1
}
