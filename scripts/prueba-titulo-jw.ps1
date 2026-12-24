<#
.SYNOPSIS
    Prueba para Control AV: ¿se puede cambiar el título de la ventana multimedia de JW Library para
    que OBS la distinga de la principal?

.DESCRIPTION
    Para Windows PowerShell 5.1. No hay que instalar nada.

    JW Library es una app de la Tienda y cada ventana suya son dos: un marco de Windows y, dentro, la
    ventana interna de la app. OBS muestra en su lista el título de la interna, pero al buscar compara
    el del marco. Por eso este script cambia los dos, primero el marco y después la interna, y anota
    qué pasó con cada uno.

    No cambia nada hasta que se presiona C y se elige la ventana. Después solo observa: anota si JW
    Library devuelve un título, si una ventana se abre, se cierra o se minimiza, y si OBS se abre o se
    cierra. No cambia nada en OBS. De su registro solo copia las líneas de las capturas de ventana.

    Teclas mientras corre:
      C  elige la ventana multimedia y le cambia el título
      M  anota que OBS muestra la multimedia
      P  anota que OBS muestra la principal
      N  anota que OBS no muestra ninguna
      L  anota que la lista de OBS no tiene el título nuevo
      Q  devuelve los títulos originales y termina

    Lo que pasa queda en un archivo dentro de la carpeta "diagnostico", junto a este script.

.PARAMETER Titulo
    Título que se le pone a la ventana multimedia.

.PARAMETER Intervalo
    Segundos entre cada revisión.

.PARAMETER ProcesoJw
    Expresión regular con el nombre del proceso de JW Library.

.PARAMETER TituloJw
    Título normal de las ventanas de JW Library. Sirve para reconocer una minimizada, porque entonces
    Windows no dice de qué programa es.

.PARAMETER RegistrosObs
    Carpeta de los registros de OBS.

.PARAMETER Salida
    Carpeta del registro de esta prueba.

.EXAMPLE
    powershell -ExecutionPolicy Bypass -File .\prueba-titulo-jw.ps1
#>
[CmdletBinding()]
param(
    [ValidateNotNullOrEmpty()][string]$Titulo = 'JW Library - Teles',
    [ValidateRange(1, 60)][int]$Intervalo = 2,
    [string]$ProcesoJw = '^JWLibrary$',
    [string]$TituloJw = 'JW Library',
    [string]$RegistrosObs = '',
    [string]$Salida = ''
)

$ErrorActionPreference = 'Stop'

if ($PSVersionTable.PSVersion.Major -ne 5) {
    Write-Host 'Este script necesita Windows PowerShell 5.1. Ejecútalo con "powershell", no con "pwsh".' -ForegroundColor Red
    exit 1
}

# C# 5 only: Windows PowerShell 5.1 compiles with the .NET Framework compiler.
$source = @'
using System;
using System.Collections.Generic;
using System.Runtime.InteropServices;
using System.Text;

namespace ControlAvJwTitle
{
    public class TopWindow
    {
        public IntPtr Handle;
        public int Pid;
        public string ClassName;
        public string Title;
        // The window of the Store app inside its frame. Zero if there is none, as in a minimized one.
        public IntPtr Inner;
        public int InnerPid;
        public string InnerClass;
        public string InnerTitle;
        public string Screen;
        public bool Fills;
        public bool Minimized;
        public bool Cloaked;
        public bool Topmost;
    }

    public static class Native
    {
        [StructLayout(LayoutKind.Sequential)]
        private struct RECT { public int Left, Top, Right, Bottom; }

        [StructLayout(LayoutKind.Sequential, CharSet = CharSet.Unicode)]
        private struct MONITORINFOEX
        {
            public int cbSize;
            public RECT rcMonitor;
            public RECT rcWork;
            public uint dwFlags;
            [MarshalAs(UnmanagedType.ByValTStr, SizeConst = 32)] public string szDevice;
        }

        private delegate bool EnumWindowsProc(IntPtr hwnd, IntPtr lParam);

