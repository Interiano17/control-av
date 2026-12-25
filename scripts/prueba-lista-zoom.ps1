<#
.SYNOPSIS
    Prueba para Control AV: ¿se puede recorrer la lista de participantes de Zoom sin mover el ratón?

.DESCRIPTION
    Para Windows PowerShell 5.1. No hay que instalar nada.

    Zoom solo muestra las filas que se ven en el panel. Este script busca una forma de bajar por la lista
    para leerlos a todos. Prueba, en orden:
      1. Mandarle al panel el mensaje de la rueda del ratón, sin mover el ratón.
      2. Mandarle al panel las teclas Re Pág y Av Pág.
    Con la que funcione, recorre la lista entera y compara cuántas personas vio con el número del título,
    "Participantes (N)". Al final deja la lista arriba.

    La lista se lee con MSAA, la interfaz de accesibilidad anterior. En la prueba del 2026-12-24, con 50
    personas, UI Automation tardó 6 segundos en cada lectura y dejó de ver a los participantes después de
    mandar la rueda. Por eso también anota qué ve UI Automation antes y después: es lo que usa la app.

    Se puede usar durante una reunión. Solo lee y desplaza la lista: no abre menús, no hace clic, no destaca
    a nadie y no elige ninguna opción.

    Lo que pasa queda en un archivo dentro de la carpeta "diagnostico", junto a este script. Los nombres de
    los participantes no se guardan ni se muestran, solo cuántos son.

    Antes de empezar: el panel de participantes separado ("Separar"), visible, sin ningún menú abierto y con
    más personas de las que caben. Con pocas personas, haz el panel muy bajito.

.PARAMETER Segundos
    Cuánto se espera, como máximo, cada respuesta de Zoom.

.PARAMETER Pausa
    Milisegundos que se espera después de cada desplazamiento antes de leer.

.PARAMETER Muescas
    Cuántas muescas de la rueda se mandan en cada paso.

.PARAMETER Salida
    Carpeta del registro.

.EXAMPLE
    powershell -ExecutionPolicy Bypass -File .\prueba-lista-zoom.ps1
