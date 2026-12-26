using System.Diagnostics;
using System.IO.Compression;
using System.Reflection;
using System.Text.Json;
using System.Text.Json.Nodes;
using Microsoft.Win32;

namespace SisrSetup;

internal static class Program
{
    [STAThread]
    static void Main()
    {
        ApplicationConfiguration.Initialize();
        Application.Run(new SetupForm());
    }
}

internal sealed class SetupForm : Form
{
    private readonly TextBox _dirBox;
    private readonly CheckBox _desktopShortcut;
    private readonly ProgressBar _progress;
    private readonly Label _status;
    private readonly Button _installBtn;
    private readonly Button _browseBtn;

    public SetupForm()
    {
        Text = "SISR Studio 安装程序";
        try
        {
            var exeIcon = Icon.ExtractAssociatedIcon(Environment.ProcessPath ?? Application.ExecutablePath);
            if (exeIcon is not null) Icon = exeIcon;
        }
        catch { }
        FormBorderStyle = FormBorderStyle.FixedDialog;
        MaximizeBox = false;
        StartPosition = FormStartPosition.CenterScreen;
        ClientSize = new Size(520, 240);
        Font = new Font("Microsoft YaHei UI", 9.5f);

        var title = new Label
        {
            Text = "SISR Studio (GIH 屏蔽与映射套件)",
            Font = new Font("Microsoft YaHei UI", 12f, FontStyle.Bold),
            Location = new Point(20, 16),
            AutoSize = true
        };
        var subtitle = new Label
        {
            Text = "所有程序文件、驱动安装包与配置数据均保存在您选择的安装目录下。",
            ForeColor = Color.DimGray,
            Location = new Point(20, 46),
            AutoSize = true
        };
        var dirLabel = new Label
        {
            Text = "安装目录：",
            Location = new Point(20, 82),
            AutoSize = true
        };
        _dirBox = new TextBox
        {
            Text = Path.Combine(Environment.GetFolderPath(Environment.SpecialFolder.ProgramFiles), "SISR Studio"),
            Location = new Point(95, 79),
            Width = 315
        };
        _browseBtn = new Button
        {
            Text = "浏览...",
            Location = new Point(418, 77),
            Width = 80,
            Height = 28
        };
        _browseBtn.Click += (_, _) =>
        {
            using var dlg = new FolderBrowserDialog { SelectedPath = _dirBox.Text };
            if (dlg.ShowDialog(this) == DialogResult.OK)
                _dirBox.Text = dlg.SelectedPath;
        };

        _desktopShortcut = new CheckBox
        {
            Text = "创建桌面快捷方式",
            Checked = true,
            Location = new Point(20, 118),
            AutoSize = true
        };

        _progress = new ProgressBar
        {
            Location = new Point(20, 152),
            Width = 478,
            Height = 20,
            Style = ProgressBarStyle.Continuous
        };
        _status = new Label
        {
            Text = "准备就绪",
            Location = new Point(20, 180),
            Width = 350,
            AutoSize = false
        };
        _installBtn = new Button
        {
            Text = "开始安装",
            Location = new Point(398, 184),
            Width = 100,
            Height = 34
        };
        _installBtn.Click += async (_, _) => await RunInstallAsync();

        Controls.AddRange(new Control[]
        {
            title, subtitle, dirLabel, _dirBox, _browseBtn, _desktopShortcut, _progress, _status, _installBtn
        });
    }

    private void SetStatus(string text, int pct)
    {
        if (InvokeRequired)
        {
            Invoke(() => SetStatus(text, pct));
            return;
        }
        _status.Text = text;
        _progress.Value = Math.Clamp(pct, 0, 100);
    }

