// Native window automation for the w14 smoke scripts (w14-installer-modules.ps1).
// Loaded with Add-Type (Windows PowerShell 5.1 = C# 5: no string interpolation,
// no `?.`, no expression-bodied members).
//
// Everything runs on a private Win32 desktop (CreateDesktop): processes are
// started there (STARTUPINFO.lpDesktop) and every call that touches a window
// hops to a short-lived thread attached to that desktop (SetThreadDesktop), so
// nothing ever appears on, or takes input from, the user's desktop. No
// SendInput, no clipboard, no focus changes: controls are driven with window
// messages only, and captured with PrintWindow.
using System;
using System.Collections.Generic;
using System.Drawing;
using System.Drawing.Imaging;
using System.Runtime.InteropServices;
using System.Text;
using System.Threading;

public class W14Win
{
    public IntPtr Hwnd;
    public IntPtr Parent;
    public int Id;
    public string Cls;
    public string Text;
    public bool Visible;
    public bool Enabled;
    public int Style;
    public int X, Y, W, H;
    public override string ToString() { return string.Format("{0} #{1} [{2}] '{3}' vis={4}", Hwnd, Id, Cls, Text, Visible); }
}

public class W14TreeItem
{
    public IntPtr Handle;
    public string Text;
    public int StateImage;
    public int Level;
    public bool Bold;
    public bool Expanded;
    public int TextRight;
    public override string ToString() { return string.Format("{0}{1} [img {2}]", new string(' ', Level * 2), Text, StateImage); }
}

public static class W14Gui
{
    // ── P/Invoke ──────────────────────────────────────────────────────────
    delegate bool EnumProc(IntPtr h, IntPtr l);
    [StructLayout(LayoutKind.Sequential)] struct RECT { public int L, T, R, B; }
    [StructLayout(LayoutKind.Sequential, CharSet = CharSet.Unicode)]
    struct STARTUPINFO
    {
        public int cb; public string lpReserved; public string lpDesktop; public string lpTitle;
        public int dwX, dwY, dwXSize, dwYSize, dwXCountChars, dwYCountChars, dwFillAttribute, dwFlags;
        public short wShowWindow, cbReserved2; public IntPtr lpReserved2, hStdInput, hStdOutput, hStdError;
    }
    [StructLayout(LayoutKind.Sequential)] struct PROCESS_INFORMATION { public IntPtr hProcess, hThread; public int dwProcessId, dwThreadId; }

