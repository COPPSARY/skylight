# Runs a release build in one scene, and reports its memory and processor use, thread by thread.
#
#   scripts\measure.ps1 rest
#   scripts\measure.ps1 picture -Picture some.gif
#   scripts\measure.ps1 music -Exe D:\before\skylight.exe
#
# `apps` hides behind windows as usual, `hidden` always hides, and `locked` thinks the computer is.
# Each takes a -Picture, and `picture` needs one.
#
# It has settings and a home folder of its own, which are gone afterwards, so yours are not touched.
# Quit an installed island first, as only one runs at a time. `music` needs something that plays.
param(
    [ValidateSet('rest', 'music', 'glass', 'picture', 'ai', 'apps', 'hidden', 'locked')][string]$Scene = 'rest',
    [string]$Exe = (Join-Path $PSScriptRoot '..\target\release\skylight.exe'),
    # A moving picture for the background.
    [string]$Picture = '',
    # More lines for the settings file, such as 'memory = bar'.
    [string[]]$Setting = @(),
    # Starting up is over by then, and what it left in memory is handed back.
    [int]$Settle = 13,
    [int]$Seconds = 12
)
$ErrorActionPreference = 'Stop'
if (Get-Process skylight -ErrorAction SilentlyContinue) { throw 'Skylight is running already. Quit it first.' }
if ($Scene -eq 'picture' -and -not $Picture) { throw 'Give a moving picture with -Picture.' }

Add-Type -TypeDefinition @'
using System;
using System.Collections.Generic;
using System.Runtime.InteropServices;
public static class Measure {
    [StructLayout(LayoutKind.Sequential)] public struct Rect { public int L, T, R, B; }
    public class Work { public ulong Cycles; public uint Turns; }
    [DllImport("ntdll.dll")] static extern int NtQuerySystemInformation(int what, IntPtr to, int size, out int need);
    [DllImport("kernel32.dll")] static extern IntPtr OpenThread(uint access, bool inherit, uint id);
    [DllImport("kernel32.dll")] static extern bool CloseHandle(IntPtr handle);
    [DllImport("kernel32.dll")] static extern int GetThreadDescription(IntPtr thread, out IntPtr text);
    [DllImport("kernel32.dll")] static extern bool QueryThreadCycleTime(IntPtr thread, out ulong cycles);
    [DllImport("user32.dll", CharSet = CharSet.Unicode)] static extern IntPtr FindWindowW(string kind, string title);
    [DllImport("user32.dll")] static extern bool PostMessageW(IntPtr window, uint what, IntPtr w, IntPtr l);
    [DllImport("user32.dll")] static extern bool IsWindowVisible(IntPtr window);
    [DllImport("user32.dll")] static extern bool GetWindowRect(IntPtr window, out Rect at);

    // The part of the screen that takes clicks, which is as large as the island.
    public static string Island() {
        Rect r;
        if (!GetWindowRect(FindWindowW("SkylightInput", null), out r)) return "none";
        // Under an app that fills the screen it is not there at all, and rests.
        string shown = IsWindowVisible(FindWindowW("SkylightVisual", null)) ? "" : ", not shown";
        return (r.R - r.L) + "x" + (r.B - r.T) + shown;
    }
    // Tells the island what Windows does when the computer is locked, without locking it.
    public static void Lock() { PostMessageW(FindWindowW("SkylightInput", null), 0x02B1, (IntPtr)7, IntPtr.Zero); }
    public static string Name(int thread) {
        IntPtr handle = OpenThread(0x0800, false, (uint)thread), text;
        if (handle == IntPtr.Zero) return "";
        string name = GetThreadDescription(handle, out text) >= 0 ? Marshal.PtrToStringUni(text) : "";
        CloseHandle(handle);
        return name;
    }
    // Processor cycles, as Windows counts time only in steps of 16 ms, and how often each
    // thread got its turn.
    public static Dictionary<int, Work> Threads(int process) {
        int size = 1 << 21, need;
        IntPtr all;
        while (true) {
            all = Marshal.AllocHGlobal(size);
            if (NtQuerySystemInformation(5, all, size, out need) == 0) break;
            Marshal.FreeHGlobal(all);
            size *= 2;
        }
        var found = new Dictionary<int, Work>();
        for (long p = all.ToInt64(); ; ) {
            int next = Marshal.ReadInt32((IntPtr)p), count = Marshal.ReadInt32((IntPtr)(p + 4));
            if (Marshal.ReadInt64((IntPtr)(p + 0x50)) == process) {
                for (int i = 0; i < count; i++) {
                    long t = p + 0x100 + i * 0x50;
                    int id = (int)Marshal.ReadInt64((IntPtr)(t + 0x30));
                    ulong cycles = 0;
                    IntPtr handle = OpenThread(0x0800, false, (uint)id);
                    if (handle != IntPtr.Zero) { QueryThreadCycleTime(handle, out cycles); CloseHandle(handle); }
                    found[id] = new Work { Cycles = cycles, Turns = (uint)Marshal.ReadInt32((IntPtr)(t + 0x40)) };
                }
            }
            if (next == 0) break;
            p += next;
        }
        Marshal.FreeHGlobal(all);
        return found;
    }
}
'@