    private async Task RunInstallAsync()
    {
        string targetDir = _dirBox.Text.Trim();
        if (string.IsNullOrWhiteSpace(targetDir))
        {
            MessageBox.Show(this, "请选择有效的安装目录。", "提示", MessageBoxButtons.OK, MessageBoxIcon.Warning);
            return;
        }

        var running = Process.GetProcessesByName("SISR Studio");
        if (running.Length > 0)
        {
            var ans = MessageBox.Show(
                this,
                "检测到 SISR Studio 正在运行。\n\n点击「是」将自动关闭正在运行的 SISR Studio 并继续安装；\n点击「否」取消安装。",
                "检测到程序正在运行",
                MessageBoxButtons.YesNo,
                MessageBoxIcon.Warning);
            if (ans != DialogResult.Yes)
                return;

            SetStatus("正在关闭正在运行的 SISR Studio...", 5);
            foreach (var p in running)
            {
                try
                {
                    if (!p.HasExited)
                    {
                        p.CloseMainWindow();
                        if (!p.WaitForExit(2500))
                        {
                            p.Kill(true);
                            p.WaitForExit(3000);
                        }
                    }
                }
                catch { }
            }
            await Task.Delay(500);
        }

        _installBtn.Enabled = false;
        _browseBtn.Enabled = false;
        _dirBox.Enabled = false;

        try
        {
            SetStatus("正在解压程序文件到安装目录...", 15);
            await Task.Run(() => ExtractPayload(targetDir));

            SetStatus("正在检查 HidHide 驱动状态...", 55);
            var existingCodes = FindHidHideProductCodes();
            bool hidHideSys = File.Exists(Path.Combine(Environment.SystemDirectory, "drivers", "HidHide.sys"));
            string hidHideExe = Path.Combine(targetDir, "Drivers", "HidHide-1.5.230-x64.exe");

            if (File.Exists(hidHideExe))
            {
                if (existingCodes.Count > 0 || hidHideSys)
                {
                    var ans = MessageBox.Show(
                        this,
                        "检测到系统已安装 HidHide。\n\n点击「是」将删除原有 HidHide 配置数据并重新安装内置版本（1.5.230）；\n点击「否」跳过 HidHide 安装。",
                        "检测到已有 HidHide",
                        MessageBoxButtons.YesNo,
                        MessageBoxIcon.Warning);

                    if (ans == DialogResult.Yes)
                    {
                        SetStatus("正在卸载旧版 HidHide 并清理配置数据...", 65);
                        await Task.Run(() =>
                        {
                            foreach (var code in existingCodes)
                                RunProcess("msiexec.exe", $"/x {code} /qn /norestart");
                            CleanHidHideData();
                        });
                        SetStatus("正在重新安装内置 HidHide 驱动...", 78);
                        await Task.Run(() => RunProcess(hidHideExe, "/exenoui /qn /norestart"));
                    }
                }
                else
                {
                    SetStatus("正在安装内置 HidHide 驱动...", 75);
                    await Task.Run(() => RunProcess(hidHideExe, "/exenoui /qn /norestart"));
                }
            }

            string usbipExe = Path.Combine(targetDir, "Drivers", "USBip-0.9.8.1-x64.exe");
            bool usbipSys =
                File.Exists(Path.Combine(Environment.SystemDirectory, "drivers", "mausbip.sys")) ||
                File.Exists(Path.Combine(Environment.SystemDirectory, "drivers", "usbip2_ude.sys")) ||
                File.Exists(@"C:\Program Files\USBip\unins000.exe") ||
                Registry.LocalMachine.OpenSubKey(@"SYSTEM\CurrentControlSet\Services\usbip2_ude") != null ||
                Registry.LocalMachine.OpenSubKey(@"SYSTEM\CurrentControlSet\Services\mausbip") != null;
            if (File.Exists(usbipExe))
            {
                bool doUsbip = true;
                bool uninstallFirst = false;
                if (usbipSys)
                {
                    var ans = MessageBox.Show(
                        this,
                        "检测到系统已安装 USB/IP 虚拟总线驱动。\n\n点击「是」将卸载旧版并重新安装内置版本（0.9.8.1）；\n点击「否」跳过安装，直接沿用当前驱动。",
                        "检测到已有 USB/IP",
                        MessageBoxButtons.YesNo,
                        MessageBoxIcon.Question);
                    doUsbip = ans == DialogResult.Yes;
                    uninstallFirst = doUsbip;
                }
                if (doUsbip)
                {
                    if (uninstallFirst)
                    {
                        string usbipUninst = @"C:\Program Files\USBip\unins000.exe";
                        if (File.Exists(usbipUninst))
                        {
                            SetStatus("正在卸载旧版 USB/IP 驱动...", 84);
                            await Task.Run(() => RunProcess(usbipUninst, "/VERYSILENT /NORESTART"));
                        }
                    }
                    SetStatus("正在安装内置 USB/IP 虚拟总线驱动...", 88);
                    await Task.Run(() => RunProcess(usbipExe, "/VERYSILENT /NORESTART"));
                }
            }

            // Remove extra desktop shortcuts created by HidHide / USBip driver installers
            string pubDesktop = Environment.GetFolderPath(Environment.SpecialFolder.CommonDesktopDirectory);
            foreach (var extra in new[] { "HidHide Configuration Client.lnk", "USBip.lnk" })
            {
                try { File.Delete(Path.Combine(pubDesktop, extra)); } catch { }
            }

            SetStatus("正在创建快捷方式...", 95);
            string exePath = Path.Combine(targetDir, "SISR Studio.exe");
            if (_desktopShortcut.Checked)
            {
                string desktopLnk = Path.Combine(Environment.GetFolderPath(Environment.SpecialFolder.DesktopDirectory), "SISR Studio.lnk");
                CreateShortcut(desktopLnk, exePath, targetDir);
            }
            string startDir = Path.Combine(Environment.GetFolderPath(Environment.SpecialFolder.CommonPrograms), "SISR Studio");
            Directory.CreateDirectory(startDir);
            CreateShortcut(Path.Combine(startDir, "SISR Studio.lnk"), exePath, targetDir);
            string uninstExe = Path.Combine(targetDir, "Uninstall.exe");
            if (File.Exists(uninstExe))
            {
                CreateShortcut(Path.Combine(startDir, "卸载 SISR Studio.lnk"), uninstExe, targetDir);
                RegisterUninstall(targetDir, exePath, uninstExe);
            }

            SetStatus("安装完成！", 100);
            MessageBox.Show(
                this,
                $"SISR Studio 已成功安装到：\n{targetDir}\n\n请自行重启 Steam 后再启动 SISR Studio。",
                "安装完成",
                MessageBoxButtons.OK,
                MessageBoxIcon.Information);
            Close();
        }
        catch (Exception ex)
        {
            MessageBox.Show(this, $"安装过程中发生错误：\n{ex.Message}", "安装失败", MessageBoxButtons.OK, MessageBoxIcon.Error);
            _installBtn.Enabled = true;
            _browseBtn.Enabled = true;
            _dirBox.Enabled = true;
        }
    }

