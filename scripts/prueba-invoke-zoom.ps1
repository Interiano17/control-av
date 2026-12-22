<#
.SYNOPSIS
    Prueba para Control AV: ¿Zoom acepta "Invoke" de UI Automation en el menú de un participante?

.DESCRIPTION
    Para Windows PowerShell 5.1. No hay que instalar nada.

    Responde lo que falta saber antes de que la app destaque en Zoom (Fase 4, parte 4):
      1. Si "Invoke" en el botón "Más opciones para <nombre>" del panel de participantes abre su menú,
         sin mover el ratón ni quitarle el foco a la ventana que lo tiene.
      2. Cómo se puede elegir "Destacar para todos" (o "Reemplazar destacado"). En la primera prueba, "Invoke"
         justo al abrirse el menú dio "No se puede realizar la operación". Se prueban, en orden, hasta que
         una funcione:
           a. "Invoke", después de esperar un momento (-Espera, 500 ms).
           b. Darle el foco a la opción y luego "Invoke".
           c. La "acción por defecto" de MSAA, la interfaz de accesibilidad anterior a UI Automation.
           d. Solo si lo aceptas al empezar: un clic del ratón en la opción. Antes se comprueba que en ese
              punto esté esa opción, dentro del menú y en la pantalla del panel. El ratón vuelve a su lugar.
         Cada forma se comprueba abriendo otra vez el menú: "Quitar destacado" debe aparecer o desaparecer.
         Así lo comprobará la app.
      3. Cómo cerrar el menú sin elegir nada: con otro "Invoke" en el botón, contrayéndolo, o pidiéndole a
         la ventana del menú que se cierre.
      4. Al final, si quieres, quita el destacado con la forma que funcionó, para dejar la reunión como estaba.

    Antes de cada cosa que cambia algo en Zoom, el script pregunta. Con un menú abierto nunca pregunta
    nada: el menú se queda con el foco, y hacer clic en esta ventana para responder lo cerraría. Solo elige opciones del menú con uno
    de estos textos exactos: "Destacar para todos", "Reemplazar destacado" y "Quitar destacado". Nunca
    elige otra; por ejemplo, "Quitar" sacaría a la persona de la reunión.

    Antes de empezar:
      - Una reunión de prueba abierta, con esta laptop como anfitrión.
      - El panel de participantes separado ("Separar"), visible y sin el menú de nadie abierto.
      - La persona que vas a destacar con la cámara encendida: Zoom no destaca a alguien con la cámara
        apagada. Puede ser esta misma laptop, con la cámara de OBS.

    Lo que pasa queda en un archivo dentro de la carpeta "diagnostico", junto a este script. Ese archivo
    tiene los nombres de los participantes: no lo subas al repositorio.

.PARAMETER Participante
    Nombre exacto de la persona, como lo muestra Zoom. Si se deja vacío, el script muestra la lista y
    pregunta.

.PARAMETER Espera
    Milisegundos que se espera con el menú abierto antes de elegir una opción.

.PARAMETER Salida
    Carpeta del registro.

.EXAMPLE
    powershell -ExecutionPolicy Bypass -File .\prueba-invoke-zoom.ps1
