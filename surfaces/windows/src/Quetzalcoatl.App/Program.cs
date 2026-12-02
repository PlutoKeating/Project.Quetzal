using System.Runtime.InteropServices;
using System.Threading;
using Microsoft.UI.Dispatching;
using Microsoft.UI.Xaml;

namespace Quetzalcoatl.App;

/// <summary>
/// 自定义入口：Velopack 钩子必须在 WinUI/XAML 初始化之前完成，普通启动才进入 XAML。
/// </summary>
public static class Program
{
    [DllImport("Microsoft.ui.xaml.dll")]
    private static extern void XamlCheckProcessRequirements();

    [STAThread]
    public static int Main(string[] args)
    {
        if (VelopackHooks.TryRun(args, out var exitCode))
        {
            return exitCode;
        }

        XamlCheckProcessRequirements();
        WinRT.ComWrappersSupport.InitializeComWrappers();
        Application.Start(_ =>
        {
            var queue = DispatcherQueue.GetForCurrentThread();
            var context = new DispatcherQueueSynchronizationContext(queue);
            SynchronizationContext.SetSynchronizationContext(context);
            _ = new App();
        });
        return 0;
    }
}
