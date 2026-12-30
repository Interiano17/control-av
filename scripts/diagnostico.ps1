<#
.SYNOPSIS
    Diagnóstico de pantallas, ventanas y Zoom para Control AV. Solo lee, no cambia nada.

.DESCRIPTION
    Para Windows PowerShell 5.1 (el que ya trae Windows 11). No hay que instalar nada.
    No hace clics, no mueve ventanas y no cambia el foco.

    Se corre durante una reunión de prueba de Zoom, en tres momentos:
      Momento 1: con el panel de participantes separado.
      Momento 2: con el menú "Más" de un participante abierto.
      Momento 3: con alguien ya destacado.

    Con -Guia, una sola ejecución recorre los pasos que faltan, explica qué preparar en
    cada uno, revisa la lectura y ofrece repetirla si salió mal.

    Guarda cada lectura en una carpeta dentro de "diagnostico", junto a este script. El nombre
    de la carpeta empieza con la fecha y la hora, y termina con la nota.
    En resumen.txt quedan las versiones, una revisión de la lectura y los avisos.

    Los archivos pueden contener nombres de participantes y títulos de otras ventanas.
    Usa -Ocultar y revísalos antes de compartirlos.

.PARAMETER Momento
    1, 2 o 3. Si no se indica, el script lo pregunta. Con -Guia no se usa.

.PARAMETER Nota
    Texto que explica la lectura. Se guarda en resumen.txt y en el nombre de la carpeta.

.PARAMETER Guia
    Recorre los pasos de la guía, uno tras otro. Cada uno se puede saltar.
      A: Todo como en una reunión real (4 pantallas, JW Library y Zoom en las teles).
      B: Menú "Más" de esta laptop, abierto desde el panel, sin nadie destacado.
      C: Menú "Más" de otro participante, abierto desde el panel, sin nadie destacado.
      D: Menú "Más" de otro participante, abierto desde el panel, con esta laptop destacada.
      E: Dos destacados (con vista completa).
      F: Muchos participantes, con el panel pequeño.
      G: Apagar y encender el extensor HDMI, para ver si las pantallas conservan su identificador.

.PARAMETER Pasos
    Con -Guia, solo estos pasos, separados con comas. Por ejemplo "B,C,D,E".

.PARAMETER Espera
    Segundos de cuenta regresiva antes de leer. Sirven para abrir el menú "Más".
    En la guía, los pasos con menú esperan al menos 15.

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

.PARAMETER IncluirInicioZoom
    Lee también la ventana de inicio de Zoom ("Zoom Workplace", con el calendario).
    Normalmente se omite porque no es parte de la reunión.

.PARAMETER Salida
    Carpeta de resultados.

.EXAMPLE
    powershell -ExecutionPolicy Bypass -File .\diagnostico.ps1 -Guia -Pasos "B,C,D,E"

.EXAMPLE
    powershell -ExecutionPolicy Bypass -File .\diagnostico.ps1 -Momento 1 -Nota "panel separado"

.EXAMPLE
    powershell -ExecutionPolicy Bypass -File .\diagnostico.ps1 -Momento 2 -Espera 15 -Ocultar "Juan Pérez,Ana López"
