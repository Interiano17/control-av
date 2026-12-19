<#
.SYNOPSIS
    Diagnóstico de pantallas, ventanas y Zoom para Control AV. Solo lee, no cambia nada.

.DESCRIPTION
    Para Windows PowerShell 5.1 (el que ya trae Windows 11). No hay que instalar nada.
    No hace clics, no mueve ventanas y no cambia el foco.

    Se corre tres veces durante una reunión de prueba de Zoom:
      Momento 1: con el panel de participantes separado.
      Momento 2: con el menú "Más" de un participante abierto.
      Momento 3: con alguien ya destacado.

    Guarda los resultados en la carpeta "diagnostico", junto a este script.

    Los archivos pueden contener nombres de participantes y títulos de otras ventanas.
    Usa -Ocultar y revísalos antes de compartirlos.

.PARAMETER Momento
    1, 2 o 3. Si no se indica, el script lo pregunta.

.PARAMETER Espera
    Segundos de cuenta regresiva antes de leer. Sirven para abrir el menú "Más".

.PARAMETER Ocultar
    Nombres que se cambian por PERSONA_1, PERSONA_2, etc. Se separan con comas.

.PARAMETER Profundidad
    Niveles que se leen dentro de cada ventana de Zoom.

.PARAMETER MaxNodos
    Máximo de elementos que se leen por ventana de Zoom.

.PARAMETER SegundosPorVentana
    Tiempo máximo de lectura por ventana de Zoom.

.PARAMETER VistaCompleta
    Incluye elementos internos que normalmente se omiten. Úsalo si falta información.

.PARAMETER ProcesoZoom
    Expresión regular con el nombre del proceso de Zoom.

.PARAMETER Salida
    Carpeta de resultados.

.EXAMPLE
    powershell -ExecutionPolicy Bypass -File .\diagnostico.ps1 -Momento 1

.EXAMPLE
    powershell -ExecutionPolicy Bypass -File .\diagnostico.ps1 -Momento 2 -Espera 15 -Ocultar "Juan Pérez,Ana López"
