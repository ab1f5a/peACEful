# peACEful

在任务管理器里给 ACE 调好优先级、选好 CPU，进程一重启，又得手动改一遍。peACEful 就是用来省掉这几次点击的。

**Windows 11 x64**　[下载安装版](https://github.com/ab1f5a/peACEful/releases/latest/download/peACEful-Setup.exe) · [下载独立版](https://github.com/ab1f5a/peACEful/releases/latest/download/peACEful.exe) · [所有版本](https://github.com/ab1f5a/peACEful/releases)

两个版本里是同一个程序。下载独立版，放到任意本地文件夹就能运行，换电脑也只需要拷这一个 EXE。安装版可以选路径，会顺手建好桌面快捷方式。两种用法都不需要装 Rust 或额外下载 DLL。

## 打开后没看到窗口？

看一下任务栏右下角，绿色叶子可能藏在折叠菜单里。左键打开面板，右键可以改检查间隔、开关自启，或者点「立即优化」。

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="docs/panel-dark.png">
  <img src="docs/panel-light.png" width="560" alt="peACEful 面板示例，显示三个进程的状态和最近的操作日志">
</picture>

关闭面板后程序还在托盘里。要彻底关掉，右键叶子选「退出」。

## 具体改了什么

启动时查一次，之后默认每 30 秒查一次。只按文件名匹配 `ACE-Tray.exe`、`SGuard64.exe` 和 `SGuardSvc64.exe`。

- 优先级调到「低」，也就是 Windows 的 `Idle` 优先级类。
- CPU 相关性选最后一个逻辑处理器。比如任务管理器里列出了 CPU 0 到 CPU 31，就只选 CPU 31。
- 尝试开启效能模式（EcoQoS）。有些系统会返回错误 1，日志里能看到。

前两项都确认生效，面板就显示「已优化」。实际改动一个进程记一次，下一轮检查发现设置没变就不再计数。所以开一次游戏，「ACE 已运行」可能加 1，「累计优化」加 3。

检查间隔可以选 5、10、30、60、120 或 300 秒。换电脑后会重新识别 CPU，设置和统计留在原来那台电脑上。多处理器组的机器用默认 CPU 集，属于软相关性，个别线程仍可能跑到其他 CPU 上。

## 使用前留意

调低优先级、把几个进程放在同一个逻辑处理器上，可能影响游戏或反作弊组件的运行。退出 peACEful 会停止检查，**已经改过的设置会保留到目标进程退出**。遇到异常，先退出 peACEful，再重启游戏。使用前请确认游戏规则允许，详见[用户协议与免责声明](AGREEMENT.txt)。

手动启动需要管理员权限。遇到能查询但不能修改的进程，程序会临时启用管理员令牌已有的 `SeDebugPrivilege`，拿到调度设置所需的句柄后立即恢复。代码在 [process.rs](src/process.rs)。

开机自启默认关闭。开启后由 Windows 任务计划程序在当前管理员登录时启动，通常不再弹 UAC。自启使用 `%ProgramFiles%\peACEful` 里的副本。如果程序放在其他地方，开启前会先询问是否复制。

## 卸载

先取消「开机自启」，再从托盘退出。删除程序、桌面快捷方式和自启副本即可。想连统计一起清掉，可以删除注册表项 `HKCU\Software\peACEful`。最近 200 条日志只放在内存里，退出就清空。

## 自己编译

在 Windows x64 上装好 Rust 和 PowerShell 7，在仓库根目录运行下面的脚本。发布包使用 `x86_64-pc-windows-gnu` 工具链构建。

```powershell
.\release.ps1
```

脚本会跑测试，编译本体和安装程序，再检查安装出来的文件和快捷方式。两个 EXE 都在 `dist\` 下，未签名。