        [DllImport("user32.dll")] private static extern bool EnumWindows(EnumWindowsProc proc, IntPtr lParam);
        [DllImport("user32.dll", CharSet = CharSet.Unicode)] private static extern IntPtr FindWindowEx(IntPtr parent, IntPtr after, string className, string title);
        [DllImport("user32.dll", CharSet = CharSet.Unicode)] private static extern int GetWindowText(IntPtr hwnd, StringBuilder text, int max);
        [DllImport("user32.dll", CharSet = CharSet.Unicode)] private static extern int GetClassName(IntPtr hwnd, StringBuilder text, int max);
        [DllImport("user32.dll", CharSet = CharSet.Unicode)] private static extern int GetWindowLong(IntPtr hwnd, int index);
        [DllImport("user32.dll")] private static extern uint GetWindowThreadProcessId(IntPtr hwnd, out int pid);
        [DllImport("user32.dll")] private static extern bool GetWindowRect(IntPtr hwnd, out RECT rect);
        [DllImport("user32.dll")] private static extern bool IsWindowVisible(IntPtr hwnd);
        [DllImport("user32.dll")] private static extern bool IsIconic(IntPtr hwnd);
        [DllImport("user32.dll")] private static extern IntPtr MonitorFromWindow(IntPtr hwnd, uint flags);
        [DllImport("user32.dll", CharSet = CharSet.Unicode)] private static extern bool GetMonitorInfo(IntPtr monitor, ref MONITORINFOEX info);
        [DllImport("user32.dll")] private static extern IntPtr SetThreadDpiAwarenessContext(IntPtr context);
        [DllImport("dwmapi.dll")] private static extern int DwmGetWindowAttribute(IntPtr hwnd, int attribute, out int value, int size);
        [DllImport("user32.dll")] public static extern bool IsWindow(IntPtr hwnd);
        [DllImport("user32.dll", CharSet = CharSet.Unicode)]
        private static extern IntPtr SendMessageTimeout(IntPtr hwnd, uint message, IntPtr wParam, string lParam, uint flags, uint timeout, out IntPtr result);

        private const string STORE_APP_FRAME = "ApplicationFrameWindow";
        private const int GWL_EXSTYLE = -20;
        private const int WS_EX_TOPMOST = 0x8;
        private const int DWMWA_CLOAKED = 14;
        private const uint MONITOR_DEFAULTTONEAREST = 2;
        private const uint WM_SETTEXT = 0x000C;
        private const uint SMTO_ABORTIFHUNG = 0x0002;
        private static readonly IntPtr PER_MONITOR_AWARE_V2 = new IntPtr(-4);

        private static string ClassOf(IntPtr hwnd)
        {
            StringBuilder text = new StringBuilder(256);
            GetClassName(hwnd, text, text.Capacity);
            return text.ToString();
        }

        // For a window of another program, Windows answers from its own copy of the title, so a
        // frozen program cannot block this.
        public static string Title(IntPtr hwnd)
        {
            StringBuilder text = new StringBuilder(512);
            GetWindowText(hwnd, text, text.Capacity);
            return text.ToString();
        }

        // The same search as OBS: the first direct child that belongs to another process.
        private static IntPtr FindInner(IntPtr frame, int framePid)
        {
            IntPtr child = FindWindowEx(frame, IntPtr.Zero, null, null);
            while (child != IntPtr.Zero)
            {
                int pid;
                GetWindowThreadProcessId(child, out pid);
                if (pid != 0 && pid != framePid) { return child; }
                child = FindWindowEx(frame, child, null, null);
            }
            return IntPtr.Zero;
        }