# Cycles in a second. They are counted at this speed, whatever the processor runs at.
$speed = 1e6 * (Get-ItemProperty 'HKLM:\HARDWARE\DESCRIPTION\System\CentralProcessor\0').'~MHz'

# How many players play right now.
function Get-Playing {
    Add-Type -AssemblyName System.Runtime.WindowsRuntime
    $kind = [Windows.Media.Control.GlobalSystemMediaTransportControlsSessionManager, Windows.Media.Control, ContentType = WindowsRuntime]
    $wait = [System.WindowsRuntimeSystemExtensions].GetMethods() | Where-Object {
        $_.Name -eq 'AsTask' -and $_.GetParameters().Count -eq 1 -and $_.GetParameters()[0].ParameterType.Name -eq 'IAsyncOperation`1'
    } | Select-Object -First 1
    $task = $wait.MakeGenericMethod($kind).Invoke($null, @($kind::RequestAsync()))
    [void]$task.Wait(5000)
    @($task.Result.GetSessions() | Where-Object { [string]$_.GetPlaybackInfo().PlaybackStatus -eq 'Playing' }).Count
}
$playing = Get-Playing
if ($Scene -eq 'music' -and -not $playing) { throw 'Nothing plays. Start some music first.' }
if ($Scene -eq 'rest' -and $playing) { Write-Warning 'Something plays, so this is not at rest.' }