    [DllImport("user32.dll", SetLastError = true, CharSet = CharSet.Unicode)] static extern IntPtr CreateDesktopW(string name, IntPtr dev, IntPtr devmode, int flags, uint access, IntPtr sa);
    [DllImport("user32.dll", SetLastError = true)] static extern bool CloseDesktop(IntPtr h);
    [DllImport("user32.dll", SetLastError = true)] static extern bool SetThreadDesktop(IntPtr h);
    [DllImport("user32.dll")] static extern bool EnumDesktopWindows(IntPtr desk, EnumProc cb, IntPtr l);
    [DllImport("user32.dll")] static extern bool EnumChildWindows(IntPtr p, EnumProc cb, IntPtr l);
    [DllImport("user32.dll")] static extern uint GetWindowThreadProcessId(IntPtr h, out uint pid);
    [DllImport("user32.dll", CharSet = CharSet.Unicode)] static extern int GetClassNameW(IntPtr h, StringBuilder sb, int n);
    [DllImport("user32.dll", CharSet = CharSet.Unicode)] static extern IntPtr SendMessageW(IntPtr h, uint msg, IntPtr w, StringBuilder l);
    [DllImport("user32.dll", CharSet = CharSet.Unicode, EntryPoint = "SendMessageW")] static extern IntPtr SendMessageStr(IntPtr h, uint msg, IntPtr w, string l);
    [DllImport("user32.dll")] static extern IntPtr SendMessageW(IntPtr h, uint msg, IntPtr w, IntPtr l);
    [DllImport("user32.dll")] static extern IntPtr SendMessageTimeoutW(IntPtr h, uint msg, IntPtr w, IntPtr l, uint flags, uint timeout, out IntPtr result);
    [DllImport("user32.dll")] static extern bool PostMessageW(IntPtr h, uint msg, IntPtr w, IntPtr l);
    [DllImport("user32.dll")] static extern bool IsWindowVisible(IntPtr h);
    [DllImport("user32.dll")] static extern bool IsWindowEnabled(IntPtr h);
    [DllImport("user32.dll")] static extern bool IsWindow(IntPtr h);
    [DllImport("user32.dll")] static extern int GetDlgCtrlID(IntPtr h);
    [DllImport("user32.dll")] static extern bool GetWindowRect(IntPtr h, out RECT r);
    [DllImport("user32.dll")] static extern bool GetClientRect(IntPtr h, out RECT r);
    [DllImport("user32.dll")] static extern IntPtr GetParent(IntPtr h);
    [DllImport("user32.dll")] static extern int GetWindowLongW(IntPtr h, int idx);
    [DllImport("user32.dll")] static extern bool PrintWindow(IntPtr h, IntPtr hdc, uint flags);
    [DllImport("user32.dll")] static extern IntPtr SetThreadDpiAwarenessContext(IntPtr ctx);
    [DllImport("kernel32.dll", SetLastError = true, CharSet = CharSet.Unicode)]
    static extern bool CreateProcessW(string app, StringBuilder cmd, IntPtr pa, IntPtr ta, bool inherit, int flags, IntPtr env, string cwd, ref STARTUPINFO si, out PROCESS_INFORMATION pi);
    [DllImport("kernel32.dll", SetLastError = true)] static extern IntPtr OpenProcess(uint access, bool inherit, int pid);
    [DllImport("kernel32.dll", SetLastError = true)] static extern bool CloseHandle(IntPtr h);
    [DllImport("kernel32.dll", SetLastError = true)] static extern uint WaitForSingleObject(IntPtr h, uint ms);
    [DllImport("kernel32.dll", SetLastError = true)] static extern bool GetExitCodeProcess(IntPtr h, out uint code);
    [DllImport("kernel32.dll", SetLastError = true)] static extern bool TerminateProcess(IntPtr h, uint code);
    [DllImport("kernel32.dll", SetLastError = true)] static extern bool IsWow64Process(IntPtr h, out bool wow);
    [DllImport("kernel32.dll", SetLastError = true)] static extern IntPtr VirtualAllocEx(IntPtr h, IntPtr addr, IntPtr size, uint type, uint protect);
    [DllImport("kernel32.dll", SetLastError = true)] static extern bool VirtualFreeEx(IntPtr h, IntPtr addr, IntPtr size, uint type);
    [DllImport("kernel32.dll", SetLastError = true)] static extern bool WriteProcessMemory(IntPtr h, IntPtr addr, byte[] buf, IntPtr size, out IntPtr written);
    [DllImport("kernel32.dll", SetLastError = true)] static extern bool ReadProcessMemory(IntPtr h, IntPtr addr, byte[] buf, IntPtr size, out IntPtr read);

    const uint WM_GETTEXT = 0x000D, WM_GETTEXTLENGTH = 0x000E, WM_SETTEXT = 0x000C, WM_COMMAND = 0x0111, WM_CHAR = 0x0102;
    const uint BM_GETCHECK = 0x00F0, BM_SETCHECK = 0x00F1;
    const uint CB_GETCOUNT = 0x0146, CB_GETLBTEXT = 0x0148, CB_GETLBTEXTLEN = 0x0149, CB_SETCURSEL = 0x014E, CB_GETCURSEL = 0x0147;
    const uint TVM_EXPAND = 0x1102, TVM_GETITEMRECT = 0x1104, TVM_GETNEXTITEM = 0x110A, TVM_SELECTITEM = 0x110B, TVM_GETITEMW = 0x113E, TVM_ENSUREVISIBLE = 0x1114;

    static IntPtr desk = IntPtr.Zero;
    static string deskName = null;
    static readonly Dictionary<int, IntPtr> procs = new Dictionary<int, IntPtr>();

    // ── desktop + processes ───────────────────────────────────────────────
    /// <summary>Creates the private desktop (null name = use the caller's desktop).</summary>
    public static void UseDesktop(string name)
    {
        if (string.IsNullOrEmpty(name)) { desk = IntPtr.Zero; deskName = null; return; }
        desk = CreateDesktopW(name, IntPtr.Zero, IntPtr.Zero, 0, 0x10000000 /* GENERIC_ALL */, IntPtr.Zero);
        if (desk == IntPtr.Zero) throw new Exception("CreateDesktop failed: " + Marshal.GetLastWin32Error());
        deskName = name;
    }
    public static string DesktopName { get { return deskName; } }
    public static void ReleaseDesktop()
    {
        if (desk != IntPtr.Zero) { CloseDesktop(desk); desk = IntPtr.Zero; }
    }

