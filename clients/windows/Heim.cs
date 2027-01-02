// Heim for Windows. The Rust helper lives only as long as an operation.
// Build with build.ps1 and the .NET Framework 4.8 compiler.
using System;
using System.Collections.Generic;
using System.Diagnostics;
using System.Drawing;
using System.Drawing.Drawing2D;
using System.IO;
using System.Text.RegularExpressions;
using System.Threading.Tasks;
using System.Web.Script.Serialization;
using System.Windows.Forms;
using Microsoft.Win32;

internal sealed class Heim : Form
{
    private readonly string local = Environment.GetEnvironmentVariable("LOCALAPPDATA");
    private readonly string home, bin = Path.GetDirectoryName(typeof(Heim).Assembly.Location);
    private readonly JavaScriptSerializer json = new JavaScriptSerializer();
    private readonly Panel rail = new Panel(), body = new Panel();
    private Color ink, paper, muted, line, tint;
    private string mode = "System", page = "Home";
    private int y, generation;
    private Process child;
    private Icon customIcon;
    private Snapshot state;
    private static readonly string[] names = { "Lytt", "Lytt audio", "Skriv", "Ark" };
    private bool Paired { get { return File.Exists(Path.Combine(home, "console", "heim", "membership.json")); } }
    private string Locator { get { return Path.Combine(home, "node.txt"); } }

    public sealed class Snapshot {
        public string home { get; set; }
        public string here { get; set; }
        public string[][] devices { get; set; }
        public bool recovery { get; set; }
        public long records { get; set; }
        public long used { get; set; }
        public long quota { get; set; }
    }
    public sealed class Request {
        public string image { get; set; }
        public string code { get; set; }
        public bool approved { get; set; }
        public bool removed { get; set; }
    }