        private static TopWindow Read(IntPtr hwnd)
        {
            TopWindow window = new TopWindow();
            window.Handle = hwnd;
            GetWindowThreadProcessId(hwnd, out window.Pid);
            window.ClassName = ClassOf(hwnd);
            window.Title = Title(hwnd);
            window.Minimized = IsIconic(hwnd);
            window.Topmost = (GetWindowLong(hwnd, GWL_EXSTYLE) & WS_EX_TOPMOST) != 0;
            int cloaked;
            window.Cloaked = DwmGetWindowAttribute(hwnd, DWMWA_CLOAKED, out cloaked, 4) == 0 && cloaked != 0;

            window.InnerClass = "";
            window.InnerTitle = "";
            if (window.ClassName == STORE_APP_FRAME)
            {
                window.Inner = FindInner(hwnd, window.Pid);
                if (window.Inner != IntPtr.Zero)
                {
                    GetWindowThreadProcessId(window.Inner, out window.InnerPid);
                    window.InnerClass = ClassOf(window.Inner);
                    window.InnerTitle = Title(window.Inner);
                }
            }

            window.Screen = "";
            MONITORINFOEX info = new MONITORINFOEX();
            info.cbSize = Marshal.SizeOf(typeof(MONITORINFOEX));
            if (GetMonitorInfo(MonitorFromWindow(hwnd, MONITOR_DEFAULTTONEAREST), ref info))
            {
                RECT rect;
                window.Screen = info.szDevice;
                window.Fills = GetWindowRect(hwnd, out rect)
                    && rect.Left == info.rcMonitor.Left && rect.Top == info.rcMonitor.Top
                    && rect.Right == info.rcMonitor.Right && rect.Bottom == info.rcMonitor.Bottom;
            }
            return window;
        }

        // Every visible top-level window, front to back.
        public static TopWindow[] List()
        {
            List<TopWindow> windows = new List<TopWindow>();
            EnumWindowsProc callback = delegate(IntPtr hwnd, IntPtr lParam)
            {
                if (IsWindowVisible(hwnd)) { windows.Add(Read(hwnd)); }
                return true;
            };
            // Without this, Windows gives other sizes when a screen is not at 100 %.
            IntPtr before = SetThreadDpiAwarenessContext(PER_MONITOR_AWARE_V2);
            try { EnumWindows(callback, IntPtr.Zero); }
            finally { if (before != IntPtr.Zero) { SetThreadDpiAwarenessContext(before); } }
            GC.KeepAlive(callback);
            return windows.ToArray();
        }

        // WM_SETTEXT with a time limit, so a frozen program cannot block the script.
        public static bool Rename(IntPtr hwnd, string text)
        {
            IntPtr result;
            return SendMessageTimeout(hwnd, WM_SETTEXT, IntPtr.Zero, text, SMTO_ABORTIFHUNG, 2000, out result) != IntPtr.Zero;
        }

        public static string Hex(IntPtr hwnd) { return "0x" + hwnd.ToInt64().ToString("X"); }
    }
}
'@

if (-not ('ControlAvJwTitle.Native' -as [type])) {
    Add-Type -TypeDefinition $source
}

if (-not $RegistrosObs) { $RegistrosObs = Join-Path $env:APPDATA 'obs-studio\logs' }
if (-not $Salida) { $Salida = Join-Path $PSScriptRoot 'diagnostico' }
$Salida = $ExecutionContext.SessionState.Path.GetUnresolvedProviderPathFromPSPath($Salida)
$null = New-Item -ItemType Directory -Path $Salida -Force
$logFile = Join-Path $Salida ('{0:yyyyMMdd-HHmmss}_prueba-titulo-jw.txt' -f (Get-Date))
$utf8 = New-Object System.Text.UTF8Encoding($false)

function Write-Log([string]$Text, [string]$Color = 'Gray') {
    $line = '{0:HH:mm:ss}  {1}' -f (Get-Date), $Text
    Write-Host $line -ForegroundColor $Color
    [System.IO.File]::AppendAllText($logFile, $line + "`r`n", $utf8)
}

# Windows of JW Library, front to back. A minimized frame does not say whose it is, so its title counts.
function Get-JwWindow {
    $jwPids = @(Get-Process | Where-Object { $_.ProcessName -match $ProcesoJw } | ForEach-Object { $_.Id })
    [ControlAvJwTitle.Native]::List() | Where-Object {
        $jwPids -contains $_.Pid -or $jwPids -contains $_.InnerPid -or
        ($_.ClassName -eq 'ApplicationFrameWindow' -and $_.Inner -eq [IntPtr]::Zero -and
            ($_.Title -eq $TituloJw -or $_.Title -eq $Titulo))
    }
}

