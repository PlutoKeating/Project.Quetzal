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
    private const string DarkTheme = "dark";
    private const string LightTheme = "light";

    public MainWindow()
    {
        InitializeComponent();
        Title = "GleanIt";
        var saved = ReadTheme();
        ThemeToggle.IsChecked = saved is LightTheme or "morning";
        ApplyTheme();
        if (saved == "morning") SaveTheme(LightTheme);
    }

    private void ApplyTheme()
    {
        var light = ThemeToggle.IsChecked == true;
        Shell.RequestedTheme = light ? ElementTheme.Light : ElementTheme.Dark;
        SunGlyph.Visibility = light ? Visibility.Collapsed : Visibility.Visible;
        MoonGlyph.Visibility = light ? Visibility.Visible : Visibility.Collapsed;
    }

    private static bool IsPreferenceUnavailable(Exception error) =>
        error is IOException or UnauthorizedAccessException or System.Security.SecurityException;

    private string? ReadTheme()
    {
        try
        {
            return Registry.GetValue(PreferenceKey, "Theme", null) as string;
        }
        catch (Exception error) when (IsPreferenceUnavailable(error))
        {
            StatusText.Text = "无法读取外观偏好，本次使用深色。";
            return null;
        }
    }

    private void SaveTheme(string theme)
    {
        try
        {
            Registry.SetValue(PreferenceKey, "Theme", theme);
        }
        catch (Exception error) when (IsPreferenceUnavailable(error))
        {
            StatusText.Text = "外观已切换，但无法在重启后保留。";
        }
    }

    private void OnThemeClick(object sender, RoutedEventArgs e)
    {
        ApplyTheme();
        SaveTheme(ThemeToggle.IsChecked == true ? LightTheme : DarkTheme);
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
