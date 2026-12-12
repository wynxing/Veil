# Veil 1.1.1 屏幕恢复与安装可靠性审查

2026-12-12 · 基线 `c2119f7` · Windows x64 · 本文记录修复前的行为

**后续进展**　诊断用例已迁入[常规回归测试](../../../src/veil-engine/src/tests/regressions.rs)。修复后的自动化结果见[支持与诊断](../support-and-diagnostics.md)。本页下文保留原审查结论。

**优先处理热键恢复后再次关屏，以及升级时丢失恢复进程的问题。** 两者都可能让用户失去物理画面。前者已在模拟中稳定复现，后者由代码路径确认，仍需真实升级验证。安装方面，已有一次历史记录能定位到设备创建之后的禁用步骤。没有足够样本估算发生概率。

审查覆盖 App、显示引擎、Recovery、DriverHelper、WiX 安装与维护、更新和自启入口、相关测试及发布预检。依据[产品要求](../../PRD.md)和[支持范围](../support-and-diagnostics.md)评估。没有运行安装器、触发 UAC、改变真实显示配置、执行睡眠或重启，也没有验证所有显卡、第三方驱动或远控软件。宣传素材不在运行时审查范围内。

## 一、先区分“看不到”的三种情况

| 现场状态 | 判断依据 | 排查方向 |
| --- | --- | --- |
| 仍在主动保持关闭 | 活动物理路径为 0，仅 MTT 活动，恢复进程存活且最新心跳为 `holding` | 此时打开面板只能出现在现有桌面。若要恢复，可按 `Ctrl+Alt+Shift+F10`，随后确认物理屏有画面 |
| 恢复后又关了 | 已收到 `hotkey` 或 `release`，随后出现新会话、`enable`、`keep-off` 或 `reapply` | 优先关联相邻会话和助手起止时间，查旧请求重发 |
| 物理屏已亮但窗口找不到 | 同时有活动物理路径和虚拟路径，窗口矩形仍与虚拟桌面相交 | 分别核查 MTT 是否应清理、Veil 面板实际落在哪块屏。其他应用的窗口位置不在 Veil 的恢复合同内 |

本次只读检查时，本机属于第一类。近期两个已结束会话均记录热键恢复完成、清理返回 0。另一次拓扑变化附近，App 记录 `QueryDisplayConfig` 错误 87 并重开面板，Recovery 在同一时段记录 `unexpected-topology`、回放基线和再关成功。不能据此认定查询错误导致再关，也不能从窗口坐标日志判定实际显示器。没有取得反馈者故障时的屏幕观察及对应日志。

### P0　热键已恢复两块屏，旧请求还能再次关光