    private Heim() {
        home = Path.Combine(local, "Atlify", "Home");
        var path = Path.Combine(home, "appearance.txt");
        if (File.Exists(path)) {
            string value = File.ReadAllText(path).Trim();
            if (value == "Dark" || value == "Light") mode = value;
        }
        Text = "Heim";
        StartPosition = FormStartPosition.CenterScreen;
        AutoScaleMode = AutoScaleMode.None;
        Font = new Font("Segoe UI", 10);
        ClientSize = new Size(850, 630);
        MinimumSize = new Size(820, 590);
        rail.SetBounds(0, 0, 198, ClientSize.Height);
        rail.Anchor = AnchorStyles.Top | AnchorStyles.Left | AnchorStyles.Bottom;
        body.SetBounds(199, 0, ClientSize.Width - 199, ClientSize.Height);
        body.Anchor = AnchorStyles.Top | AnchorStyles.Bottom | AnchorStyles.Left | AnchorStyles.Right;
        body.AutoScroll = true;
        Controls.AddRange(new Control[] { rail, body });
        FormClosed += delegate { Cancel(); if (customIcon != null) customIcon.Dispose(); };
        Shown += delegate { RefreshHome(); };
        ApplyTheme();
    }
    private void ApplyTheme() {
        const string key = @"HKEY_CURRENT_USER\Software\Microsoft\Windows\CurrentVersion\Themes\Personalize";
        bool dark = mode == "Dark" || (mode == "System" && object.Equals(Registry.GetValue(key, "AppsUseLightTheme", 1), 0));
        paper = ColorTranslator.FromHtml(dark ? "#0a0a0a" : "#ffffff");
        ink = ColorTranslator.FromHtml(dark ? "#ededed" : "#111111");
        muted = ColorTranslator.FromHtml(dark ? "#adadad" : "#565656");
        line = ColorTranslator.FromHtml(dark ? "#363636" : "#dedede");
        tint = ColorTranslator.FromHtml(dark ? "#161616" : "#f7f7f7");
        var icon = Path.Combine(bin, dark ? "heim-dark.ico" : "heim.ico");
        if (File.Exists(icon)) {
            var previous = customIcon;
            customIcon = new Icon(icon, 32, 32);
            Icon = customIcon;
            if (previous != null) previous.Dispose();
        }
        BackColor = line;
        body.BackColor = paper;
        rail.BackColor = tint;
    }
    private static void Clear(Panel panel) {
        while (panel.Controls.Count != 0) {
            var c = panel.Controls[0];
            var pic = c as PictureBox;
            if (pic != null && pic.Image != null) pic.Image.Dispose();
            c.Dispose();
        }
        panel.AutoScrollPosition = Point.Empty;
    }
    private void LabelAt(Control parent, string value, int x, int top, int w, int h, float size, bool bold, Color color) {
        var l = new Label { Text = value, UseMnemonic = false, ForeColor = color,
            Font = new Font("Segoe UI", size, bold ? FontStyle.Bold : FontStyle.Regular),
            TextAlign = ContentAlignment.MiddleLeft };
        l.SetBounds(x, top, w, h);
        parent.Controls.Add(l);
    }
    private Button ActionAt(Control parent, string value, int x, int top, int w, Action click, bool primary) {
        var b = new Button { Text = value, FlatStyle = FlatStyle.Flat, UseVisualStyleBackColor = false,
            BackColor = primary ? ink : parent.BackColor, ForeColor = primary ? paper : ink,
            Cursor = Cursors.Hand };
        b.FlatAppearance.BorderColor = primary ? ink : line;
        b.SetBounds(x, top, w, 38);
        b.Click += delegate { click(); };
        parent.Controls.Add(b);
        return b;
    }
    private void Write(string text, int height, bool strong) {
        LabelAt(body, text, 38, y, 540, height, strong ? 13 : 11, strong, strong ? ink : muted);
        y += height;
    }
    private void Rule() {
        var r = new Panel { BackColor = line };
        r.SetBounds(38, y + 14, 534, 1);
        body.Controls.Add(r);
        y += 30;
    }
    private void ButtonRow(string title, Action click) {
        ActionAt(body, title, 38, y + 12, 190, click, true);
        y += 64;
    }
    private void Header(string title) {
        body.SuspendLayout();
        rail.SuspendLayout();
        Clear(body);
        Clear(rail);
        var picture = new PictureBox { Image = Icon.ToBitmap(), SizeMode = PictureBoxSizeMode.Zoom };
        picture.SetBounds(20, 32, 34, 34);
        rail.Controls.Add(picture);
        LabelAt(rail, "Heim", 62, 25, 120, 46, 18, true, ink);
        int pos = 105;
        foreach (string key in new[] { "Home", "Connect apps", "Devices", "Appearance" }) {
            string target = key;
            ActionAt(rail, key, 18, pos, 162, delegate { Navigate(target); }, page == key);
            pos += 48;
        }
        LabelAt(rail, "ATLIFY  /  HOME", 20, rail.Height - 60, 165, 32, 9, true, muted);
        rail.Controls[rail.Controls.Count - 1].Anchor = AnchorStyles.Left | AnchorStyles.Bottom;
        LabelAt(body, title, 36, 24, 535, 54, 22, true, ink);
        y = 91;
        rail.ResumeLayout();
        body.ResumeLayout();
    }
    private void Cancel() {
        generation++;
        if (child != null) {
            try { if (!child.HasExited) child.Kill(); } catch (InvalidOperationException) {}
            child = null;
        }
    }
    private void Navigate(string target) {
        Cancel();
        page = target;
        if (target == "Connect apps") Connect();
        else if (target == "Appearance") Themes();
        else RefreshHome();
    }
    private void Themes() {
        Header("Appearance");
        Write("Choose the colors for Heim on this computer.", 44, false);
        foreach (string item in new[] { "System", "Light", "Dark" }) {
            string key = item;
            ActionAt(body, item, 38, y, 190, delegate {
                try {
                    Directory.CreateDirectory(home);
                    File.WriteAllText(Path.Combine(home, "appearance.txt"), key);
                    mode = key;
                    ApplyTheme();
                    Themes();
                } catch (Exception) { MessageBox.Show(this, "Could not save the appearance."); }
            }, mode == key);
            y += 48;
        }
    }
    private void ShowSetup() {
        try {
            string alias = File.ReadAllText(Path.Combine(home, "ssh-host.txt")).Trim();
            if (!Regex.IsMatch(alias, @"\A[a-zA-Z0-9][a-zA-Z0-9._-]*\z")) throw new InvalidDataException();
            Process.Start(new ProcessStartInfo(Path.Combine(home, "HomeSetup.exe"), alias) { UseShellExecute = false });
        } catch (Exception) { MessageBox.Show(this, "Check the Pi setup helper and saved SSH host."); }
    }
    private void SelectLocation() {
        using (var dialog = new OpenFileDialog { Filter = "Public home locator|*.txt", Title = "Choose node.txt from your home" }) {
            if (dialog.ShowDialog(this) != DialogResult.OK) return;
            try {
                if (new FileInfo(dialog.FileName).Length > 256) throw new InvalidDataException();
                var value = File.ReadAllText(dialog.FileName).Trim();
                if (!Regex.IsMatch(value, @"\A[a-f0-9]{64}\s+[^\s]+:\d{1,5}\z")) throw new InvalidDataException();
                Directory.CreateDirectory(home);
                if (File.Exists(Locator)) throw new InvalidDataException();
                File.WriteAllText(Locator, value);
                Navigate("Connect apps");
            } catch (Exception) { MessageBox.Show(this, "Choose the public node.txt file supplied with your home."); }
        }
    }
    private static string SizeText(long size) {
        double units = size;
        string[] labels = { "B", "KiB", "MiB", "GiB", "TiB" };
        int i = 0;
        while (units >= 1024 && i < labels.Length - 1) { units /= 1024; i++; }
        return units.ToString("0.#") + " " + labels[i];
    }
    private void Dashboard() {
        Header("Atlify Home");
        if (state == null) {
            Write("Heim stays awake so your other devices don’t have to.", 66, true);
            Write("Direct sync still works on its own. Your home keeps encrypted changes so apps can catch up when another device is offline.", 75, false);
            Rule();
            Write("1   Set up your home on Android", 38, true);
            Write("Open Heim on your phone and choose Set up home. Scan the code on your home device or display it here for a Pi.", 65, false);
            if (File.Exists(Path.Combine(home, "ssh-host.txt")) && File.Exists(Path.Combine(home, "HomeSetup.exe")))
                ButtonRow("Show setup code", ShowSetup);
            Rule();
            Write("2   Link this computer", 38, true);
            Write("Choose the apps to add and approve them together on your phone.", 48, false);
            ButtonRow("Connect apps", delegate { Navigate("Connect apps"); });
            return;
        }
        Write("Online   /   " + state.home, 40, true);
        Write("Heim holds encrypted changes until your devices can catch up.", 46, false);
        Rule();
        Write("Storage", 38, true);
        Write(SizeText(state.used) + " of " + SizeText(state.quota) + " used     ·     " + state.records + (state.records == 1 ? " encrypted record" : " encrypted records"), 34, false);
        Rule();
        Write("Access", 38, true);
        Write(state.devices.Length + (state.devices.Length == 1 ? " approval     ·     " : " approvals     ·     ") + (state.recovery ? "Recovery kit active" : "Save a recovery kit in Heim on Android"), 42, false);
        ButtonRow("Review devices", delegate { Navigate("Devices"); });
        ActionAt(body, "Refresh", 245, y - 52, 135, RefreshHome, false);
    }
    private void Devices() {
        Header("Devices");
        Write("Each row is one approval. Removing it stops future access for the listed apps. Copies on the device stay there.", 62, false);
        foreach (var entry in state.devices) {
            string id = entry[0];
            bool here = id == state.here;
            var label = entry[1].Split('\n');
            string title = (here ? "This computer" : label[0]) + "   /   " + id.Substring(0, 8);
            string apps = string.Join(", ", Array.ConvertAll(label[1].Split(','), Permission));
            Rule();
            LabelAt(body, title, 38, y, 385, 30, 11, true, ink);
            LabelAt(body, apps, 38, y+31, 385, 26, 10, false, muted);
            if (!here) ActionAt(body, "Remove", 444, y+9, 125, delegate {
                if (MessageBox.Show(this, "Remove access for " + apps + " on " + title + "?", "Heim",
                    MessageBoxButtons.YesNo, MessageBoxIcon.Warning, MessageBoxDefaultButton.Button2) == DialogResult.Yes) Remove(id);
            }, false);
            y += 60;
        }
        Rule();
        Write("Only the owner phone can approve new devices or replace the recovery kit.", 60, false);
    }
    private static string Permission(string scope) {
        scope = scope.Trim();
        if (scope == "lytt") return "Lytt progress";
        if (scope == "lytt-media") return "Lytt audio";
        return System.Globalization.CultureInfo.InvariantCulture.TextInfo.ToTitleCase(scope);
    }