function Format-JwWindow($Window) {
    $parts = @("$([ControlAvJwTitle.Native]::Hex($Window.Handle)) «$($Window.Title)» ($($Window.ClassName))")
    if ($Window.Inner -ne [IntPtr]::Zero) {
        $parts += "interna $([ControlAvJwTitle.Native]::Hex($Window.Inner)) «$($Window.InnerTitle)» ($($Window.InnerClass))"
    } else {
        $parts += 'sin ventana interna'
    }
    $parts += "pantalla $($Window.Screen)"
    if ($Window.Fills) { $parts += 'llena la pantalla' }
    if ($Window.Topmost) { $parts += 'siempre encima' }
    if ($Window.Minimized) { $parts += 'MINIMIZADA' }
    if ($Window.Cloaked) { $parts += 'oculta por Windows' }
    return $parts -join ', '
}

function Write-JwWindow {
    $windows = @(Get-JwWindow)
    Write-Log "Ventanas de JW Library, de adelante hacia atrás: $($windows.Count)."
    foreach ($window in $windows) { Write-Log "    $(Format-JwWindow $window)" }
}

$script:frame = [IntPtr]::Zero
$script:inner = [IntPtr]::Zero
$script:frameOriginal = ''
$script:innerOriginal = ''
$script:known = @{}
$script:obsOpen = $false
$script:obsLines = @{}

# Changes one title and says whether the window has it afterwards.
function Set-WindowTitle([IntPtr]$Handle, [string]$Text, [string]$Name) {
    $answered = [ControlAvJwTitle.Native]::Rename($Handle, $Text)
    Start-Sleep -Milliseconds 1500
    $now = [ControlAvJwTitle.Native]::Title($Handle)
    if ($now -eq $Text) {
        Write-Log "${Name}: ahora se llama «$now»." Green
        return $true
    }
    $why = if ($answered) { 'aceptó el cambio, pero no lo conservó' } else { 'no respondió o Windows no lo permitió' }
    Write-Log "${Name}: $why. Se llama «$now»." Red
    return $false
}

# Gives back the titles that are still the ones of this test.
function Restore-Title {
    $targets = @(
        @{ Name = 'Ventana interna'; Handle = $script:inner; Original = $script:innerOriginal },
        @{ Name = 'Marco'; Handle = $script:frame; Original = $script:frameOriginal }
    )
    foreach ($target in $targets) {
        if ($target.Handle -ne [IntPtr]::Zero -and [ControlAvJwTitle.Native]::IsWindow($target.Handle) -and
            [ControlAvJwTitle.Native]::Title($target.Handle) -eq $Titulo) {
            $null = Set-WindowTitle $target.Handle $target.Original $target.Name
        }
    }
    $script:frame = [IntPtr]::Zero
    $script:inner = [IntPtr]::Zero
}

