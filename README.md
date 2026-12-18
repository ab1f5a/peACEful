<p align="center">
  <img src="docs/leaf.png" width="96" height="96" alt="peACEful">
</p>

<h1 align="center">peACEful</h1>

<p align="center">
  <b>Windows 下的 ACE 进程调度工具</b><br>
  常驻系统托盘。检测到 ACE 进程后，自动调整优先级和 CPU 相关性，并尝试启用效能模式。
</p>

<p align="center">
  <a href="https://github.com/ab1f5a/peACEful/releases/latest"><img src="https://img.shields.io/github/v/release/ab1f5a/peACEful?style=for-the-badge&amp;logo=github&amp;label=release&amp;color=098665" alt="最新版本"></a>
  <a href="https://github.com/ab1f5a/peACEful/releases"><img src="https://img.shields.io/github/downloads/ab1f5a/peACEful/total?style=for-the-badge&amp;label=downloads&amp;color=0078D4" alt="累计下载量"></a>
</p>

<p align="center">
  <img src="https://img.shields.io/badge/Windows-11%20x64-0078D4?style=flat-square" alt="Windows 11 x64">
  <a href="Cargo.toml"><img src="https://img.shields.io/badge/Rust-Win32-B7410E?style=flat-square&amp;logo=rust&amp;logoColor=white" alt="Rust / Win32"></a>
  <a href="https://github.com/ab1f5a/peACEful/stargazers"><img src="https://img.shields.io/github/stars/ab1f5a/peACEful?style=flat-square&amp;logo=github&amp;color=E3B341" alt="GitHub Stars"></a>
</p>

<p align="center">
  <a href="https://github.com/ab1f5a/peACEful/releases/latest/download/peACEful-Setup.exe"><b>↓ 安装版</b></a> ·
  <a href="https://github.com/ab1f5a/peACEful/releases/latest/download/peACEful.exe"><b>↓ 独立版</b></a> ·
  <a href="#调度策略">调度策略</a> ·
  <a href="#安装与使用">安装与使用</a> ·
  <a href="#构建">构建</a> ·
  <a href="https://github.com/ab1f5a/peACEful/issues">Issues</a>
</p>

<p align="center">
  <picture>
    <source media="(prefers-color-scheme: dark)" srcset="docs/panel-dark.png">
    <img src="docs/panel-light.png" width="560" alt="peACEful 面板示例，包含进程状态、优化次数和操作日志">
  </picture>
</p>

> [!WARNING]
> 将多个进程限制在同一个逻辑处理器上可能导致游戏卡顿、掉线或反作弊组件异常。**暂停或退出 peACEful 不会还原已修改的设置。** 如需恢复，先退出 peACEful，再重启相关进程或电脑。
>
> 使用前请确认游戏规则允许，并阅读[用户协议与免责声明](AGREEMENT.txt)。

## 调度策略

peACEful 按文件名匹配 `ACE-Tray.exe`、`SGuard64.exe` 和 `SGuardSvc64.exe`。同名进程也会被处理。

<table>
  <tr>
    <td width="33%" valign="top"><b>进程优先级</b><br>设为任务管理器中的「低」，对应 Win32 的 <code>IDLE_PRIORITY_CLASS</code>。</td>
    <td width="34%" valign="top"><b>CPU 相关性</b><br>选择编号最大的活动逻辑处理器。以 32 线程的机器为例，目标为 <code>CPU 31</code>。</td>
    <td width="33%" valign="top"><b>效能模式</b><br>尝试启用 EcoQoS。系统拒绝或不支持时，日志会保留错误码。</td>
  </tr>
</table>

启动时立即检查一次，之后默认每 30 秒检查一次。每次先读取现有设置，只写入有差异的项。跨多个处理器组时使用默认 CPU 集，属于软相关性，线程仍可能在其他 CPU 上运行。

面板中的「已优化」表示优先级和 CPU 相关性均已回读确认。即使日志中出现 `效能模式写入错误 1`，也只表示 EcoQoS 设置失败。具体实现见 [src/process.rs](src/process.rs)。

