<#
.SYNOPSIS
    Prueba para Control AV: ¿Zoom le devuelve el título original a su segunda ventana?

.DESCRIPTION
    Para Windows PowerShell 5.1. No hay que instalar nada.

    Cambia el título de la segunda ventana de la reunión de Zoom (la de "Usar monitores duales")
    y después solo observa: cada pocos segundos anota si Zoom le devolvió su título, o si la
    ventana desapareció. Nunca lo vuelve a cambiar por su cuenta.

    La ventana principal se reconoce porque es dueña de la barra de herramientas de la reunión;
    la segunda es la otra ventana de reunión.

    Teclas mientras corre:
      R  vuelve a buscar las ventanas y cambia otra vez el título
      Q  devuelve el título original y termina

    Lo que pasa queda en un archivo dentro de la carpeta "diagnostico", junto a este script.

.PARAMETER Titulo
    Título que se le pone a la segunda ventana.

.PARAMETER Intervalo
    Segundos entre cada revisión.

.PARAMETER ProcesoZoom
    Expresión regular con el nombre del proceso de Zoom.

.PARAMETER ClaseReunion
    Clase de las ventanas de reunión de Zoom.

.PARAMETER ClaseBarra
    Clase de la barra de herramientas, cuya dueña es la ventana principal.

.PARAMETER Salida
    Carpeta del registro.

.EXAMPLE
    powershell -ExecutionPolicy Bypass -File .\prueba-titulo-zoom.ps1
#>
[CmdletBinding()]
param(
    [string]$Titulo = 'Zoom Reunión - Teles',
    [ValidateRange(1, 60)][int]$Intervalo = 2,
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

namespace ControlAvTitle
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
        [DllImport("user32.dll")] public static extern bool IsWindow(IntPtr hwnd);
        [DllImport("user32.dll", CharSet = CharSet.Unicode)]
        private static extern IntPtr SendMessageTimeout(IntPtr hwnd, uint message, IntPtr wParam, string lParam, uint flags, uint timeout, out IntPtr result);

        private const uint GW_OWNER = 4;
        private const uint WM_SETTEXT = 0x000C;
        private const uint SMTO_ABORTIFHUNG = 0x0002;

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

        // WM_SETTEXT with a time limit, so a frozen Zoom cannot block the script.
        public static bool Rename(IntPtr hwnd, string text)
        {
            IntPtr result;
            return SendMessageTimeout(hwnd, WM_SETTEXT, IntPtr.Zero, text, SMTO_ABORTIFHUNG, 2000, out result) != IntPtr.Zero
                && result != IntPtr.Zero;
        }

        public static string Hex(IntPtr hwnd) { return "0x" + hwnd.ToInt64().ToString("X"); }
    }
}
'@

if (-not ('ControlAvTitle.Native' -as [type])) {
    Add-Type -TypeDefinition $source
}

if (-not $Salida) { $Salida = Join-Path $PSScriptRoot 'diagnostico' }
$Salida = $ExecutionContext.SessionState.Path.GetUnresolvedProviderPathFromPSPath($Salida)
$null = New-Item -ItemType Directory -Path $Salida -Force
$logFile = Join-Path $Salida ('{0:yyyyMMdd-HHmmss}_prueba-titulo-zoom.txt' -f (Get-Date))
$utf8 = New-Object System.Text.UTF8Encoding($false)

function Write-Log([string]$Text, [string]$Color = 'Gray') {
    $line = '{0:HH:mm:ss}  {1}' -f (Get-Date), $Text
    Write-Host $line -ForegroundColor $Color
    [System.IO.File]::AppendAllText($logFile, $line + "`r`n", $utf8)
}

# The meeting windows of Zoom, and which of them owns the toolbar.
function Find-MeetingWindow {
    $all = [ControlAvTitle.Native]::List()
    $zoomPids = @(Get-Process | Where-Object { $_.ProcessName -match $ProcesoZoom } | ForEach-Object { $_.Id })
    $meetings = @($all | Where-Object { $_.Visible -and $_.ClassName -eq $ClaseReunion -and $zoomPids -contains $_.Pid })
    $owners = @($all | Where-Object { $_.ClassName -eq $ClaseBarra } | ForEach-Object { $_.Owner })
    $main = @($meetings | Where-Object { $owners -contains $_.Handle })
    $others = @($meetings | Where-Object { $owners -notcontains $_.Handle })
    return [pscustomobject]@{ Meetings = $meetings; Main = $main; Others = $others }
}

$script:target = [IntPtr]::Zero
$script:original = ''
$script:lastState = ''
$script:lastCount = -1