function Start-Rename {
    # A window that already has the title would be saved with it as the original.
    Restore-Title
    $windows = @(Get-JwWindow | Where-Object { -not $_.Cloaked })
    if ($windows.Count -eq 0) {
        Write-Log 'No hay ninguna ventana de JW Library abierta. Ábrela y presiona C.' Yellow
        return
    }
    if ($windows.Count -gt 9) { $windows = $windows[0..8] }
    Write-Host ''
    Write-Host '¿Cuál es la ventana MULTIMEDIA, la que va en las teles?' -ForegroundColor Cyan
    for ($i = 0; $i -lt $windows.Count; $i++) { Write-Host "  $($i + 1) = $(Format-JwWindow $windows[$i])" }
    Write-Host '  Otra tecla = no cambiar nada'
    $number = 0
    $typed = [string][Console]::ReadKey($true).KeyChar
    if (-not [int]::TryParse($typed, [ref]$number) -or $number -lt 1 -or $number -gt $windows.Count) {
        Write-Log 'No se eligió ninguna ventana. No se cambió nada.' Yellow
        return
    }
    $chosen = $windows[$number - 1]
    if ($chosen.Minimized) {
        Write-Log 'Esa ventana está minimizada. Ábrela y presiona C otra vez. No se cambió nada.' Yellow
        return
    }
    if (-not [ControlAvJwTitle.Native]::IsWindow($chosen.Handle)) {
        Write-Log 'Esa ventana ya se cerró. Presiona C otra vez.' Yellow
        return
    }

    Write-Log "Se eligió como multimedia: $(Format-JwWindow $chosen)" Cyan
    $others = @($windows | Where-Object { $_.Handle -ne $chosen.Handle })
    $sameScreen = @($others | Where-Object { -not $_.Minimized -and $_.Screen -eq $chosen.Screen })
    if ($others.Count -eq 0) {
        Write-Log 'Ojo: no hay otra ventana de JW Library. En ese caso la app no podría saber cuál es.' Yellow
    } elseif ($sameScreen.Count -gt 0) {
        Write-Log 'Ojo: hay otra ventana de JW Library en la misma pantalla. En ese caso la app no podría saber cuál es.' Yellow
    } else {
        Write-Log 'Es la única de JW Library en su pantalla, así que la app podría reconocerla.' Green
    }

    $script:frame = $chosen.Handle
    $script:frameOriginal = $chosen.Title
    $script:inner = $chosen.Inner
    $script:innerOriginal = $chosen.InnerTitle

    # One at a time, to see whether changing one also changes the other.
    $null = Set-WindowTitle $script:frame $Titulo 'Marco'
    if ($script:inner -eq [IntPtr]::Zero) {
        Write-Log 'Esta ventana no tiene ventana interna. OBS usa solo el título de arriba.' Yellow
    } else {
        Write-Log "    Después de cambiar solo el marco, la interna se llama «$([ControlAvJwTitle.Native]::Title($script:inner))»."
        $null = Set-WindowTitle $script:inner $Titulo 'Ventana interna'
        Write-Log "    Después de cambiar la interna, el marco se llama «$([ControlAvJwTitle.Native]::Title($script:frame))»."
    }
    Write-Log 'Desde aquí solo se observa.'
    # What was just changed is not news.
    Test-JwWindow -Quiet
}

# Writes only what changed since the last check.
function Test-JwWindow([switch]$Quiet) {
    $now = @{}
    foreach ($window in @(Get-JwWindow)) {
        $id = [ControlAvJwTitle.Native]::Hex($window.Handle)
        $now[$id] = Format-JwWindow $window
        if ($Quiet -or $script:known[$id] -eq $now[$id]) { continue }
        $what = if ($script:known.ContainsKey($id)) { 'Cambió' } else { 'Apareció' }
        Write-Log "${what}: $($now[$id])" Yellow
    }
    if (-not $Quiet) {
        foreach ($id in @($script:known.Keys)) {
            if (-not $now.ContainsKey($id)) { Write-Log "Ya no está: $($script:known[$id])" Yellow }
        }
    }
    $script:known = $now

    if ($script:frame -ne [IntPtr]::Zero -and -not [ControlAvJwTitle.Native]::IsWindow($script:frame)) {
        Write-Log 'La ventana multimedia se cerró. Cuando la abras otra vez, presiona C.' Yellow
        $script:frame = [IntPtr]::Zero
        $script:inner = [IntPtr]::Zero
    }
}

function Test-Obs {
    $open = @(Get-Process -Name 'obs64' -ErrorAction SilentlyContinue).Count -gt 0
    if ($open -ne $script:obsOpen) {
        Write-Log $(if ($open) { 'OBS se abrió.' } else { 'OBS se cerró.' }) Cyan
        $script:obsOpen = $open
    }
}

# What the newest log of OBS says about window captures, only the lines not copied before.
function Write-ObsLog {
    try {
        $file = Get-ChildItem -LiteralPath $RegistrosObs -Filter '*.txt' -File |
            Sort-Object LastWriteTime -Descending | Select-Object -First 1
        if (-not $file) { Write-Log "No hay registros de OBS en $RegistrosObs." Yellow; return }
        # OBS keeps the file open.
        $stream = New-Object System.IO.FileStream($file.FullName, [System.IO.FileMode]::Open, [System.IO.FileAccess]::Read, [System.IO.FileShare]'ReadWrite, Delete')
        $reader = New-Object System.IO.StreamReader($stream, $utf8)
        try { $lines = $reader.ReadToEnd() -split "`r?`n" } finally { $reader.Dispose() }
    } catch {
        Write-Log "No se pudo leer el registro de OBS: $($_.Exception.Message)" Yellow
        return
    }
    $pattern = 'CreateForWindow|winrt_capture|GraphicsCapture|StartCapture|\[window-capture|\b(executable|method selected|method chosen):'
    $new = 0
    for ($i = 0; $i -lt $lines.Count; $i++) {
        $id = "$($file.Name):$i"
        if ($lines[$i] -notmatch $pattern -or $script:obsLines.ContainsKey($id)) { continue }
        $script:obsLines[$id] = $true
        if ($new -eq 0) { Write-Log "Registro de OBS ($($file.Name)):" }
        Write-Log "    $($lines[$i])" DarkGray
        $new++
    }
    if ($new -eq 0) { Write-Log 'El registro de OBS no tiene nada nuevo sobre capturas de ventana.' }
}

