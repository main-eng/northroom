# Uses an installed Northroom on Windows the way a person does, with the system's own pointer and
# keys, and leaves pictures of the screen. Every other check drives the app from inside it, in
# folders of a check's own, so none of them sees a press the system keeps for itself, or a session
# that begins where the app really keeps its files.
#
# Usage: by-hand.ps1 -Setup <folder with Northroom-...-x64.exe> -Out <folder>
#
# The variable STEPS says what to do, parted by ";", with places from the window's top left:
#   wait <seconds>          shot <name>            click|double|right <x> <y>
#   drag <x> <y> <x> <y>    type <words>           key <as SendKeys writes it: {ENTER}, ^n>
#   hold <x> <y> <x> <y>    is a drag held still for a moment first, as a widget is picked up
#   place                   says where the window is and how it is shown
#   start                   starts the app again, when it was closed
#   run <command>           runs a line of PowerShell
param(
    [Parameter(Mandatory)][string]$Setup,
    [Parameter(Mandatory)][string]$Out
)
$ErrorActionPreference = 'Stop'
# What this script was let to do is not let to what the app starts.
Remove-Item Env:PSExecutionPolicyPreference -ErrorAction SilentlyContinue
$Setup = (Get-ChildItem $Setup -Recurse -Filter 'Northroom-*-x64.exe' | Select-Object -First 1).FullName
Add-Type -AssemblyName System.Windows.Forms, System.Drawing
Add-Type @'
using System;
using System.Runtime.InteropServices;
public static class Hand {
    [StructLayout(LayoutKind.Sequential)] public struct Box { public int Left, Top, Right, Bottom; }
    [DllImport("user32.dll")] public static extern bool SetProcessDPIAware();
    [DllImport("user32.dll")] public static extern bool SetCursorPos(int x, int y);
    [DllImport("user32.dll")] public static extern void mouse_event(uint what, int x, int y, int data, IntPtr extra);
    [DllImport("user32.dll")] public static extern bool GetWindowRect(IntPtr window, out Box box);
    [DllImport("user32.dll")] public static extern bool SetForegroundWindow(IntPtr window);
    [DllImport("user32.dll")] public static extern bool SystemParametersInfo(uint what, uint one, int[] values, uint keeps);
    [DllImport("user32.dll")] public static extern bool IsIconic(IntPtr window);
    [DllImport("user32.dll")] public static extern bool IsZoomed(IntPtr window);
}
'@
[void][Hand]::SetProcessDPIAware()
# A quick hand goes further than it is moved, unless the system is told not to (SPI_SETMOUSE).
[void][Hand]::SystemParametersInfo(4, 0, [int[]](0, 0, 0), 0)
New-Item -ItemType Directory -Force $Out | Out-Null
$Out = (Resolve-Path $Out).Path
$folder = Join-Path $env:LOCALAPPDATA 'Programs\Northroom'

$installed = Start-Process $Setup -Wait -PassThru -ArgumentList '/VERYSILENT', '/SUPPRESSMSGBOXES', '/NORESTART', "/DIR=`"$folder`""
if ($installed.ExitCode -ne 0) { throw "the setup ended with $($installed.ExitCode)" }

function Start-App {
    $script:app = Start-Process (Join-Path $folder 'Northroom.exe') -PassThru `
        -RedirectStandardError (Join-Path $Out "app-$([DateTime]::Now.ToString('HHmmss')).txt")
    foreach ($try in 1..60) {
        Start-Sleep -Milliseconds 500
        $app.Refresh()
        if ($app.HasExited) { throw "the app ended by itself with $($app.ExitCode)" }
        if ($app.MainWindowHandle -ne 0) { break }
    }
    if ($app.MainWindowHandle -eq 0) { throw 'the app opened no window' }
    $script:window = $app.MainWindowHandle
    [void][Hand]::SetForegroundWindow($window)
}

function Get-Box {
    $box = New-Object Hand+Box
    [void][Hand]::GetWindowRect($window, [ref]$box)
    $box
}

# The window's frame has a border of 8 pixels nobody sees at its sides and foot, and none on top.
function Move-Hand([int]$x, [int]$y) {
    $box = Get-Box
    $edge = if ([Hand]::IsZoomed($window)) { 8, 8 } else { 8, 0 }
    [void][Hand]::SetCursorPos($box.Left + $edge[0] + $x, $box.Top + $edge[1] + $y)
    # The system says where the pointer is by a move of it.
    [Hand]::mouse_event(1, 0, 0, 0, [IntPtr]::Zero)
    Start-Sleep -Milliseconds 80
}

function Press([uint32]$down, [uint32]$up) {
    [Hand]::mouse_event($down, 0, 0, 0, [IntPtr]::Zero)
    Start-Sleep -Milliseconds 60
    [Hand]::mouse_event($up, 0, 0, 0, [IntPtr]::Zero)
}

