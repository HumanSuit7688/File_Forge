$ErrorActionPreference = 'Stop'
$appId = [int]$env:FILEFORGE_TEST_PID
$inputPath = $env:FILEFORGE_TEST_INPUT
if ($appId -le 0 -or !(Test-Path -LiteralPath $inputPath -PathType Leaf)) {
    throw 'Missing test process or fixture.'
}

Add-Type -TypeDefinition @"
using System;
using System.Runtime.InteropServices;
using System.Text;
public static class FileForgeTestPicker {
    delegate bool Callback(IntPtr handle, IntPtr parameter);
    [DllImport("user32.dll")] static extern bool EnumWindows(Callback callback, IntPtr parameter);
    [DllImport("user32.dll")] static extern bool EnumChildWindows(IntPtr parent, Callback callback, IntPtr parameter);
    [DllImport("user32.dll")] static extern uint GetWindowThreadProcessId(IntPtr handle, out uint pid);
    [DllImport("user32.dll", CharSet=CharSet.Unicode)] static extern int GetClassName(IntPtr handle, StringBuilder name, int length);
    [DllImport("user32.dll")] static extern bool IsWindowVisible(IntPtr handle);
    [DllImport("user32.dll")] static extern int GetDlgCtrlID(IntPtr handle);
    [DllImport("user32.dll", CharSet=CharSet.Unicode)] static extern IntPtr SendMessage(IntPtr handle, uint message, IntPtr flag, string text);
    [DllImport("user32.dll")] static extern bool PostMessage(IntPtr handle, uint message, IntPtr flag, IntPtr data);

    static string ClassName(IntPtr handle) {
        var name = new StringBuilder(256);
        GetClassName(handle, name, name.Capacity);
        return name.ToString();
    }

    public static bool Choose(int process, string path) {
        bool selected = false;
        EnumWindows((window, _) => {
            uint pid;
            GetWindowThreadProcessId(window, out pid);
            if (pid != process || !IsWindowVisible(window) || ClassName(window) != "#32770") return true;
            IntPtr filename = IntPtr.Zero;
            IntPtr open = IntPtr.Zero;
            EnumChildWindows(window, (child, unused) => {
                var kind = ClassName(child);
                if (kind == "Edit" && IsWindowVisible(child)) filename = child;
                if (kind == "Button" && GetDlgCtrlID(child) == 1) open = child;
                return true;
            }, IntPtr.Zero);
            if (filename == IntPtr.Zero || open == IntPtr.Zero) return true;
            SendMessage(filename, 0x000C, IntPtr.Zero, path);
            selected = PostMessage(open, 0x00F5, IntPtr.Zero, IntPtr.Zero);
            return !selected;
        }, IntPtr.Zero);
        return selected;
    }
}
"@

$watch = [Diagnostics.Stopwatch]::StartNew()
while ($watch.Elapsed.TotalSeconds -lt 12) {
    if ([FileForgeTestPicker]::Choose($appId, $inputPath)) { exit 0 }
    Start-Sleep -Milliseconds 200
}
throw 'File selection dialog did not appear.'