$own = Join-Path ([IO.Path]::GetTempPath()) "skylight-measure-$PID"
$roaming = Join-Path $own 'roaming'
$log = $tool = $null
$settings = @(
    'look_for_updates = no', 'plugin_updates = no', 'lyrics = no', 'start_with_windows = no'
    'connect_ai_tool = no', 'logged_ai_tool = no', 'third_ai_tool = no'
    # Whatever Windows itself is set to.
    'animations = on'
    "auto_hide = $(switch ($Scene) { 'hidden' { 'always' } 'apps' { 'apps' } default { 'off' } })"
    "theme = $(switch ($Scene) { 'glass' { 'glass' } 'picture' { 'picture' } default { 'solid' } })"
)
if ($Picture) { $settings += "theme_picture = $((Resolve-Path $Picture).Path)", 'theme = picture' }
[void](New-Item -ItemType Directory -Force (Join-Path $roaming 'Skylight'))
if ($Scene -eq 'ai') {
    $settings += 'logged_ai_tool = yes'
    $day = Join-Path $own ('.codex\sessions\' + (Get-Date).ToString('yyyy\\MM\\dd'))
    [void](New-Item -ItemType Directory -Force $day)
    $log = Join-Path $day 'measure.jsonl'
}
function Add-Line($type) {
    $time = [DateTime]::UtcNow.ToString('yyyy-MM-ddTHH:mm:ss.fffZ')
    [IO.File]::AppendAllText($log, "{`"timestamp`":`"$time`",`"payload`":{`"type`":`"$type`"}}`n")
}
if ($log) {
    Add-Line 'task_started'
    # Connected already, or the island would ask.
    $hook = '{"hooks":{"Stop":[{"hooks":[{"type":"command","command":"skylight-hook.exe"}]}]}}'
    [IO.File]::WriteAllText((Join-Path $own '.codex\hooks.json'), $hook)
    # Does nothing, but has the name of the tool, whose process is looked for. Ends by itself.
    $idle = Join-Path $own 'codex.exe'
    Add-Type 'class Idle { static void Main() { System.Threading.Thread.Sleep(180000); } }' -OutputAssembly $idle -OutputType ConsoleApplication
    $tool = Start-Process $idle -WindowStyle Hidden -PassThru
}
[IO.File]::WriteAllLines((Join-Path $roaming 'Skylight\settings.txt'), [string[]]($settings + $Setting))

$start = New-Object Diagnostics.ProcessStartInfo (Resolve-Path $Exe).Path
$start.UseShellExecute = $false
$start.EnvironmentVariables['APPDATA'] = $roaming
$start.EnvironmentVariables['USERPROFILE'] = $own
$p = [Diagnostics.Process]::Start($start)
try {
    Start-Sleep $Settle
    if ($p.HasExited) { throw "skylight ended early, code $($p.ExitCode)" }
    if ($Scene -eq 'locked') { [Measure]::Lock(); Start-Sleep 5 }
    $island = [Measure]::Island()
    $before = [Measure]::Threads($p.Id)
    $clock = [Diagnostics.Stopwatch]::StartNew()
    while ($clock.Elapsed.TotalSeconds -lt $Seconds) {
        # A tool that works writes something all the time.
        if ($log) { Add-Line 'agent_message' }
        Start-Sleep -Milliseconds ([math]::Max(1, [math]::Min(2000, $Seconds * 1000 - $clock.ElapsedMilliseconds)))
    }
    $after = [Measure]::Threads($p.Id)
    $time = $clock.Elapsed.TotalSeconds
    $p.Refresh()
    if ($p.HasExited) { throw "skylight ended early, code $($p.ExitCode)" }
    $rows = foreach ($id in $after.Keys) {
        $old = $before[$id]
        $name = [Measure]::Name($id)
        [pscustomobject]@{
            Name  = if ($name) { $name } else { '(system)' }
            Part  = 100 * ($after[$id].Cycles - $(if ($old) { $old.Cycles } else { 0 })) / $speed / $time
            Turns = ($after[$id].Turns - $(if ($old) { $old.Turns } else { 0 })) / $time
        }
    }
    $private = (Get-CimInstance Win32_PerfFormattedData_PerfProc_Process -Filter "IDProcess=$($p.Id)").WorkingSetPrivate
    [pscustomobject]@{
        Scene            = $Scene
        Island           = $island
        Playing          = [bool]$playing
        # Of one processor core.
        CpuPercent       = [math]::Round(($rows | Measure-Object Part -Sum).Sum, 2)
        TurnsPerSecond   = [math]::Round(($rows | Measure-Object Turns -Sum).Sum)
        PrivateWorkingMB = [math]::Round($private / 1MB, 1)
        CommitMB         = [math]::Round($p.PrivateMemorySize64 / 1MB, 1)
        Threads          = $p.Threads.Count
        ExeKB            = [math]::Round((Get-Item $Exe).Length / 1KB)
    } | Format-List | Out-String | ForEach-Object Trim
    ''
    $rows | Group-Object Name | ForEach-Object {
        [pscustomobject]@{
            Thread         = $_.Name
            CpuPercent     = [math]::Round(($_.Group | Measure-Object Part -Sum).Sum, 2)
            TurnsPerSecond = [math]::Round(($_.Group | Measure-Object Turns -Sum).Sum, 1)
        }
    } | Where-Object { $_.CpuPercent -or $_.TurnsPerSecond } | Sort-Object CpuPercent, TurnsPerSecond -Descending |
        Format-Table -AutoSize | Out-String | ForEach-Object Trim
} finally {
    foreach ($one in @($p, $tool) | Where-Object { $_ -and -not $_.HasExited }) { $one.Kill(); [void]$one.WaitForExit(5000) }
    Remove-Item -Recurse -Force $own -ErrorAction SilentlyContinue
}