## 安装与使用

两个版本包含相同的 `peACEful.exe`，运行时无需安装 Rust 或额外的运行库。发布文件未签名，SHA-256 校验值见对应的 [Release](https://github.com/ab1f5a/peACEful/releases)。

| 文件 | 用途 |
| --- | --- |
| [`peACEful-Setup.exe`](https://github.com/ab1f5a/peACEful/releases/latest/download/peACEful-Setup.exe) | 选择安装目录，阅读并同意协议后安装。默认目录为 `%ProgramFiles%\peACEful`，安装完成后创建桌面快捷方式。 |
| [`peACEful.exe`](https://github.com/ab1f5a/peACEful/releases/latest/download/peACEful.exe) | 单文件运行。换电脑时只需复制此文件，CPU 编号在启动时重新检测。 |

<details>
<summary>安装界面</summary>

<p align="center"><img src="docs/installer.png" width="574" alt="安装目录、用户协议与免责声明"></p>

</details>

程序以管理员权限运行，启动后只显示绿色叶片托盘图标。左键打开面板，右键打开菜单。关闭面板会结束界面进程，后台检查继续运行。

| 托盘菜单 | 行为 |
| --- | --- |
| 立即优化 | 执行一次检查并应用设置，暂停自动优化时仍可用。 |
| 自动优化 | 默认开启。关闭后只检测进程，不写入设置。 |
| 轮询间隔 | 可选 5、10、30、60、120、300 秒。 |
| 开机自启 | 默认关闭。启用后通过 Windows 任务计划程序在当前管理员账户登录时启动。 |
| 退出 | 停止检查，清空本次运行的日志。 |

<details>
<summary>权限与自启路径</summary>

部分进程允许查询，但拒绝修改。核对进程文件名后，peACEful 会在申请调度设置句柄时临时启用管理员令牌已有的 `SeDebugPrivilege`，随后恢复原状态。

登录任务使用当前账户的最高可用权限，启动 `%ProgramFiles%\peACEful\peACEful.exe`。独立版或自定义目录安装的版本会在开启自启前询问是否复制到该目录。取消自启会删除对应的计划任务。

</details>

<details>
<summary>统计与日志</summary>

- **ACE 已运行** 按检测到的 `ACE-Tray.exe` 创建时间计数。两次轮询之间启动又退出的进程可能漏计。
- **累计优化** 按进程计数。只有发生实际修改且优先级和相关性均生效才记一次。同一轮修改三个进程记三次，后续检查无变化则不计数。
- 设置和统计保存在 `HKCU\Software\peACEful`。日志仅在内存中保留最近 200 条。

</details>

## 更新与卸载

**更新**　从托盘退出旧版，再运行新版安装程序或替换独立版 EXE。已启用自启且使用自定义安装目录时，安装程序会询问是否同步更新自启副本。

**卸载**　先取消「开机自启」并退出程序，再删除程序文件、桌面快捷方式和自启副本。如需清除设置及统计，删除注册表项 `HKCU\Software\peACEful`。

## 构建

发布环境为 Windows 11 x64、Rust stable（`x86_64-pc-windows-gnu`）和 PowerShell 7。

```powershell
git clone https://github.com/ab1f5a/peACEful.git
cd peACEful
.\release.ps1
```

[`release.ps1`](release.ps1) 先编译本体并写入图标、版本信息和管理员清单，再将本体嵌入安装程序。脚本会在临时目录验证安装路径、桌面快捷方式和文件哈希。产物位于 `dist\`。

---

<p align="center">
  <img src="docs/leaf.png" width="36" alt=""><br>
  <sub><a href="https://github.com/ab1f5a/peACEful/releases">版本记录</a> · <a href="https://github.com/ab1f5a/peACEful/issues/new">提交问题</a> · <a href="AGREEMENT.txt">用户协议与免责声明</a></sub>
</p>
