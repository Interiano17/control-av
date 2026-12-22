<#
.SYNOPSIS
    Prueba para Control AV: ¿Zoom acepta "Invoke" de UI Automation en el menú de un participante?

.DESCRIPTION
    Para Windows PowerShell 5.1. No hay que instalar nada.

    Responde lo que falta saber antes de que la app destaque en Zoom (Fase 4, parte 4):
      1. Si "Invoke" en el botón "Más opciones para <nombre>" del panel de participantes abre su menú,
         sin mover el ratón ni quitarle el foco a la ventana que lo tiene.
      2. Si "Invoke" en "Destacar para todos" (o "Reemplazar destacado") destaca a la persona.
      3. Si al abrir otra vez el menú aparece "Quitar destacado", que es cómo la app comprobará el resultado.
      4. Cómo cerrar el menú sin elegir nada: con otro "Invoke" en el botón, contrayéndolo, o pidiéndole a
         la ventana del menú que se cierre.
      5. Al final, si quieres, quita el destacado para dejar la reunión como estaba.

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
        public long Milliseconds;
    }

    public static class Native
    {
        private delegate bool EnumWindowsProc(IntPtr hwnd, IntPtr lParam);

        [StructLayout(LayoutKind.Sequential)]
        private struct POINT { public int X; public int Y; }

        [DllImport("user32.dll")] private static extern bool EnumWindows(EnumWindowsProc proc, IntPtr lParam);
        [DllImport("user32.dll", CharSet = CharSet.Unicode)] private static extern int GetWindowText(IntPtr hwnd, StringBuilder text, int max);
        [DllImport("user32.dll", CharSet = CharSet.Unicode)] private static extern int GetClassName(IntPtr hwnd, StringBuilder text, int max);
        [DllImport("user32.dll")] private static extern uint GetWindowThreadProcessId(IntPtr hwnd, out int pid);
        [DllImport("user32.dll")] private static extern IntPtr GetWindow(IntPtr hwnd, uint command);
        [DllImport("user32.dll")] private static extern bool IsWindowVisible(IntPtr hwnd);
        [DllImport("user32.dll")] public static extern bool IsWindow(IntPtr hwnd);
        [DllImport("user32.dll")] private static extern bool GetCursorPos(out POINT point);
        [DllImport("user32.dll")] private static extern IntPtr GetForegroundWindow();
        [DllImport("user32.dll")]
        private static extern IntPtr SendMessageTimeout(IntPtr hwnd, uint message, IntPtr wParam, IntPtr lParam, uint flags, uint timeout, out IntPtr result);

        private const uint GW_OWNER = 4;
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
            Outcome outcome = new Outcome();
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
    }
}
'@

Add-Type -AssemblyName UIAutomationClient, UIAutomationTypes, WindowsBase
if (-not ('ControlAvInvoke.Uia' -as [type])) {
    Add-Type -TypeDefinition $source -ReferencedAssemblies @(
        [System.Windows.Automation.AutomationElement].Assembly.Location
        [System.Windows.Automation.ControlType].Assembly.Location
        [System.Windows.Rect].Assembly.Location
    )
}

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

# Chooses one option by its exact text, only if it is allowed, enabled and the only one.
function Select-Option([IntPtr]$Panel, [IntPtr]$Menu, [string]$Text) {
    if ($allowed -cnotcontains $Text) {
        Write-Log "El script no elige «$Text»." Red
        return $false
    }
    $items = @(Read-Menu $Menu | Where-Object { $_.Name.Trim() -ceq $Text })
    if ($items.Count -ne 1 -or -not $items[0].Enabled -or -not $items[0].CanInvoke) {
        Write-Log "No se elige «$Text»: hay $($items.Count) opción(es) con ese texto, o no está habilitada o no ofrece Invoke." Red
        return $false
    }
    Write-Outcome "Invoke en «$Text»" ([ControlAvInvoke.Uia]::Invoke($items[0].Element, $Segundos))
    $left, $elapsed = Wait-Menu $Panel $false 2000
    if ($left -eq [IntPtr]::Zero) {
        Write-Log "El menú se cerró solo en $elapsed ms." Green
    } else {
        Write-Log "El menú sigue abierto después de $elapsed ms." Yellow
    }
    return $true
}

# Tries one way of closing the menu without choosing anything. Returns whether it closed.
function Test-Closing([IntPtr]$Panel, [IntPtr]$Menu, [string]$Name, [string]$Way) {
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
    if ($closed) {
        Add-Result "Cerrar el menú con «$label»: funciona ($elapsed ms)."
    } else {
        Add-Result "Cerrar el menú con «$label»: no lo cierra."
    }
    return $closed
}