    private static void ExtractPayload(string targetDir)
    {
        Directory.CreateDirectory(targetDir);
        using var stream = Assembly.GetExecutingAssembly().GetManifestResourceStream("payload.zip")
            ?? throw new InvalidOperationException("安装包内缺少程序载荷。");
        using var archive = new ZipArchive(stream, ZipArchiveMode.Read);
        foreach (var entry in archive.Entries)
        {
            string destPath = Path.GetFullPath(Path.Combine(targetDir, entry.FullName));
            if (!destPath.StartsWith(Path.GetFullPath(targetDir), StringComparison.OrdinalIgnoreCase))
                continue;
            if (string.IsNullOrEmpty(entry.Name))
            {
                Directory.CreateDirectory(destPath);
            }
            else
            {
                Directory.CreateDirectory(Path.GetDirectoryName(destPath)!);
                entry.ExtractToFile(destPath, overwrite: true);
            }
        }
        string dataDir = Path.Combine(targetDir, "Data");
        Directory.CreateDirectory(dataDir);
        foreach (var stale in new[] { "gih_known_devices.json", "gih_state.json" })
        {
            string p = Path.Combine(dataDir, stale);
            try { if (File.Exists(p)) File.Delete(p); } catch { }
        }
        // Reset remembered shielding state on install while preserving user preferences
        // such as MsGyroCurve, LiveSync, BackupDirectory, Retention and Confirm.
        string settingsPath = Path.Combine(dataDir, "settings.json");
        try
        {
            if (File.Exists(settingsPath))
            {
                var node = JsonNode.Parse(File.ReadAllText(settingsPath)) as JsonObject;
                if (node != null)
                {
                    node.Remove("GihShieldEnabled");
                    node.Remove("ShieldMode");
                    File.WriteAllText(settingsPath, node.ToJsonString(new JsonSerializerOptions { WriteIndented = false }));
                }
            }
        }
        catch { }
    }

    private static List<string> FindHidHideProductCodes()
    {
        var codes = new List<string>();
        string[] roots =
        {
            @"SOFTWARE\Microsoft\Windows\CurrentVersion\Uninstall",
            @"SOFTWARE\WOW6432Node\Microsoft\Windows\CurrentVersion\Uninstall"
        };
        foreach (var rootPath in roots)
        {
            using var root = Registry.LocalMachine.OpenSubKey(rootPath);
            if (root == null) continue;
            foreach (var subName in root.GetSubKeyNames())
            {
                using var sub = root.OpenSubKey(subName);
                var name = sub?.GetValue("DisplayName") as string;
                if (name != null && name.Contains("HidHide", StringComparison.OrdinalIgnoreCase))
                {
                    if (subName.StartsWith("{") && subName.EndsWith("}"))
                        codes.Add(subName);
                }
            }
        }
        return codes;
    }