# Finds the second window again and renames it. Returns whether it worked.
function Start-Rename {
    $found = Find-MeetingWindow
    $script:lastCount = $found.Meetings.Count
    if ($found.Meetings.Count -ne 2) {
        Write-Log "Hay $($found.Meetings.Count) ventana(s) de reunión de Zoom y se necesitan 2. Activa ""Usar monitores duales"" en Zoom y presiona R." Yellow
        return $false
    }
    if ($found.Main.Count -ne 1 -or $found.Others.Count -ne 1) {
        Write-Log "No se pudo saber cuál es la ventana principal: $($found.Main.Count) son dueñas de la barra de herramientas. Presiona R para intentarlo otra vez." Yellow
        return $false
    }

    $main = $found.Main[0].Handle
    $second = $found.Others[0].Handle
    # Both windows start with the same title, so the main one keeps the original.
    $script:original = [ControlAvTitle.Native]::Title($main)
    $before = [ControlAvTitle.Native]::Title($second)
    Write-Log "Ventana principal: $([ControlAvTitle.Native]::Hex($main)), «$($script:original)». Segunda ventana: $([ControlAvTitle.Native]::Hex($second)), «$before»."

    if (-not [ControlAvTitle.Native]::Rename($second, $Titulo)) {
        Write-Log 'Windows no dejó cambiar el título. ¿Zoom corre como administrador, o no responde?' Red
        return $false
    }
    $now = [ControlAvTitle.Native]::Title($second)
    if ($now -ne $Titulo) {
        Write-Log "Se pidió el título «$Titulo», pero la ventana dice «$now»." Red
        return $false
    }
    $script:target = $second
    $script:lastState = "título:$Titulo"
    Write-Log "Listo: la segunda ventana ahora se llama «$Titulo». Desde aquí solo se observa." Green
    return $true
}

# Writes only what changed since the last check.
function Test-Window {
    $count = (Find-MeetingWindow).Meetings.Count
    if ($count -ne $script:lastCount) {
        Write-Log "Ahora hay $count ventana(s) de reunión de Zoom (antes $($script:lastCount))." Yellow
        $script:lastCount = $count
    }
    if ($script:target -eq [IntPtr]::Zero) { return }

    if (-not [ControlAvTitle.Native]::IsWindow($script:target)) {
        $state = 'cerrada'
        $message = 'La segunda ventana ya no existe: Zoom la cerró o la volvió a crear. Presiona R para renombrar la nueva.'
    } else {
        $title = [ControlAvTitle.Native]::Title($script:target)
        $state = "título:$title"
        if ($title -eq $Titulo) {
            $message = "La segunda ventana vuelve a llamarse «$Titulo»."
        } else {
            $message = "Zoom cambió el título de la segunda ventana a «$title»."
        }
    }
    if ($state -ne $script:lastState) {
        $color = if ($state -eq "título:$Titulo") { 'Green' } else { 'Yellow' }
        Write-Log $message $color
        $script:lastState = $state
    }
}

Write-Host ''
Write-Host 'Prueba del título de la segunda ventana de Zoom.' -ForegroundColor Cyan
Write-Host "Registro: $logFile"
Write-Host ''
Write-Host 'Mientras corre:'
Write-Host '  1. En OBS, en la fuente de la segunda ventana, elige la ventana con el título nuevo. En la'
Write-Host '     fuente de la principal, elige la que conserva el título de siempre. En las dos, en la'
Write-Host '     prioridad de coincidencia, elige la opción de que el título debe coincidir.'
Write-Host '  2. Cierra y abre OBS: ¿cada fuente toma su ventana?'
Write-Host '  3. En Zoom: ancla, destaca, quita el destacado, cambia de vista, comparte pantalla, y que'
Write-Host '     alguien entre y salga. Este script anota si Zoom devuelve el título.'
Write-Host '  4. Si Zoom lo devuelve: mira qué muestra esa fuente en OBS, y luego cierra y abre OBS.'
Write-Host ''
Write-Host 'Teclas: R = renombrar otra vez, Q = devolver el título original y terminar.' -ForegroundColor Cyan
Write-Host ''

Write-Log "Inicio de la prueba. Título nuevo: «$Titulo». Revisión cada $Intervalo s."
$null = Start-Rename
$clock = [System.Diagnostics.Stopwatch]::StartNew()

try {
    while ($true) {
        if ([Console]::KeyAvailable) {
            $key = [Console]::ReadKey($true).Key
            if ($key -eq 'Q') { break }
            if ($key -eq 'R') {
                Write-Log 'Se pidió renombrar otra vez (tecla R).'
                $null = Start-Rename
            }
        }
        if ($clock.Elapsed.TotalSeconds -ge $Intervalo) {
            Test-Window
            $clock.Restart()
        }
        Start-Sleep -Milliseconds 200
    }
} finally {
    $restored = $false
    if ($script:target -ne [IntPtr]::Zero -and [ControlAvTitle.Native]::IsWindow($script:target) -and
        [ControlAvTitle.Native]::Title($script:target) -eq $Titulo) {
        $restored = [ControlAvTitle.Native]::Rename($script:target, $script:original)
    }
    if ($restored) {
        Write-Log "Fin. La segunda ventana volvió a llamarse «$($script:original)»."
    } else {
        Write-Log 'Fin. No hubo título que devolver (la ventana ya no existe o ya tenía otro título).'
    }
    Write-Host "Registro guardado en: $logFile" -ForegroundColor Green
}