# Leaves no menu open: tries every way, and at the end asks the volunteer.
function Close-Menu([IntPtr]$Panel, [IntPtr]$Menu, [string]$Name) {
    foreach ($way in 'invoke', 'collapse', 'close') {
        if (@(Find-Menu $Panel).Count -eq 0) { return }
        $null = Test-Closing $Panel $Menu $Name $way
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

Write-Log "Inicio de la prueba. Textos: «$TextoMenu», «$Destacar», «$Reemplazar», «$QuitarDestacado»."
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
    if (-not (Confirm-Step "¿Abrir con Invoke el menú de «$Participante» y elegir la opción que toque?")) { return }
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
    $items = @(Read-Menu $menu)
    $names = @($items | ForEach-Object { $_.Name.Trim() })

    # 2. Spotlight.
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
    Write-Log "Se elige «$choice» para «$Participante» con Invoke."
    if (-not (Select-Option $panel $menu $choice)) {
        Close-Menu $panel $menu $Participante
        return
    }
    $spotlighted = $choice -cne $QuitarDestacado
    Write-Host ''
    $seen = Read-Answer '¿Se ve el cambio en Zoom? (S/N)'
    Add-Result ("Invoke en «$choice»: " + $(if ($seen -match '^\s*[sS]') { 'Zoom hizo el cambio.' } else { 'NO se vio el cambio en Zoom.' }))
    if (@(Find-Menu $panel).Count -gt 0) {
        Write-Log 'El menú sigue abierto después de elegir. Se prueba cómo cerrarlo.' Yellow
        Close-Menu $panel (Find-Menu $panel)[0] $Participante
    }

    # 3. Check by opening the menu again, as the app will do.
    Start-Sleep -Milliseconds 800
    $menu = Open-Menu $panel $Participante 'paso 3, comprobar'
    if ($menu -eq [IntPtr]::Zero) { return }
    $names = @(Read-Menu $menu | ForEach-Object { $_.Name.Trim() })
    $shows = $names -ccontains $QuitarDestacado
    if ($shows -eq $spotlighted) {
        Add-Result "Comprobar abriendo otra vez el menú: funciona («$QuitarDestacado» $(if ($shows) { 'aparece' } else { 'ya no aparece' }))."
    } else {
        Add-Result "Comprobar abriendo otra vez el menú: NO coincide («$QuitarDestacado» $(if ($shows) { 'aparece' } else { 'no aparece' }))."
    }

    # 4. Close without choosing: each way gets its own open menu. The one from step 3 is still open.
    $first = $true
    foreach ($way in 'invoke', 'collapse', 'close') {
        if ($way -eq 'collapse') {
            $row = Find-Row $panel $Participante
            if ($row -and -not $row.CanExpand) {
                Add-Result 'Cerrar el menú contrayendo el botón: no se puede, el botón no ofrece ExpandCollapse.'
                continue
            }
        }
        if (-not $first) {
            Start-Sleep -Milliseconds 500
            $menu = Open-Menu $panel $Participante "paso 4, cerrar con «$way»"
            if ($menu -eq [IntPtr]::Zero) { break }
        }
        $first = $false
        if (-not (Test-Closing $panel $menu $Participante $way)) {
            $null = Read-Host 'El menú sigue abierto. Ciérralo con Esc, haz clic en esta ventana y presiona Enter'
        }
    }

    # 5. Leave the meeting as it was.
    if ($spotlighted -and (Confirm-Step "¿Quitar el destacado de «$Participante» para dejar la reunión como estaba?")) {
        Start-Sleep -Milliseconds 500
        $menu = Open-Menu $panel $Participante 'paso 5'
        if ($menu -ne [IntPtr]::Zero -and (Select-Option $panel $menu $QuitarDestacado)) {
            $seen = Read-Answer '¿Se quitó el destacado en Zoom? (S/N)'
            Add-Result ("Invoke en «$QuitarDestacado»: " + $(if ($seen -match '^\s*[sS]') { 'Zoom hizo el cambio.' } else { 'NO se vio el cambio en Zoom.' }))
            if (@(Find-Menu $panel).Count -gt 0) { Close-Menu $panel (Find-Menu $panel)[0] $Participante }
        } elseif ($menu -ne [IntPtr]::Zero) {
            Close-Menu $panel $menu $Participante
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