    private static void CleanHidHideData()
    {
        string[] dirs =
        {
            Path.Combine(Environment.GetFolderPath(Environment.SpecialFolder.CommonApplicationData), "Nefarius Software Solutions e.U.", "HidHide"),
            Path.Combine(Environment.GetFolderPath(Environment.SpecialFolder.ApplicationData), "Nefarius Software Solutions e.U.", "HidHide"),
            Path.Combine(Environment.GetFolderPath(Environment.SpecialFolder.LocalApplicationData), "Nefarius Software Solutions e.U.", "HidHide"),
        };
        foreach (var d in dirs)
        {
            try { if (Directory.Exists(d)) Directory.Delete(d, true); } catch { }
        }
    }

    private static int RunProcess(string file, string args)
    {
        using var p = Process.Start(new ProcessStartInfo(file, args)
        {
            UseShellExecute = false,
            CreateNoWindow = true
        });
        if (p == null) return -1;
        p.WaitForExit();
        return p.ExitCode;
    }

    private static void RestartSteamAndLaunch(string studioExe)
    {
        string steamExe = Path.Combine(Environment.GetFolderPath(Environment.SpecialFolder.ProgramFilesX86), "Steam", "steam.exe");
        if (!File.Exists(steamExe))
        {
            try
            {
                using var k = Registry.CurrentUser.OpenSubKey(@"Software\Valve\Steam");
                var p = k?.GetValue("SteamExe") as string;
                if (!string.IsNullOrWhiteSpace(p) && File.Exists(p))
                    steamExe = p.Replace('/', '\\');
            }
            catch { }
        }

        if (File.Exists(steamExe))
        {
            RunProcess(steamExe, "-shutdown");
            for (int i = 0; i < 20; i++)
            {
                if (Process.GetProcessesByName("steam").Length == 0) break;
                Thread.Sleep(400);
            }
            foreach (var p in Process.GetProcessesByName("steam"))
            {
                try { p.Kill(true); } catch { }
            }
            Thread.Sleep(600);
        }

        string? rungameId = null;
        try
        {
            using var reg = Process.Start(new ProcessStartInfo(studioExe, "--register-steam")
            {
                UseShellExecute = false,
                RedirectStandardOutput = true,
                CreateNoWindow = true,
                WorkingDirectory = Path.GetDirectoryName(studioExe) ?? ""
            });
            if (reg != null)
            {
                string stdout = reg.StandardOutput.ReadToEnd();
                reg.WaitForExit(10000);
                foreach (var line in stdout.Split('\n'))
                {
                    var trimmed = line.Trim();
                    if (trimmed.StartsWith("RUNGAMEID=", StringComparison.Ordinal))
                        rungameId = trimmed["RUNGAMEID=".Length..];
                }
            }
        }
        catch { }

        if (File.Exists(steamExe))
        {
            Process.Start(new ProcessStartInfo(steamExe) { UseShellExecute = true });
            Thread.Sleep(3500);
        }

        if (!string.IsNullOrEmpty(rungameId))
        {
            Process.Start(new ProcessStartInfo($"steam://rungameid/{rungameId}") { UseShellExecute = true });
        }
        else
        {
            Process.Start(new ProcessStartInfo(studioExe)
            {
                UseShellExecute = true,
                WorkingDirectory = Path.GetDirectoryName(studioExe) ?? ""
            });
        }
    }

    private static void RegisterUninstall(string installDir, string exePath, string uninstExe)
    {
        try
        {
            using var key = Registry.LocalMachine.CreateSubKey(@"SOFTWARE\Microsoft\Windows\CurrentVersion\Uninstall\SISRStudio");
            key?.SetValue("DisplayName", "SISR Studio (GIH)");
            key?.SetValue("DisplayVersion", "1.0.0");
            key?.SetValue("Publisher", "SISR Studio");
            key?.SetValue("InstallLocation", installDir);
            key?.SetValue("DisplayIcon", exePath);
            key?.SetValue("UninstallString", $"\"{uninstExe}\"");
            key?.SetValue("NoModify", 1, RegistryValueKind.DWord);
            key?.SetValue("NoRepair", 1, RegistryValueKind.DWord);
        }
        catch { }
    }

    private static void CreateShortcut(string lnkPath, string targetExe, string workDir)
    {
        string ps = $"$s=(New-Object -COM WScript.Shell).CreateShortcut('{lnkPath.Replace("'", "''")}');" +
                    $"$s.TargetPath='{targetExe.Replace("'", "''")}';" +
                    $"$s.WorkingDirectory='{workDir.Replace("'", "''")}';" +
                    "$s.Save()";
        RunProcess("powershell.exe", $"-NoProfile -ExecutionPolicy Bypass -Command \"{ps}\"");
    }
}