function Save-Screen([string]$name) {
    $screen = [System.Windows.Forms.Screen]::PrimaryScreen.Bounds
    $picture = New-Object System.Drawing.Bitmap $screen.Width, $screen.Height
    $draws = [System.Drawing.Graphics]::FromImage($picture)
    $draws.CopyFromScreen($screen.Location, [System.Drawing.Point]::Empty, $screen.Size)
    $picture.Save((Join-Path $Out "$name.png"))
    $draws.Dispose(); $picture.Dispose()
}

function Get-Place {
    if ($app.HasExited) { return 'closed' }
    if ([Hand]::IsIconic($window)) { return 'minimised' }
    $box = Get-Box
    $shown = if ([Hand]::IsZoomed($window)) { 'maximised' } else { 'normal' }
    "$shown at $($box.Left),$($box.Top) to $($box.Right),$($box.Bottom)"
}

function Invoke-Step([string]$step) {
    $verb, $rest = $step -split '\s+', 2
    $at = @("$rest" -split '\s+')
    switch ($verb) {
        'wait' { Start-Sleep -Seconds ([double]$rest) }
        'shot' { Save-Screen $rest }
        'click' { Move-Hand $at[0] $at[1]; Press 2 4 }
        'right' { Move-Hand $at[0] $at[1]; Press 8 16 }
        'double' { Move-Hand $at[0] $at[1]; Press 2 4; Start-Sleep -Milliseconds 60; Press 2 4 }
        'type' { [System.Windows.Forms.SendKeys]::SendWait(($rest -replace '([+^%~(){}\[\]])', '{$1}')) }
        'key' { [System.Windows.Forms.SendKeys]::SendWait($rest) }
        'place' { }
        'run' { Invoke-Expression $rest | Out-String }
        'start' { if ($app.HasExited) { Start-App } }
        { $_ -in 'drag', 'hold' } {
            Move-Hand $at[0] $at[1]
            [Hand]::mouse_event(2, 0, 0, 0, [IntPtr]::Zero)
            Start-Sleep -Milliseconds $(if ($verb -eq 'hold') { 700 } else { 60 })
            # In steps, as a hand moves: by how far, since what is dragged may be the window.
            foreach ($part in 1..20) {
                [Hand]::mouse_event(1, ([int]$at[2] - [int]$at[0]) / 20, ([int]$at[3] - [int]$at[1]) / 20, 0, [IntPtr]::Zero)
                Start-Sleep -Milliseconds 25
            }
            Start-Sleep -Milliseconds 200
            [Hand]::mouse_event(4, 0, 0, 0, [IntPtr]::Zero)
        }
        default { throw "no step is called '$verb'" }
    }
    Start-Sleep -Milliseconds 250
    Write-Output "$step`t$(Get-Place)"
}

Start-App
Write-Output "start`t$(Get-Place)"
try {
    foreach ($step in ($env:STEPS -split ';' | ForEach-Object Trim | Where-Object { $_ })) { Invoke-Step $step }
} finally {
    Save-Screen 'last'
    # What the app wrote of itself, and what runs of it.
    Get-CimInstance Win32_Process | Where-Object { $_.CommandLine -match 'northroom' -and $_.ProcessId -ne $PID } |
        Format-List ProcessId, ParentProcessId, Name, CommandLine | Out-File (Join-Path $Out 'processes.txt')
    foreach ($base in $env:APPDATA, $env:LOCALAPPDATA) {
        foreach ($name in 'Northroom', 'Northroom Native') {
            $from = Join-Path $base $name
            if (-not (Test-Path $from)) { continue }
            $files = Get-ChildItem $from -Recurse -File -Force
            $files | Where-Object FullName -NotMatch 'node_modules|EBWebView' |
                ForEach-Object { "$($_.Length)`t$($_.FullName)" } | Out-File -Append (Join-Path $Out 'files.txt')
            $files | Where-Object { $_.Extension -in '.log', '.jsonl', '.json', '.txt' -and $_.Length -lt 300kb -and $_.FullName -notmatch 'node_modules|EBWebView|programs' } |
                ForEach-Object {
                    $to = Join-Path $Out ('kept' + $_.FullName.Substring($base.Length))
                    New-Item -ItemType Directory -Force (Split-Path $to) | Out-Null
                    Copy-Item $_.FullName $to -ErrorAction SilentlyContinue
                }
        }
    }
    Get-WinEvent -FilterHashtable @{ LogName = 'Application'; Level = 1, 2; StartTime = (Get-Date).AddMinutes(-20) } -ErrorAction SilentlyContinue |
        Select-Object -First 20 | Format-List TimeCreated, ProviderName, Message | Out-File (Join-Path $Out 'events.txt')
}
