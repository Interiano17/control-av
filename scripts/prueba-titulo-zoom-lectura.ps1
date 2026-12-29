<#
.SYNOPSIS
    Prueba para Control AV: ¿cuándo pierde la segunda ventana de Zoom el título que le puso la app?

.DESCRIPTION
    Para Windows PowerShell 5.1. No hay que instalar nada.

    Solo lee: no cambia títulos, ventanas ni nada en Zoom. Quien pone el título es la app, que debe
    estar abierta. Varias veces por segundo mira las ventanas de reunión de Zoom y anota, con la hora
    en milisegundos, cada cambio en su título, su identificador, si está visible y cuál es dueña de la
    barra de herramientas. No lee ni guarda nombres de participantes.

    Teclas mientras corre:
      D  anota "voy a destacar"
      F  anota "voy a quitar el destacado"
      M  anota una marca para cualquier otra cosa
      Q  termina

    Lo que pasa queda en un archivo dentro de la carpeta "diagnostico", junto a este script.

.PARAMETER Milisegundos
    Tiempo entre cada lectura.

.PARAMETER ProcesoZoom
    Expresión regular con el nombre del proceso de Zoom.

.PARAMETER ClaseReunion
    Clase de las ventanas de reunión de Zoom.

.PARAMETER ClaseBarra
    Clase de la barra de herramientas, cuya dueña es la ventana principal.

.PARAMETER Salida
    Carpeta del registro.

.EXAMPLE
    powershell -ExecutionPolicy Bypass -File .\prueba-titulo-zoom-lectura.ps1
