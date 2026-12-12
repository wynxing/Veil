# Veil {{INFORMATIONAL}}（{{CHANNEL}}）

Veil 是 Windows 屏幕保持关闭工具：按物理屏决定关或开，直到主动恢复。本次发布范围为 **Windows 11 x64**。

## 本版本

- 修复快捷键恢复后旧请求可能再次关屏的问题。恢复时检查物理输出和虚拟屏状态，未能确认恢复时显示错误。
- 物理屏恢复后，将停留在虚拟工作区的 Veil 面板移回物理屏。
- 安装辅助虚拟屏时等待设备就绪，遇到暂时无法禁用的情况会重试，失败时提供更具体的诊断信息。
- **升级前请先恢复物理屏并从托盘退出旧版 Veil。** 如果无法确认恢复或旧版仍在运行，升级会停止。

自动化测试覆盖了恢复和安装异常路径。真实多屏切换、驱动安装及升级仍需机旁验证。

详细变更见 [变更日志](https://github.com/wynxing/Veil/blob/main/CHANGELOG.md)，支持与验证范围见 [支持与诊断](https://github.com/wynxing/Veil/blob/main/doc/validation/support-and-diagnostics.md)。

## 下载与安装

- 安装包：`{{SETUP_FILE}}`。下载后核对本 Release 的 `SHA256SUMS.txt`。
- 安装包没有 Authenticode 签名，Windows 可能显示 SmartScreen 或「未知发布者」提示。
- MTT 是已签名的第三方显示驱动，用于关光全部物理屏时留下活动路径。安装时可取消设备安装，驱动文件仍随应用保留，之后可从面板安装。
- Windows 10 与 ARM 不在本版支持范围内。应用不需要预装 .NET。
