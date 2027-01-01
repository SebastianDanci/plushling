// Gives a finished program its icon, name and version, so that it shows up
// properly in Task Manager and Explorer. Used by pack.ps1.
using System;
using System.Collections.Generic;
using System.ComponentModel;
using System.Drawing;
using System.Drawing.Drawing2D;
using System.Drawing.Imaging;
using System.IO;
using System.Runtime.InteropServices;
using System.Text;

public static class Stamp
{
    [DllImport("kernel32.dll", CharSet = CharSet.Unicode, SetLastError = true)]
    static extern IntPtr BeginUpdateResource(string file, bool deleteOld);
    [DllImport("kernel32.dll", CharSet = CharSet.Unicode, SetLastError = true)]
    static extern bool UpdateResource(IntPtr h, IntPtr type, IntPtr name, ushort language, byte[] data, int length);
    [DllImport("kernel32.dll", CharSet = CharSet.Unicode, SetLastError = true)]
    static extern bool EndUpdateResource(IntPtr h, bool discard);

    const int ICON = 3, GROUP_ICON = 14, VERSION = 16, MANIFEST = 24;

    public static void Write(string exe, string sheet, string name, string about, string version)
    {
        IntPtr h = BeginUpdateResource(exe, false);
        if (h == IntPtr.Zero) throw new Win32Exception();
        Action<int, int, byte[]> put = (type, id, data) =>
        {
            if (!UpdateResource(h, (IntPtr)type, (IntPtr)id, 1033, data, data.Length)) throw new Win32Exception();
        };

        var group = new MemoryStream();
        var g = new BinaryWriter(group);
        int[] sizes = { 16, 20, 24, 32, 48, 64, 256 };
        g.Write((ushort)0); g.Write((ushort)1); g.Write((ushort)sizes.Length);
        using (var all = new Bitmap(sheet))
            for (int i = 0; i < sizes.Length; i++)
            {
                byte[] png = Icon(all, sizes[i]);
                put(ICON, i + 1, png);
                g.Write((byte)(sizes[i] % 256)); g.Write((byte)(sizes[i] % 256)); g.Write((ushort)0);
                g.Write((ushort)1); g.Write((ushort)32); g.Write(png.Length); g.Write((ushort)(i + 1));
            }
        put(GROUP_ICON, 1, group.ToArray());
        put(VERSION, 1, Version(exe, name, about, version));
        put(MANIFEST, 1, Encoding.UTF8.GetBytes(Manifest));
        if (!EndUpdateResource(h, false)) throw new Win32Exception();
    }

    public static void Picture(string sheet, string to, int size)
    {
        using (var all = new Bitmap(sheet)) File.WriteAllBytes(to, Icon(all, size));
    }

    // The pet's first resting frame, filling a square.
    static byte[] Icon(Bitmap sheet, int size)
    {
        int w = sheet.Width / 8, h = w / 12 * 13;
        int l = w, t = h, r = 0, b = 0;
        for (int y = 0; y < h; y++)
            for (int x = 0; x < w; x++)
                if (sheet.GetPixel(x, y).A > 30) { l = Math.Min(l, x); r = Math.Max(r, x + 1); t = Math.Min(t, y); b = Math.Max(b, y + 1); }
        float side = Math.Max(r - l, b - t) * 1.02f;
        using (var icon = new Bitmap(size, size, PixelFormat.Format32bppArgb))
        using (var g = Graphics.FromImage(icon))
        {
            g.InterpolationMode = InterpolationMode.HighQualityBicubic;
            g.PixelOffsetMode = PixelOffsetMode.HighQuality;
            g.DrawImage(sheet, new RectangleF(0, 0, size, size), new RectangleF((l + r - side) / 2, (t + b - side) / 2, side, side), GraphicsUnit.Pixel);
            var png = new MemoryStream();
            icon.Save(png, ImageFormat.Png);
            return png.ToArray();
        }
    }

    // One block of the version information: a name, a value, and blocks inside it.
    static byte[] Block(string key, byte[] value, int length, bool text, params byte[][] inside)
    {
        var m = new MemoryStream();
        var w = new BinaryWriter(m);
        w.Write((ushort)0); w.Write((ushort)length); w.Write((ushort)(text ? 1 : 0));
        w.Write(Encoding.Unicode.GetBytes(key + "\0"));
        Pad(w); w.Write(value);
        foreach (var block in inside) { Pad(w); w.Write(block); }
        w.Flush();
        byte[] all = m.ToArray();
        BitConverter.GetBytes((ushort)all.Length).CopyTo(all, 0);
        return all;
    }

    static void Pad(BinaryWriter w) { w.Flush(); while (w.BaseStream.Position % 4 != 0) w.Write((byte)0); w.Flush(); }

    static byte[] Version(string exe, string name, string about, string version)
    {
        var v = new System.Version(version + ".0");
        var fixedPart = new MemoryStream();
        var f = new BinaryWriter(fixedPart);
        int high = v.Major << 16 | v.Minor, low = v.Build << 16 | v.Revision;
        foreach (int n in new[] { unchecked((int)0xFEEF04BD), 0x10000, high, low, high, low, 0x3F, 0, 0x40004, 1, 0, 0, 0 }) f.Write(n);
        var texts = new List<byte[]>();
        Action<string, string> add = (key, text) => texts.Add(Block(key, Encoding.Unicode.GetBytes(text + "\0"), text.Length + 1, true));
        add("FileDescription", about); add("ProductName", name); add("FileVersion", version); add("ProductVersion", version);
        add("InternalName", Path.GetFileNameWithoutExtension(exe)); add("OriginalFilename", Path.GetFileName(exe));
        add("LegalCopyright", "Free for personal use, see LICENSE");
        var none = new byte[0];
        return Block("VS_VERSION_INFO", fixedPart.ToArray(), 52, false,
            Block("StringFileInfo", none, 0, true, Block("040904B0", none, 0, true, texts.ToArray())),
            Block("VarFileInfo", none, 0, true, Block("Translation", BitConverter.GetBytes(0x04B00409), 4, false)));
    }

    const string Manifest = @"<?xml version=""1.0"" encoding=""UTF-8"" standalone=""yes""?>
<assembly xmlns=""urn:schemas-microsoft-com:asm.v1"" manifestVersion=""1.0"">
  <trustInfo xmlns=""urn:schemas-microsoft-com:asm.v3""><security><requestedPrivileges><requestedExecutionLevel level=""asInvoker"" uiAccess=""false""/></requestedPrivileges></security></trustInfo>
  <compatibility xmlns=""urn:schemas-microsoft-com:compatibility.v1""><application><supportedOS Id=""{8e0f7a12-bfb3-4fe8-b9a5-48fd50a15a9a}""/></application></compatibility>
  <application xmlns=""urn:schemas-microsoft-com:asm.v3""><windowsSettings>
    <dpiAware xmlns=""http://schemas.microsoft.com/SMI/2005/WindowsSettings"">true/pm</dpiAware>
    <dpiAwareness xmlns=""http://schemas.microsoft.com/SMI/2016/WindowsSettings"">PerMonitorV2</dpiAwareness>
  </windowsSettings></application>
</assembly>";
}