    /// <summary>Starts a process on the private desktop with the current environment. Returns its pid.</summary>
    public static int Launch(string commandLine, string cwd)
    {
        var si = new STARTUPINFO();
        si.cb = Marshal.SizeOf(typeof(STARTUPINFO));
        if (deskName != null) si.lpDesktop = "WinSta0\\" + deskName;
        PROCESS_INFORMATION pi;
        var cmd = new StringBuilder(commandLine, 32768);
        // env = null → inherit; CREATE_NO_WINDOW keeps console builds off the caller's console.
        if (!CreateProcessW(null, cmd, IntPtr.Zero, IntPtr.Zero, false, 0x08000000, IntPtr.Zero, cwd, ref si, out pi))
            throw new Exception("CreateProcess failed: " + Marshal.GetLastWin32Error() + " for " + commandLine);
        CloseHandle(pi.hThread);
        procs[pi.dwProcessId] = pi.hProcess;
        return pi.dwProcessId;
    }
    /// <summary>Waits for an own process; true when it exited.</summary>
    public static bool Wait(int pid, int ms)
    {
        IntPtr h; if (!procs.TryGetValue(pid, out h)) return true;
        return WaitForSingleObject(h, (uint)ms) == 0;
    }
    public static int ExitCode(int pid)
    {
        IntPtr h; uint code; if (!procs.TryGetValue(pid, out h)) return -1;
        GetExitCodeProcess(h, out code); return (int)code;
    }
    /// <summary>Terminates a process this class started (never anything else).</summary>
    public static void Kill(int pid)
    {
        IntPtr h; if (!procs.TryGetValue(pid, out h)) return;
        if (WaitForSingleObject(h, 0) != 0) TerminateProcess(h, 1);
        WaitForSingleObject(h, 5000);
    }
    public static int[] OwnPids() { var l = new List<int>(procs.Keys); return l.ToArray(); }

    // ── desktop thread hop ────────────────────────────────────────────────
    static T OnDesk<T>(Func<T> f)
    {
        T result = default(T); Exception err = null;
        var th = new Thread(() =>
        {
            try
            {
                SetThreadDpiAwarenessContext(new IntPtr(-4)); // per-monitor v2: real pixels
                if (desk != IntPtr.Zero && !SetThreadDesktop(desk)) throw new Exception("SetThreadDesktop failed: " + Marshal.GetLastWin32Error());
                result = f();
            }
            catch (Exception e) { err = e; }
        });
        th.Start(); th.Join();
        if (err != null) throw new Exception(err.Message, err);
        return result;
    }

    // ── windows ───────────────────────────────────────────────────────────
    static string ClassOf(IntPtr h) { var sb = new StringBuilder(256); GetClassNameW(h, sb, 256); return sb.ToString(); }
    static string TextOf(IntPtr h)
    {
        IntPtr len;
        if (SendMessageTimeoutW(h, WM_GETTEXTLENGTH, IntPtr.Zero, IntPtr.Zero, 2, 3000, out len) == IntPtr.Zero) return "";
        var sb = new StringBuilder(len.ToInt32() + 2);
        SendMessageW(h, WM_GETTEXT, new IntPtr(sb.Capacity), sb);
        return sb.ToString();
    }
    static W14Win Describe(IntPtr h)
    {
        RECT r; GetWindowRect(h, out r);
        var w = new W14Win();
        w.Hwnd = h; w.Parent = GetParent(h); w.Id = GetDlgCtrlID(h); w.Cls = ClassOf(h); w.Text = TextOf(h);
        w.Visible = IsWindowVisible(h); w.Enabled = IsWindowEnabled(h); w.Style = GetWindowLongW(h, -16);
        w.X = r.L; w.Y = r.T; w.W = r.R - r.L; w.H = r.B - r.T;
        return w;
    }

    /// <summary>Top-level windows of a process on the private desktop.</summary>
    public static W14Win[] TopWindows(int pid)
    {
        return OnDesk(() =>
        {
            var list = new List<W14Win>();
            EnumProc cb = (h, l) => { uint p; GetWindowThreadProcessId(h, out p); if ((int)p == pid) list.Add(Describe(h)); return true; };
            if (desk != IntPtr.Zero) EnumDesktopWindows(desk, cb, IntPtr.Zero);
            else EnumDesktopWindows(IntPtr.Zero, cb, IntPtr.Zero);
            GC.KeepAlive(cb);
            return list.ToArray();
        });
    }
    /// <summary>All descendants of a window.</summary>
    public static W14Win[] Children(IntPtr parent)
    {
        return OnDesk(() =>
        {
            var list = new List<W14Win>();
            EnumProc cb = (h, l) => { list.Add(Describe(h)); return true; };
            EnumChildWindows(parent, cb, IntPtr.Zero);
            GC.KeepAlive(cb);
            return list.ToArray();
        });
    }
    public static string GetText(IntPtr h) { return OnDesk(() => TextOf(h)); }
    public static bool SetText(IntPtr h, string text) { return OnDesk(() => SendMessageStr(h, WM_SETTEXT, IntPtr.Zero, text) != IntPtr.Zero); }
    public static bool IsAlive(IntPtr h) { return OnDesk(() => IsWindow(h)); }