function Write-Answer([string]$Text) {
    $phase = if ($script:frame -eq [IntPtr]::Zero) { 'sin título nuevo' } else { 'con el título nuevo' }
    Write-Log "RESPUESTA ($phase): $Text" Cyan
    Write-JwWindow
    Write-ObsLog
}

Write-Host ''
Write-Host 'Prueba del título de la ventana multimedia de JW Library.' -ForegroundColor Cyan
Write-Host "Registro: $logFile"
Write-Host ''
Write-Host 'Antes: abre JW Library con la multimedia en el monitor externo y la principal en la laptop.'
Write-Host 'En OBS, deja a la vista la escena con la fuente de JW Library: OBS no busca la ventana de una'
Write-Host 'fuente que no se está mostrando.'
Write-Host ''
Write-Host 'A. Sin cambiar nada:'
Write-Host '  1. Cierra y abre OBS. Espera 5 segundos, mira qué muestra la fuente y presiona M, P o N.'
Write-Host 'B. Con el título nuevo:'
Write-Host '  2. Presiona C y elige la ventana multimedia.'
Write-Host '  3. En OBS, abre las propiedades de la fuente y elige la ventana con el título nuevo. En la'
Write-Host '     prioridad de coincidencia, elige la opción de que el título debe coincidir.'
Write-Host '     Si la lista no tiene el título nuevo, presiona L y salta al paso 5.'
Write-Host '  4. Cierra y abre OBS dos veces, la segunda con la ventana principal al frente. Cada vez,'
Write-Host '     presiona M, P o N.'
Write-Host '  5. En JW Library: cambia de imagen, pon un video, y minimiza y abre la principal. Este'
Write-Host '     script anota si JW Library devuelve algún título.'
Write-Host '  6. Presiona Q. Si en el paso 3 elegiste el título nuevo, vuelve a elegir la ventana de'
Write-Host '     siempre en OBS.'
Write-Host ''
Write-Host 'Teclas: C = cambiar el título. OBS muestra: M = la multimedia, P = la principal, N = ninguna.' -ForegroundColor Cyan
Write-Host '        L = la lista de OBS no tiene el título nuevo. Q = devolver los títulos y terminar.' -ForegroundColor Cyan
Write-Host ''

Write-Log "Inicio de la prueba. Título nuevo: «$Titulo». Revisión cada $Intervalo s."
Write-Log "Windows $([Environment]::OSVersion.Version)."
Write-JwWindow
Test-JwWindow -Quiet
Test-Obs
$clock = [System.Diagnostics.Stopwatch]::StartNew()

try {
    while ($true) {
        if ([Console]::KeyAvailable) {
            $key = [Console]::ReadKey($true).Key
            if ($key -eq 'Q') { break }
            switch ($key) {
                'C' { Start-Rename }
                'M' { Write-Answer 'OBS muestra la ventana multimedia.' }
                'P' { Write-Answer 'OBS muestra la ventana principal.' }
                'N' { Write-Answer 'OBS no muestra ninguna ventana.' }
                'L' { Write-Answer 'La lista de OBS no tiene el título nuevo.' }
            }
        }
        if ($clock.Elapsed.TotalSeconds -ge $Intervalo) {
            Test-Obs
            Test-JwWindow
            $clock.Restart()
        }
        Start-Sleep -Milliseconds 200
    }
} finally {
    Restore-Title
    Write-JwWindow
    Write-ObsLog
    Write-Log 'Fin de la prueba.'
    Write-Host "Registro guardado en: $logFile" -ForegroundColor Green
}