#>
[CmdletBinding()]
param(
    [ValidateRange(0, 3)][int]$Momento = 0,
    [ValidateRange(0, 120)][int]$Espera = 10,
    [string[]]$Ocultar = @(),
    [ValidateRange(1, 60)][int]$Profundidad = 16,
    [ValidateRange(1, 50000)][int]$MaxNodos = 3000,
    [ValidateRange(1, 300)][int]$SegundosPorVentana = 20,
    [switch]$VistaCompleta,
    [string]$ProcesoZoom = '^Zoom',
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
using System.Text.RegularExpressions;
using System.Threading;
using System.Windows.Automation;

namespace ControlAv
{
    public class ScreenInfo
    {
        public int index;
        public string device;
        public string monitorName;
        public bool primary;
        public int x, y, width, height;
        public int scalePercent;
    }

    public class WindowInfo
    {
        public int zOrder;
        public string handle;
        public string title;
        public string className;
        public string process;
        public string hostedProcess;
        public bool topmost;
        public bool minimized;
        public bool maximized;
        public bool cloaked;
        public string owner;
        public string screen;
        public int x, y, width, height;

        // Methods, not fields, so they stay out of the JSON output.
        private IntPtr hwnd;
        private int pid;
        private int hostedPid;
        public IntPtr GetHwnd() { return hwnd; }
        public int GetPid() { return pid; }
        public int GetHostedPid() { return hostedPid; }
        public void SetIds(IntPtr h, int p, int hosted) { hwnd = h; pid = p; hostedPid = hosted; }
    }

    public static class Masker
    {
        private static readonly List<KeyValuePair<Regex, string>> Names = new List<KeyValuePair<Regex, string>>();

        // Meeting IDs and phone numbers: 9 to 13 digits, grouped or not.
        private static readonly Regex Numbers = new Regex(@"(?<!\d)\+?\d(?:[ \-]?\d){8,12}(?!\d)");

        public static void AddName(string name)
        {
            Names.Add(new KeyValuePair<Regex, string>(
                new Regex(Regex.Escape(name), RegexOptions.IgnoreCase | RegexOptions.CultureInvariant),
                "PERSONA_" + (Names.Count + 1)));
        }

        public static string Mask(string text)
        {
            if (string.IsNullOrEmpty(text)) { return ""; }
            foreach (KeyValuePair<Regex, string> pair in Names)
            {
                text = pair.Key.Replace(text, pair.Value);
            }
            return Numbers.Replace(text, "[NUMERO]");
        }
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

        [StructLayout(LayoutKind.Sequential, CharSet = CharSet.Unicode)]
        private struct DISPLAY_DEVICE
        {
            public int cb;
            [MarshalAs(UnmanagedType.ByValTStr, SizeConst = 32)] public string DeviceName;
            [MarshalAs(UnmanagedType.ByValTStr, SizeConst = 128)] public string DeviceString;
            public int StateFlags;
            [MarshalAs(UnmanagedType.ByValTStr, SizeConst = 128)] public string DeviceID;
            [MarshalAs(UnmanagedType.ByValTStr, SizeConst = 128)] public string DeviceKey;
        }

        private delegate bool EnumWindowsProc(IntPtr hwnd, IntPtr lParam);
        private delegate bool MonitorEnumProc(IntPtr monitor, IntPtr hdc, IntPtr rect, IntPtr data);

        [DllImport("user32.dll")] private static extern bool EnumWindows(EnumWindowsProc proc, IntPtr lParam);
        [DllImport("user32.dll")] private static extern bool EnumChildWindows(IntPtr parent, EnumWindowsProc proc, IntPtr lParam);
        [DllImport("user32.dll")] private static extern bool EnumDisplayMonitors(IntPtr hdc, IntPtr clip, MonitorEnumProc proc, IntPtr data);
        [DllImport("user32.dll", CharSet = CharSet.Unicode)] private static extern bool GetMonitorInfo(IntPtr monitor, ref MONITORINFOEX info);
        [DllImport("user32.dll", CharSet = CharSet.Unicode)] private static extern bool EnumDisplayDevices(string device, uint index, ref DISPLAY_DEVICE info, uint flags);
        [DllImport("user32.dll", CharSet = CharSet.Unicode)] private static extern int GetWindowText(IntPtr hwnd, StringBuilder text, int max);
        [DllImport("user32.dll", CharSet = CharSet.Unicode)] private static extern int GetClassName(IntPtr hwnd, StringBuilder text, int max);
        [DllImport("user32.dll", CharSet = CharSet.Unicode)] private static extern int GetWindowLong(IntPtr hwnd, int index);
        [DllImport("user32.dll")] private static extern uint GetWindowThreadProcessId(IntPtr hwnd, out int pid);
        [DllImport("user32.dll")] private static extern bool GetWindowRect(IntPtr hwnd, out RECT rect);
        [DllImport("user32.dll")] private static extern bool IsWindowVisible(IntPtr hwnd);
        [DllImport("user32.dll")] private static extern bool IsIconic(IntPtr hwnd);
        [DllImport("user32.dll")] private static extern bool IsZoomed(IntPtr hwnd);
        [DllImport("user32.dll")] private static extern IntPtr GetWindow(IntPtr hwnd, uint command);
        [DllImport("user32.dll")] private static extern IntPtr MonitorFromWindow(IntPtr hwnd, uint flags);
        [DllImport("user32.dll")] private static extern IntPtr SetThreadDpiAwarenessContext(IntPtr context);
        [DllImport("dwmapi.dll")] private static extern int DwmGetWindowAttribute(IntPtr hwnd, int attribute, out int value, int size);
        [DllImport("shcore.dll")] private static extern int GetDpiForMonitor(IntPtr monitor, int type, out uint dpiX, out uint dpiY);

        private const int GWL_EXSTYLE = -20;
        private const int WS_EX_TOPMOST = 0x8;
        private const int DWMWA_CLOAKED = 14;
        private const uint GW_OWNER = 4;
        private const uint MONITOR_DEFAULTTONEAREST = 2;

        // Per-monitor aware, so coordinates are real pixels on every screen.
        public static bool UseRealPixels()
        {
            return SetThreadDpiAwarenessContext(new IntPtr(-4)) != IntPtr.Zero;
        }

        public static string Hex(IntPtr hwnd) { return "0x" + hwnd.ToInt64().ToString("X"); }

        private static bool TryMonitorInfo(IntPtr monitor, out MONITORINFOEX info)
        {
            info = new MONITORINFOEX();
            info.cbSize = Marshal.SizeOf(typeof(MONITORINFOEX));
            return GetMonitorInfo(monitor, ref info);
        }

        public static ScreenInfo[] GetScreens()
        {
            List<ScreenInfo> screens = new List<ScreenInfo>();
            MonitorEnumProc callback = delegate(IntPtr monitor, IntPtr hdc, IntPtr rect, IntPtr data)
            {
                MONITORINFOEX info;
                if (!TryMonitorInfo(monitor, out info)) { return true; }

                ScreenInfo screen = new ScreenInfo();
                screen.index = screens.Count + 1;
                screen.device = info.szDevice;
                screen.primary = (info.dwFlags & 1) != 0;
                screen.x = info.rcMonitor.Left;
                screen.y = info.rcMonitor.Top;
                screen.width = info.rcMonitor.Right - info.rcMonitor.Left;
                screen.height = info.rcMonitor.Bottom - info.rcMonitor.Top;

                uint dpiX, dpiY;
                if (GetDpiForMonitor(monitor, 0, out dpiX, out dpiY) == 0)
                {
                    screen.scalePercent = (int)Math.Round(dpiX * 100.0 / 96.0);
                }

                DISPLAY_DEVICE device = new DISPLAY_DEVICE();
                device.cb = Marshal.SizeOf(typeof(DISPLAY_DEVICE));
                if (EnumDisplayDevices(info.szDevice, 0, ref device, 0))
                {
                    screen.monitorName = device.DeviceString;
                }
                screens.Add(screen);
                return true;
            };
            EnumDisplayMonitors(IntPtr.Zero, IntPtr.Zero, callback, IntPtr.Zero);
            GC.KeepAlive(callback);
            return screens.ToArray();
        }

        private static string ClassOf(IntPtr hwnd)
        {
            StringBuilder text = new StringBuilder(256);
            GetClassName(hwnd, text, text.Capacity);
            return text.ToString();
        }

        // Store apps show a window owned by ApplicationFrameHost; the real process is in a child window.
        private static int FindHostedPid(IntPtr frame, int framePid)
        {
            int found = 0;
            EnumWindowsProc callback = delegate(IntPtr child, IntPtr lParam)
            {
                int childPid;
                GetWindowThreadProcessId(child, out childPid);
                if (childPid != 0 && childPid != framePid) { found = childPid; return false; }
                return true;
            };
            EnumChildWindows(frame, callback, IntPtr.Zero);
            GC.KeepAlive(callback);
            return found;
        }

        // EnumWindows goes from the top of the Z order to the bottom.
        public static WindowInfo[] GetWindows()
        {
            List<WindowInfo> windows = new List<WindowInfo>();
            EnumWindowsProc callback = delegate(IntPtr hwnd, IntPtr lParam)
            {
                if (!IsWindowVisible(hwnd)) { return true; }

                RECT rect;
                GetWindowRect(hwnd, out rect);
                StringBuilder title = new StringBuilder(512);
                GetWindowText(hwnd, title, title.Capacity);
                int width = rect.Right - rect.Left;
                int height = rect.Bottom - rect.Top;
                if (title.Length == 0 && (width <= 0 || height <= 0)) { return true; }

                int pid;
                GetWindowThreadProcessId(hwnd, out pid);

                WindowInfo window = new WindowInfo();
                window.zOrder = windows.Count + 1;
                window.handle = Hex(hwnd);
                window.title = Masker.Mask(title.ToString());
                window.className = ClassOf(hwnd);
                window.topmost = (GetWindowLong(hwnd, GWL_EXSTYLE) & WS_EX_TOPMOST) != 0;
                window.minimized = IsIconic(hwnd);
                window.maximized = IsZoomed(hwnd);
                window.x = rect.Left;
                window.y = rect.Top;
                window.width = width;
                window.height = height;

                int cloaked;
                window.cloaked = DwmGetWindowAttribute(hwnd, DWMWA_CLOAKED, out cloaked, 4) == 0 && cloaked != 0;

                IntPtr owner = GetWindow(hwnd, GW_OWNER);
                window.owner = owner == IntPtr.Zero ? "" : Hex(owner);

                MONITORINFOEX info;
                window.screen = TryMonitorInfo(MonitorFromWindow(hwnd, MONITOR_DEFAULTTONEAREST), out info) ? info.szDevice : "";

                int hosted = window.className == "ApplicationFrameWindow" ? FindHostedPid(hwnd, pid) : 0;
                window.SetIds(hwnd, pid, hosted);
                windows.Add(window);
                return true;
            };
            EnumWindows(callback, IntPtr.Zero);
            GC.KeepAlive(callback);
            return windows.ToArray();
        }
    }

    // Reads one window's UI Automation tree on its own thread, so a frozen window cannot hang the script.
    public class UiaReader
    {
        private readonly object gate = new object();
        private readonly StringBuilder buffer = new StringBuilder();
        private readonly Stopwatch clock = new Stopwatch();
        private volatile bool cancelled;
        private int nodes;
        private int menuItems;
        private string note = "";
        private int maxDepth;
        private int maxNodes;
        private int maxSeconds;
        private bool depthCut;
        private TreeWalker walker;
        private CacheRequest cache;

        public string Text { get { lock (gate) { return buffer.ToString(); } } }
        public string Note { get { lock (gate) { return note; } } }
        public int Nodes { get { lock (gate) { return nodes; } } }
        public int MenuItems { get { lock (gate) { return menuItems; } } }

        private static readonly AutomationProperty[] Properties = new AutomationProperty[]
        {
            AutomationElement.NameProperty,
            AutomationElement.ControlTypeProperty,
            AutomationElement.LocalizedControlTypeProperty,
            AutomationElement.AutomationIdProperty,
            AutomationElement.ClassNameProperty,
            AutomationElement.HelpTextProperty,
            AutomationElement.IsEnabledProperty,
            AutomationElement.IsOffscreenProperty,
            AutomationElement.BoundingRectangleProperty,
            AutomationElement.IsInvokePatternAvailableProperty,
            AutomationElement.IsTogglePatternAvailableProperty,
            AutomationElement.IsExpandCollapsePatternAvailableProperty,
            AutomationElement.IsSelectionItemPatternAvailableProperty,
            AutomationElement.IsScrollItemPatternAvailableProperty,
            AutomationElement.IsScrollPatternAvailableProperty,
            TogglePattern.ToggleStateProperty,
            ExpandCollapsePattern.ExpandCollapseStateProperty,
            SelectionItemPattern.IsSelectedProperty
        };

        public void Read(IntPtr hwnd, int depth, int nodeLimit, int seconds, bool rawView)
        {
            maxDepth = depth;
            maxNodes = nodeLimit;
            maxSeconds = seconds;
            Thread thread = new Thread(delegate() { Run(hwnd, rawView); });
            thread.IsBackground = true;
            clock.Start();
            thread.Start();
            if (!thread.Join((seconds + 3) * 1000))
            {
                cancelled = true;
                AddNote("la ventana dejó de responder; el árbol está incompleto");
            }
        }

        private void AddNote(string text)
        {
            lock (gate) { note = note.Length == 0 ? text : note + "; " + text; }
        }

        private void Run(IntPtr hwnd, bool rawView)
        {
            try
            {
                Native.UseRealPixels();
                walker = rawView ? TreeWalker.RawViewWalker : TreeWalker.ControlViewWalker;
                cache = new CacheRequest();
                cache.TreeScope = TreeScope.Element;
                cache.TreeFilter = rawView ? Automation.RawViewCondition : Automation.ControlViewCondition;
                foreach (AutomationProperty property in Properties) { cache.Add(property); }

                AutomationElement root = AutomationElement.FromHandle(hwnd).GetUpdatedCache(cache);
                Walk(root, 0, false);
                if (depthCut) { AddNote("hay más niveles; repetir con -Profundidad mayor"); }
            }
            catch (Exception error)
            {
                AddNote("error al leer: " + error.GetType().Name + ": " + error.Message);
            }
        }

        private bool ShouldStop()
        {
            if (cancelled) { return true; }
            if (nodes >= maxNodes)
            {
                cancelled = true;
                AddNote("se llegó al máximo de elementos; repetir con -MaxNodos mayor");
                return true;
            }
            if (clock.Elapsed.TotalSeconds >= maxSeconds)
            {
                cancelled = true;
                AddNote("se acabó el tiempo; repetir con -SegundosPorVentana mayor");
                return true;
            }
            return false;
        }

        private void Walk(AutomationElement element, int depth, bool insideMenuBar)
        {
            if (ShouldStop()) { return; }
            ControlType type = Describe(element, depth, insideMenuBar);
            bool menuBar = insideMenuBar || type == ControlType.MenuBar;

            AutomationElement child = Next(element, true, depth);
            if (child != null && depth + 1 > maxDepth) { depthCut = true; return; }
            while (child != null && !cancelled)
            {
                Walk(child, depth + 1, menuBar);
                if (cancelled) { return; }
                child = Next(child, false, depth);
            }
        }

        // Elements can vanish while reading, for example when a menu closes.
        private AutomationElement Next(AutomationElement element, bool firstChild, int depth)
        {
            try
            {
                return firstChild ? walker.GetFirstChild(element, cache) : walker.GetNextSibling(element, cache);
            }
            catch (Exception error)
            {
                Append(depth + 1, "(no se pudo seguir leyendo aquí: " + error.GetType().Name + ")");
                return null;
            }
        }

        private void Append(int depth, string line)
        {
            lock (gate) { buffer.Append(' ', depth * 2).Append(line).Append("\r\n"); }
        }

        private static string Quote(object value)
        {
            string text = Masker.Mask(value as string);
            return "\"" + text.Replace("\r", "").Replace("\n", "\\n").Replace("\"", "'") + "\"";
        }

        private static object Get(AutomationElement element, AutomationProperty property)
        {
            object value = element.GetCachedPropertyValue(property, true);
            return value == AutomationElement.NotSupported ? null : value;
        }

        private static bool Has(AutomationElement element, AutomationProperty property)
        {
            object value = Get(element, property);
            return value is bool && (bool)value;
        }

        private ControlType Describe(AutomationElement element, int depth, bool insideMenuBar)
        {
            ControlType type = null;
            StringBuilder line = new StringBuilder();
            try
            {
                type = Get(element, AutomationElement.ControlTypeProperty) as ControlType;
                line.Append('[').Append(type == null ? "?" : type.ProgrammaticName.Replace("ControlType.", "")).Append(']');
                line.Append(" name=").Append(Quote(Get(element, AutomationElement.NameProperty)));
                line.Append(" automationId=").Append(Quote(Get(element, AutomationElement.AutomationIdProperty)));
                line.Append(" class=").Append(Quote(Get(element, AutomationElement.ClassNameProperty)));
                line.Append(" enabled=").Append(Has(element, AutomationElement.IsEnabledProperty) ? "yes" : "no");
                if (Has(element, AutomationElement.IsOffscreenProperty)) { line.Append(" offscreen=yes"); }

                string localized = Get(element, AutomationElement.LocalizedControlTypeProperty) as string;
                if (!string.IsNullOrEmpty(localized)) { line.Append(" localizedType=").Append(Quote(localized)); }
                string help = Get(element, AutomationElement.HelpTextProperty) as string;
                if (!string.IsNullOrEmpty(help)) { line.Append(" help=").Append(Quote(help)); }

                List<string> patterns = new List<string>();
                if (Has(element, AutomationElement.IsInvokePatternAvailableProperty)) { patterns.Add("Invoke"); }
                if (Has(element, AutomationElement.IsTogglePatternAvailableProperty))
                {
                    patterns.Add("Toggle:" + Get(element, TogglePattern.ToggleStateProperty));
                }
                if (Has(element, AutomationElement.IsExpandCollapsePatternAvailableProperty))
                {
                    patterns.Add("ExpandCollapse:" + Get(element, ExpandCollapsePattern.ExpandCollapseStateProperty));
                }
                if (Has(element, AutomationElement.IsSelectionItemPatternAvailableProperty))
                {
                    patterns.Add("SelectionItem:" + (Has(element, SelectionItemPattern.IsSelectedProperty) ? "Selected" : "NotSelected"));
                }
                if (Has(element, AutomationElement.IsScrollItemPatternAvailableProperty)) { patterns.Add("ScrollItem"); }
                if (Has(element, AutomationElement.IsScrollPatternAvailableProperty)) { patterns.Add("Scroll"); }
                if (patterns.Count > 0) { line.Append(" patterns=").Append(string.Join(",", patterns.ToArray())); }

                object bounds = Get(element, AutomationElement.BoundingRectangleProperty);
                if (bounds is System.Windows.Rect)
                {
                    System.Windows.Rect rect = (System.Windows.Rect)bounds;
                    if (!rect.IsEmpty)
                    {
                        line.Append(" x=").Append((int)rect.X).Append(" y=").Append((int)rect.Y);
                        line.Append(" w=").Append((int)rect.Width).Append(" h=").Append((int)rect.Height);
                    }
                }
            }
            catch (Exception error)
            {
                line.Append(" (no se pudo leer: ").Append(error.GetType().Name).Append(')');
            }
            lock (gate)
            {
                nodes++;
                // The title bar's system menu is a MenuItem too; it must not count as an open menu.
                if (!insideMenuBar && (type == ControlType.MenuItem || type == ControlType.Menu)) { menuItems++; }
            }
            Append(depth, line.ToString());
            return type;
        }
    }
}
'@

$utf8 = New-Object System.Text.UTF8Encoding($false)
$problems = New-Object System.Collections.Generic.List[string]

function Add-Problem([string]$Text) {
    $problems.Add($Text)
    Write-Host "  Aviso: $Text" -ForegroundColor Yellow
}

function Save-Text([string]$Name, [string]$Text) {
    [System.IO.File]::WriteAllText((Join-Path $folder $Name), $Text, $utf8)
}

function Save-Json([string]$Name, [object[]]$Items) {
    # -InputObject keeps the brackets even when there is only one item.
    Save-Text $Name (ConvertTo-Json -InputObject $Items -Depth 4)
}

function Get-ProcessNameById([int]$Id) {
    if ($Id -eq 0) { return '' }
    $process = Get-Process -Id $Id -ErrorAction SilentlyContinue
    if ($process) { return $process.ProcessName }
    return ''
}

function Get-ProgramVersion([string]$ProcessName) {
    $process = Get-Process -Name $ProcessName -ErrorAction SilentlyContinue |
        Where-Object { $_.Path } | Select-Object -First 1
    if (-not $process) { return 'no está abierto, o no se pudo leer' }
    return (Get-Item -LiteralPath $process.Path).VersionInfo.ProductVersion
}

$moments = @{
    1 = 'el panel de participantes separado'
    2 = 'el menú "Más" de un participante abierto'
    3 = 'alguien ya destacado'
}

Write-Host ''
Write-Host 'Diagnóstico de Control AV. Solo lee, no cambia nada.' -ForegroundColor Cyan

while ($Momento -notin 1, 2, 3) {
    Write-Host ''
    foreach ($number in 1, 2, 3) { Write-Host "  $number. Con $($moments[$number])" }
    $answer = Read-Host '¿Qué momento vas a registrar? (1, 2 o 3)'
    if ($answer -match '^\s*[123]\s*$') { $Momento = [int]$answer }
}

Add-Type -AssemblyName UIAutomationClient, UIAutomationTypes, WindowsBase
if (-not ('ControlAv.Native' -as [type])) {
    Add-Type -TypeDefinition $source -ReferencedAssemblies @(
        [System.Windows.Automation.AutomationElement].Assembly.Location
        [System.Windows.Automation.ControlType].Assembly.Location
        [System.Windows.Rect].Assembly.Location
    )
}

# With "powershell -File", a list arrives as one string, so it is split here.
$names = @($Ocultar | ForEach-Object { $_ -split ',' } | ForEach-Object { $_.Trim() } | Where-Object { $_ })
# Longest first: "Ana López" must be replaced before "Ana".
foreach ($name in ($names | Sort-Object -Property Length -Descending)) { [ControlAv.Masker]::AddName($name) }

if (-not $Salida) { $Salida = Join-Path $PSScriptRoot 'diagnostico' }
$Salida = $ExecutionContext.SessionState.Path.GetUnresolvedProviderPathFromPSPath($Salida)
$folder = Join-Path $Salida "momento-$Momento"
if (Test-Path -LiteralPath $folder) { $folder = '{0}_{1:yyyyMMdd-HHmmss}' -f $folder, (Get-Date) }
[void](New-Item -ItemType Directory -Path $folder -Force)

if (-not [ControlAv.Native]::UseRealPixels()) {
    Add-Problem 'No se pudo activar la lectura en píxeles reales; las coordenadas pueden estar escaladas.'
}

function Get-AllWindow {
    $list = [ControlAv.Native]::GetWindows()
    foreach ($window in $list) {
        $window.process = Get-ProcessNameById $window.GetPid()
        $window.hostedProcess = Get-ProcessNameById $window.GetHostedPid()
    }
    return $list
}

function Get-ZoomWindow([object[]]$All) {
    return @($All | Where-Object {
        $_.process -match $ProcesoZoom -and -not $_.cloaked -and -not $_.minimized -and $_.width -gt 0 -and $_.height -gt 0
    })
}

# Some programs only build their accessibility tree after the first request, so ask once and discard it.
try {
    foreach ($window in (Get-ZoomWindow (Get-AllWindow))) {
        (New-Object ControlAv.UiaReader).Read($window.GetHwnd(), 4, 200, 2, $false)
    }
} catch {
    Add-Problem "Falló la lectura previa de Zoom: $($_.Exception.Message)"
}

Write-Host ''
Write-Host "Momento ${Momento}: deja Zoom con $($moments[$Momento])." -ForegroundColor Cyan
if ($Momento -eq 2) { Write-Host 'Abre el menú ahora y no toques nada hasta que el script diga "Listo".' }
for ($left = $Espera; $left -gt 0; $left--) {
    Write-Host "`r  Leyendo en $left s...   " -NoNewline
    Start-Sleep -Seconds 1
}
Write-Host "`r  Leyendo. No toques nada...   "

$screens = @()
$windows = @()
$zoomWindows = @()
$takenAt = Get-Date

try { $windows = @(Get-AllWindow) } catch { Add-Problem "No se pudieron leer las ventanas: $($_.Exception.Message)" }
$zoomWindows = @(Get-ZoomWindow $windows)

# Top of the Z order first, so an open menu is read before anything can close it.
$tree = New-Object System.Text.StringBuilder
$menuItems = 0
$totalNodes = 0
foreach ($window in $zoomWindows) {
    [void]$tree.AppendLine(('=' * 100))
    [void]$tree.AppendLine("VENTANA title=`"$($window.title)`" class=`"$($window.className)`" handle=$($window.handle) screen=$($window.screen) topmost=$($window.topmost)")
    $reader = New-Object ControlAv.UiaReader
    try {
        $reader.Read($window.GetHwnd(), $Profundidad, $MaxNodos, $SegundosPorVentana, [bool]$VistaCompleta)
    } catch {
        Add-Problem "No se pudo leer la ventana $($window.handle): $($_.Exception.Message)"
    }
    $menuItems += $reader.MenuItems
    $totalNodes += $reader.Nodes
    [void]$tree.AppendLine("elementos=$($reader.Nodes)")
    if ($reader.Note) {
        [void]$tree.AppendLine("NOTA: $($reader.Note)")
        Add-Problem "Ventana `"$($window.title)`" ($($window.handle)): $($reader.Note)"
    }
    [void]$tree.AppendLine(('=' * 100))
    [void]$tree.AppendLine($reader.Text)
}

try { $screens = @([ControlAv.Native]::GetScreens()) } catch { Add-Problem "No se pudieron leer las pantallas: $($_.Exception.Message)" }

if ($screens.Count -ne 4) { Add-Problem "Se esperaban 4 pantallas y hay $($screens.Count)." }
if ($zoomWindows.Count -eq 0) {
    Add-Problem 'No se encontró ninguna ventana de Zoom abierta.'
} elseif ($Momento -eq 2 -and $menuItems -eq 0) {
    Add-Problem 'No se detectó ningún menú abierto. Es posible que se haya cerrado: repite el momento 2.'
}

Save-Json 'pantallas.json' $screens
Save-Json 'ventanas.json' $windows
Save-Text 'zoom-uia.txt' $tree.ToString()

$summary = New-Object System.Collections.Generic.List[string]
$summary.Add("Momento ${Momento}: con $($moments[$Momento])")
$summary.Add("Fecha: $($takenAt.ToString('yyyy-MM-dd HH:mm:ss'))")
try {
    $os = Get-ItemProperty 'HKLM:\SOFTWARE\Microsoft\Windows NT\CurrentVersion'
    $summary.Add("Windows: $($os.DisplayVersion), compilación $($os.CurrentBuild).$($os.UBR), idioma $((Get-UICulture).Name)")
} catch { Add-Problem "No se pudo leer la versión de Windows: $($_.Exception.Message)" }
try { $summary.Add("Zoom: $(Get-ProgramVersion 'Zoom')") } catch { Add-Problem "No se pudo leer la versión de Zoom: $($_.Exception.Message)" }
try { $summary.Add("OBS: $(Get-ProgramVersion 'obs64')") } catch { Add-Problem "No se pudo leer la versión de OBS: $($_.Exception.Message)" }
try {
    $packages = @(Get-AppxPackage -Name '*Watchtower*')
    if ($packages.Count -eq 0) { $summary.Add('JW Library: no se encontró el paquete de Microsoft Store') }
    foreach ($package in $packages) { $summary.Add("JW Library: $($package.Version) ($($package.PackageFamilyName))") }
} catch { Add-Problem "No se pudo leer la versión de JW Library: $($_.Exception.Message)" }
$summary.Add("Pantallas: $($screens.Count)")
$summary.Add("Ventanas visibles: $($windows.Count)")
$summary.Add("Ventanas de Zoom: $($zoomWindows.Count), con $totalNodes elementos ($menuItems de menú)")
$summary.Add("Parámetros: Profundidad=$Profundidad MaxNodos=$MaxNodos SegundosPorVentana=$SegundosPorVentana VistaCompleta=$([bool]$VistaCompleta)")
$summary.Add('')
if ($problems.Count -eq 0) {
    $summary.Add('Avisos: ninguno')
} else {
    $summary.Add('Avisos:')
    foreach ($problem in $problems) { $summary.Add("  - $problem") }
}
Save-Text 'resumen.txt' (($summary -join "`r`n") + "`r`n")

Write-Host ''
Write-Host 'Listo. Ya puedes usar Zoom.' -ForegroundColor Green
Write-Host "  Pantallas: $($screens.Count). Ventanas de Zoom: $($zoomWindows.Count), con $totalNodes elementos."
Write-Host "  Resultados en: $folder"
Write-Host '  Los archivos pueden tener nombres de personas. Revísalos antes de compartirlos.'