    /// <summary>A button click as the dialog sees it: WM_COMMAND(id, BN_CLICKED) to the owner dialog.</summary>
    public static bool Command(IntPtr dialog, int id, IntPtr button)
    {
        return OnDesk(() => PostMessageW(dialog, WM_COMMAND, new IntPtr(id & 0xFFFF), button));
    }
    public static int GetCheck(IntPtr button) { return OnDesk(() => SendMessageW(button, BM_GETCHECK, IntPtr.Zero, IntPtr.Zero).ToInt32()); }
    public static void SetCheck(IntPtr button, bool on) { OnDesk(() => SendMessageW(button, BM_SETCHECK, new IntPtr(on ? 1 : 0), IntPtr.Zero)); }

    public static string[] ComboItems(IntPtr combo)
    {
        return OnDesk(() =>
        {
            int n = SendMessageW(combo, CB_GETCOUNT, IntPtr.Zero, IntPtr.Zero).ToInt32();
            var l = new List<string>();
            for (int i = 0; i < n; i++)
            {
                int len = SendMessageW(combo, CB_GETLBTEXTLEN, new IntPtr(i), IntPtr.Zero).ToInt32();
                var sb = new StringBuilder(Math.Max(len, 0) + 2);
                SendMessageW(combo, CB_GETLBTEXT, new IntPtr(i), sb);
                l.Add(sb.ToString());
            }
            return l.ToArray();
        });
    }
    public static int ComboSelect(IntPtr combo, int index) { return OnDesk(() => SendMessageW(combo, CB_SETCURSEL, new IntPtr(index), IntPtr.Zero).ToInt32()); }

    // ── tree view (cross-process TVITEMW) ─────────────────────────────────
    static IntPtr Next(IntPtr tree, int code, IntPtr item) { return SendMessageW(tree, TVM_GETNEXTITEM, new IntPtr(code), item); }

    /// <summary>Every item of a SysTreeView32 (depth first) with its text, state image and bold flag.</summary>
    public static W14TreeItem[] TreeItems(IntPtr tree, int pid)
    {
        return OnDesk(() =>
        {
            IntPtr hp = OpenProcess(0x0008 | 0x0010 | 0x0020 | 0x0400 /* VM_OP|VM_READ|VM_WRITE|QUERY_INFO */, false, pid);
            if (hp == IntPtr.Zero) throw new Exception("OpenProcess failed: " + Marshal.GetLastWin32Error());
            bool wow; IsWow64Process(hp, out wow);
            IntPtr mem = VirtualAllocEx(hp, IntPtr.Zero, new IntPtr(8192), 0x3000, 0x04);
            var list = new List<W14TreeItem>();
            try
            {
                RECT client; GetClientRect(tree, out client);
                Action<IntPtr, int> walk = null;
                walk = (first, level) =>
                {
                    for (IntPtr it = first; it != IntPtr.Zero; it = Next(tree, 1 /* TVGN_NEXT */, it))
                    {
                        list.Add(ReadItem(tree, hp, mem, wow, it, level));
                        walk(Next(tree, 4 /* TVGN_CHILD */, it), level + 1);
                    }
                };
                walk(Next(tree, 0 /* TVGN_ROOT */, IntPtr.Zero), 0);
            }
            finally { VirtualFreeEx(hp, mem, IntPtr.Zero, 0x8000); CloseHandle(hp); }
            return list.ToArray();
        });
    }

