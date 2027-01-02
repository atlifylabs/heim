// Standalone Windows setup display for a headless Heim reachable over trusted WSL SSH.
// This is optional. No setup code, key or credential is saved by this program.
using System;
using System.Diagnostics;
using System.Drawing;
using System.IO;
using System.Text.RegularExpressions;
using System.Threading.Tasks;
using System.Windows.Forms;
using Microsoft.Win32;

internal sealed class HomeSetup : Form
{
    private readonly Label check, note;
    private readonly PictureBox frame = new PictureBox();
    private readonly Timer timer = new Timer { Interval = 1000 };
    private readonly Stopwatch elapsed = new Stopwatch();
    private readonly string alias;

    private HomeSetup(string host, bool light)
    {
        alias = host;
        Text = "Atlify Home";
        StartPosition = FormStartPosition.CenterScreen;
        FormBorderStyle = FormBorderStyle.FixedDialog;
        MaximizeBox = false;
        Icon = Icon.ExtractAssociatedIcon(Application.ExecutablePath);
        ClientSize = new Size(440, 580);
        BackColor = ColorTranslator.FromHtml(light ? "#ffffff" : "#0a0a0a");
        ForeColor = ColorTranslator.FromHtml(light ? "#111111" : "#ededed");
        Line("Set up Atlify Home", 12, 17, 40);
        Line("Open Heim on your Android phone and choose Set up home.", 52, 11, 60);
        frame.SetBounds(46, 120, 348, 348);
        frame.SizeMode = PictureBoxSizeMode.CenterImage;
        Controls.Add(frame);
        check = Line("Connecting to Heim...", 480, 14, 40);
        note = Line("Keep this code private.", 520, 10, 42);
        timer.Tick += delegate {
            int left = 275 - (int)elapsed.Elapsed.TotalSeconds;
            if (left <= 0) { Close(); return; }
            note.Text = "Close after approval. Expires in " + left + " seconds.";
        };
    }

    private Label Line(string text, int top, int size, int height)
    {
        var label = new Label { Text = text, Font = new Font("Segoe UI", size),
                                TextAlign = ContentAlignment.MiddleCenter };
        label.SetBounds(16, top, 408, height);
        Controls.Add(label);
        return label;
    }

    private string[] Fetch()
    {
        string path = Path.Combine(AppDomain.CurrentDomain.BaseDirectory, "node.txt");
        string[] locator = Regex.Split(File.ReadAllText(path).Trim(), @"\s+");
        if (locator.Length != 2 || !Regex.IsMatch(locator[0], @"\A[a-f0-9]{64}\z") ||
            !Regex.IsMatch(locator[1], @"\A([0-9]{1,3}\.){3}[0-9]{1,3}:[0-9]{1,5}\z"))
            throw new InvalidDataException();
        var run = new ProcessStartInfo {
            FileName = Path.Combine(Environment.SystemDirectory, "wsl.exe"),
            Arguments = "-d Ubuntu --cd / --exec ssh -n -o BatchMode=yes -o StrictHostKeyChecking=yes " +
                "-o ConnectTimeout=8 " + alias + " sudo -n -u heim /usr/local/bin/heim setup " +
                "--data-dir /var/lib/heim --address " + locator[1] + " --grid",
            UseShellExecute = false, CreateNoWindow = true, RedirectStandardOutput = true,
            RedirectStandardError = true
        };
        using (var child = Process.Start(run)) {
            child.BeginErrorReadLine();
            var data = child.StandardOutput.ReadToEndAsync();
            if (!child.WaitForExit(30000)) { child.Kill(); throw new TimeoutException(); }
            if (child.ExitCode != 0) throw new IOException();
            return data.Result.Trim().Replace("\r", "").Split('\n');
        }
    }

    private void Render(string[] lines)
    {
        int side = lines.Length - 1;
        if (side < 29 || side > 96 || !Regex.IsMatch(lines[0], @"\A[0-9a-f]{8}\z"))
            throw new InvalidDataException();
        for (int i = 1; i <= side; i++)
            if (lines[i].Length != side || !Regex.IsMatch(lines[i], @"\A[01]+\z"))
                throw new InvalidDataException();
        int scale = frame.Width / side;
        var bitmap = new Bitmap(scale * side, scale * side);
        using (var g = Graphics.FromImage(bitmap)) {
            g.Clear(Color.White);
            for (int y = 0; y < side; y++)
                for (int x = 0; x < side; x++)
                    if (lines[y + 1][x] == '1')
                        g.FillRectangle(Brushes.Black, x * scale, y * scale, scale, scale);
        }
        frame.Image = bitmap;
        check.Text = "Compare " + lines[0];
    }

    protected override async void OnShown(EventArgs args)
    {
        base.OnShown(args);
        elapsed.Start();
        try {
            var lines = await Task.Run(() => Fetch());
            if (IsDisposed) return;
            Render(lines);
            timer.Start();
        } catch (Exception) {
            if (IsDisposed) return;
            check.Text = "Setup unavailable";
            note.Text = "Check the Pi connection. If you already set up this home, use Add computer in Heim on Android.";
        }
    }

    protected override void Dispose(bool disposing)
    {
        if (disposing) {
            timer.Dispose();
            if (frame.Image != null) { frame.Image.Dispose(); frame.Image = null; }
        }
        base.Dispose(disposing);
    }

    [STAThread]
    public static int Main(string[] args)
    {
        if (args.Length < 1 || args.Length > 2 || !Regex.IsMatch(args[0], @"\A[a-zA-Z0-9][a-zA-Z0-9._-]*\z"))
            return 2;
        Application.EnableVisualStyles();
        const string key = @"HKEY_CURRENT_USER\Software\Microsoft\Windows\CurrentVersion\Themes\Personalize";
        bool light = !object.Equals(Registry.GetValue(key, "AppsUseLightTheme", 1), 0);
        using (var form = new HomeSetup(args[0], light)) {
            if (args.Length == 2) {
                if (args[1] != "--test") return 2;
                try { form.Render(form.Fetch()); return 0; } catch (Exception) { return 1; }
            }
            Application.Run(form);
        }
        return 0;
    }
}