#>
[CmdletBinding()]
param(
    [string]$Participante = '',
    [string]$ProcesoZoom = '^Zoom$',
    [string]$ClasePanel = 'ZPlistPopupContainerWndClass',
    [string]$ClaseMenu = 'WCN_ModelessWnd',
    [string]$TextoMenu = 'Más opciones para',
    [string]$MarcaPropia = 'yo',
    [string]$VideoActivado = 'Vídeo activado',
    [string]$Destacar = 'Destacar para todos',
    [string]$Reemplazar = 'Reemplazar destacado',
    [string]$QuitarDestacado = 'Quitar destacado',
    [ValidateRange(1, 30)][int]$Segundos = 5,
    [ValidateRange(0, 5000)][int]$Espera = 500,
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

namespace ControlAvInvoke
{
    public class TopWindow
    {
        public IntPtr Handle;
        public IntPtr Owner;
        public int Pid;
        public string ClassName;
        public bool Visible;
    }

    public class Row
    {
        public string Name = "";
        public string Said = "";
        public bool Me;
        public bool CanInvoke;
        public bool CanExpand;
        public AutomationElement Button;
    }

    public class Item
    {
        public string Name = "";
        public bool Enabled;
        public bool CanInvoke;
        public AutomationElement Element;
    }

    public class Outcome
    {
        public bool Answered;
        public string Error = "";
        public string Note = "";
        public long Milliseconds;
    }

    public static class Native
    {
        private delegate bool EnumWindowsProc(IntPtr hwnd, IntPtr lParam);

        [StructLayout(LayoutKind.Sequential)]
        private struct POINT { public int X; public int Y; }

        [StructLayout(LayoutKind.Sequential)]
        private struct RECT { public int Left; public int Top; public int Right; public int Bottom; }

        [StructLayout(LayoutKind.Sequential)]
        private struct MOUSEINPUT
        {
            public int Dx;
            public int Dy;
            public uint MouseData;
            public uint Flags;
            public uint Time;
            public IntPtr Extra;
        }

        [StructLayout(LayoutKind.Sequential)]
        private struct INPUT
        {
            public uint Type;
            public MOUSEINPUT Mouse;
        }

        [DllImport("user32.dll")] private static extern bool EnumWindows(EnumWindowsProc proc, IntPtr lParam);
        [DllImport("user32.dll", CharSet = CharSet.Unicode)] private static extern int GetWindowText(IntPtr hwnd, StringBuilder text, int max);
        [DllImport("user32.dll", CharSet = CharSet.Unicode)] private static extern int GetClassName(IntPtr hwnd, StringBuilder text, int max);
        [DllImport("user32.dll")] private static extern uint GetWindowThreadProcessId(IntPtr hwnd, out int pid);
        [DllImport("user32.dll")] private static extern IntPtr GetWindow(IntPtr hwnd, uint command);
        [DllImport("user32.dll")] private static extern bool IsWindowVisible(IntPtr hwnd);
        [DllImport("user32.dll")] public static extern bool IsWindow(IntPtr hwnd);
        [DllImport("user32.dll")] private static extern bool GetCursorPos(out POINT point);
        [DllImport("user32.dll")] private static extern IntPtr GetForegroundWindow();
        [DllImport("user32.dll")] private static extern bool GetWindowRect(IntPtr hwnd, out RECT rect);
        [DllImport("user32.dll")] private static extern IntPtr WindowFromPoint(POINT point);
        [DllImport("user32.dll")] private static extern IntPtr GetAncestor(IntPtr hwnd, uint flags);
        [DllImport("user32.dll")] private static extern IntPtr MonitorFromPoint(POINT point, uint flags);
        [DllImport("user32.dll")] private static extern IntPtr MonitorFromWindow(IntPtr hwnd, uint flags);
        [DllImport("user32.dll")] private static extern bool SetCursorPos(int x, int y);
        [DllImport("user32.dll", SetLastError = true)] private static extern uint SendInput(uint count, INPUT[] inputs, int size);
        [DllImport("user32.dll")] private static extern bool SetProcessDPIAware();
        [DllImport("user32.dll")] private static extern bool SetProcessDpiAwarenessContext(IntPtr context);
        [DllImport("user32.dll")]
        private static extern IntPtr SendMessageTimeout(IntPtr hwnd, uint message, IntPtr wParam, IntPtr lParam, uint flags, uint timeout, out IntPtr result);

        private const uint GW_OWNER = 4;
        private const uint GA_ROOT = 2;
        private const uint MONITOR_DEFAULTTONULL = 0;
        private const uint MONITOR_DEFAULTTONEAREST = 2;
        private const uint INPUT_MOUSE = 0;
        private const uint MOUSEEVENTF_LEFTDOWN = 0x0002;
        private const uint MOUSEEVENTF_LEFTUP = 0x0004;
        private const uint WM_CLOSE = 0x0010;
        private const uint SMTO_ABORTIFHUNG = 0x0002;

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

        // UI Automation gives positions in real pixels: without this, with the screen scaled, the
        // mouse would go somewhere else.
        public static string BeDpiAware()
        {
            try
            {
                if (SetProcessDpiAwarenessContext(new IntPtr(-4))) { return "por monitor"; }
            }
            catch (EntryPointNotFoundException) { }
            return SetProcessDPIAware() ? "de sistema" : "ya estaba fijada";
        }

        // A click may only land on the menu, on the screen of the panel, with nothing covering it.
        public static void CheckClickPoint(IntPtr menu, IntPtr panel, int x, int y)
        {
            RECT area;
            if (!GetWindowRect(menu, out area)) { throw new InvalidOperationException("no se pudo leer dónde está el menú"); }
            if (x < area.Left || x >= area.Right || y < area.Top || y >= area.Bottom)
            {
                throw new InvalidOperationException("el punto " + x + "," + y + " queda fuera del menú");
            }
            POINT point = new POINT();
            point.X = x;
            point.Y = y;
            IntPtr screen = MonitorFromPoint(point, MONITOR_DEFAULTTONULL);
            if (screen == IntPtr.Zero || screen != MonitorFromWindow(panel, MONITOR_DEFAULTTONEAREST))
            {
                throw new InvalidOperationException("el punto " + x + "," + y + " no está en la pantalla del panel");
            }
            IntPtr under = WindowFromPoint(point);
            if (under == IntPtr.Zero || GetAncestor(under, GA_ROOT) != menu)
            {
                throw new InvalidOperationException("en el punto " + x + "," + y + " hay otra ventana encima del menú");
            }
        }

        // Moves the mouse to the point, clicks, and puts the mouse back where it was.
        public static void ClickAt(int x, int y)
        {
            POINT before;
            bool known = GetCursorPos(out before);
            if (!SetCursorPos(x, y)) { throw new InvalidOperationException("Windows no dejó mover el ratón"); }
            try
            {
                Thread.Sleep(60);
                POINT now;
                GetCursorPos(out now);
                if (now.X != x || now.Y != y)
                {
                    throw new InvalidOperationException("el ratón quedó en " + now.X + "," + now.Y + " y no en " + x + "," + y + "; no se hizo clic");
                }
                INPUT[] inputs = new INPUT[2];
                inputs[0].Type = INPUT_MOUSE;
                inputs[0].Mouse.Flags = MOUSEEVENTF_LEFTDOWN;
                inputs[1].Type = INPUT_MOUSE;
                inputs[1].Mouse.Flags = MOUSEEVENTF_LEFTUP;
                if (SendInput(2, inputs, Marshal.SizeOf(typeof(INPUT))) != 2)
                {
                    throw new InvalidOperationException("Windows no aceptó el clic (error " + Marshal.GetLastWin32Error() + ")");
                }
                Thread.Sleep(60);
            }
            finally
            {
                if (known) { SetCursorPos(before.X, before.Y); }
            }
        }

        // As closing it from its title bar, with a time limit so a frozen Zoom cannot block the script.
        public static bool Close(IntPtr hwnd)
        {
            IntPtr result;
            return SendMessageTimeout(hwnd, WM_CLOSE, IntPtr.Zero, IntPtr.Zero, SMTO_ABORTIFHUNG, 2000, out result) != IntPtr.Zero;
        }

        public static string Hex(IntPtr hwnd) { return "0x" + hwnd.ToInt64().ToString("X"); }
    }

    // Every call to Zoom runs on its own thread with a time limit, so a Zoom that does not answer
    // cannot hang the script, and an "Invoke" that waits for the menu to close is noticed.
    public static class Uia
    {
        private delegate void Work();

        private static Outcome Run(Work work, int seconds)
        {
            return Run(work, seconds, new Outcome());
        }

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

        private static bool Has(AutomationElement element, AutomationProperty property)
        {
            object value = element.GetCurrentPropertyValue(property);
            return value is bool && (bool)value;
        }

        private static AutomationElementCollection All(AutomationElement root, ControlType type)
        {
            return root.FindAll(TreeScope.Descendants, new PropertyCondition(AutomationElement.ControlTypeProperty, type));
        }

        // A participant is a row with its own button "<prefix> <name>". Headers and the waiting room have none.
        public static Outcome ReadRows(IntPtr panel, string prefix, string mark, int seconds, List<Row> rows)
        {
            return Run(delegate()
            {
                AutomationElement root = AutomationElement.FromHandle(panel);
                foreach (AutomationElement item in All(root, ControlType.ListItem))
                {
                    AutomationElement button = null;
                    string owner = "";
                    foreach (AutomationElement split in All(item, ControlType.SplitButton))
                    {
                        string name = split.Current.Name.Trim();
                        if (name.StartsWith(prefix + " ", StringComparison.Ordinal))
                        {
                            button = split;
                            owner = name.Substring(prefix.Length + 1).Trim();
                            break;
                        }
                    }
                    if (button == null) { continue; }
                    Row row = new Row();
                    row.Name = owner;
                    row.Said = item.Current.Name;
                    row.Button = button;
                    row.CanInvoke = Has(button, AutomationElement.IsInvokePatternAvailableProperty);
                    row.CanExpand = Has(button, AutomationElement.IsExpandCollapsePatternAvailableProperty);
                    bool first = true;
                    foreach (AutomationElement text in All(item, ControlType.Text))
                    {
                        string shown = text.Current.Name.Trim();
                        if (shown.Length == 0) { continue; }
                        if (first) { first = false; continue; }
                        foreach (string word in shown.Trim('(', ')').Split(','))
                        {
                            if (string.Equals(word.Trim(), mark, StringComparison.OrdinalIgnoreCase)) { row.Me = true; }
                        }
                    }
                    lock (rows) { rows.Add(row); }
                }
            }, seconds);
        }

        public static Outcome ReadItems(IntPtr menu, int seconds, List<Item> items)
        {
            return Run(delegate()
            {
                AutomationElement root = AutomationElement.FromHandle(menu);
                foreach (AutomationElement element in All(root, ControlType.MenuItem))
                {
                    Item item = new Item();
                    item.Name = element.Current.Name;
                    item.Enabled = element.Current.IsEnabled;
                    item.CanInvoke = Has(element, AutomationElement.IsInvokePatternAvailableProperty);
                    item.Element = element;
                    lock (items) { items.Add(item); }
                }
            }, seconds);
        }

        public static Outcome Invoke(AutomationElement element, int seconds)
        {
            return Run(delegate()
            {
                ((InvokePattern)element.GetCurrentPattern(InvokePattern.Pattern)).Invoke();
            }, seconds);
        }

        public static Outcome Expand(AutomationElement element, int seconds)
        {
            return Run(delegate()
            {
                ((ExpandCollapsePattern)element.GetCurrentPattern(ExpandCollapsePattern.Pattern)).Expand();
            }, seconds);
        }

        public static Outcome Collapse(AutomationElement element, int seconds)
        {
            return Run(delegate()
            {
                ((ExpandCollapsePattern)element.GetCurrentPattern(ExpandCollapsePattern.Pattern)).Collapse();
            }, seconds);
        }

        // The one option of the menu with exactly this text, and enabled.
        private static AutomationElement Option(AutomationElement menu, string text)
        {
            AutomationElement found = null;
            int count = 0;
            foreach (AutomationElement element in All(menu, ControlType.MenuItem))
            {
                if (string.Equals(element.Current.Name.Trim(), text, StringComparison.Ordinal)) { found = element; count++; }
            }
            if (count != 1) { throw new InvalidOperationException("hay " + count + " opciones «" + text + "» en el menú"); }
            if (!found.Current.IsEnabled) { throw new InvalidOperationException("«" + text + "» no está habilitada"); }
            return found;
        }

        // Way 1: Invoke on the option, read again just before.
        public static Outcome InvokeOption(IntPtr menu, string text, int seconds)
        {
            return Run(delegate()
            {
                AutomationElement option = Option(AutomationElement.FromHandle(menu), text);
                ((InvokePattern)option.GetCurrentPattern(InvokePattern.Pattern)).Invoke();
            }, seconds);
        }

        // Way 2: the option gets the focus, and then Invoke.
        public static Outcome FocusAndInvoke(IntPtr menu, string text, int seconds)
        {
            return Run(delegate()
            {
                AutomationElement option = Option(AutomationElement.FromHandle(menu), text);
                option.SetFocus();
                Thread.Sleep(150);
                ((InvokePattern)option.GetCurrentPattern(InvokePattern.Pattern)).Invoke();
            }, seconds);
        }

        private class Accessible
        {
            public IAccessible Parent;
            public object Child;
            public int State;
        }

        [DllImport("oleacc.dll")]
        private static extern int AccessibleObjectFromWindow(IntPtr hwnd, int objectId, ref Guid iid, [MarshalAs(UnmanagedType.Interface)] out object accessible);

        [DllImport("oleacc.dll")]
        private static extern int AccessibleChildren(IAccessible container, int start, int count, [In, Out] object[] children, out int obtained);

        private const int OBJID_CLIENT = -4;
        private const int ROLE_SYSTEM_MENUITEM = 12;
        private const int STATE_SYSTEM_UNAVAILABLE = 0x1;

        // Every menu item that MSAA shows, and the ones with exactly this text.
        private static void Walk(IAccessible container, string text, int depth, List<Accessible> found, List<string> seen)
        {
            if (depth > 12) { return; }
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
                int role = 0;
                int state = 0;
                try { name = owner.get_accName(id); } catch (Exception) { }
                try { role = Convert.ToInt32(owner.get_accRole(id)); } catch (Exception) { }
                try { state = Convert.ToInt32(owner.get_accState(id)); } catch (Exception) { }
                if (role == ROLE_SYSTEM_MENUITEM)
                {
                    seen.Add(name == null ? "(sin nombre)" : name.Trim());
                    if (name != null && string.Equals(name.Trim(), text, StringComparison.Ordinal))
                    {
                        Accessible match = new Accessible();
                        match.Parent = owner;
                        match.Child = id;
                        match.State = state;
                        found.Add(match);
                    }
                }
                if (inner != null) { Walk(inner, text, depth + 1, found, seen); }
            }
        }

        // Way 3: the "default action" of the older accessibility interface (MSAA).
        public static Outcome DefaultAction(IntPtr menu, string text, int seconds)
        {
            Outcome outcome = new Outcome();
            return Run(delegate()
            {
                Guid iid = new Guid("618736E0-3C3D-11CF-810C-00AA00389B71");
                object root;
                int result = AccessibleObjectFromWindow(menu, OBJID_CLIENT, ref iid, out root);
                IAccessible menuObject = root as IAccessible;
                if (result != 0 || menuObject == null)
                {
                    throw new InvalidOperationException("el menú no ofrece MSAA (0x" + result.ToString("X") + ")");
                }
                List<Accessible> found = new List<Accessible>();
                List<string> seen = new List<string>();
                Walk(menuObject, text, 0, found, seen);
                outcome.Note = "MSAA ve " + seen.Count + " opciones: «" + string.Join("», «", seen.ToArray()) + "»";
                if (found.Count != 1) { throw new InvalidOperationException("MSAA ve " + found.Count + " opciones «" + text + "»"); }
                if ((found[0].State & STATE_SYSTEM_UNAVAILABLE) != 0) { throw new InvalidOperationException("MSAA dice que «" + text + "» no está habilitada"); }
                string action = "";
                try { action = found[0].Parent.get_accDefaultAction(found[0].Child); } catch (Exception) { }
                outcome.Note += "; acción por defecto: «" + action + "»";
                found[0].Parent.accDoDefaultAction(found[0].Child);
            }, seconds, outcome);
        }

        // The menu item at a point of the screen, or null.
        private static AutomationElement MenuItemAt(int x, int y)
        {
            AutomationElement element = AutomationElement.FromPoint(new System.Windows.Point(x, y));
            TreeWalker walker = TreeWalker.ControlViewWalker;
            for (int depth = 0; element != null && depth < 6; depth++)
            {
                if (element.Current.ControlType == ControlType.MenuItem) { return element; }
                element = walker.GetParent(element);
            }
            return null;
        }

        // Way 4: a real click in the middle of the option, after checking what is under that point.
        public static Outcome Click(IntPtr menu, IntPtr panel, string text, int seconds)
        {
            Outcome outcome = new Outcome();
            return Run(delegate()
            {
                AutomationElement option = Option(AutomationElement.FromHandle(menu), text);
                System.Windows.Rect area = option.Current.BoundingRectangle;
                if (area.IsEmpty || area.Width < 4 || area.Height < 4)
                {
                    throw new InvalidOperationException("«" + text + "» no dice dónde está en la pantalla");
                }
                int x = (int)(area.Left + area.Width / 2);
                int y = (int)(area.Top + area.Height / 2);
                outcome.Note = "clic en " + x + "," + y;
                Native.CheckClickPoint(menu, panel, x, y);
                AutomationElement under = MenuItemAt(x, y);
                string name = under == null ? "" : under.Current.Name.Trim();
                if (!string.Equals(name, text, StringComparison.Ordinal))
                {
                    throw new InvalidOperationException("en " + x + "," + y + " está «" + name + "» y no «" + text + "»; no se hizo clic");
                }
                Native.ClickAt(x, y);
            }, seconds, outcome);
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
if (-not ('ControlAvInvoke.Uia' -as [type])) {
    Add-Type -TypeDefinition $source -ReferencedAssemblies @(
        [System.Windows.Automation.AutomationElement].Assembly.Location
        [System.Windows.Automation.ControlType].Assembly.Location
        [System.Windows.Rect].Assembly.Location
        $accessibility.Location
    )
}
# Before reading any position: UI Automation gives real pixels, and the click must use the same.
$dpi = [ControlAvInvoke.Native]::BeDpiAware()

if (-not $Salida) { $Salida = Join-Path $PSScriptRoot 'diagnostico' }
$Salida = $ExecutionContext.SessionState.Path.GetUnresolvedProviderPathFromPSPath($Salida)
$null = New-Item -ItemType Directory -Path $Salida -Force
$logFile = Join-Path $Salida ('{0:yyyyMMdd-HHmmss}_prueba-invoke-zoom.txt' -f (Get-Date))
$utf8 = New-Object System.Text.UTF8Encoding($false)
# The only options this script may choose. Anything else, like "Quitar", is never pressed.
$allowed = @($Destacar, $Reemplazar, $QuitarDestacado)
$script:results = New-Object System.Collections.Generic.List[string]
# How the menu opens: 'invoke', or 'expand' if only that works.
$script:openWith = 'invoke'
# The way of choosing an option that worked, if any.
$script:chooseWith = $null
$wayNames = @{
    'invoke' = "Invoke, después de esperar $Espera ms"
    'focus'  = 'darle el foco a la opción y luego Invoke'
    'msaa'   = 'la acción por defecto de MSAA'
    'click'  = 'un clic del ratón en la opción'
}

function Write-Log([string]$Text, [string]$Color = 'Gray') {
    $line = '{0:HH:mm:ss}  {1}' -f (Get-Date), $Text
    Write-Host $line -ForegroundColor $Color
    [System.IO.File]::AppendAllText($logFile, $line + "`r`n", $utf8)
}

# One line of the summary at the end.
function Add-Result([string]$Text) {
    $script:results.Add($Text)
    Write-Log "RESULTADO: $Text" Cyan
}

# Never called with a menu open: the menu has the focus, and clicking here to answer would close it.
function Read-Answer([string]$Question) {
    Write-Host '(Si no puedes escribir, haz clic en esta ventana: ahora no hay ningún menú abierto.)' -ForegroundColor DarkGray
    return Read-Host $Question
}

function Confirm-Step([string]$Question) {
    $answer = Read-Answer "$Question (S/N)"
    $yes = $answer -match '^\s*[sS]'
    Write-Log "Pregunta: $Question Respuesta: $(if ($yes) { 'sí' } else { 'no' })."
    return $yes
}

function Get-ZoomPids {
    return @(Get-Process | Where-Object { $_.ProcessName -match $ProcesoZoom } | ForEach-Object { $_.Id })
}

function Find-Panel {
    $pids = Get-ZoomPids
    $panels = @([ControlAvInvoke.Native]::List() | Where-Object {
        $_.Visible -and $_.ClassName -eq $ClasePanel -and $pids -contains $_.Pid
    })
    if ($panels.Count -ne 1) {
        Write-Log "Hay $($panels.Count) panel(es) de participantes separados y se necesita 1. Abre «Participantes» en Zoom y sepáralo con «Separar»." Red
        return [IntPtr]::Zero
    }
    $panel = $panels[0].Handle
    $screen = [System.Windows.Forms.Screen]::FromHandle($panel)
    Write-Log "Panel: «$([ControlAvInvoke.Native]::Title($panel))», $([ControlAvInvoke.Native]::Hex($panel)), en la pantalla $($screen.DeviceName)."
    return $panel
}

# Menus of Zoom whose owner is the panel.
function Find-Menu([IntPtr]$Panel) {
    $pids = Get-ZoomPids
    return @([ControlAvInvoke.Native]::List() | Where-Object {
        $_.Visible -and $_.ClassName -eq $ClaseMenu -and $_.Owner -eq $Panel -and $pids -contains $_.Pid
    } | ForEach-Object { $_.Handle })
}

# Waits until the menu is there (or gone). Returns its handle, or zero, and how long it took.
function Wait-Menu([IntPtr]$Panel, [bool]$Open, [int]$Milliseconds = 3000) {
    $clock = [System.Diagnostics.Stopwatch]::StartNew()
    while ($true) {
        $menus = @(Find-Menu $Panel)
        if ($Open -and $menus.Count -gt 0) { return @($menus[0], $clock.ElapsedMilliseconds) }
        if (-not $Open -and $menus.Count -eq 0) { return @([IntPtr]::Zero, $clock.ElapsedMilliseconds) }
        if ($clock.ElapsedMilliseconds -ge $Milliseconds) {
            return @($(if ($menus.Count -gt 0) { $menus[0] } else { [IntPtr]::Zero }), $clock.ElapsedMilliseconds)
        }
        Start-Sleep -Milliseconds 100
    }
}

function Write-Outcome([string]$What, $Outcome) {
    if ($Outcome.Note) { Write-Log "$What`: $($Outcome.Note)." }
    if ($Outcome.Answered -and -not $Outcome.Error) {
        Write-Log "$What regresó en $($Outcome.Milliseconds) ms."
    } else {
        Write-Log "$What falló o no regresó: $($Outcome.Error) ($($Outcome.Milliseconds) ms)." Red
    }
}

function Read-Rows([IntPtr]$Panel) {
    $rows = New-Object 'System.Collections.Generic.List[ControlAvInvoke.Row]'
    $outcome = [ControlAvInvoke.Uia]::ReadRows($Panel, $TextoMenu, $MarcaPropia, $Segundos, $rows)
    if (-not $outcome.Answered -or $outcome.Error) {
        Write-Outcome 'Leer el panel' $outcome
        return @()
    }
    return @($rows)
}

# The row of the person, read again: Zoom may have rebuilt the list.
function Find-Row([IntPtr]$Panel, [string]$Name) {
    $found = @(Read-Rows $Panel | Where-Object { $_.Name -ceq $Name })
    if ($found.Count -ne 1) {
        Write-Log "Se encontraron $($found.Count) filas de «$Name» en el panel, y se necesita 1." Red
        return $null
    }
    return $found[0]
}

function Read-Menu([IntPtr]$Menu) {
    $items = New-Object 'System.Collections.Generic.List[ControlAvInvoke.Item]'
    $outcome = [ControlAvInvoke.Uia]::ReadItems($Menu, $Segundos, $items)
    if (-not $outcome.Answered -or $outcome.Error) { Write-Outcome 'Leer el menú' $outcome }
    Write-Log "El menú tiene $($items.Count) opciones:"
    foreach ($item in $items) {
        $state = @()
        $state += $(if ($item.Enabled) { 'habilitada' } else { 'deshabilitada' })
        if (-not $item.CanInvoke) { $state += 'sin Invoke' }
        Write-Log "    «$($item.Name)» ($($state -join ', '))"
    }
    return @($items)
}

# Opens the menu of the person with Invoke. Returns the menu, or zero.
function Open-Menu([IntPtr]$Panel, [string]$Name, [string]$Why) {
    if (@(Find-Menu $Panel).Count -gt 0) {
        Write-Log 'Ya hay un menú abierto. Ciérralo a mano (Esc o un clic fuera) y vuelve a correr el script.' Red
        return [IntPtr]::Zero
    }
    $row = Find-Row $Panel $Name
    if (-not $row) { return [IntPtr]::Zero }
    $byInvoke = $script:openWith -eq 'invoke'
    if (($byInvoke -and -not $row.CanInvoke) -or (-not $byInvoke -and -not $row.CanExpand)) {
        Write-Log "El botón «$TextoMenu $Name» no ofrece $(if ($byInvoke) { 'Invoke' } else { 'ExpandCollapse' }) en UI Automation." Red
        return [IntPtr]::Zero
    }
    $cursor = [ControlAvInvoke.Native]::Cursor()
    $focus = [ControlAvInvoke.Native]::Foreground()
    $how = if ($byInvoke) { 'Invoke' } else { 'Expand' }
    Write-Log "Abrir el menú de «$Name» con $how ($Why). Ratón en $cursor; ventana con el foco: «$([ControlAvInvoke.Native]::Title($focus))»."
    if ($byInvoke) {
        Write-Outcome 'Invoke en el botón del menú' ([ControlAvInvoke.Uia]::Invoke($row.Button, $Segundos))
    } else {
        Write-Outcome 'Expand en el botón del menú' ([ControlAvInvoke.Uia]::Expand($row.Button, $Segundos))
    }
    $menu, $elapsed = Wait-Menu $Panel $true
    $cursorAfter = [ControlAvInvoke.Native]::Cursor()
    $focusAfter = [ControlAvInvoke.Native]::Foreground()
    if ($menu -eq [IntPtr]::Zero) {
        Write-Log "No apareció ningún menú en $elapsed ms." Red
    } else {
        Write-Log "Apareció el menú $([ControlAvInvoke.Native]::Hex($menu)) en $elapsed ms." Green
    }
    if ($cursorAfter -ne $cursor) { Write-Log "El ratón se movió: ahora está en $cursorAfter." Yellow }
    if ($focusAfter -ne $focus) {
        Write-Log "El foco cambió a «$([ControlAvInvoke.Native]::Title($focusAfter))» ($([ControlAvInvoke.Native]::Hex($focusAfter)))." Yellow
    }
    return $menu
}

# What the menu says: $true if the person is spotlighted, $false if not, $null if it offers neither.
function Get-Shown($Names) {
    if ($Names -ccontains $QuitarDestacado) { return $true }
    if (($Names -ccontains $Destacar) -or ($Names -ccontains $Reemplazar)) { return $false }
    return $null
}

# Opens the menu again, as the app will do, and reads whether the person is spotlighted.
# Leaves no menu open.
function Read-Spotlight([IntPtr]$Panel, [string]$Name, [string]$Why) {
    Start-Sleep -Milliseconds 800
    $menu = Open-Menu $Panel $Name $Why
    if ($menu -eq [IntPtr]::Zero) { return $null }
    Start-Sleep -Milliseconds $Espera
    $names = @(Read-Menu $menu | ForEach-Object { $_.Name.Trim() })
    Close-Menu $Panel $menu $Name
    return Get-Shown $names
}

# Chooses one option by its exact text in one way, and checks it by opening the menu again.
# Uses the menu given, or opens one. Returns 'done', 'failed' or 'stop', and leaves no menu open.
function Invoke-Way([IntPtr]$Panel, [IntPtr]$Menu, [string]$Name, [string]$Text, [bool]$Wanted, [string]$Way) {
    $label = $wayNames[$Way]
    if ($allowed -cnotcontains $Text) {
        Write-Log "El script no elige «$Text»." Red
        if ($Menu -ne [IntPtr]::Zero) { Close-Menu $Panel $Menu $Name }
        return 'stop'
    }
    if ($Menu -eq [IntPtr]::Zero) {
        Start-Sleep -Milliseconds 500
        $Menu = Open-Menu $Panel $Name "elegir con $label"
        if ($Menu -eq [IntPtr]::Zero) { return 'stop' }
    }
    Start-Sleep -Milliseconds $Espera
    $names = @(Read-Menu $Menu | ForEach-Object { $_.Name.Trim() })
    if ((Get-Shown $names) -eq $Wanted) {
        Add-Result "Antes de probar «$label», el menú ya muestra el cambio hecho."
        Close-Menu $Panel $Menu $Name
        return 'done'
    }
    if ($names -cnotcontains $Text) {
        Write-Log "El menú ya no ofrece «$Text»." Red
        Close-Menu $Panel $Menu $Name
        return 'stop'
    }
    Write-Log "Elegir «$Text» con $label."
    switch ($Way) {
        'invoke' { $outcome = [ControlAvInvoke.Uia]::InvokeOption($Menu, $Text, $Segundos) }
        'focus'  { $outcome = [ControlAvInvoke.Uia]::FocusAndInvoke($Menu, $Text, $Segundos) }
        'msaa'   { $outcome = [ControlAvInvoke.Uia]::DefaultAction($Menu, $Text, $Segundos) }
        'click'  { $outcome = [ControlAvInvoke.Uia]::Click($Menu, $Panel, $Text, $Segundos) }
    }
    Write-Outcome "Elegir «$Text» con $label" $outcome
    $refused = (-not $outcome.Answered) -or $outcome.Error
    $left, $elapsed = Wait-Menu $Panel $false 2000
    if ($left -eq [IntPtr]::Zero) {
        Write-Log "El menú se cerró solo en $elapsed ms." Green
    } else {
        Write-Log "El menú sigue abierto después de $elapsed ms." Yellow
        Close-Menu $Panel $left $Name
    }
    $now = Read-Spotlight $Panel $Name "comprobar «$label»"
    if ($null -eq $now) {
        Add-Result "Elegir «$Text» con $label`: no se pudo comprobar (el menú no se abrió o no ofrece las opciones de destacar)."
        return 'stop'
    }
    if ($now -eq $Wanted) {
        $extra = if ($refused) { ", aunque dio error ($($outcome.Error))" } else { '' }
        Add-Result "Elegir «$Text» con $label`: funciona$extra. Comprobado abriendo otra vez el menú («$QuitarDestacado» $(if ($now) { 'aparece' } else { 'ya no aparece' }))."
        return 'done'
    }
    $why = if ($refused) { "Zoom lo rechaza: $($outcome.Error)" } else { 'no dio error, pero Zoom no hizo el cambio' }
    Add-Result "Elegir «$Text» con $label`: NO funciona ($why)."
    return 'failed'
}

# Tries one way of closing the menu without choosing anything. Returns whether it closed.
function Test-Closing([IntPtr]$Panel, [IntPtr]$Menu, [string]$Name, [string]$Way, [switch]$Quiet) {
    switch ($Way) {
        'invoke' {
            $row = Find-Row $Panel $Name
            if (-not $row) { return $false }
            $label = 'otro Invoke en el botón del menú'
            $outcome = [ControlAvInvoke.Uia]::Invoke($row.Button, $Segundos)
        }
        'collapse' {
            $row = Find-Row $Panel $Name
            if (-not $row) { return $false }
            $label = 'contraer el botón del menú (ExpandCollapse)'
            if (-not $row.CanExpand) {
                Write-Log "El botón no ofrece ExpandCollapse: no se puede probar «$label»." Yellow
                return $false
            }
            $outcome = [ControlAvInvoke.Uia]::Collapse($row.Button, $Segundos)
        }
        'close' {
            $label = 'pedirle a la ventana del menú que se cierre (WM_CLOSE)'
            $outcome = New-Object ControlAvInvoke.Outcome
            $outcome.Answered = [ControlAvInvoke.Native]::Close($Menu)
            if (-not $outcome.Answered) { $outcome.Error = 'la ventana no respondió' }
        }
    }
    Write-Outcome "Cerrar: $label" $outcome
    $left, $elapsed = Wait-Menu $Panel $false 1500
    $closed = $left -eq [IntPtr]::Zero
    if ($Quiet) {
        Write-Log "Cerrar el menú con «$label»: $(if ($closed) { "se cerró ($elapsed ms)" } else { 'no lo cierra' })."
    } elseif ($closed) {
        Add-Result "Cerrar el menú con «$label»: funciona ($elapsed ms)."
    } else {
        Add-Result "Cerrar el menú con «$label»: no lo cierra."
    }
    return $closed
}

# Leaves no menu open: the window is asked to close first, as the app does by default, then the
# button is pressed again, and at the end the volunteer is asked. Step 3 tests each way on its own.
function Close-Menu([IntPtr]$Panel, [IntPtr]$Menu, [string]$Name) {
    foreach ($way in 'close', 'invoke') {
        if (@(Find-Menu $Panel).Count -eq 0) { return }
        $null = Test-Closing $Panel $Menu $Name $way -Quiet
    }
    if (@(Find-Menu $Panel).Count -gt 0) {
        $null = Read-Host 'El menú sigue abierto. Ciérralo con Esc, haz clic en esta ventana y presiona Enter'
    }
}

Add-Type -AssemblyName System.Windows.Forms

Write-Host ''
Write-Host 'Prueba de Invoke en el menú de un participante de Zoom.' -ForegroundColor Cyan
Write-Host "Registro: $logFile"
Write-Host ''
Write-Host 'Antes de empezar: reunión de prueba abierta, panel de participantes separado y sin menús abiertos,'
Write-Host 'y la persona que vas a destacar con la cámara encendida. No muevas el ratón mientras el script'
Write-Host 'trabaja: así se sabe si fue Zoom quien lo movió. Cuando pregunte algo, haz clic en esta ventana si'
Write-Host 'no puedes escribir; en ese momento nunca hay un menú abierto.'
Write-Host ''

Write-Log "Inicio de la prueba. Textos: «$TextoMenu», «$Destacar», «$Reemplazar», «$QuitarDestacado». Espera: $Espera ms. Escala de pantalla: $dpi."
try {
    $panel = Find-Panel
    if ($panel -eq [IntPtr]::Zero) { return }

    $rows = @(Read-Rows $panel)
    if ($rows.Count -eq 0) {
        Write-Log "No se encontró ningún participante con el botón «$TextoMenu …»." Red
        return
    }
    Write-Log "Participantes en el panel: $($rows.Count)."
    for ($i = 0; $i -lt $rows.Count; $i++) {
        $row = $rows[$i]
        $notes = @()
        if ($row.Me) { $notes += 'esta laptop' }
        if ($row.Said.Contains($VideoActivado)) { $notes += 'cámara encendida' }
        if (-not $row.CanInvoke) { $notes += 'su botón no ofrece Invoke' }
        Write-Log ("  {0}. {1}{2}" -f ($i + 1), $row.Name, $(if ($notes) { " (" + ($notes -join ', ') + ")" } else { '' }))
    }

    if (-not $Participante) {
        $answer = Read-Answer '¿A quién destacas? Escribe su número'
        $index = 0
        if (-not [int]::TryParse($answer.Trim(), [ref]$index) -or $index -lt 1 -or $index -gt $rows.Count) {
            Write-Log "«$answer» no es un número de la lista." Red
            return
        }
        $Participante = $rows[$index - 1].Name
    }
    Write-Log "Persona elegida: «$Participante»."

    # 1. Open the menu. Everything is asked first: once it is open, the menu has the focus.
    Write-Host ''
    Write-Host "Ahora se abre el menú de «$Participante» y, sin preguntar más, se elige una de estas opciones:"
    Write-Host "  - «$Destacar», si nadie está destacado;"
    Write-Host "  - «$Reemplazar», si ya hay alguien destacado: a esa persona se le quita el destacado;"
    Write-Host "  - «$QuitarDestacado», si «$Participante» ya está destacado."
    Write-Host 'Si el menú no ofrece ninguna, se cierra sin elegir nada.'
    Write-Host ''
    Write-Host 'Se prueban estas formas de elegir, una tras otra, hasta que una funcione. Cada una se comprueba'
    Write-Host 'abriendo otra vez el menú:'
    foreach ($way in 'invoke', 'focus', 'msaa', 'click') { Write-Host "  - $($wayNames[$way])" }
    Write-Host 'El clic solo si lo aceptas ahora: el ratón va un instante a la opción y vuelve a su lugar. Antes'
    Write-Host 'se comprueba que en ese punto esté esa opción, dentro del menú y en la pantalla del panel.'
    $withClick = Confirm-Step '¿Probar también el clic del ratón, si las otras formas no funcionan?'
    if (-not (Confirm-Step "¿Abrir el menú de «$Participante» y elegir la opción que toque?")) { return }
    $menu = Open-Menu $panel $Participante 'paso 1'
    if ($menu -eq [IntPtr]::Zero) {
        Add-Result 'Invoke en «Más opciones para…» NO abre el menú.'
        $row = Find-Row $panel $Participante
        if (-not $row -or -not $row.CanExpand -or -not (Confirm-Step '¿Probar a abrirlo con Expand (ExpandCollapse)?')) { return }
        $script:openWith = 'expand'
        $menu = Open-Menu $panel $Participante 'paso 1, con Expand'
        if ($menu -eq [IntPtr]::Zero) {
            Add-Result 'Expand en «Más opciones para…» tampoco abre el menú.'
            return
        }
        Add-Result 'Expand en «Más opciones para…» abre el menú. El resto de la prueba lo abre así.'
    } else {
        Add-Result 'Invoke en «Más opciones para…» abre el menú.'
    }
    $names = @(Read-Menu $menu | ForEach-Object { $_.Name.Trim() })

    # 2. Spotlight (or remove it, if the person already has it), trying each way until one works.
    if ($names -ccontains $QuitarDestacado) {
        Write-Log "«$Participante» ya está destacado: el menú ofrece «$QuitarDestacado». Se probará quitarlo." Yellow
        $choice = $QuitarDestacado
    } elseif ($names -ccontains $Destacar) {
        $choice = $Destacar
    } elseif ($names -ccontains $Reemplazar) {
        Write-Log "Ya hay alguien destacado: el menú ofrece «$Reemplazar», que le quita el destacado a esa persona." Yellow
        $choice = $Reemplazar
    } else {
        Write-Log "El menú no tiene «$Destacar», «$Reemplazar» ni «$QuitarDestacado». ¿La cámara de «$Participante» está encendida?" Red
        Close-Menu $panel $menu $Participante
        return
    }
    $wanted = $choice -cne $QuitarDestacado
    $spotlighted = -not $wanted
    $ways = @('invoke', 'focus', 'msaa')
    if ($withClick) { $ways += 'click' }
    foreach ($way in $ways) {
        $result = Invoke-Way $panel $menu $Participante $choice $wanted $way
        $menu = [IntPtr]::Zero
        if ($result -eq 'done') { $script:chooseWith = $way; break }
        if ($result -eq 'stop') { break }
    }
    if (@(Find-Menu $panel).Count -gt 0) { Close-Menu $panel (Find-Menu $panel)[0] $Participante }
    if ($script:chooseWith) {
        $spotlighted = $wanted
        Write-Host ''
        $seen = Read-Answer '¿Se ve el cambio en Zoom? (S/N)'
        Add-Result ("Elegir «$choice» con $($wayNames[$script:chooseWith]), a la vista: " + $(if ($seen -match '^\s*[sS]') { 'Zoom hizo el cambio.' } else { 'NO se vio el cambio en Zoom.' }))
    } else {
        Add-Result "Ninguna de las formas probadas elige «$choice»."
    }

    # 3. Close without choosing: each way gets its own open menu.
    foreach ($way in 'invoke', 'collapse', 'close') {
        if ($way -eq 'collapse') {
            $row = Find-Row $panel $Participante
            if ($row -and -not $row.CanExpand) {
                Add-Result 'Cerrar el menú contrayendo el botón: no se puede, el botón no ofrece ExpandCollapse.'
                continue
            }
        }
        Start-Sleep -Milliseconds 500
        $menu = Open-Menu $panel $Participante "paso 3, cerrar con «$way»"
        if ($menu -eq [IntPtr]::Zero) { break }
        if (-not (Test-Closing $panel $menu $Participante $way)) {
            $null = Read-Host 'El menú sigue abierto. Ciérralo con Esc, haz clic en esta ventana y presiona Enter'
        }
    }

    # 4. Leave the meeting as it was, with the way that worked.
    if ($spotlighted -and -not $script:chooseWith) {
        Write-Log "«$Participante» sigue destacado y ninguna forma funcionó: quítale el destacado a mano en Zoom." Yellow
    } elseif ($spotlighted -and (Confirm-Step "¿Quitar el destacado de «$Participante» para dejar la reunión como estaba?")) {
        $result = Invoke-Way $panel ([IntPtr]::Zero) $Participante $QuitarDestacado $false $script:chooseWith
        if ($result -eq 'done') {
            $seen = Read-Answer '¿Se quitó el destacado en Zoom? (S/N)'
            Add-Result ("Quitar el destacado con $($wayNames[$script:chooseWith]), a la vista: " + $(if ($seen -match '^\s*[sS]') { 'Zoom hizo el cambio.' } else { 'NO se vio el cambio en Zoom.' }))
        } else {
            Write-Log "No se pudo quitar el destacado: quítalo a mano en Zoom." Yellow
        }
    }
} catch {
    Write-Log "Error inesperado: $($_.Exception.Message)" Red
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