#>
[CmdletBinding()]
param(
    [ValidateRange(0, 3)][int]$Momento = 0,
    [string]$Nota = '',
    [switch]$Guia,
    [string[]]$Pasos = @(),
    [ValidateRange(0, 120)][int]$Espera = 10,
    [string[]]$Ocultar = @(),
    [ValidateRange(1, 60)][int]$Profundidad = 16,
    [ValidateRange(1, 50000)][int]$MaxNodos = 3000,
    [ValidateRange(1, 300)][int]$SegundosPorVentana = 20,
    [switch]$VistaCompleta,
    [string]$ProcesoZoom = '^Zoom',
    [switch]$IncluirInicioZoom,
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
        // Name of the driver, often "Generic PnP Monitor".
        public string monitorName;
        // Name that the screen itself reports. Empty for some built-in screens.
        public string edidName;
        public string connection;
        // The identifier that Control AV saves for each screen.
        public string monitorId;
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
        // "sí", "no" or "no se pudo leer". A program running as administrator cannot be moved by
        // Control AV; Windows usually refuses to read it then.
        public string elevated;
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

        // Display configuration, read the same way as Control AV does.
        [StructLayout(LayoutKind.Sequential)]
        private struct LUID { public uint LowPart; public int HighPart; }

        // DISPLAYCONFIG_PATH_INFO, 72 bytes, with its source and target parts inlined.
        [StructLayout(LayoutKind.Sequential)]
        private struct PATH_INFO
        {
            public LUID sourceAdapter;
            public uint sourceId;
            public uint sourceModeIndex;
            public uint sourceStatus;
            public LUID targetAdapter;
            public uint targetId;
            public uint targetModeIndex;
            public uint outputTechnology;
            public uint rotation;
            public uint scaling;
            public uint refreshNumerator;
            public uint refreshDenominator;
            public uint scanLineOrdering;
            public int targetAvailable;
            public uint targetStatus;
            public uint flags;
        }

        [StructLayout(LayoutKind.Sequential)]
        private struct DEVICE_INFO_HEADER { public uint type; public uint size; public LUID adapterId; public uint id; }

        [StructLayout(LayoutKind.Sequential, CharSet = CharSet.Unicode)]
        private struct SOURCE_DEVICE_NAME
        {
            public DEVICE_INFO_HEADER header;
            [MarshalAs(UnmanagedType.ByValTStr, SizeConst = 32)] public string viewGdiDeviceName;
        }

        [StructLayout(LayoutKind.Sequential, CharSet = CharSet.Unicode)]
        private struct TARGET_DEVICE_NAME
        {
            public DEVICE_INFO_HEADER header;
            public uint flags;
            public uint outputTechnology;
            public ushort edidManufactureId;
            public ushort edidProductCodeId;
            public uint connectorInstance;
            [MarshalAs(UnmanagedType.ByValTStr, SizeConst = 64)] public string monitorFriendlyDeviceName;
            [MarshalAs(UnmanagedType.ByValTStr, SizeConst = 128)] public string monitorDevicePath;
        }

        private class MonitorPath
        {
            public string device;
            public string name;
            public string connection;
            public string id;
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
        [DllImport("user32.dll")] private static extern int GetDisplayConfigBufferSizes(uint flags, out uint paths, out uint modes);
        [DllImport("user32.dll")] private static extern int QueryDisplayConfig(uint flags, ref uint paths, IntPtr pathArray, ref uint modes, IntPtr modeArray, IntPtr topology);
        [DllImport("user32.dll", EntryPoint = "DisplayConfigGetDeviceInfo")] private static extern int GetSourceName(ref SOURCE_DEVICE_NAME info);
        [DllImport("user32.dll", EntryPoint = "DisplayConfigGetDeviceInfo")] private static extern int GetTargetName(ref TARGET_DEVICE_NAME info);
        [DllImport("kernel32.dll", SetLastError = true)] private static extern IntPtr OpenProcess(uint access, bool inherit, int pid);
        [DllImport("advapi32.dll", SetLastError = true)] private static extern bool OpenProcessToken(IntPtr process, uint access, out IntPtr token);
        [DllImport("advapi32.dll", SetLastError = true)] private static extern bool GetTokenInformation(IntPtr token, int infoClass, out int value, int length, out int returned);
        [DllImport("kernel32.dll")] private static extern bool CloseHandle(IntPtr handle);

        private const int GWL_EXSTYLE = -20;
        private const int WS_EX_TOPMOST = 0x8;
        private const int DWMWA_CLOAKED = 14;
        private const uint GW_OWNER = 4;
        private const uint MONITOR_DEFAULTTONEAREST = 2;
        private const uint QDC_ONLY_ACTIVE_PATHS = 2;
        private const int ERROR_INSUFFICIENT_BUFFER = 122;
        private const uint GET_SOURCE_NAME = 1;
        private const uint GET_TARGET_NAME = 2;
        // DISPLAYCONFIG_MODE_INFO is only stored, never read.
        private const int MODE_INFO_SIZE = 64;
        private const uint PROCESS_QUERY_LIMITED_INFORMATION = 0x1000;
        private const uint TOKEN_QUERY = 0x8;
        private const int TOKEN_ELEVATION = 20;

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

        private static string Connection(uint technology, uint connector)
        {
            string name;
            switch (technology)
            {
                case 0: name = "VGA"; break;
                case 4: name = "DVI"; break;
                case 5: name = "HDMI"; break;
                case 6: name = "interna (LVDS)"; break;
                case 10: name = "DisplayPort"; break;
                case 11: name = "interna (DisplayPort)"; break;
                case 12: name = "UDI"; break;
                case 13: name = "interna (UDI)"; break;
                case 15: name = "inalámbrica (Miracast)"; break;
                case 16: name = "indirecta (USB o adaptador)"; break;
                case 17: name = "virtual"; break;
                case 18: name = "DisplayPort por USB-C"; break;
                case 0x80000000: name = "interna"; break;
                default: name = "otra (" + technology + ")"; break;
            }
            return name + ", conector " + connector;
        }

        // One entry per monitor. A screen duplicated on two monitors has two entries.
        private static List<MonitorPath> GetMonitorPaths()
        {
            List<MonitorPath> list = new List<MonitorPath>();
            int pathSize = Marshal.SizeOf(typeof(PATH_INFO));
            // A screen may be connected between asking for the size and reading, so it is tried again.
            for (int attempt = 0; attempt < 3; attempt++)
            {
                uint pathCount, modeCount;
                if (GetDisplayConfigBufferSizes(QDC_ONLY_ACTIVE_PATHS, out pathCount, out modeCount) != 0) { return list; }
                IntPtr paths = Marshal.AllocHGlobal((int)Math.Max(1, pathCount) * pathSize);
                IntPtr modes = Marshal.AllocHGlobal((int)Math.Max(1, modeCount) * MODE_INFO_SIZE);
                try
                {
                    int result = QueryDisplayConfig(QDC_ONLY_ACTIVE_PATHS, ref pathCount, paths, ref modeCount, modes, IntPtr.Zero);
                    if (result == ERROR_INSUFFICIENT_BUFFER) { continue; }
                    if (result != 0) { return list; }
                    for (int i = 0; i < pathCount; i++)
                    {
                        PATH_INFO path = (PATH_INFO)Marshal.PtrToStructure(new IntPtr(paths.ToInt64() + (long)i * pathSize), typeof(PATH_INFO));

                        SOURCE_DEVICE_NAME source = new SOURCE_DEVICE_NAME();
                        source.header.type = GET_SOURCE_NAME;
                        source.header.size = (uint)Marshal.SizeOf(typeof(SOURCE_DEVICE_NAME));
                        source.header.adapterId = path.sourceAdapter;
                        source.header.id = path.sourceId;

                        TARGET_DEVICE_NAME target = new TARGET_DEVICE_NAME();
                        target.header.type = GET_TARGET_NAME;
                        target.header.size = (uint)Marshal.SizeOf(typeof(TARGET_DEVICE_NAME));
                        target.header.adapterId = path.targetAdapter;
                        target.header.id = path.targetId;

                        if (GetSourceName(ref source) != 0 || GetTargetName(ref target) != 0) { continue; }
                        MonitorPath monitor = new MonitorPath();
                        monitor.device = source.viewGdiDeviceName;
                        monitor.name = target.monitorFriendlyDeviceName;
                        monitor.connection = Connection(target.outputTechnology, target.connectorInstance);
                        monitor.id = target.monitorDevicePath;
                        list.Add(monitor);
                    }
                    return list;
                }
                finally
                {
                    Marshal.FreeHGlobal(paths);
                    Marshal.FreeHGlobal(modes);
                }
            }
            return list;
        }

        public static ScreenInfo[] GetScreens()
        {
            List<ScreenInfo> screens = new List<ScreenInfo>();
            List<MonitorPath> monitors = GetMonitorPaths();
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

                List<string> names = new List<string>();
                List<string> connections = new List<string>();
                List<string> ids = new List<string>();
                foreach (MonitorPath path in monitors)
                {
                    if (path.device != info.szDevice) { continue; }
                    names.Add(path.name);
                    connections.Add(path.connection);
                    ids.Add(path.id);
                }
                screen.edidName = string.Join(" + ", names.ToArray());
                screen.connection = string.Join(" + ", connections.ToArray());
                screen.monitorId = string.Join(" + ", ids.ToArray());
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

        // Windows lets a normal program read whether another one is elevated, except for some
        // elevated or system ones.
        private static string ReadElevation(int pid)
        {
            if (pid == 0) { return "no se pudo leer"; }
            IntPtr process = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid);
            if (process == IntPtr.Zero) { return "no se pudo leer"; }
            try
            {
                IntPtr token;
                if (!OpenProcessToken(process, TOKEN_QUERY, out token)) { return "no se pudo leer"; }
                try
                {
                    int elevated, returned;
                    if (!GetTokenInformation(token, TOKEN_ELEVATION, out elevated, 4, out returned)) { return "no se pudo leer"; }
                    return elevated != 0 ? "sí" : "no";
                }
                finally { CloseHandle(token); }
            }
            finally { CloseHandle(process); }
        }

        // EnumWindows goes from the top of the Z order to the bottom.
        public static WindowInfo[] GetWindows()
        {
            List<WindowInfo> windows = new List<WindowInfo>();
            Dictionary<int, string> elevation = new Dictionary<int, string>();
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

                string elevated;
                if (!elevation.TryGetValue(pid, out elevated))
                {
                    elevated = ReadElevation(pid);
                    elevation[pid] = elevated;
                }
                window.elevated = elevated;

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

# Window classes of Zoom 7 on Windows, as seen in the first readings.
$zoomClass = @{
    Panel   = 'ZPlistPopupContainerWndClass'
    Meeting = 'ConfMultiTabContentWndClass'
    Menu    = 'WCN_ModelessWnd'
    Toolbar = 'ZPToolBarParentWndClass'
    Home    = 'ZPPTMainFrmWndClassEx'
}

# Texts of Zoom in Spanish. Only the review in resumen.txt uses them; the readings keep everything.
$zoomText = @{
    VideoOn  = 'Vídeo activado'
    VideoOff = 'Vídeo desactivado'
    # Only the row of a participant has this button; headers and the waiting room do not.
    More     = 'Más opciones para '
    # The own row says "(Anfitrión, yo)", or "(yo)" without a role.
    Own      = '[(,] ?yo\)'
}

$moments = @{
    1 = 'el panel de participantes separado'
    2 = 'el menú "Más" de un participante abierto'
    3 = 'alguien ya destacado'
}

# The steps of -Guia. Expect says what the reading must show; anything else is a warning.
$guide = [ordered]@{
    A = @{
        Moment = 1
        Title  = 'Todo como en una reunión real'
        Expect = @('FourScreens', 'Panel', 'JwMedia', 'TwoMeetingWindows', 'OwnVideoOn', 'NoMenu')
        Lines  = @(
            'Esta laptop en la reunión como anfitrión, con "Usar monitores duales" activado.'
            'La ventana multimedia de JW Library mostrando una imagen en las teles.'
            'La segunda ventana de Zoom también en las teles.'
            'El panel de participantes separado ("Separar"), donde no toque las teles ni el timer.'
            'La cámara de OBS encendida en Zoom. Ningún menú abierto.'
        )
    }
    B = @{
        Moment = 2
        Title  = 'Menú de esta laptop desde el panel'
        Expect = @('MenuFromPanel', 'OwnVideoOn')
        Lines  = @(
            'Nadie destacado. La cámara de OBS encendida en Zoom.'
            'Durante la cuenta regresiva, en el panel de participantes, abre "Más" en la fila de esta laptop.'
        )
    }
    C = @{
        Moment = 2
        Title  = 'Menú de otro participante desde el panel'
        Expect = @('MenuFromPanel', 'OwnVideoOn')
        Lines  = @(
            'Nadie destacado. Otro participante con la cámara encendida; mejor si no es coanfitrión.'
            'Durante la cuenta regresiva, en el panel de participantes, abre "Más" en la fila de ese participante.'
        )
    }
    D = @{
        Moment = 2
        Title  = 'Menú de otro participante con esta laptop destacada'
        Expect = @('MenuFromPanel', 'OwnVideoOn')
        Lines  = @(
            'Destaca a esta laptop ("Destacar para todos").'
            'Durante la cuenta regresiva, en el panel, abre "Más" en la fila de otro participante con la cámara encendida.'
        )
    }
    E = @{
        Moment  = 3
        Title   = 'Dos destacados'
        Expect  = @('OwnVideoOn', 'NoMenu')
        RawView = $true
        Lines   = @(
            'Esta laptop y otro participante con cámara destacados a la vez (usa "Añadir destacado").'
            'Ningún menú abierto. Esta lectura usa la vista completa y tarda un poco más.'
        )
    }
    F = @{
        Moment = 1
        Title  = 'Muchos participantes con el panel pequeño'
        Expect = @('FourScreens', 'Panel', 'NoMenu')
        Lines  = @(
            'Solo sirve si hay más participantes de los que caben en el panel (unos 6).'
            'Deja el panel de participantes pequeño, sin hacerlo más alto. Ningún menú abierto.'
        )
    }
    G = @{
        Moment = 1
        Title  = 'Apagar y encender el extensor HDMI'
        Expect = @('FourScreens')
        Lines  = @(
            'Las 4 pantallas conectadas y funcionando, como siempre.'
            'Primero se leen las pantallas así. Después se pide apagar y encender el extensor.'
        )
        Before = @(
            'Apaga el extensor HDMI y espera 10 segundos.'
            'Enciéndelo y espera a que las teles vuelvan a mostrar imagen.'
        )
    }
}

function Add-Problem([string]$Text) {
    $problems.Add($Text)
    Write-Host "  Aviso: $Text" -ForegroundColor Yellow
}

function Save-Text([string]$Folder, [string]$Name, [string]$Text) {
    [System.IO.File]::WriteAllText((Join-Path $Folder $Name), $Text, $utf8)
}

function Save-Json([string]$Folder, [string]$Name, [object[]]$Items) {
    # -InputObject keeps the brackets even when there is only one item.
    Save-Text $Folder $Name (ConvertTo-Json -InputObject $Items -Depth 4)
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

# A note turned into something that can go in a folder name.
function Get-Slug([string]$Text) {
    $clean = ($Text -replace '[\\/:*?"<>|\x00-\x1f]', '') -replace '\s+', '-'
    if ($clean.Length -gt 40) { $clean = $clean.Substring(0, 40) }
    return $clean.Trim([char[]]'-. ')
}

# The elements of one type in a tree, with their name and whether they are enabled.
function Get-Element([string]$Text, [string]$Type) {
    $pattern = '^\s*\[' + $Type + '\] name="(?<name>[^"]*)".*? enabled=(?<enabled>yes|no)'
    foreach ($line in ($Text -split "`r?`n")) {
        $found = [regex]::Match($line, $pattern)
        if ($found.Success) {
            [pscustomobject]@{ Name = $found.Groups['name'].Value; Enabled = $found.Groups['enabled'].Value -eq 'yes' }
        }
    }
}

# The rows of the panel's list. Headers like "Unido (3)" and people in the waiting room are rows
# too, so a participant is a row that has its own "Más opciones para" button.
function Get-PanelRow([string]$Text) {
    $rows = New-Object System.Collections.Generic.List[object]
    $more = '\[SplitButton\] name="' + [regex]::Escape($zoomText.More)
    $current = $null
    $indent = -1
    foreach ($line in ($Text -split "`r?`n")) {
        $depth = $line.Length - $line.TrimStart().Length
        if ($current -and $depth -le $indent) {
            $rows.Add($current)
            $current = $null
        }
        $found = [regex]::Match($line, '^\s*\[ListItem\] name="(?<name>[^"]*)"')
        if ($found.Success) {
            $current = [pscustomobject]@{ Name = $found.Groups['name'].Value; Participant = $false }
            $indent = $depth
        } elseif ($current -and ($line -match $more)) {
            $current.Participant = $true
        }
    }
    if ($current) { $rows.Add($current) }
    return $rows
}

function Get-AllWindow {
    $list = [ControlAv.Native]::GetWindows()
    foreach ($window in $list) {
        $window.process = Get-ProcessNameById $window.GetPid()
        $window.hostedProcess = Get-ProcessNameById $window.GetHostedPid()
    }
    return $list
}

function Test-ZoomWindow([object]$Window) {
    return $Window.process -match $ProcesoZoom -and -not $Window.cloaked -and -not $Window.minimized -and
        $Window.width -gt 0 -and $Window.height -gt 0
}

# The start window of Zoom (calendar and chats) is not part of the meeting.
function Get-ZoomWindow([object[]]$All) {
    return @($All | Where-Object { (Test-ZoomWindow $_) -and ($IncluirInicioZoom -or $_.className -ne $zoomClass.Home) })
}

# One line per thing found, for resumen.txt. What the reading should show and does not becomes a warning.
function Get-Review {
    param([object[]]$Screens, [object[]]$Windows, [object[]]$Trees, [string[]]$Expect, [object[]]$Reference)
    $lines = New-Object System.Collections.Generic.List[string]

    foreach ($screen in $Screens) {
        $name = if ($screen.edidName) { $screen.edidName } else { $screen.monitorName }
        $primary = if ($screen.primary) { ', principal' } else { '' }
        $connection = if ($screen.connection) { $screen.connection } else { 'no se pudo leer' }
        $lines.Add("Pantalla $($screen.device): $($screen.width)x$($screen.height) en ($($screen.x), $($screen.y)), escala $($screen.scalePercent) %$primary. Monitor ""$name"", conexión $connection")
    }
    if ($Expect -contains 'FourScreens' -and $Screens.Count -ne 4) {
        Add-Problem "Se esperaban 4 pantallas y hay $($Screens.Count)."
    }

    # Compares with the screens read before switching the HDMI extender off and on.
    if ($Reference) {
        $same = $true
        foreach ($before in $Reference) {
            if (-not $before.monitorId) {
                $same = $false
                $lines.Add("No se pudo leer el identificador de $($before.device) antes de apagar el extensor")
                continue
            }
            $now = @($Screens | Where-Object { $_.monitorId -eq $before.monitorId })
            if ($now.Count -eq 0) {
                $same = $false
                Add-Problem "La pantalla que era $($before.device) ($($before.width)x$($before.height) en ($($before.x), $($before.y))) ya no aparece con el mismo identificador."
            } elseif ($now[0].device -ne $before.device -or $now[0].x -ne $before.x -or $now[0].y -ne $before.y) {
                $same = $false
                $lines.Add("La pantalla que era $($before.device) en ($($before.x), $($before.y)) conserva su identificador, pero ahora es $($now[0].device) en ($($now[0].x), $($now[0].y))")
            }
        }
        if ($Reference.Count -ne $Screens.Count) {
            $same = $false
            Add-Problem "Antes de apagar el extensor había $($Reference.Count) pantallas y ahora hay $($Screens.Count)."
        }
        if ($same) { $lines.Add('Pantallas: iguales que antes de apagar el extensor, con los mismos identificadores') }
    }

    $meetings = @($Windows | Where-Object { $_.className -eq $zoomClass.Meeting -and -not $_.cloaked })
    foreach ($meeting in $meetings) {
        $owns = @($Windows | Where-Object { $_.className -eq $zoomClass.Toolbar -and $_.owner -eq $meeting.handle }).Count -gt 0
        $kind = if ($owns) { 'principal: es dueña de la barra de herramientas' } else { 'no es dueña de la barra de herramientas (¿segunda ventana?)' }
        $lines.Add("Ventana de reunión de Zoom $($meeting.handle) en $($meeting.screen), $kind")
    }
    if ($meetings.Count -eq 0) { $lines.Add('Ventanas de reunión de Zoom: ninguna') }
    if ($Expect -contains 'TwoMeetingWindows' -and $meetings.Count -lt 2) {
        Add-Problem "Hay $($meetings.Count) ventana(s) de reunión de Zoom y se esperaban 2. Activa ""Usar monitores duales"" y repite."
    }

    $panels = @($Trees | Where-Object { $_.Window.className -eq $zoomClass.Panel })
    if ($panels.Count -eq 0) {
        $lines.Add('Panel de participantes: no está separado')
        if ($Expect -contains 'Panel' -or $Expect -contains 'MenuFromPanel') {
            Add-Problem 'El panel de participantes no está separado. Sepáralo con "Separar" y repite.'
        }
    }
    foreach ($panel in $panels) {
        $all = @(Get-PanelRow $panel.Text)
        $rows = @($all | Where-Object { $_.Participant })
        $others = $all.Count - $rows.Count
        $total = if ($panel.Window.title -match '\((\d+)\)') { [int]$Matches[1] } else { -1 }
        $totalText = if ($total -ge 0) { "$total" } else { '?' }
        $withVideo = @($rows | Where-Object { $_.Name -like "*$($zoomText.VideoOn)*" }).Count
        $lines.Add("Panel de participantes en $($panel.Window.screen): $($rows.Count) participantes leídos de $totalText, $withVideo con la cámara encendida. Otras filas (encabezados o sala de espera): $others")
        if ($total -gt $rows.Count) {
            Add-Problem "El panel dice $total participantes y solo se leyeron $($rows.Count) filas: las que no caben en el panel no aparecen."
        }

        $own = @($rows | Where-Object { $_.Name -match $zoomText.Own })
        $camera = 'no se reconoce'
        if ($own.Count -ne 1) { $camera = 'no se encontró la fila con "yo"' }
        elseif ($own[0].Name -like "*$($zoomText.VideoOn)*") { $camera = 'encendida' }
        elseif ($own[0].Name -like "*$($zoomText.VideoOff)*") { $camera = 'apagada' }
        $lines.Add("Cámara de esta laptop (fila con ""yo""): $camera")
        if ($Expect -contains 'OwnVideoOn' -and $camera -ne 'encendida') {
            Add-Problem "La cámara de esta laptop (OBS) no está encendida en Zoom: $camera. Enciéndela y repite."
        }
    }

    # A menu is its own window; its owner says where it was opened.
    $fromPanel = $false
    $menus = @($Trees | Where-Object { $_.Window.className -eq $zoomClass.Menu })
    foreach ($menu in $menus) {
        $owner = @($Windows | Where-Object { $_.handle -eq $menu.Window.owner })
        $from = 'una ventana que no se encontró'
        if ($owner.Count -gt 0) {
            if ($owner[0].className -eq $zoomClass.Panel) { $from = 'el panel de participantes'; $fromPanel = $true }
            elseif ($owner[0].className -eq $zoomClass.Meeting) { $from = 'la ventana de la reunión' }
            else { $from = "otra ventana ($($owner[0].className))" }
        }
        $options = @(Get-Element $menu.Text 'MenuItem' | Where-Object { $_.Enabled } | ForEach-Object { $_.Name })
        $lines.Add("Menú abierto desde $from. Opciones: $($options -join ' | ')")
    }
    if ($menus.Count -eq 0) { $lines.Add('Menús de Zoom abiertos: ninguno') }
    if ($Expect -contains 'MenuFromPanel' -and -not $fromPanel) {
        Add-Problem 'No hay un menú abierto desde el panel de participantes. Ábrelo con el botón "Más" de la fila, dentro del panel, y repite.'
    }
    if ($Expect -contains 'NoMenu' -and $menus.Count -gt 0) {
        Add-Problem 'Hay un menú de Zoom abierto. Ciérralo y repite.'
    }

    $jw = @($Windows | Where-Object { -not $_.cloaked -and ($_.process -match 'JWLibrary' -or $_.hostedProcess -match 'JWLibrary') })
    $jwText = @($jw | ForEach-Object {
        $onTop = if ($_.topmost) { ', siempre encima' } else { '' }
        "$($_.className) en $($_.screen)$onTop"
    }) -join '; '
    $lines.Add("JW Library: $($jw.Count) ventana(s). $jwText")
    if ($Expect -contains 'JwMedia' -and $jw.Count -lt 2) {
        Add-Problem 'Solo hay una ventana de JW Library. Abre la ventana multimedia con una imagen en las teles y repite.'
    }

    $top = @($Windows | Where-Object { $_.topmost -and -not $_.cloaked -and $_.width -gt 0 -and $_.className -notlike 'Shell_*TrayWnd' })
    $topText = if ($top.Count -eq 0) { 'ninguna' } else { @($top | ForEach-Object { "$($_.process) ($($_.className)) en $($_.screen)" }) -join '; ' }
    $lines.Add("Ventanas ""siempre encima"": $topText")

    $visible = @($Windows | Where-Object { -not $_.cloaked -and $_.width -gt 0 -and $_.height -gt 0 })
    $elevated = @($visible | Where-Object { $_.elevated -ne 'no' } | ForEach-Object { "$($_.process): $($_.elevated)" } | Sort-Object -Unique)
    $elevatedText = if ($elevated.Count -eq 0) { 'ninguno' } else { $elevated -join '; ' }
    $lines.Add("Programas como administrador, o sin poder saberlo: $elevatedText")

    return $lines
}

# One reading, saved in its own folder. Returns how many warnings it had.
function Invoke-Reading {
    param(
        [int]$Moment,
        [string]$Note = '',
        [bool]$RawView = $false,
        [string[]]$Expect = @(),
        [int]$Wait = $Espera,
        [object[]]$Reference = $null
    )
    $problems.Clear()
    if (-not $realPixels) {
        Add-Problem 'No se pudo activar la lectura en píxeles reales; las coordenadas pueden estar escaladas.'
    }

    $maskedNote = [ControlAv.Masker]::Mask($Note)
    $name = '{0:yyyyMMdd-HHmmss}_momento-{1}' -f (Get-Date), $Moment
    $slug = Get-Slug $maskedNote
    if ($slug) { $name = "${name}_$slug" }
    $folder = Join-Path $Salida $name
    $copy = 2
    while (Test-Path -LiteralPath $folder) {
        $folder = Join-Path $Salida "$name-$copy"
        $copy++
    }
    $null = New-Item -ItemType Directory -Path $folder -Force

    # Some programs only build their accessibility tree after the first request, so ask once and discard it.
    try {
        foreach ($window in (Get-ZoomWindow (Get-AllWindow))) {
            (New-Object ControlAv.UiaReader).Read($window.GetHwnd(), 4, 200, 2, $false)
        }
    } catch {
        Add-Problem "Falló la lectura previa de Zoom: $($_.Exception.Message)"
    }

    if ($Moment -eq 2) { Write-Host 'Abre el menú ahora y no toques nada hasta que el script diga "Listo".' }
    for ($left = $Wait; $left -gt 0; $left--) {
        Write-Host "`r  Leyendo en $left s...   " -NoNewline
        Start-Sleep -Seconds 1
    }
    Write-Host "`r  Leyendo. No toques nada...   "

    $screens = @()
    $windows = @()
    $takenAt = Get-Date

    try { $windows = @(Get-AllWindow) } catch { Add-Problem "No se pudieron leer las ventanas: $($_.Exception.Message)" }
    $zoomWindows = @(Get-ZoomWindow $windows)
    $skippedHome = 0
    if (-not $IncluirInicioZoom) {
        $skippedHome = @($windows | Where-Object { (Test-ZoomWindow $_) -and $_.className -eq $zoomClass.Home }).Count
    }

    # Top of the Z order first, so an open menu is read before anything can close it.
    $tree = New-Object System.Text.StringBuilder
    $trees = New-Object System.Collections.Generic.List[object]
    $menuItems = 0
    $totalNodes = 0
    foreach ($window in $zoomWindows) {
        [void]$tree.AppendLine(('=' * 100))
        [void]$tree.AppendLine("VENTANA title=`"$($window.title)`" class=`"$($window.className)`" handle=$($window.handle) screen=$($window.screen) topmost=$($window.topmost)")
        $reader = New-Object ControlAv.UiaReader
        try {
            $reader.Read($window.GetHwnd(), $Profundidad, $MaxNodos, $SegundosPorVentana, $RawView)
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
        $trees.Add([pscustomobject]@{ Window = $window; Text = $reader.Text })
    }

    try { $screens = @([ControlAv.Native]::GetScreens()) } catch { Add-Problem "No se pudieron leer las pantallas: $($_.Exception.Message)" }

    if ($zoomWindows.Count -eq 0) {
        Add-Problem 'No se encontró ninguna ventana de Zoom abierta.'
    } elseif ($Moment -eq 2 -and $menuItems -eq 0) {
        Add-Problem 'No se detectó ningún menú abierto. Es posible que se haya cerrado: repite el momento 2.'
    }
    $review = @(Get-Review -Screens $screens -Windows $windows -Trees $trees.ToArray() -Expect $Expect -Reference $Reference)

    Save-Json $folder 'pantallas.json' $screens
    Save-Json $folder 'ventanas.json' $windows
    Save-Text $folder 'zoom-uia.txt' $tree.ToString()

    $summary = New-Object System.Collections.Generic.List[string]
    $summary.Add("Momento ${Moment}: con $($moments[$Moment])")
    if ($maskedNote) { $summary.Add("Nota: $maskedNote") }
    $summary.Add("Fecha: $($takenAt.ToString('yyyy-MM-dd HH:mm:ss'))")
    try {
        $os = Get-ItemProperty 'HKLM:\SOFTWARE\Microsoft\Windows NT\CurrentVersion'
        $summary.Add("Windows: $($os.DisplayVersion), compilación $($os.CurrentBuild).$($os.UBR), idioma $((Get-UICulture).Name)")
    } catch { Add-Problem "No se pudo leer la versión de Windows: $($_.Exception.Message)" }
    $summary.Add("Script como administrador: $(if ($scriptIsAdmin) { 'sí' } else { 'no' })")
    try { $summary.Add("Zoom: $(Get-ProgramVersion 'Zoom')") } catch { Add-Problem "No se pudo leer la versión de Zoom: $($_.Exception.Message)" }
    try { $summary.Add("OBS: $(Get-ProgramVersion 'obs64')") } catch { Add-Problem "No se pudo leer la versión de OBS: $($_.Exception.Message)" }
    try {
        $packages = @(Get-AppxPackage -Name '*Watchtower*')
        if ($packages.Count -eq 0) { $summary.Add('JW Library: no se encontró el paquete de Microsoft Store') }
        foreach ($package in $packages) { $summary.Add("JW Library: $($package.Version) ($($package.PackageFamilyName))") }
    } catch { Add-Problem "No se pudo leer la versión de JW Library: $($_.Exception.Message)" }
    $summary.Add("Pantallas: $($screens.Count)")
    $summary.Add("Ventanas visibles: $($windows.Count)")
    $skipped = if ($skippedHome -gt 0) { '. Se omitió la ventana de inicio (Zoom Workplace)' } else { '' }
    $summary.Add("Ventanas de Zoom: $($zoomWindows.Count), con $totalNodes elementos ($menuItems de menú)$skipped")
    $summary.Add("Parámetros: Profundidad=$Profundidad MaxNodos=$MaxNodos SegundosPorVentana=$SegundosPorVentana VistaCompleta=$RawView IncluirInicioZoom=$([bool]$IncluirInicioZoom)")
    $summary.Add('')
    $summary.Add('Revisión:')
    foreach ($line in $review) { $summary.Add("  - $line") }
    $summary.Add('')
    if ($problems.Count -eq 0) {
        $summary.Add('Avisos: ninguno')
    } else {
        $summary.Add('Avisos:')
        foreach ($problem in $problems) { $summary.Add("  - $problem") }
    }
    Save-Text $folder 'resumen.txt' (($summary -join "`r`n") + "`r`n")

    Write-Host ''
    Write-Host 'Listo. Ya puedes usar Zoom.' -ForegroundColor Green
    foreach ($line in $review) { Write-Host "  $line" }
    if ($problems.Count -gt 0) { Write-Host "  Avisos: $($problems.Count). Están arriba y en resumen.txt." -ForegroundColor Yellow }
    Write-Host "  Resultados en: $folder"
    return $problems.Count
}

Write-Host ''
Write-Host 'Diagnóstico de Control AV. Solo lee, no cambia nada.' -ForegroundColor Cyan

# With "powershell -File", a list arrives as one string, so it is split here.
$steps = @()
if ($Guia) {
    $chosen = @($Pasos | ForEach-Object { $_ -split ',' } | ForEach-Object { $_.Trim().ToUpper() } | Where-Object { $_ })
    $unknown = @($chosen | Where-Object { -not $guide.Contains($_) })
    if ($unknown.Count -gt 0) {
        Write-Host "Pasos desconocidos: $($unknown -join ', '). Los pasos son: $(@($guide.Keys) -join ', ')." -ForegroundColor Red
        exit 1
    }
    $steps = @($guide.Keys | Where-Object { $chosen.Count -eq 0 -or $chosen -contains $_ })
} else {
    while ($Momento -notin 1, 2, 3) {
        Write-Host ''
        foreach ($number in 1, 2, 3) { Write-Host "  $number. Con $($moments[$number])" }
        $answer = Read-Host '¿Qué momento vas a registrar? (1, 2 o 3)'
        if ($answer -match '^\s*[123]\s*$') { $Momento = [int]$answer }
    }
}

Add-Type -AssemblyName UIAutomationClient, UIAutomationTypes, WindowsBase
if (-not ('ControlAv.Native' -as [type])) {
    Add-Type -TypeDefinition $source -ReferencedAssemblies @(
        [System.Windows.Automation.AutomationElement].Assembly.Location
        [System.Windows.Automation.ControlType].Assembly.Location
        [System.Windows.Rect].Assembly.Location
    )
} elseif (-not [ControlAv.WindowInfo].GetField('elevated')) {
    # A type cannot be replaced in the same session, so an older copy of the script left its own.
    Write-Host 'Esta ventana de PowerShell ya corrió una versión anterior del script. Ábrela de nuevo y vuelve a correrlo.' -ForegroundColor Red
    exit 1
}

$names = @($Ocultar | ForEach-Object { $_ -split ',' } | ForEach-Object { $_.Trim() } | Where-Object { $_ })
# Longest first: "Ana López" must be replaced before "Ana".
foreach ($name in ($names | Sort-Object -Property Length -Descending)) { [ControlAv.Masker]::AddName($name) }

if (-not $Salida) { $Salida = Join-Path $PSScriptRoot 'diagnostico' }
$Salida = $ExecutionContext.SessionState.Path.GetUnresolvedProviderPathFromPSPath($Salida)
$null = New-Item -ItemType Directory -Path $Salida -Force

$realPixels = [ControlAv.Native]::UseRealPixels()
$identity = [Security.Principal.WindowsIdentity]::GetCurrent()
$scriptIsAdmin = (New-Object Security.Principal.WindowsPrincipal($identity)).IsInRole([Security.Principal.WindowsBuiltInRole]::Administrator)

if (-not $Guia) {
    Write-Host ''
    Write-Host "Momento ${Momento}: deja Zoom con $($moments[$Momento])." -ForegroundColor Cyan
    $null = Invoke-Reading -Moment $Momento -Note $Nota -RawView ([bool]$VistaCompleta) -Expect @('FourScreens')
    Write-Host '  Los archivos pueden tener nombres de personas. Revísalos antes de compartirlos.'
    exit 0
}

Write-Host "Guía: pasos $($steps -join ', '). Cada lectura va en su propia carpeta dentro de $Salida"
foreach ($key in $steps) {
    $step = $guide[$key]
    Write-Host ''
    Write-Host "Paso ${key}: $($step.Title)" -ForegroundColor Cyan
    foreach ($line in $step.Lines) { Write-Host "  - $line" }
    $answer = Read-Host 'Presiona Enter cuando esté listo, o escribe "s" para saltar este paso'
    if ($answer -match '^\s*s') { continue }

    $note = "$key $($step.Title)"
    if ($Nota) { $note = "$Nota $note" }
    $wait = if ($step.Moment -eq 2) { [Math]::Max($Espera, 15) } else { $Espera }
    $raw = ([bool]$VistaCompleta) -or ([bool]$step.RawView)
    do {
        $reference = $null
        if ($step.Before) {
            $reference = @([ControlAv.Native]::GetScreens())
            Write-Host "  Se leyeron $($reference.Count) pantallas."
            foreach ($line in $step.Before) { Write-Host "  - $line" }
            $null = Read-Host 'Presiona Enter cuando esté listo'
        }
        $count = @(Invoke-Reading -Moment $step.Moment -Note $note -RawView $raw -Expect $step.Expect -Wait $wait -Reference $reference)[-1]
        if ($count -eq 0) { break }
        $again = Read-Host '¿Repetir este paso? (s/n)'
    } while ($again -match '^\s*s')
}

Write-Host ''
Write-Host "Guía terminada. Resultados en: $Salida" -ForegroundColor Green
Write-Host 'Los archivos pueden tener nombres de personas. Revísalos antes de compartirlos.'