#>
[CmdletBinding()]
param(
    [string]$ProcesoZoom = '^Zoom$',
    [string]$ClasePanel = 'ZPlistPopupContainerWndClass',
    [string]$TextoMenu = 'Más opciones para',
    [string]$TextoTodos = 'Más opciones para administrar todos los participantes',
    [ValidateRange(1, 120)][int]$Segundos = 30,
    [ValidateRange(50, 5000)][int]$Pausa = 400,
    [ValidateRange(1, 10)][int]$Muescas = 3,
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
using System.Diagnostics;
using System.Runtime.InteropServices;
using System.Text;
using System.Threading;
using System.Windows.Automation;
using Accessibility;

namespace ControlAvMsaaList
{
    public class Win
    {
        public IntPtr Handle;
        public int Pid;
        public string ClassName;
        public bool Visible;
        public int Left;
        public int Top;
        public int Right;
        public int Bottom;
    }

    // Who is seen in the list at one moment. X and Y are a point in the middle of their rows.
    public class Page
    {
        public int Elements;
        public List<string> Names = new List<string>();
        public int X;
        public int Y;
        public int Top = int.MaxValue;
        public int Bottom = int.MinValue;
    }

    public class Outcome
    {
        public bool Answered;
        public string Error = "";
        public long Milliseconds;
        public string Seen = "";
    }

    public static class Native
    {
        private delegate bool EnumWindowsProc(IntPtr hwnd, IntPtr lParam);

        [StructLayout(LayoutKind.Sequential)]
        private struct POINT { public int X; public int Y; }

        [StructLayout(LayoutKind.Sequential)]
        private struct RECT { public int Left; public int Top; public int Right; public int Bottom; }

        [DllImport("user32.dll")] private static extern bool EnumWindows(EnumWindowsProc proc, IntPtr lParam);
        [DllImport("user32.dll", CharSet = CharSet.Unicode)] private static extern int GetWindowText(IntPtr hwnd, StringBuilder text, int max);
        [DllImport("user32.dll", CharSet = CharSet.Unicode)] private static extern int GetClassName(IntPtr hwnd, StringBuilder text, int max);
        [DllImport("user32.dll")] private static extern uint GetWindowThreadProcessId(IntPtr hwnd, out int pid);
        [DllImport("user32.dll")] private static extern bool IsWindowVisible(IntPtr hwnd);
        [DllImport("user32.dll")] private static extern bool GetWindowRect(IntPtr hwnd, out RECT rect);
        [DllImport("user32.dll")] private static extern bool GetCursorPos(out POINT point);
        [DllImport("user32.dll")] private static extern IntPtr GetForegroundWindow();
        [DllImport("user32.dll")] private static extern bool SetProcessDPIAware();
        [DllImport("user32.dll")] private static extern bool SetProcessDpiAwarenessContext(IntPtr context);
        [DllImport("user32.dll", SetLastError = true)] private static extern bool PostMessage(IntPtr hwnd, uint message, IntPtr wParam, IntPtr lParam);

        private const uint WM_KEYDOWN = 0x0100;
        private const uint WM_KEYUP = 0x0101;
        private const uint WM_MOUSEWHEEL = 0x020A;
        private const int WHEEL_DELTA = 120;
        private const int VK_PRIOR = 0x21;
        private const int VK_NEXT = 0x22;

        private static Win Describe(IntPtr hwnd)
        {
            Win window = new Win();
            window.Handle = hwnd;
            int pid;
            GetWindowThreadProcessId(hwnd, out pid);
            window.Pid = pid;
            StringBuilder name = new StringBuilder(256);
            GetClassName(hwnd, name, name.Capacity);
            window.ClassName = name.ToString();
            window.Visible = IsWindowVisible(hwnd);
            RECT area;
            if (GetWindowRect(hwnd, out area))
            {
                window.Left = area.Left;
                window.Top = area.Top;
                window.Right = area.Right;
                window.Bottom = area.Bottom;
            }
            return window;
        }

        public static Win[] List()
        {
            List<Win> windows = new List<Win>();
            EnumWindowsProc callback = delegate(IntPtr hwnd, IntPtr lParam) { windows.Add(Describe(hwnd)); return true; };
            EnumWindows(callback, IntPtr.Zero);
            GC.KeepAlive(callback);
            return windows.ToArray();
        }

        public static string Title(IntPtr hwnd)
        {
            StringBuilder text = new StringBuilder(512);
            GetWindowText(hwnd, text, text.Capacity);
            return text.ToString();
        }

        public static string Cursor()
        {
            POINT point;
            return GetCursorPos(out point) ? point.X + "," + point.Y : "?";
        }

        public static IntPtr Foreground() { return GetForegroundWindow(); }

        // UI Automation gives positions in real pixels, and the wheel message must use the same.
        public static string BeDpiAware()
        {
            try
            {
                if (SetProcessDpiAwarenessContext(new IntPtr(-4))) { return "por monitor"; }
            }
            catch (EntryPointNotFoundException) { }
            return SetProcessDPIAware() ? "de sistema" : "ya estaba fijada";
        }

        // Only a message for that window: the mouse does not move.
        public static bool Wheel(IntPtr hwnd, int x, int y, bool down, int notches)
        {
            int delta = down ? -WHEEL_DELTA : WHEEL_DELTA;
            IntPtr wParam = new IntPtr(delta * 65536);
            IntPtr lParam = new IntPtr(unchecked((int)(((uint)(y & 0xFFFF) << 16) | (uint)(x & 0xFFFF))));
            for (int i = 0; i < notches; i++)
            {
                if (!PostMessage(hwnd, WM_MOUSEWHEEL, wParam, lParam)) { return false; }
                Thread.Sleep(30);
            }
            return true;
        }

        public static bool PageKey(IntPtr hwnd, bool down)
        {
            int key = down ? VK_NEXT : VK_PRIOR;
            int scan = down ? 0x51 : 0x49;
            int pressed = 1 | (scan << 16) | (1 << 24);
            int released = unchecked(pressed | (int)0xC0000000);
            return PostMessage(hwnd, WM_KEYDOWN, new IntPtr(key), new IntPtr(pressed))
                && PostMessage(hwnd, WM_KEYUP, new IntPtr(key), new IntPtr(released));
        }

    }

    // Every call to Zoom runs on its own thread with a time limit, so a Zoom that does not answer
    // cannot hang the script.
    public static class Uia
    {
        private delegate void Work();

        private static Outcome Run(Work work, int seconds, Outcome outcome)
        {
            Stopwatch clock = Stopwatch.StartNew();
            Thread thread = new Thread(delegate()
            {
                try { work(); }
                catch (Exception error) { outcome.Error = error.GetType().Name + ": " + error.Message; }
            });
            thread.IsBackground = true;
            thread.Start();
            outcome.Answered = thread.Join(seconds * 1000);
            outcome.Milliseconds = clock.ElapsedMilliseconds;
            if (!outcome.Answered) { outcome.Error = "no regresó en " + seconds + " s"; }
            return outcome;
        }

        private static void Flatten(AutomationElement element, int depth, List<AutomationElement> found)
        {
            found.Add(element);
            if (depth > 40) { return; }
            AutomationElementCollection children = element.CachedChildren;
            if (children == null) { return; }
            foreach (AutomationElement child in children) { Flatten(child, depth + 1, found); }
        }

        // What UI Automation sees of the panel, asked for in one single request, as the app does. Only counts.
        public static Outcome Summary(IntPtr panel, string prefix, int seconds)
        {
            Outcome outcome = new Outcome();
            return Run(delegate()
            {
                CacheRequest request = new CacheRequest();
                request.Add(AutomationElement.NameProperty);
                request.Add(AutomationElement.ControlTypeProperty);
                request.TreeScope = TreeScope.Subtree;
                request.TreeFilter = Automation.ControlViewCondition;
                request.AutomationElementMode = AutomationElementMode.None;
                List<AutomationElement> elements = new List<AutomationElement>();
                Flatten(AutomationElement.FromHandle(panel).GetUpdatedCache(request), 0, elements);
                int lists = 0;
                int rows = 0;
                int people = 0;
                foreach (AutomationElement element in elements)
                {
                    ControlType type = element.Cached.ControlType;
                    if (type == ControlType.List) { lists++; }
                    if (type == ControlType.ListItem) { rows++; }
                    string name = element.Cached.Name;
                    if (type == ControlType.SplitButton && name != null && name.Trim().StartsWith(prefix + " ", StringComparison.Ordinal)) { people++; }
                }
                outcome.Seen = elements.Count + " elementos, " + lists + " listas, " + rows + " filas, " + people + " botones «" + prefix + "»";
            }, seconds, outcome);
        }

        [DllImport("oleacc.dll")]
        private static extern int AccessibleObjectFromWindow(IntPtr hwnd, int objectId, ref Guid iid, [MarshalAs(UnmanagedType.Interface)] out object accessible);

        [DllImport("oleacc.dll")]
        private static extern int AccessibleChildren(IAccessible container, int start, int count, [In, Out] object[] children, out int obtained);

        private const int OBJID_CLIENT = -4;

        // Every element of the panel. A participant is a button "<prefix> <name>", except the one for everybody.
        private static void Collect(IAccessible container, string prefix, string everybody, int depth, Page page)
        {
            if (depth > 25) { return; }
            int count = 0;
            try { count = container.accChildCount; } catch (Exception) { return; }
            if (count <= 0) { return; }
            object[] children = new object[count];
            int obtained;
            if (AccessibleChildren(container, 0, count, children, out obtained) < 0) { return; }
            for (int i = 0; i < obtained; i++)
            {
                IAccessible inner = children[i] as IAccessible;
                IAccessible owner = inner != null ? inner : container;
                object id = inner != null ? (object)0 : children[i];
                string name = null;
                try { name = owner.get_accName(id); } catch (Exception) { }
                page.Elements++;
                name = name == null ? "" : name.Trim();
                if (name.StartsWith(prefix + " ", StringComparison.Ordinal) && name != everybody)
                {
                    page.Names.Add(name.Substring(prefix.Length + 1).Trim());
                    try
                    {
                        int left;
                        int top;
                        int width;
                        int height;
                        owner.accLocation(out left, out top, out width, out height, id);
                        page.X = left - 100;
                        page.Top = Math.Min(page.Top, top);
                        page.Bottom = Math.Max(page.Bottom, top + height);
                    }
                    catch (Exception) { }
                }
                if (inner != null) { Collect(inner, prefix, everybody, depth + 1, page); }
            }
        }

        public static Outcome ReadPage(IntPtr panel, string prefix, string everybody, int seconds, Page page)
        {
            return Run(delegate()
            {
                Guid iid = new Guid("618736E0-3C3D-11CF-810C-00AA00389B71");
                object root;
                int result = AccessibleObjectFromWindow(panel, OBJID_CLIENT, ref iid, out root);
                IAccessible window = root as IAccessible;
                if (result != 0 || window == null) { throw new InvalidOperationException("el panel no ofrece MSAA"); }
                Collect(window, prefix, everybody, 0, page);
                if (page.Names.Count == 0) { throw new InvalidOperationException("no se vio a ningún participante"); }
                if (page.Bottom < page.Top) { throw new InvalidOperationException("no se sabe dónde están las filas"); }
                page.Y = (page.Top + page.Bottom) / 2;
            }, seconds, new Outcome());
        }
    }
}
'@

Add-Type -AssemblyName UIAutomationClient, UIAutomationTypes, WindowsBase
$accessibility = [System.Reflection.Assembly]::LoadWithPartialName('Accessibility')
if (-not $accessibility) {
    Write-Host 'No se encontró la biblioteca "Accessibility" de .NET, que se usa para MSAA.' -ForegroundColor Red
    exit 1
}
if (-not ('ControlAvMsaaList.Uia' -as [type])) {
    Add-Type -TypeDefinition $source -ReferencedAssemblies @(
        [System.Windows.Automation.AutomationElement].Assembly.Location
        [System.Windows.Automation.ControlType].Assembly.Location
        [System.Windows.Rect].Assembly.Location
        $accessibility.Location
    )
}
$dpi = [ControlAvMsaaList.Native]::BeDpiAware()

if (-not $Salida) { $Salida = Join-Path $PSScriptRoot 'diagnostico' }
$Salida = $ExecutionContext.SessionState.Path.GetUnresolvedProviderPathFromPSPath($Salida)
$null = New-Item -ItemType Directory -Path $Salida -Force
$logFile = Join-Path $Salida ('{0:yyyyMMdd-HHmmss}_prueba-lista-zoom.txt' -f (Get-Date))
$utf8 = New-Object System.Text.UTF8Encoding($false)
$script:reads = 0
$script:readTime = 0
$script:results = New-Object System.Collections.Generic.List[string]

function Write-Log([string]$Text, [string]$Color = 'Gray') {
    $line = '{0:HH:mm:ss.fff}  {1}' -f (Get-Date), $Text
    Write-Host $line -ForegroundColor $Color
    [System.IO.File]::AppendAllText($logFile, $line + "`r`n", $utf8)
}

# One line of the summary at the end.
function Add-Result([string]$Text) {
    $script:results.Add($Text)
    Write-Log "RESULTADO: $Text" Cyan
}

function Find-Panel {
    $zoom = @(Get-Process | Where-Object { $_.ProcessName -match $ProcesoZoom } | ForEach-Object { $_.Id })
    $panels = @([ControlAvMsaaList.Native]::List() | Where-Object {
        $_.Visible -and $_.ClassName -eq $ClasePanel -and $zoom -contains $_.Pid
    })
    if ($panels.Count -ne 1) {
        Write-Log "Hay $($panels.Count) panel(es) de participantes separados y se necesita 1. Abre «Participantes» en Zoom y sepáralo con «Separar»." Red
        return [IntPtr]::Zero
    }
    return $panels[0].Handle
}

# How many people the title says there are, or 0.
function Get-Total {
    $title = [ControlAvMsaaList.Native]::Title($panel)
    if ($title -match '\((\d+)\)') { return [int]$Matches[1] }
    return 0
}

# Who is in sight, read with MSAA. Tries again for a moment: the rows may be changing.
function Read-Page {
    for ($try = 1; $try -le 4; $try++) {
        $page = New-Object ControlAvMsaaList.Page
        $outcome = [ControlAvMsaaList.Uia]::ReadPage($panel, $TextoMenu, $TextoTodos, $Segundos, $page)
        if (-not $outcome.Error) {
            $script:reads++
            $script:readTime += $outcome.Milliseconds
            return $page
        }
        Write-Log "Lectura $try con MSAA: $($outcome.Error) ($($outcome.Milliseconds) ms, $($page.Elements) elementos)." Yellow
        if (-not $outcome.Answered) { break }
        Start-Sleep -Milliseconds 500
    }
    return $null
}

function Show-Uia([string]$When) {
    $outcome = [ControlAvMsaaList.Uia]::Summary($panel, $TextoMenu, $Segundos)
    $what = $(if ($outcome.Error) { $outcome.Error } else { $outcome.Seen })
    Add-Result "UI Automation, $When`: $what ($($outcome.Milliseconds) ms)."
}

function Get-Key($Page) { return ($Page.Names -join "`n") }

# One step down or up. Returns an error, or nothing.
function Move-List($Way, $Page, [bool]$Down) {
    $sent = $false
    switch ($Way.Kind) {
        'wheel' { $sent = [ControlAvMsaaList.Native]::Wheel($panel, $Page.X, $Page.Y, $Down, $Muescas) }
        'key'   { $sent = [ControlAvMsaaList.Native]::PageKey($panel, $Down) }
    }
    if (-not $sent) { return 'Windows no dejó mandar el mensaje' }
    Start-Sleep -Milliseconds $Pausa
    return ''
}

# Whether people that were not seen appear after moving down, or up if the list was already at the end.
function Test-Way($Way) {
    foreach ($down in $true, $false) {
        $before = Read-Page
        if (-not $before) { return $false }
        $problem = Move-List $Way $before $down
        if ($problem) {
            Add-Result "$($Way.Label): no se puede. $problem."
            return $false
        }
        $after = Read-Page
        if (-not $after) {
            Add-Result "$($Way.Label): después de mandarla no se pudo leer la lista. No se sabe si se movió."
            return $false
        }
        $new = @($after.Names | Where-Object { $before.Names -cnotcontains $_ })
        $side = $(if ($down) { 'hacia abajo' } else { 'hacia arriba' })
        Write-Log "$($Way.Label), $side`: antes $($before.Names.Count) personas a la vista, después $($after.Names.Count), nuevas $($new.Count)."
        if ($new.Count -gt 0) {
            Add-Result "$($Way.Label): DESPLAZA la lista."
            return $true
        }
    }
    Add-Result "$($Way.Label): no desplaza la lista."
    return $false
}

# Moves until nothing changes twice in a row. Returns the pages seen, the first one included.
function Move-ToEnd($Way, [bool]$Down) {
    $pages = New-Object System.Collections.Generic.List[object]
    $page = Read-Page
    if (-not $page) { return $null }
    $pages.Add($page)
    $still = 0
    for ($i = 0; $i -lt 150 -and $still -lt 2; $i++) {
        $problem = Move-List $Way $page $Down
        if ($problem) { Write-Log "$($Way.Label): $problem." Red; return $null }
        $next = Read-Page
        if (-not $next) { return $null }
        if ((Get-Key $next) -ceq (Get-Key $page)) { $still++ } else { $still = 0; $pages.Add($next) }
        $page = $next
    }
    if ($still -lt 2) { Write-Log 'La lista no llegó al final después de 150 pasos.' Yellow }
    return , $pages
}

# The whole list, from top to bottom, and back to the top.
function Read-WholeList($Way) {
    Write-Log "Recorrido completo con: $($Way.Label)." Cyan
    if ($null -eq (Move-ToEnd $Way $false)) { Add-Result "$($Way.Label): el recorrido se interrumpió."; return $false }
    $before = Get-Total
    $clock = [System.Diagnostics.Stopwatch]::StartNew()
    $pages = Move-ToEnd $Way $true
    $clock.Stop()
    if ($null -eq $pages) { Add-Result "$($Way.Label): el recorrido se interrumpió."; return $false }
    $after = Get-Total

    $seen = New-Object 'System.Collections.Generic.HashSet[string]'
    $jumps = 0
    $repeated = 0
    for ($i = 0; $i -lt $pages.Count; $i++) {
        $names = @($pages[$i].Names)
        $new = @($names | Where-Object { -not $seen.Contains($_) } | Select-Object -Unique)
        # Without anybody in common with the page before, some row may have been skipped.
        if ($i -gt 0 -and @($names | Where-Object { $pages[$i - 1].Names -ccontains $_ }).Count -eq 0) { $jumps++ }
        $repeated = [Math]::Max($repeated, $names.Count - @($names | Select-Object -Unique).Count)
        foreach ($name in $names) { $null = $seen.Add($name) }
        Write-Log "  Vista $($i + 1): $($names.Count) personas, $($new.Count) nuevas, $($seen.Count) en total."
    }
    $time = [Math]::Round($clock.Elapsed.TotalSeconds, 1)
    Add-Result "$($Way.Label): se vieron $($seen.Count) nombres distintos. El título decía $before al empezar y $after al terminar. Vistas: $($pages.Count). Tiempo: $time s. Saltos sin nadie en común: $jumps. Nombres repetidos en una misma vista: $repeated."

    # Back to the top without reading: only so that the list stays as it usually is.
    for ($i = 0; $i -lt $pages.Count + 2; $i++) { $null = Move-List $Way $pages[$pages.Count - 1] $false }
    # Two people with the same name count as one in $seen.
    return ($seen.Count + $repeated -ge [Math]::Min($before, $after) -and $seen.Count -gt 0)
}

Write-Host ''
Write-Host 'Prueba para recorrer la lista de participantes de Zoom' -ForegroundColor Cyan
Write-Host 'Solo lee y desplaza la lista: no abre menús, no hace clic y no destaca a nadie.'
Write-Host 'No guarda nombres. No muevas el ratón ni uses Zoom hasta que termine.'
Write-Host ''

try {
    Write-Log "Inicio. Pausa: $Pausa ms. Muescas: $Muescas. Escala de pantalla: $dpi."
    $panel = Find-Panel
    if ($panel -eq [IntPtr]::Zero) { return }
    $cursor = [ControlAvMsaaList.Native]::Cursor()
    $foreground = [ControlAvMsaaList.Native]::Foreground()

    $first = Read-Page
    if (-not $first) { return }
    Add-Result "Primera lectura con MSAA: $($script:readTime) ms, $($first.Elements) elementos."
    $total = Get-Total
    Add-Result "A la vista: $($first.Names.Count) personas. El título dice $total."
    if ($total -gt 0 -and $first.Names.Count -ge $total) {
        Write-Log 'Ya caben todos en el panel. Hazlo más bajito, para que alguien quede fuera de la vista, y corre el script otra vez.' Yellow
        return
    }

    Write-Log 'Leyendo también con UI Automation. Puede tardar unos segundos...'
    Show-Uia 'antes de desplazar'

    $ways = @(
        @{ Kind = 'wheel'; Label = 'Rueda' }
        @{ Kind = 'key'; Label = 'Teclas Re Pág y Av Pág' }
    )
    # The first one that sees everybody is enough: the others are not tried.
    $working = @()
    $complete = $false
    foreach ($way in $ways) {
        if (-not (Test-Way $way)) { continue }
        $working += $way
        Show-Uia 'después de desplazar'
        if (Read-WholeList $way) { $complete = $true; break }
    }

    if ($working.Count -eq 0) {
        Add-Result 'Con ninguna forma se pudo comprobar que la lista se desplace.'
    } elseif (-not $complete) {
        Add-Result 'La lista se desplaza, pero ningún recorrido vio a tantas personas como dice el título.'
    }

    Show-Uia 'al terminar'
    if ($script:reads -gt 0) {
        Add-Result "Lecturas con MSAA: $($script:reads), de $([Math]::Round($script:readTime / $script:reads)) ms en promedio."
    }

    $moved = $(if ([ControlAvMsaaList.Native]::Cursor() -eq $cursor) { 'no se movió' } else { 'cambió de lugar' })
    $focus = $(if ([ControlAvMsaaList.Native]::Foreground() -eq $foreground) { 'sin cambios' } else { 'pasó a otra ventana' })
    Add-Result "Ratón: $moved. Foco: $focus."
    $answer = Read-Host '¿Viste que la lista del panel se desplazara? (S/N)'
    Add-Result "A la vista, la lista $(if ($answer -match '^\s*[sS]') { 'SÍ' } else { 'NO' }) se desplazó."
} catch {
    Write-Log "Error inesperado: $($_.Exception.Message) (línea $($_.InvocationInfo.ScriptLineNumber))" Red
} finally {
    Write-Log 'Fin de la prueba.'
    [System.IO.File]::AppendAllText($logFile, "`r`nResumen:`r`n", $utf8)
    foreach ($line in $script:results) {
        [System.IO.File]::AppendAllText($logFile, "  - $line`r`n", $utf8)
    }
    Write-Host ''
    Write-Host 'Resumen:' -ForegroundColor Cyan
    foreach ($line in $script:results) { Write-Host "  - $line" }
    Write-Host "Registro guardado en: $logFile" -ForegroundColor Green
}