#>
[CmdletBinding()]
param(
    [ValidateRange(50, 5000)][int]$Milisegundos = 100,
    [string]$ProcesoZoom = '^Zoom$',
    [string]$ClaseReunion = 'ConfMultiTabContentWndClass',
    [string]$ClaseBarra = 'ZPToolBarParentWndClass',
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

namespace ControlAvTitleWatch
{
    public class TopWindow
    {
        public IntPtr Handle;
        public IntPtr Owner;
        public int Pid;
        public string ClassName;
        public bool Visible;
    }

    public static class Native
    {
        private delegate bool EnumWindowsProc(IntPtr hwnd, IntPtr lParam);

        [DllImport("user32.dll")] private static extern bool EnumWindows(EnumWindowsProc proc, IntPtr lParam);
        [DllImport("user32.dll", CharSet = CharSet.Unicode)] private static extern int GetWindowText(IntPtr hwnd, StringBuilder text, int max);
        [DllImport("user32.dll", CharSet = CharSet.Unicode)] private static extern int GetClassName(IntPtr hwnd, StringBuilder text, int max);
        [DllImport("user32.dll")] private static extern uint GetWindowThreadProcessId(IntPtr hwnd, out int pid);
        [DllImport("user32.dll")] private static extern IntPtr GetWindow(IntPtr hwnd, uint command);
        [DllImport("user32.dll")] private static extern bool IsWindowVisible(IntPtr hwnd);

        private const uint GW_OWNER = 4;

        // Every top-level window, visible or not: the toolbar that says which window is the main one
        // may be hidden.
        public static TopWindow[] List()
        {
            List<TopWindow> windows = new List<TopWindow>();
            EnumWindowsProc callback = delegate(IntPtr hwnd, IntPtr lParam)
            {
                TopWindow window = new TopWindow();
                window.Handle = hwnd;
                window.Owner = GetWindow(hwnd, GW_OWNER);
                GetWindowThreadProcessId(hwnd, out window.Pid);
                StringBuilder name = new StringBuilder(256);
                GetClassName(hwnd, name, name.Capacity);
                window.ClassName = name.ToString();
                window.Visible = IsWindowVisible(hwnd);
                windows.Add(window);
                return true;
            };
            EnumWindows(callback, IntPtr.Zero);
            GC.KeepAlive(callback);
            return windows.ToArray();
        }

        // For a window of another program, Windows answers from its own copy of the title, so a
        // frozen Zoom cannot block this.
        public static string Title(IntPtr hwnd)
        {
            StringBuilder text = new StringBuilder(512);
            GetWindowText(hwnd, text, text.Capacity);
            return text.ToString();
        }

        public static string Hex(IntPtr hwnd) { return "0x" + hwnd.ToInt64().ToString("X"); }
    }
}
'@

if (-not ('ControlAvTitleWatch.Native' -as [type])) {
    Add-Type -TypeDefinition $source
}

if (-not $Salida) { $Salida = Join-Path $PSScriptRoot 'diagnostico' }
$Salida = $ExecutionContext.SessionState.Path.GetUnresolvedProviderPathFromPSPath($Salida)
$null = New-Item -ItemType Directory -Path $Salida -Force
$logFile = Join-Path $Salida ('{0:yyyyMMdd-HHmmss}_prueba-titulo-zoom-lectura.txt' -f (Get-Date))
$utf8 = New-Object System.Text.UTF8Encoding($false)

function Write-Log([string]$Text, [string]$Color = 'Gray') {
    $line = '{0:HH:mm:ss.fff}  {1}' -f (Get-Date), $Text
    Write-Host $line -ForegroundColor $Color
    [System.IO.File]::AppendAllText($logFile, $line + "`r`n", $utf8)
}

# One text per meeting window, in order from front to back, which is how OBS looks for them.
# Hidden ones too: Zoom may hide the second one instead of closing it.
function Read-Meeting {
    $zoomPids = @(Get-Process | Where-Object { $_.ProcessName -match $ProcesoZoom } | ForEach-Object { $_.Id })
    $all = @([ControlAvTitleWatch.Native]::List() | Where-Object { $zoomPids -contains $_.Pid })
    $owners = @($all | Where-Object { $_.ClassName -eq $ClaseBarra } | ForEach-Object { $_.Owner })
    foreach ($window in @($all | Where-Object { $_.ClassName -eq $ClaseReunion })) {
        $id = [ControlAvTitleWatch.Native]::Hex($window.Handle)
        $title = [ControlAvTitleWatch.Native]::Title($window.Handle)
        $bar = if ($owners -contains $window.Handle) { 'dueña de la barra' } else { 'sin barra' }
        $seen = if ($window.Visible) { 'visible' } else { 'oculta' }
        "$id «$title», $bar, $seen"
    }
}

function Write-Meeting([string[]]$Windows, [string]$Color) {
    if ($Windows.Count -eq 0) { Write-Log '    ninguna ventana de reunión' $Color }
    foreach ($window in $Windows) { Write-Log "    $window" $Color }
}

Write-Host ''
Write-Host 'Lectura de los títulos de Zoom. Este script no cambia nada.' -ForegroundColor Cyan
Write-Host "Registro: $logFile"
Write-Host ''
Write-Host 'Teclas: D = voy a destacar, F = voy a quitar el destacado, M = otra marca, Q = terminar.' -ForegroundColor Cyan
Write-Host ''

$marks = @{ D = 'VOY A DESTACAR'; F = 'VOY A QUITAR EL DESTACADO'; M = 'MARCA' }
$last = @(Read-Meeting)
Write-Log 'Inicio. Ventanas de reunión, de adelante hacia atrás:'
Write-Meeting $last 'Gray'

while ($true) {
    $quit = $false
    while ([Console]::KeyAvailable) {
        $key = [Console]::ReadKey($true).Key.ToString()
        if ($key -eq 'Q') { $quit = $true }
        elseif ($marks.ContainsKey($key)) { Write-Log "--- $($marks[$key])" 'Cyan' }
    }
    if ($quit) { break }

    $now = @(Read-Meeting)
    if (($now -join "`n") -ne ($last -join "`n")) {
        Write-Log 'Cambio:' 'Yellow'
        Write-Meeting $now 'Yellow'
        $last = $now
    }
    Start-Sleep -Milliseconds $Milisegundos
}

Write-Log 'Fin.'
Write-Host "Registro guardado en: $logFile" -ForegroundColor Green