    static W14TreeItem ReadItem(IntPtr tree, IntPtr hp, IntPtr mem, bool wow, IntPtr item, int level)
    {
        // TVITEMW: 32-bit layout (40 bytes) for a WOW64 target, 64-bit (56 bytes) otherwise.
        long textAddr = mem.ToInt64() + 1024;
        byte[] buf;
        const int TVIF_TEXT = 1, TVIF_STATE = 8, TVIF_HANDLE = 0x10;
        if (wow)
        {
            buf = new byte[40];
            BitConverter.GetBytes(TVIF_TEXT | TVIF_STATE | TVIF_HANDLE).CopyTo(buf, 0);
            BitConverter.GetBytes((int)item.ToInt64()).CopyTo(buf, 4);
            BitConverter.GetBytes(0xFFFF).CopyTo(buf, 12); // stateMask
            BitConverter.GetBytes((int)textAddr).CopyTo(buf, 16);
            BitConverter.GetBytes(1000).CopyTo(buf, 20);
        }
        else
        {
            buf = new byte[56];
            BitConverter.GetBytes(TVIF_TEXT | TVIF_STATE | TVIF_HANDLE).CopyTo(buf, 0);
            BitConverter.GetBytes(item.ToInt64()).CopyTo(buf, 8);
            BitConverter.GetBytes(0xFFFF).CopyTo(buf, 20);
            BitConverter.GetBytes(textAddr).CopyTo(buf, 24);
            BitConverter.GetBytes(1000).CopyTo(buf, 32);
        }
        IntPtr n;
        WriteProcessMemory(hp, mem, buf, new IntPtr(buf.Length), out n);
        WriteProcessMemory(hp, new IntPtr(textAddr), new byte[4], new IntPtr(4), out n);
        SendMessageW(tree, TVM_GETITEMW, IntPtr.Zero, mem);
        ReadProcessMemory(hp, mem, buf, new IntPtr(buf.Length), out n);
        int state = BitConverter.ToInt32(buf, wow ? 8 : 16);
        var tb = new byte[2000];
        ReadProcessMemory(hp, new IntPtr(textAddr), tb, new IntPtr(tb.Length), out n);
        string text = Encoding.Unicode.GetString(tb);
        int z = text.IndexOf('\0'); if (z >= 0) text = text.Substring(0, z);
        // TVM_GETITEMRECT (text only): in = item handle at the start of the RECT.
        var rb = new byte[16];
        if (wow) BitConverter.GetBytes((int)item.ToInt64()).CopyTo(rb, 0); else BitConverter.GetBytes(item.ToInt64()).CopyTo(rb, 0);
        WriteProcessMemory(hp, mem, rb, new IntPtr(16), out n);
        int right = -1;
        if (SendMessageW(tree, TVM_GETITEMRECT, new IntPtr(1), mem) != IntPtr.Zero)
        {
            ReadProcessMemory(hp, mem, rb, new IntPtr(16), out n);
            right = BitConverter.ToInt32(rb, 8);
        }
        var t = new W14TreeItem();
        t.Handle = item; t.Text = text; t.Level = level; t.StateImage = (state & 0xF000) >> 12;
        t.Bold = (state & 0x10) != 0; t.Expanded = (state & 0x20) != 0; t.TextRight = right;
        return t;
    }

    /// <summary>Client width of a window (to compare with item text extents).</summary>
    public static int ClientWidth(IntPtr h) { return OnDesk(() => { RECT r; GetClientRect(h, out r); return r.R - r.L; }); }

    /// <summary>Selects a tree item (fires TVN_SELCHANGED → the installer updates the description).</summary>
    public static void TreeSelect(IntPtr tree, IntPtr item)
    {
        OnDesk(() => { SendMessageW(tree, TVM_ENSUREVISIBLE, IntPtr.Zero, item); return SendMessageW(tree, TVM_SELECTITEM, new IntPtr(9 /* TVGN_CARET */), item); });
    }
    /// <summary>Toggles the selected item the way the space bar does (WM_CHAR VK_SPACE to the tree).</summary>
    public static void TreeToggleSelected(IntPtr tree)
    {
        OnDesk(() => SendMessageW(tree, WM_CHAR, new IntPtr(0x20), new IntPtr(1)));
    }

    // ── capture ───────────────────────────────────────────────────────────
    /// <summary>PrintWindow of an own window into a PNG. Returns the share of non-black pixels (0..1).</summary>
    public static double Capture(IntPtr h, string path, int flags)
    {
        return OnDesk(() =>
        {
            RECT r; GetWindowRect(h, out r);
            int w = r.R - r.L, ht = r.B - r.T;
            if (w <= 0 || ht <= 0) throw new Exception("empty window rect");
            using (var bmp = new Bitmap(w, ht, PixelFormat.Format32bppArgb))
            {
                using (var g = Graphics.FromImage(bmp))
                {
                    IntPtr hdc = g.GetHdc();
                    try { PrintWindow(h, hdc, (uint)flags); } finally { g.ReleaseHdc(hdc); }
                }
                int lit = 0, total = 0;
                for (int y = 0; y < ht; y += 4)
                    for (int x = 0; x < w; x += 4)
                    {
                        var c = bmp.GetPixel(x, y); total++;
                        if (c.R + c.G + c.B > 30) lit++;
                    }
                bmp.Save(path, ImageFormat.Png);
                return total == 0 ? 0 : (double)lit / total;
            }
        });
    }
}
