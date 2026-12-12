# Veil 安装器

传统 WiX 5 Burn 引导 EXE + 应用 MSI。安装包没有 Authenticode 签名。发布流程见 [doc/RELEASE.md](../doc/RELEASE.md)。

## 构建

1. 运行 `installer/FetchPayload.ps1`，或按 [payload/README.md](payload/README.md) 放入已核验的 VDD 与 NefCon。
2. 运行 `installer/ValidatePayload.ps1`：缺失或哈希/签名不符会失败。
3. 运行 `installer/pack.ps1`：用 `cargo build --release` 产出三个 exe（拷成 `Veil.*.exe`）并编译 MSI/Bundle。缺 payload 时会先 fetch。产物在 `installer/dist/`。
4. 打 `v*` 标签后由 CI 按版本后缀创建正式 Release 或 prerelease；本机也可用 `installer/release.ps1`。Release 正文模板是 `installer/release-notes.template.md`。

无 payload 时不得打出缺驱动的包。版本、标签与发布渠道见 [doc/RELEASE.md](../doc/RELEASE.md)。

## 安装行为

- 默认写入 `%ProgramFiles%\Veil`。首次安装可在「选项」中选择本机固定磁盘上受保护的目录；普通用户可写的目录、移动盘和网络路径会被拒绝。升级沿用原目录，迁移位置须先卸载再安装。
- 始终创建开始菜单入口。默认在当前用户桌面创建快捷方式，可在「选项」中取消；卸载时由 MSI 移除安装器创建的入口。
- EXE、安装器、窗口、托盘及快捷方式使用统一的屏幕与帷幕图标，托盘保持关闭时使用暖色变体。
- 安装目录、桌面快捷方式和辅助设备选择记录在 64 位 HKLM。桌面快捷方式读 `DesktopShortcutUserPref`；没有该值的旧安装在升级时按默认创建。之后升级沿用用户这次的选择。
- 驱动同意：MTT 是显示驱动，用于关光全部物理屏时留下活动路径。默认一起装设备（禁用）。`INSTALLVDD=0` 只表示这次不创建设备，**驱动文件仍写入**，以后可在面板安装。
- INF 安装后设备保持禁用。
- 安装时不开机自启、不关屏。
- 卸载：先建立维护门禁、请求并确认物理屏恢复，再按安装记录的实例 ID 禁用和移除设备。恢复失败、未知、协议错误或超时停止卸载。提交/回滚动作释放门禁。

## vdd_settings.xml 路径

产品把 INF/DLL 放到实际安装目录的 `vdd` 子目录，并把 `vdd_settings.xml` 同时写到该目录与 **`C:\VirtualDisplayDriver`**。对捆绑 `MttVDD.dll` 的只读字符串检查显示驱动写死后者。启用辅助设备前，助手把选中物理屏的初始分辨率放在首位，并写入常用分辨率和 60 至 300 Hz 刷新率列表。助手拒绝覆盖其他程序的自定义 XML，第二处写入失败时尝试还原第一处。哈希与发布者指纹见 [payload.manifest.json](payload.manifest.json)。再分发许可见仓库根目录 `NOTICE`。

## 可靠性门禁（协议 v2）

- `Veil.App --restore-and-exit`：退出码 0 为恢复完成或无需恢复，1 为恢复失败/未知，2 为协议错误/超时。已结束的历史 `result.json`（含协议 v1）和没有恢复进程的目录不再当失败。MSI 不忽略仍在进行的恢复失败，也不忽略驱动移除失败。
- 升级前请先从托盘退出旧版。Burn 在发现旧版时请求恢复并检查交互会话和物理输出，再获取单实例互斥并调用原版 MSI 卸载。不会强制结束进程或修改缓存 MSI。若旧版自身的恢复检查失败，升级会停止。直接 MSI 升级也在移除旧版前检查恢复条件。
- MSI 的 `install-msi` 只对本次新建实例登记设备回滚，提交后清除回滚清单。设备安装失败仍保留应用。助手将错误码写入安装目录的 `install-error.json`，面板在设备缺失且驱动包可用时显示原因，用户可通过面板重试。常规 MSI 修复不负责重新创建设备。
- 创建后每 250 毫秒检查一次 PnP 在场和启动状态，最多 40 次。禁用采用 `CM_DISABLE_PERSIST`，仅在 `CR_REMOVE_VETOED` 时进行有限次数的延迟重试。接管既有设备时保留当时状态。真实重启、设备拒绝和跨版本升级仍需机旁验证。
- 维护标记存于 64 位 HKLM `Software\Veil\Maintenance`，由提权安装动作写入；全局命名互斥串行化门禁与关屏 APPLY。提交/回滚使用嵌入 MSI 的助手，删除安装目录后仍可清理标记。异常断电可能留下标记，此时拒绝关屏；应先通过安装器修复/完成维护，不能默默清除标记。
- 恢复检查只支持可确认的当前交互用户。SYSTEM 安装动作先确认只有一个登录用户，再通过该会话主令牌和用户环境启动实际安装目录中的 App 恢复入口。其它用户仍登录（含断开的会话）、无登录用户或令牌/会话查询失败均阻止卸载；先在各用户会话恢复显示并注销其它用户。
- 设备实例写入实际安装目录的 `owned-devices.json`。启用、禁用、移除只匹配此清单。本机已有同一 `Root\MttVDD` 时应写入清单并接管，不停止安装，也不新建第二块。向日葵 / GameViewer 仍不接管。
- 安装后禁用失败返回安装失败；清理限于本次新建实例和 XML。缺失/损坏的历史会话证明不能用一个 `ok=true` 绕过恢复门禁。

安装与维护的验证覆盖见 [支持与诊断](../doc/validation/support-and-diagnostics.md)。
