namespace Quetzalcoatl.App;

using System.ComponentModel;
using System.Diagnostics;
using Microsoft.UI.Xaml;
using Microsoft.Win32;

/// <summary>最小治理外壳：说明治理面在哪里，并提供一个打开本机治理面的按钮。</summary>
public sealed partial class MainWindow : Window
{
    // Unpackaged WinUI shell: HKCU does not require package identity or elevation.
    private const string PreferenceKey = @"HKEY_CURRENT_USER\Software\GleanIt\Appearance";
    public MainWindow()
    {
        InitializeComponent();
        Title = "GleanIt";
        try { Morning.IsChecked = Registry.GetValue(PreferenceKey, "Theme", null) as string == "morning"; }
        catch (Exception error) when (IsPreferenceUnavailable(error)) { Morning.IsChecked = false; }
        ApplyTheme();
    }

    private void ApplyTheme() => Shell.RequestedTheme = Morning.IsChecked == true ? ElementTheme.Light : ElementTheme.Dark;

    private static bool IsPreferenceUnavailable(Exception error) =>
        error is IOException or UnauthorizedAccessException or System.Security.SecurityException;

    private void OnThemeClick(object sender, RoutedEventArgs e)
    {
        ApplyTheme();
        try { Registry.SetValue(PreferenceKey, "Theme", Morning.IsChecked == true ? "morning" : "dark"); }
        catch (Exception error) when (IsPreferenceUnavailable(error)) { /* Keep the live selection. */ }
    }

    private void OnOpenGovernance(object sender, RoutedEventArgs e)
    {
        _ = sender;
        _ = e;
        StatusText.Text = TryRunQzOpen()
            ? "已请求打开本机治理面。"
            : "没有找到 qz 命令；请在终端运行 qz open。";
    }

    private static bool TryRunQzOpen()
    {
        try
        {
            var start = new ProcessStartInfo("qz", "open")
            {
                UseShellExecute = false,
                CreateNoWindow = true,
            };
            using var process = Process.Start(start);
            return process is not null;
        }
        catch (Win32Exception)
        {
            return false;
        }
        catch (InvalidOperationException)
        {
            return false;
        }
    }
}
