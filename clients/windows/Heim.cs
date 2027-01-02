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
    private Color ink, paper, muted, line, tint, accent, picked;
    private readonly ToolTip tips = new ToolTip();
    private int Span { get { return Math.Max(544,body.ClientSize.Width - 76); } }

    // Keep native button semantics and keyboard navigation, but paint a quiet
    // surface that follows the app theme and the system focus indicator.
    private sealed class PermissionBox : CheckBox {
        public Color Accent, Muted;
        public PermissionBox() {
            SetStyle(ControlStyles.UserPaint | ControlStyles.OptimizedDoubleBuffer |
                ControlStyles.ResizeRedraw | ControlStyles.AllPaintingInWmPaint, true);
        }
        protected override void OnPaint(PaintEventArgs e) {
            var g=e.Graphics;
            g.Clear(BackColor);
            int y=Height/2;
            Color mark=Enabled ? ForeColor : Checked ? Accent : Muted;
            if(Checked) {
                using(var b=new SolidBrush(mark)) g.FillRectangle(b,2,y-8,16,16);
                g.SmoothingMode=SmoothingMode.AntiAlias;
                using(var pen=new Pen(BackColor,2)) g.DrawLines(pen,new[]{
                    new Point(5,y),new Point(9,y+4),new Point(15,y-4)});
            } else {
                using(var pen=new Pen(mark)) g.DrawRectangle(pen,2,y-8,15,15);
            }
            TextRenderer.DrawText(g,Text,Font,new Rectangle(25,0,Width-25,Height),
                Enabled ? ForeColor : Muted,TextFormatFlags.VerticalCenter | TextFormatFlags.SingleLine);
            if(Focused && ShowFocusCues)
                ControlPaint.DrawFocusRectangle(g,ClientRectangle,ForeColor,BackColor);
        }
    }
    private sealed class ActionButton : Button {
        public Color Border, Hover;
        public bool Side, Sample;
        private static void DrawSample(Graphics g,Rectangle frame,bool dark) {
            using (var paper=new SolidBrush(dark ? Color.FromArgb(10,10,10) : Color.White))
            using (var nav=new SolidBrush(dark ? Color.FromArgb(40,40,40) : Color.FromArgb(236,236,236)))
            using (var ink=new SolidBrush(dark ? Color.FromArgb(237,237,237) : Color.FromArgb(17,17,17))) {
                int x=frame.X, y=frame.Y, w=frame.Width;
                g.FillRectangle(paper,frame);
                g.FillRectangle(nav,x,y,29,frame.Height);
                g.FillRectangle(ink,x+7,y+10,15,4);
                g.FillRectangle(ink,x+40,y+10,(w-52)/2,6);
                g.FillRectangle(nav,x+40,y+26,w-52,4);
                g.FillRectangle(nav,x+40,y+38,w-52,4);
                g.FillRectangle(nav,x+40,y+50,(w-52)*2/3,4);
            }
        }
        private bool hot;
        public ActionButton() {
            SetStyle(ControlStyles.UserPaint | ControlStyles.OptimizedDoubleBuffer |
                ControlStyles.ResizeRedraw | ControlStyles.AllPaintingInWmPaint, true);
        }
        protected override void OnMouseEnter(EventArgs e) { base.OnMouseEnter(e); hot=true; Invalidate(); }
        protected override void OnMouseLeave(EventArgs e) { base.OnMouseLeave(e); hot=false; Invalidate(); }
        protected override void OnPaint(PaintEventArgs e) {
            var g = e.Graphics;
            g.Clear(Parent.BackColor);
            g.SmoothingMode = SmoothingMode.AntiAlias;
            var box = new Rectangle(1, 1, Width-3, Height-3);
            using (var path = new GraphicsPath()) {
                const int d = 12;
                path.AddArc(box.Left, box.Top,d,d,180,90);
                path.AddArc(box.Right-d,box.Top,d,d,270,90);
                path.AddArc(box.Right-d,box.Bottom-d,d,d,0,90);
                path.AddArc(box.Left,box.Bottom-d,d,d,90,90);
                path.CloseFigure();
                using (var b=new SolidBrush(Enabled && hot ? Hover : BackColor)) g.FillPath(b,path);
                using (var pen=new Pen(Focused && ShowFocusCues ? ForeColor : Border)) g.DrawPath(pen,path);
            }
            var color=Enabled ? ForeColor : SystemColors.GrayText;
            var flags=TextFormatFlags.VerticalCenter | TextFormatFlags.SingleLine | TextFormatFlags.NoPrefix | TextFormatFlags.EndEllipsis;
            if(Sample) {
                var frame=new Rectangle(14,14,Width-28,64);
                DrawSample(g,frame,Text=="Dark");
                if(Text=="System") {
                    var state=g.Save();
                    g.SetClip(new Rectangle(Width/2,frame.Y,frame.Width/2,frame.Height));
                    DrawSample(g,frame,true);
                    g.Restore(state);
                }
                using (var pen=new Pen(Color.FromArgb(90,Color.Gray))) g.DrawRectangle(pen,frame);
                box.Y=81; box.Height=36;
            }
            if(Side) {
                int x=20, y=Height/2;
                using(var pen=new Pen(color,1.6f)) {
                    pen.LineJoin=LineJoin.Round;
                    if(Text=="Home") {
                        g.DrawLines(pen,new[]{new Point(x-8,y-1),new Point(x,y-8),new Point(x+8,y-1)});
                        g.DrawLines(pen,new[]{new Point(x-6,y-3),new Point(x-6,y+6),new Point(x+6,y+6),new Point(x+6,y-3)});
                        g.DrawRectangle(pen,x-2,y,4,6);
                    } else if(Text=="Connect apps") {
                        for(int i=-7;i<3;i+=9) for(int j=-7;j<3;j+=9) g.DrawRectangle(pen,x+i,y+j,5,5);
                    } else if(Text=="Devices") {
                        g.DrawRectangle(pen,x-9,y-6,13,10);g.DrawLine(pen,x-7,y+7,x,y+7);
                        using(var b=new SolidBrush(hot?Hover:BackColor))g.FillRectangle(b,x+1,y-3,7,11);
                        g.DrawRectangle(pen,x+1,y-3,7,11);
                    } else {
                        g.DrawEllipse(pen,x-7,y-7,14,14);
                        using(var b=new SolidBrush(color))g.FillPie(b,x-7,y-7,14,14,90,180);
                    }
                }
                box.X+=38; box.Width-=42; flags|=TextFormatFlags.Left;
            } else flags|=TextFormatFlags.HorizontalCenter;
            TextRenderer.DrawText(g,Text,Font,box,color,flags);
        }
    }
    private static Font Type(float size, bool strong) {
        return new Font(strong ? "Segoe UI Semibold" : "Segoe UI", size, FontStyle.Regular);
    }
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
        ClientSize = new Size(916, 636);
        DoubleBuffered = true;
        KeyPreview = true;
        KeyDown += HandleKey;
        MinimumSize = new Size(850, 580);
        rail.SetBounds(0, 0, 198, ClientSize.Height);
        rail.Anchor = AnchorStyles.Top | AnchorStyles.Left | AnchorStyles.Bottom;
        body.SetBounds(199, 0, ClientSize.Width - 199, ClientSize.Height);
        body.Anchor = AnchorStyles.Top | AnchorStyles.Bottom | AnchorStyles.Left | AnchorStyles.Right;
        body.AutoScroll = true;
        Controls.AddRange(new Control[] { rail, body });
        FormClosed += delegate { tips.Dispose(); Cancel(); if (customIcon != null) customIcon.Dispose(); };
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
        tint = ColorTranslator.FromHtml(dark ? "#121212" : "#f7f7f7");
        accent = ColorTranslator.FromHtml(dark ? "#30a46c" : "#15803d");
        picked = ColorTranslator.FromHtml(dark ? "#282828" : "#e8e8e8");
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
    private Label LabelAt(Control parent, string value, int x, int top, int w, int h, float size, bool bold, Color color) {
        var l = new Label { Text = value, UseMnemonic = false, ForeColor = color,
            Font = Type(size,bold), AutoEllipsis = true,
            TextAlign = ContentAlignment.MiddleLeft };
        l.SetBounds(x, top, w, h);
        parent.Controls.Add(l);
        return l;
    }
    private Button ActionAt(Control parent, string value, int x, int top, int w, Action click, bool primary) {
        bool side = parent == rail;
        bool inverse = primary && !side;
        var b = new ActionButton { Text = value, FlatStyle = FlatStyle.Flat, UseVisualStyleBackColor = false,
            Side=side, Border=side || inverse ? Color.Transparent : line,
            Font=Type(10, primary), BackColor = side ? (primary ? picked : tint) : inverse ? ink : paper,
            Hover=side ? picked : inverse ? Color.FromArgb(ink.R > 130 ? 210 : 50, ink.R > 130 ? 210 : 50, ink.R > 130 ? 210 : 50) : tint,
            ForeColor=inverse ? paper : ink, Cursor=Cursors.Hand, AccessibleName=value };
        b.SetBounds(x,top,w,side ? 40 : 36);
        b.Click += delegate { click(); };
        parent.Controls.Add(b);
        return b;
    }
    private void Write(string text, int height, bool strong) {
        LabelAt(body, text, 38, y, Span, height, strong ? 13 : 10, strong, strong ? ink : muted)
            .Anchor=AnchorStyles.Left|AnchorStyles.Right|AnchorStyles.Top;
        y += height;
    }
    private void Rule() {
        var r = new Panel { BackColor = line };
        r.SetBounds(38, y + 14, Span, 1);
        r.Anchor=AnchorStyles.Left|AnchorStyles.Right|AnchorStyles.Top;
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
        picture.SetBounds(22,24,30,30);
        rail.Controls.Add(picture);
        LabelAt(rail,"Heim",62,17,120,43,15,true,ink);
        int pos = 90, shortcut = 1;
        foreach (string key in new[] { "Home", "Connect apps", "Devices", "Appearance" }) {
            string target=key;
            var tab=ActionAt(rail,key,12,pos,174,delegate { Navigate(target); },page==key);
            tips.SetToolTip(tab,"Ctrl+" + shortcut++);
            pos += 43;
        }
        LabelAt(rail,"This computer",22,rail.Height-56,152,30,10,false,muted)
            .Anchor=AnchorStyles.Left|AnchorStyles.Bottom;
        LabelAt(body,title,36,22,Span-120,45,20,true,ink);
        y=82;
        rail.ResumeLayout();
        body.ResumeLayout();
    }
    private void HandleKey(object sender, KeyEventArgs e) {
        if(child != null) return;
        if(e.KeyCode==Keys.F5 && Paired) Navigate(page);
        else if(e.Control && e.KeyCode>=Keys.D1 && e.KeyCode<=Keys.D4)
            Navigate(new[]{"Home","Connect apps","Devices","Appearance"}[e.KeyValue-(int)Keys.D1]);
        else return;
        e.SuppressKeyPress=true;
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
        int x=38, w=Math.Min(194,(Span-28)/3);
        y += 12;
        foreach (string item in new[] { "System", "Light", "Dark" }) {
            string key = item;
            var choice=(ActionButton)ActionAt(body, item, x, y, w, delegate {
                try {
                    Directory.CreateDirectory(home);
                    File.WriteAllText(Path.Combine(home, "appearance.txt"), key);
                    mode = key;
                    ApplyTheme();
                    Themes();
                } catch (Exception) { MessageBox.Show(this, "Could not save the appearance."); }
            }, mode == key);
            choice.Sample=true;
            choice.Height=120;
            choice.AccessibleDescription=mode==key?"Selected":"Choose this appearance";
            x += w+14;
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
        var refresh=ActionAt(body,"Refresh",Span-56,27,94,RefreshHome,false);
        refresh.Anchor=AnchorStyles.Top | AnchorStyles.Right;
        tips.SetToolTip(refresh,"Check home status (F5)");
        var dot=new Panel { BackColor=paper };
        dot.SetBounds(39,71,10,10);
        dot.Paint += delegate(object sender,PaintEventArgs e) {
            e.Graphics.SmoothingMode=SmoothingMode.AntiAlias;
            using(var brush=new SolidBrush(accent))e.Graphics.FillEllipse(brush,0,0,9,9);
        };
        body.Controls.Add(dot);
        LabelAt(body,"Connected",55,62,110,26,10,true,accent);
        LabelAt(body,"Encrypted storage",158,62,240,26,10,false,muted);
        y=120;
        long free=Math.Max(0,state.quota-state.used);
        double ratio=state.quota==0 ? 0 : Math.Min(1,(double)state.used/state.quota);
        Write("Home storage",30,true);
        LabelAt(body,SizeText(state.used)+" used",38,y,Span/2,40,17,true,ink);
        RightText(SizeText(free)+" available",y+7,11);
        y+=50;
        var meter=new Panel {BackColor=picked,AccessibleName="Home storage used",AccessibleDescription=Math.Round(ratio*100)+" percent"};
        meter.SetBounds(38,y,Span,9);
        meter.Anchor=AnchorStyles.Left|AnchorStyles.Top|AnchorStyles.Right;
        meter.Paint += delegate(object sender,PaintEventArgs e) {
            using(var b=new SolidBrush(ink)) e.Graphics.FillRectangle(b,0,0,(int)Math.Round(meter.ClientSize.Width*ratio),meter.Height);
        };
        meter.Resize += delegate {meter.Invalidate();};
        body.Controls.Add(meter);
        y+=18;
        Write(SizeText(state.quota)+" limit    ·    "+state.records.ToString("N0")+(state.records==1?" encrypted record":" encrypted records"),30,false);
        y+=10;
        Rule();
        var grants=new List<string>();
        foreach(var name in names) if(Installed(name)) grants.Add(name=="Lytt"?"Lytt progress":name);
        Summary("Apps on this computer",grants.Count>0 ? string.Join("  ·  ",grants.ToArray()) : "Choose the apps that can use this home.",
            "Connect apps",delegate {Navigate("Connect apps");});
        Rule();
        Summary("Device access",state.devices.Length+(state.devices.Length==1?" approval":" approvals")+" for devices and apps",
            "Review access",delegate {Navigate("Devices");});
        Rule();
        Summary("Recovery kit",state.recovery?"A recovery kit is active. Keep it somewhere safe.":"Save a recovery kit in Heim on your phone.",null,null);
    }
    private bool Installed(string app) {
        string folder=app=="Lytt audio" ? Path.Combine("Lytt","audio") : app;
        return File.Exists(Path.Combine(local,folder,"heim","membership.json"));
    }
    private void RightText(string text,int top,float size) {
        var label=LabelAt(body,text,Span-186,top,224,30,size,false,muted);
        label.Anchor=AnchorStyles.Right|AnchorStyles.Top;
        label.TextAlign=ContentAlignment.MiddleRight;
    }
    private void Summary(string title,string detail,string action,Action click) {
        LabelAt(body,title,38,y,Span-164,29,12,true,ink).Anchor=AnchorStyles.Left|AnchorStyles.Right|AnchorStyles.Top;
        LabelAt(body,detail,38,y+29,action==null?Span:Span-152,31,10,false,muted)
            .Anchor=AnchorStyles.Left|AnchorStyles.Right|AnchorStyles.Top;
        if(action!=null) ActionAt(body,action,Span-94,y+11,132,click,false).Anchor=AnchorStyles.Right|AnchorStyles.Top;
        y+=63;
    }
    private void Devices() {
        Header("Devices");
        Write("Review each approval separately. Removing access keeps existing copies on that device.", 52, false);
        foreach (var entry in state.devices) {
            string id = entry[0];
            bool here = id == state.here;
            var label = entry[1].Split('\n');
            string title = (here ? "This computer" : label[0]) + "   ·   " + id.Substring(0,8);
            string apps = string.Join(", ", Array.ConvertAll(label[1].Split(','), Permission));
            Rule();
            LabelAt(body,title,38,y,Span-148,30,11,true,ink).Anchor=AnchorStyles.Left|AnchorStyles.Top|AnchorStyles.Right;
            LabelAt(body,apps,38,y+31,Span-148,26,10,false,muted).Anchor=AnchorStyles.Left|AnchorStyles.Top|AnchorStyles.Right;
            if (!here) ActionAt(body, "Remove", Span-76, y+9, 114, delegate {
                if (MessageBox.Show(this, "Remove access for " + apps + " on " + title + "?", "Heim",
                    MessageBoxButtons.YesNo, MessageBoxIcon.Warning, MessageBoxDefaultButton.Button2) == DialogResult.Yes) Remove(id);
            }, false).Anchor=AnchorStyles.Right|AnchorStyles.Top;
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
        Write(Paired ? "Choose apps for this computer. Approve the request in Heim on your phone." : "Approve this computer on your phone to see storage and manage access. You can include apps in the same request.", 54, false);
        Rule();
        var choices = new List<CheckBox>();
        string[] scopes = { "Resume podcasts and audiobooks", "Stream, download and back up tracks", "Read and edit text drafts", "Read and edit notes" };
        for (int i=0; i<names.Length; i++) {
            string app = names[i];
            bool taken = Installed(app) || Directory.Exists(Path.Combine(local, app == "Lytt audio" ? Path.Combine("Lytt", "audio") : app, "heim"));
            var check = new PermissionBox { Accent=accent, Muted=muted, Text = app == "Lytt" ? "Lytt progress" : app, Tag = app == "Lytt audio" ? "lytt-media" : app.ToLowerInvariant(), Enabled = !taken, ForeColor = ink, BackColor = paper,
                Font=Type(10,true), Checked=Installed(app), Cursor=taken?Cursors.Default:Cursors.Hand };
            check.SetBounds(38, y, 159, 48);
            choices.Add(check);
            body.Controls.Add(check);
            string detail=scopes[i];
            if(taken) detail += Environment.NewLine + (check.Checked ? "Already connected" : "Setup started");
            check.AccessibleDescription=detail;
            LabelAt(body,detail,206,y,Span-172,48,10,false,muted).Anchor=AnchorStyles.Left|AnchorStyles.Right|AnchorStyles.Top;
            y += 56;
        }
        Rule();
        Write("Choose either Lytt permission or both. Progress alone keeps audio on your devices. After approval, enable sync inside each app.", 63, false);
        ButtonRow("Create request", delegate {
            string args = "join";
            foreach (var c in choices) if (c.Enabled && c.Checked) args += " " + (string)c.Tag;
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