**模拟复现。** [用例](../../../src/veil-engine/src/tests/regressions.rs#L298)使用两个模拟物理输出。先关闭 A，再请求关闭 B，在启用 MTT 的助手返回前由恢复进程处理热键。确认 A、B 均已恢复后，模拟助手成功返回，后续助手调用也均允许成功。5 轮都观察到 `enable → disable → enable`，累计启动两次恢复进程，最后活动物理路径从 2 降为 0。这个顺序说明存在竞态，真实系统的授权结果、设备时延会影响是否触发。

- [coordinator.rs](../../../src/veil-engine/src/coordinator.rs#L856) 在关闭第二块时先写关屏意图，再等待助手。此时 [recovery.rs](../../../src/veil-engine/src/recovery.rs#L274) 可以先完成紧急恢复。
- 助手返回后，[预检与再次发布](../../../src/veil-engine/src/coordinator.rs#L997)仅在特殊的“已关闭”分支校验旧请求。物理屏刚恢复时可通过普通预检。
- [ensure_recovery](../../../src/veil-engine/src/coordinator.rs#L1109) 轮询并消费上一会话成功结果，清理旧会话后允许创建新会话。调用者仍持有原目标集合，又写入新的关屏意图。

**建议** 将关屏操作与原会话和请求编号绑定。助手返回、激活路径和最终发出意图前都检查是否已恢复、已中断或被替代。热键、恢复全部与退出应使旧操作失效，迟到的成功只能进入清理。验收时交换两块屏的先后次序，在确认、提权、设备出现和最终提交期间分别触发恢复，要求没有后续自动关屏。

### P0　升级可能在恢复前结束两个进程

**静态检查。** [Bundle.wxs](../../../installer/Veil.Bundle/Bundle.wxs#L24) 在新 MSI 前运行 `retire-old`。[助手](../../../src/veil-driver-helper/src/main.rs#L50) 先调用 [stop_veil_apps](../../../src/veil-driver-helper/src/retire.rs#L147) 强制结束 App 和 Recovery，随后尝试清扫会话，清扫失败仍继续。[旧版卸载](../../../src/veil-driver-helper/src/retire.rs#L50) 直接改写缓存 MSI 的 `RestoreDisplays` 条件并提交，未见复制到独立文件或失败后恢复原条件。[会话清扫](../../../src/veil-engine/src/session.rs#L524) 会删除没有存活恢复进程的目录，可能连同基线一起删除。[卸载设备](../../../src/veil-driver-helper/src/main.rs#L245) 自身没有常规 `disable` 的物理输出复查。

若用户仍在保持关闭，恢复、热键和基线都有可能丢失。建议在停止进程前进入维护状态，在交互用户会话完成恢复并验证物理输出。任一步未知或失败就停止移除，保留恢复上下文。升级与卸载共用这条门禁，避免就地改写缓存。真实升级、回滚及旧包兼容性待测。

### P1　面板没有物理屏优先规则

**静态检查。** [面板重建](../../../src/veil-app/src/main.rs#L282) 未指定显示器，首次 [sync_open](../../../src/veil-app/src/panel_window.rs#L114) 在恢复前就记住新窗口的矩形，同一窗口后续更新只记位置。[monitor_area](../../../src/veil-app/src/panel_window.rs#L264) 使用 [MonitorFromRect](https://learn.microsoft.com/en-us/windows/win32/api/winuser/nf-winuser-monitorfromrect) 选择相交面积最大或最近的显示器，没有依据物理或虚拟身份筛选。只要虚拟桌面还在，落在其上的矩形可以通过检查。托盘“恢复全部”也要先创建窗口再提交操作。

[恢复判断](../../../src/veil-engine/src/recovery.rs#L987) 允许物理目标恢复但布局有变化。预先已活动的 MTT 可直接参与关屏，本轮未承担启用责任时会保留它。另有本轮启用、清理却未确认的情形，见下表。仅凭残留虚拟屏不能判断应该卸载哪个设备。

**建议** 在恢复稳定、托盘打开和第二实例唤起时，将 CCD 活动物理源与显示器工作区匹配。若面板不在可见物理工作区，移到当前物理主屏或另一块活动物理屏并复核。单独保存最近一次可见物理位置。仅有虚拟输出时保留远控操作能力，托盘恢复命令直接交给工作线程。不要移动其他程序的窗口。

## 二、辅助虚拟输出为什么会报安装失败

**历史证据。** 本机助手历史日志中相邻记录为 `enable=false configRet=23` 与 `install=0, disable=1, devices=1`。按 [Windows SDK 定义](https://raw.githubusercontent.com/microsoft/win32metadata/main/generation/WinSDK/RecompiledIdlHeaders/um/cfgmgr32.h)，十进制 23 对应 `CR_REMOVE_VETOED`。此次安装命令成功，枚举到一个实例，在禁用阶段被拒绝。记录未标版本和时间，无法据此判断拒绝原因，或将其归为反馈者的同一次故障。

| 优先级 | 代码与影响 | 建议 |
| --- | --- | --- |
| P1 | [新建实例](../../../src/veil-driver-helper/src/main.rs#L199) 固定等待 2 秒，无条件枚举一次并立即禁用。[安装结果](../../../src/veil-engine/src/driver_policy.rs#L1) 将未找到实例、安装失败和禁用失败均视为失败，并尝试移除实例。枚举或写归属清单直接报错还会提前退出清理分支 | 有时限地观察设备就绪状态，区分可重试的过渡和明确拒绝。保留原始错误码、清理结果和已创建实例信息 |
| P1 | [MSI](../../../installer/Veil.Setup/Package.wxs#L46) 对 `InstallVdd` 使用 `Return="ignore"`，条件为 `NOT Installed AND INSTALLVDD=1`。应用可安装成功，常规 MSI 修复也不会重新执行该动作。面板多数错误[合并成一句话](../../../src/veil-engine/src/coordinator.rs#L550) | 保留可选安装策略，单列设备结果和修复入口。区分安装、禁用、启用、路径激活与用户取消 |
| P1 | [设备枚举](../../../src/veil-engine/src/devices.rs#L48) 未限定 [DIGCF_PRESENT](https://learn.microsoft.com/en-us/windows/win32/api/setupapi/nf-setupapi-setupdigetclassdevsw)。[已安装判定](../../../src/veil-engine/src/coordinator.rs#L1296) 只看是否有实例，历史实例可能隐藏安装按钮。枚举错误又可能退化为“没有设备” | 区分当前在场、已禁用、异常、历史实例和查询失败，不能把已禁用的正常设备当作缺失 |
| P1 | [禁用调用](../../../src/veil-driver-helper/src/main.rs#L352) 标志为 0。[微软文档](https://learn.microsoft.com/en-us/windows/win32/api/cfgmgr32/nf-cfgmgr32-cm_disable_devnode) 说明默认禁用在重启后失效。既有设备的接管分支也只登记，不验证禁用状态 | 对 Veil 创建的设备落实跨重启禁用策略，接管设备单独记录原状态。设备重新启用与实际产生虚拟桌面要分别验证 |
| P1 | [接管](../../../src/veil-driver-helper/src/main.rs#L208) 和新建都写入同一实例清单，[MSI 回滚](../../../installer/Veil.Setup/Package.wxs#L44) 调用常规卸载，可能移除安装前已有的 MTT | 区分新建、接管和原状态，回滚仅撤销本次变更 |
| P2 | [XML 写入](../../../src/veil-engine/src/vdd_mode.rs#L98) 遇到已有自定义配置会拒绝覆盖。若第二个目录冲突，第一个目录中已改写的旧配置未恢复 | 先检查两个目录，保存旧内容并通过临时文件替换。向用户说明冲突位置，保留自定义文件 |

启用助手退出 0 后还需等待活动路径。[App 等待](../../../src/veil-engine/src/coordinator.rs#L890) 遇到查询错误立即结束，尝试激活失败后也不会在本次等待内再次激活。[Recovery 等待](../../../src/veil-engine/src/recovery.rs#L1289) 则允许继续观察。建议统一对暂时查询失败的有限重试，避免重复提交已生效的拓扑写入。

## 三、15 个模拟断言的结果

这些是测试输入下的实际行为。部分断言采用建议的验收标准，多个现象可来自同一原因。优先级为本次建议。代码行号对应 `c2119f7`，引擎文件位于 [src/veil-engine/src](../../../src/veil-engine/src/)。

| 优先级 | 用例及代码 | 观察结果和修复方向 |
| --- | --- | --- |
| P0 | [热键与第二次启用](../../../src/veil-engine/src/tests/regressions.rs#L298) · coordinator.rs 856–885、1035–1079、1109–1154 | 热键恢复后旧操作重新关光，详见第一节 |
| P0 | [无会话且只剩虚拟屏](../../../src/veil-engine/src/tests/regressions.rs#L37) · coordinator.rs 716–729 | 新协调器没有会话就返回 `Complete`。App 的“恢复全部”和正常退出均走此分支。应复查物理输出，无可信基线时明确告知无法确认，保留现有输出 |
| P0 | [仅剩第三方虚拟路径](../../../src/veil-engine/src/tests/regressions.rs#L83) · recovery.rs 366–390、1485–1501 | 剩余物理屏消失后，只要还有任意活动路径且选中屏未亮，就继续 `Holding`。应重新验证剩余目标类型，丢失有效退路时结束保持并恢复 |
| P1 | [等待 MTT 时出现执行间隙](../../../src/veil-engine/src/tests/regressions.rs#L199) · recovery.rs 345–352 | 等待分支早于 3 秒间隙检查，模拟停顿 5 秒后仍关屏。先处理中断，再决定能否继续旧请求 |
| P1 | [遗漏恢复通知](../../../src/veil-engine/src/tests/regressions.rs#L220) · recovery.rs 306–352 | 收到挂起但没有收到唤醒通知，模拟跨过 60 秒后仍跳过间隙判断。应在确认已恢复执行后结束旧要求 |
| P1 | [恢复时残留启用请求](../../../src/veil-engine/src/tests/regressions.rs#L254) · coordinator.rs 352、479–518、657–700 | 写出 `release.json` 后仍可处理旧 `vdd-request.json` 并调用 `enable`。按请求编号和终止状态丢弃过期工作 |
| P1 | [清理返回 0 但路径仍在](../../../src/veil-engine/src/tests/regressions.rs#L9) · coordinator.rs 1208–1244 | 模拟助手返回 0 而 MTT 仍活动时，会话被释放。助手在没有匹配实例时也可能返回 0。应限时复查本次管理的路径和设备状态，未确认时保留重试 |
| P1 | [热键后清理取消](../../../src/veil-engine/src/tests/regressions.rs#L25) · coordinator.rs 383–434 | 取消清理后保留了阻塞原因，但没有请求显示面板。应通知一次并保留只重试清理的入口 |
| P1 | [恢复进程意外退出](../../../src/veil-engine/src/tests/regressions.rs#L60) · coordinator.rs 319–352 | 生成失败结果却未请求面板，原热键随进程退出。应主动呈现失败状态和独立恢复入口 |
| P1 | [关屏失败后回滚成功](../../../src/veil-engine/src/tests/regressions.rs#L277) · coordinator.rs 376–434 | `reason=error` 且恢复完成时没有请求面板。App 在意图提交后即可收起，应区分关屏结果和回滚结果 |
| P1 | [身份信息缺失](../../../src/veil-engine/src/tests/regressions.rs#L290) · native.rs 584–600、714–764，capability.rs 250–268 | 模拟非内置且身份字符串全空，分类为外接物理屏。不能以未知输出作为清理最后退路的依据。此用例没有证明真实 MTT 发生过误分类 |
| P1 | [普通模式下的索引](../../../src/veil-engine/src/tests/regressions.rs#L109) · topology.rs 98–115 | 完整索引为 1、模式 0 也是源时错误选中 0。按 [Windows 源模式定义](https://learn.microsoft.com/en-us/windows/win32/api/wingdi/ns-wingdi-displayconfig_path_source_info) 区分普通与虚拟模式索引，并核对适配器和源 ID |
| P2 | [三屏关闭主屏后的间距](../../../src/veil-engine/src/tests/regressions.rs#L122) · topology.rs 65–96 | 两个剩余源横坐标从 1920、3840 变为 0、3840。建议整体平移并对克隆源去重。现有测试只统计原点数，实际驱动是否拒绝该布局有待验证 |
| P2 | [短暂旧快照](../../../src/veil-engine/src/tests/regressions.rs#L170) · recovery.rs 362–394、782–805、1024–1143 | 首次心跳读取旧状态，路径稳定后再执行 20 轮仍是 `Pending`。应在状态稳定后补发确认，查询失败时保持未知 |
| P2 | [双目录配置冲突](../../../src/veil-engine/src/tests/regressions.rs#L148) · vdd_mode.rs 98–137 | 第二处写入被拒，第一处已有文件被改写，详见第二节 |

### 其他静态发现

- **热键注册错误会丢失细节。** [注册失败](../../../src/veil-engine/src/recovery.rs#L195) 在写就绪文件之前返回，[主进程等待](../../../src/veil-engine/src/coordinator.rs#L1128) 只查就绪文件，可能等满 8 秒后只提示恢复进程未就绪。建议同时检查最终结果和存活状态。
- **托盘恢复依赖渲染器。** [托盘命令](../../../src/veil-app/src/session.rs#L77) 在面板重建后才提交，[已选择渲染器](../../../src/veil-app/src/main.rs#L220) 再次初始化失败时没有尝试另一后端。建议让恢复请求不依赖窗口初始化成功。
- **自启状态可能失真。** [自启检测](../../../src/veil-app/src/startup.rs#L35) 只看同名值的长度和旧快捷方式是否存在。[安装组件](../../../installer/Veil.Setup/Files.wxs) 未见对应用自行创建的 Run 项执行卸载清理。迁移目录后应核对路径，卸载只清理本安装对应的项。
- **发布与运行时校验口径不同。** [打包校验](../../../installer/ValidatePayload.ps1) 检查签名，[运行时](../../../src/veil-engine/src/payload.rs#L111) 比较清单指纹字段与文件哈希。建议明确各阶段的责任，给文件不可读、签名和哈希异常分别提供诊断。
- **文档有过期描述。** [安装说明](../../../installer/README.md) 仍写单一分辨率和 60 Hz，并描述复制缓存 MSI。1.1.1 已生成多模式 XML，当前卸旧逻辑直接打开缓存路径。

## 四、复核方式与发布建议

基线工作区测试通过 218 项（App 43、引擎 175），格式检查、工作区全目标 Clippy 拒绝警告、发布预检均通过。两个独立二进制目标在 Cargo 配置中关闭了自身测试，现有测试没有执行真实安装、禁用和升级。

修复后的分支可直接运行以下命令。

```powershell
cargo test --manifest-path src/Cargo.toml --locked -p veil-engine regressions -- --test-threads=1
```

修复前的诊断版本连续运行 5 轮，每轮 15 个目标断言均失败。用例刻意构造边界条件，不能按 100% 的真实故障率解读。当前常规测试另有正常恢复和清理成功的对照。

建议在下一次发布前优先验证以下场景。使用有现场恢复手段的测试机，不在仅靠远控连接的工作机上做破坏性切换。

1. 单屏、双屏交换关闭顺序、混合 DPI、已有 MTT 及第三方虚拟屏。分别从热键、托盘、面板恢复，记录每个阶段活动物理路径数、MTT 状态和面板所在显示器。每种时序至少重复 5 次。
2. 在恢复进程等待辅助输出时，分别覆盖助手迟到、取消授权、睡眠和恢复。恢复确认后观察 60 秒，确保没有新关屏请求。
3. 测试全新安装、已有同硬件 ID、历史离线实例、自定义 XML、禁用被拒、重启、升级与回滚。逐项记录安装工具退出码、设备就绪状态、禁用返回码、清理结果、重启后设备和活动路径。
4. 对齐 [App、助手和会话日志](../support-and-diagnostics.md) 的时间。重点保留故障前后相邻会话的 `hotkey/release`、`vdd-request`、`topology-write`、`cleanup` 和助手起止事件。面板诊断建议额外记录目标显示器角色与实际矩形，外发前移除设备标识。
