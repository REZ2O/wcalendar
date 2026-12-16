# wcalendar

一个贴在 Windows 桌面上的透明日历，用 Rust + [CPUI](https://crates.io/crates/cpui) 绘制。

日历没有底色和单元格底块，只有文字浮在壁纸上；锁定时会沉到桌面图标之下并鼠标穿透，看起来就是桌面的一部分。

## 功能

- **两种模式**
  - 普通模式：顶部一条米色标题栏（`wcalendar` + 锁定/设置图标），可拖动、可拖边缘缩放，日历面板带 1px 圆角边框。
  - 锁定模式：隐藏标题栏与边框，窗口沉到所有普通窗口之下，鼠标点击穿透到桌面；通过托盘或设置窗口解锁。
  - 两种模式的日历本体位置、大小、行列间距完全一致，锁定只隐藏标题栏和边框。
- **自适应布局**：日期列宽、行高随面板尺寸均分，面板放大时日期间距同步变大；最小宽高保证 7×6 日期放得下。
- **中国节假日**：启动时读取 `%APPDATA%\wcalendar\holiday.ics`，没有就从配置的地址下载；当天是休息日在日期格右上角标 `休`，调休上班标 `班`；`SUMMARY` 按 `，` 拆分后的节日名以小字居中写在日期下方（最多两行）。
- **外观设置**：日期文字颜色、当日颜色、周末单独配色（周六/周日）、首列周一或周日、日历字体（系统字体列表）、字号、字重。
- **其他**：开机自启动、托盘菜单（打开设置 / 显示日历 / 锁定或解锁 / 退出）、位置与尺寸记忆。

## 构建与运行

```bash
cargo build --release
```

产物：`target\release\wcalendar.exe`（无控制台窗口）。

- 首次运行会在 `%APPDATA%\wcalendar\` 下生成 `settings.json`，并缓存节假日 `holiday.ics`。
- 启动时带 `--settings` 参数会直接打开设置窗口：`wcalendar.exe --settings`。

## 配置与数据

| 文件 | 说明 |
|---|---|
| `%APPDATA%\wcalendar\settings.json` | 颜色、字体、窗口位置与尺寸、锁定状态、自启动、节假日下载地址 |
| `%APPDATA%\wcalendar\holiday.ics` | 节假日日历缓存，可在设置里点「刷新节假日」重新下载 |

节假日下载地址默认为 `https://holiday.ailcc.com/api/holiday/ics`，可在设置面板中改成任意 ics 地址。下载或解析失败都不会影响程序启动：坏的分块会跳过，缓存只有解析成功才会被覆盖。

## 技术说明

- 窗口：CPUI 0.3.0 分层透明窗口（`UpdateLayeredWindow`），无边框、不占任务栏；锁定用 `WS_EX_TRANSPARENT` + 桌面层 z-order 实现穿透与置底，并屏蔽「显示桌面」造成的最小化。
- 缩放：CPUI 的无边框窗口客户区与窗口等大，系统找不到缩放边，因此由自绘窗口过程在窗口边缘 8px 返回 `HTLEFT/HTTOP/...` 交给 `DefWindowProcW` 完成拖拽缩放。
- 日期与网格自行绘制；节假日用 `ureq` 下载、自解析 ics（RFC 5545 折行、`DTSTART`/`DTEND` 区间、`SUMMARY` 多节日拆分与 `（班）/（休）` 标记）。

## 作者

create by [@REZ2O](https://github.com/REZ2O/wcalendar)