    private void Connect() {
        Header("Connect apps");
        if (!File.Exists(Locator)) {
            Write("Find your home", 38, true);
            Write("Choose the public node.txt file for your home. It contains a network address and home identity. You’ll approve access on Android.", 80, false);
            ButtonRow("Choose node.txt", SelectLocation);
            return;
        }
        Write(Paired ? "Choose additional apps for this computer." : "You’ll approve Heim on this PC to view storage and remove devices. You can include apps in the same request.", 70, false);
        Rule();
        var choices = new List<CheckBox>();
        string[] scopes = { "Resume podcasts and audiobooks", "Stream, download and back up tracks", "Read and edit text drafts", "Read and edit notes" };
        for (int i=0; i<names.Length; i++) {
            string app = names[i];
            bool taken = Directory.Exists(Path.Combine(local, app == "Lytt audio" ? Path.Combine("Lytt", "audio") : app, "heim"));
            var check = new CheckBox { Text = app == "Lytt" ? "Lytt progress" : app, Tag = app == "Lytt audio" ? "lytt-media" : app.ToLowerInvariant(), Enabled = !taken, ForeColor = ink, BackColor = paper,
                Font = new Font("Segoe UI", 11, FontStyle.Bold), Cursor = Cursors.Hand };
            check.SetBounds(38, y, 159, 48);
            choices.Add(check);
            body.Controls.Add(check);
            LabelAt(body, scopes[i] + (taken ? "\nAlready set up" : ""), 206, y, 348, 48, 10, false, muted);
            y += 54;
        }
        Rule();
        Write("Lytt has two permissions. Choose either or both. Progress alone keeps your audio private. After approval, enable sync in each app.", 76, false);
        ButtonRow("Create request", delegate {
            string args = "join";
            foreach (var c in choices) if (c.Checked) args += " " + (string)c.Tag;
            if (args == "join" && Paired) { MessageBox.Show(this, "Choose an app to connect."); return; }
            Join(args);
        });
    }
    private void ShowCode(Request request) {
        Header("Approve on your phone");
        Write("In Heim on Android, choose Add computer. Compare the code and review each permission before you approve.", 60, false);
        using (var stream = new MemoryStream(Convert.FromBase64String(request.image)))
        using (var image = new Bitmap(stream)) {
            // SDK PNG uses six pixels per module including the white quiet zone.
            int modules = image.Width / 6;
            int size = modules * Math.Max(1, 338 / modules);
            var pixels = new Bitmap(size, size);
            using (var g = Graphics.FromImage(pixels)) {
                g.InterpolationMode = InterpolationMode.NearestNeighbor;
                g.PixelOffsetMode = PixelOffsetMode.Half;
                g.DrawImage(image, 0, 0, size, size);
            }
            var frame = new PictureBox { Image = pixels, BackColor = Color.White, SizeMode = PictureBoxSizeMode.CenterImage };
            frame.SetBounds(38, y+10, 344, 344);
            body.Controls.Add(frame);
        }
        LabelAt(body, "VERIFY", 406, y+95, 165, 29, 9, true, muted);
        LabelAt(body, request.code, 404, y+126, 165, 44, 18, true, ink);
        LabelAt(body, "Waiting for approval", 406, y+180, 172, 44, 10, false, muted);
        ActionAt(body, "Cancel", 406, y+241, 145, delegate { Navigate("Connect apps"); }, false);
    }
    private async Task Run(string args, Action<string> first, Action<string> completed) {
        Cancel();
        int request = generation;
        Header("Checking Heim…");
        try {
            var info = new ProcessStartInfo(Path.Combine(bin, "heim-control.exe"), args) {
                CreateNoWindow = true, UseShellExecute = false, RedirectStandardOutput = true,
                RedirectStandardError = true
            };
            using (var process = Process.Start(info)) {
                child = process;
                process.BeginErrorReadLine();
                if (first != null) {
                    string header = await process.StandardOutput.ReadLineAsync();
                    if (request != generation) return;
                    if (header == null) throw new InvalidDataException();
                    first(header);
                }
                string value = await process.StandardOutput.ReadLineAsync();
                await Task.Run(() => process.WaitForExit());
                if (request != generation) return;
                child = null;
                if (process.ExitCode != 0 || value == null) throw new InvalidDataException();
                completed(value);
            }
        } catch (Exception) {
            if (generation != request) return;
            Cancel();
            Header("Couldn’t reach Heim");
            Write("Check your home Wi-Fi and approval on the owner phone. If a request expired, check the devices list before creating a new request.", 88, false);
            ButtonRow("Try again", delegate { Navigate(page); });
        }
    }
    private async void Join(string args) {
        await Run(args, value => ShowCode(json.Deserialize<Request>(value)), value => {
            if (!json.Deserialize<Request>(value).approved) throw new InvalidDataException();
            Header("Connected");
            Write("Access approved. Open each app and enable sync in its Heim settings. You can still use the apps independently.", 80, false);
            ButtonRow("View home", delegate { Navigate("Home"); });
        });
    }
    private async void Remove(string id) {
        if (!Regex.IsMatch(id, @"\A[0-9a-f]{64}\z")) return;
        await Run("revoke " + id, null, value => {
            if (!json.Deserialize<Request>(value).removed) throw new InvalidDataException();
            RefreshHome();
        });
    }
    private async void RefreshHome() {
        state = null;
        if (!Paired) {
            if (page == "Devices") {
                Header("Devices");
                Write("Link this computer to review access to your home.", 60, false);
                ButtonRow("Connect apps", delegate { Navigate("Connect apps"); });
            } else Dashboard();
            return;
        }
        await Run("status", null, value => {
            state = json.Deserialize<Snapshot>(value);
            if (page == "Devices") Devices();
            else Dashboard();
        });
    }

    [STAThread]
    private static void Main() {
        Application.EnableVisualStyles();
        Application.SetCompatibleTextRenderingDefault(false);
        Application.Run(new Heim());
    }
}
