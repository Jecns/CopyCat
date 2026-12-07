// CopyCat 后端 —— Tauri 2 命令/事件实现
// 事件：pet-input(60fps) / pet-settings / pet-action
// 命令：前端 Ee 类调用的全部命令

#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod input;
mod settings;

use settings::{Settings, SettingsPatch};
use std::sync::Mutex;
use std::sync::atomic::Ordering;
use tauri::menu::ContextMenu;
use tauri::{AppHandle, Emitter, Manager, Wry};
use tauri::tray::{TrayIconBuilder, TrayIconEvent};
use tauri_plugin_autostart::{MacosLauncher, ManagerExt};

pub struct AppState {
    pub settings: Mutex<Settings>,
    pub hit_regions: Mutex<Vec<settings::HitRegion>>,
}

/// 启动前的前台窗口 HWND（用于启动后恢复焦点，避免 focusable:false 导致焦点悬空）
static STARTUP_FOREGROUND: std::sync::atomic::AtomicIsize = std::sync::atomic::AtomicIsize::new(0);

/// 当前猫窗口是否处于鼠标穿透状态（用于避免重复调用 set_ignore_cursor_events）
static PASSTHROUGH_STATE: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// 持久化设置是否已加载进 AppState。
/// 前端 WebView 有时在 setup() 之前就调用 get_state（双击启动时常见），
/// 此时若直接返回 AppState 初始值会得到默认设置（scale=1.0）。用它兜底。
static SETTINGS_READY: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// 猫窗口当前是否因「工作/视频模式」的全屏检测而隐藏。
/// 与用户手动 set_pet_hidden 区分开：手动隐藏时本标记为 false，
/// 全屏检测只在自己触发隐藏时才负责恢复，避免把用户手动隐藏的猫又显示出来。
static FULLSCREEN_HIDDEN: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// 诊断日志路径：%APPDATA%\com.ysluo.copycat\CopyCat\debug.log
///
/// 之前只有 `COPYCAT_DEBUG=1` 才写盘，导致用户双击运行时完全没有现场，
/// 排查只能靠猜（"打开设置后键盘失灵"就因此连改两版没命中）。
/// 现在改为**默认开启**：调用点本身很少（首次触发、粘连清理、心跳、异常），
/// 且单文件限制 1MB，写满即截断重开，不存在磁盘压力。
/// 需要完全静默时设 `COPYCAT_DEBUG=0`。
pub fn log_path() -> std::path::PathBuf {
    let base = std::env::var("APPDATA").unwrap_or_else(|_| ".".to_string());
    std::path::PathBuf::from(base)
        .join("com.ysluo.copycat")
        .join("CopyCat")
        .join("debug.log")
}

pub fn dbg_log(msg: &str) {
    static ENABLED: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    if !*ENABLED.get_or_init(|| std::env::var("COPYCAT_DEBUG").as_deref() != Ok("0")) {
        return;
    }
    use std::io::Write;
    static LOG_LOCK: std::sync::Mutex<()> = std::sync::Mutex::new(());
    let _g = LOG_LOCK.lock().unwrap();
    let path = log_path();
    if let Some(dir) = path.parent() {
        let _ = std::fs::create_dir_all(dir);
    }
    // 1MB 上限：超过就截断重开，避免长期运行时无限增长
    if std::fs::metadata(&path).map(|m| m.len() > 1_048_576).unwrap_or(false) {
        let _ = std::fs::write(&path, b"");
    }
    let ts = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_millis())
        .unwrap_or(0);
    if let Ok(mut f) = std::fs::OpenOptions::new().create(true).append(true).open(&path) {
        let _ = writeln!(f, "[{ts}] {msg}");
    }
}

/// 确保设置在任何 IPC 读取前已加载（前端可能早于 setup 调用）。
fn ensure_settings_loaded(app: &AppHandle, state: &tauri::State<'_, AppState>) {
    if SETTINGS_READY.load(Ordering::Relaxed) { return; }
    let loaded = load_settings(app);
    if let Ok(mut s) = state.settings.lock() { *s = loaded; }
    SETTINGS_READY.store(true, Ordering::Relaxed);
    dbg_log("get_state: 兜底加载持久化设置（前端早于 setup）");
}

fn load_settings(app: &AppHandle) -> Settings {
    let base = app.path().app_data_dir().expect("no appdata");
    // 数据目录：{appdata}/CopyCat/settings.json。与旧项目完全无关，不做任何旧目录兼容。
    let path = base.join("CopyCat").join("settings.json");
    if let Ok(raw) = std::fs::read_to_string(&path) {
        if let Ok(s) = serde_json::from_str::<Settings>(&raw) {
            return s;
        }
    }
    Settings::default()
}

fn save_settings(app: &AppHandle, s: &Settings) {
    let dir = app.path().app_data_dir().expect("no appdata").join("CopyCat");
    let _ = std::fs::create_dir_all(&dir);
    if let Ok(json) = serde_json::to_string_pretty(s) {
        let _ = std::fs::write(dir.join("settings.json"), json);
    }
}

fn permissions_json() -> serde_json::Value {
    serde_json::json!({
        "inputMonitoring": true,
        "accessibility": true,
        "supported": true,
        "listenerRunning": true,
        "message": serde_json::Value::Null,
    })
}

#[tauri::command]
fn get_state(app: AppHandle, state: tauri::State<'_, AppState>) -> Result<serde_json::Value, String> {
    dbg_log("IPC get_state <- 前端已接通");
    ensure_settings_loaded(&app, &state);
    let s = state.settings.lock().map_err(|e| e.to_string())?;
    let mut settings = serde_json::to_value(&*s).map_err(|e| e.to_string())?;
    if let Some(obj) = settings.as_object_mut() {
        obj.insert("systemLanguage".into(), serde_json::json!("zh"));
    }
    Ok(serde_json::json!({
        "hidden": false,
        "exposed": true,
        "settings": settings,
        "input": input::build_frame(),
        "permissions": permissions_json(),
        "version": env!("CARGO_PKG_VERSION"),
    }))
}

#[tauri::command]
fn get_settings_state(app: AppHandle, state: tauri::State<'_, AppState>) -> Result<serde_json::Value, String> {
    dbg_log("IPC get_settings_state");
    // 与 get_state 一致：设置面板 WebView 可能早于 setup 调用本命令，
    // 此时必须先兜底加载持久化设置，否则会读到默认值（scale=1.0 等）。
    ensure_settings_loaded(&app, &state);
    let s = state.settings.lock().map_err(|e| e.to_string())?;
    let mut settings = serde_json::to_value(&*s).map_err(|e| e.to_string())?;
    // 关键：设置入口用 D(language, systemLanguage) 决定语言包；缺 systemLanguage 会导致语言 undefined
    if let Some(obj) = settings.as_object_mut() {
        obj.insert("systemLanguage".into(), serde_json::json!("zh"));
    }
    Ok(serde_json::json!({
        "settings": settings,
        "status": { "hidden": false, "exposed": true, "permissions": permissions_json() },
        "version": env!("CARGO_PKG_VERSION"),
    }))
}

#[tauri::command]
fn set_hit_regions(_app: AppHandle, regions: Vec<settings::HitRegion>, state: tauri::State<'_, AppState>) -> Result<(), String> {
    // 注意：不要用 SetWindowRgn——它会同时裁剪绘制区域（耳朵/尾巴会被裁掉）。
    // 猫外区域禁止拖动由前端 pointerdown 判断 hit regions 实现。
    let mut r = state.hit_regions.lock().map_err(|e| e.to_string())?;
    *r = regions;
    Ok(())
}

fn apply_patch(s: &mut Settings, p: SettingsPatch) {
    if let Some(v) = p.language { s.language = v; }
    if let Some(v) = p.keyboard_layout { s.keyboard_layout = v; }
    if let Some(v) = p.breed { s.breed = v; }
    if let Some(v) = p.handover_animation { s.handover_animation = v; }
    if let Some(v) = p.duel_voice { s.duel_voice = v; }
    if let Some(v) = p.keyboard_sound { s.keyboard_sound = v; }
    if let Some(v) = p.mouse_sound { s.mouse_sound = v; }
    if let Some(v) = p.keyboard_tone { s.keyboard_tone = v; }
    if let Some(v) = p.mouse_tone { s.mouse_tone = v; }
    if let Some(v) = p.keyboard_volume { s.keyboard_volume = v; }
    if let Some(v) = p.mouse_volume { s.mouse_volume = v; }
    if let Some(v) = p.scale { s.scale = v; }
    if let Some(v) = p.show_key_labels { s.show_key_labels = v; }
    if let Some(v) = p.show_key_bubbles { s.show_key_bubbles = v; }
    if let Some(v) = p.privacy_mode { s.privacy_mode = v; }
    if let Some(v) = p.paused { s.paused = v; }
    if let Some(v) = p.click_through { s.click_through = v; }
    if let Some(v) = p.always_on_top { s.always_on_top = v; }
    if let Some(v) = p.show_on_all_spaces { s.show_on_all_spaces = v; }
    if let Some(v) = p.reduced_motion { s.reduced_motion = v; }
    if let Some(v) = p.hide_in_fullscreen { s.hide_in_fullscreen = v; }
    if let Some(v) = p.fullscreen_targets { s.fullscreen_targets = v; }
}

#[tauri::command]
fn update_settings(app: AppHandle, patch: SettingsPatch, state: tauri::State<'_, AppState>) -> Result<Settings, String> {
    dbg_log(&format!("IPC update_settings patch={}", serde_json::to_string(&patch).unwrap_or_default()));
    let mut s = state.settings.lock().map_err(|e| e.to_string())?;
    apply_patch(&mut s, patch);
    let out = s.clone();
    drop(s);
    // 同步输入模块的暂停/隐私开关
    // 只在这两个值真正翻转时记一行日志：一旦出现「猫对键盘无反应」，这条日志能立刻区分
    // 是「被暂停/隐私挡掉了输入」还是「键盘事件根本没进钩子」（后者是焦点问题）。
    let prev_paused = input::INPUT.paused.load(Ordering::Relaxed);
    let prev_privacy = input::INPUT.privacy.load(Ordering::Relaxed);
    input::INPUT.paused.store(out.paused, Ordering::Relaxed);
    input::INPUT.privacy.store(out.privacy_mode, Ordering::Relaxed);
    if prev_paused != out.paused || prev_privacy != out.privacy_mode {
        dbg_log(&format!(
            "input: 暂停/隐私变更 paused {}->{} privacy {}->{}",
            prev_paused, out.paused, prev_privacy, out.privacy_mode
        ));
    }
    // 设置面板改这些开关时，后端要真正执行副作用
    if let Some(w) = app.get_webview_window("main") {
        let _ = w.set_always_on_top(out.always_on_top);
    }
    // 穿透状态统一交给动态穿透逻辑重算：它综合 click_through / paused /
    // 设置窗口是否打开 / 鼠标是否在猫身，避免窗口实际状态与全局标志脱节。
    // 旧代码直接 set_ignore_cursor_events(out.click_through || out.paused) 却不更新
    // PASSTHROUGH_STATE，导致关闭完全穿透后标志误判 changed=false 而不再修正。
    let _ = crate::update_dynamic_passthrough(&app);
    save_settings(&app, &out);
    // 用户在设置里操作时顺手重装一次输入钩子：
    // 低级钩子被系统静默摘除后不会自愈，而「打开设置」正是已知的触发场景之一
    // （窗口显示/WebView2 初始化会在主线程造成瞬时卡顿 → 钩子回调超时 → 被移除）。
    // 重装幂等、代价只有几十微秒，却能让设置窗口开着时打字始终有反应。
    input::reinstall_hooks();
    let _ = app.emit("pet-settings", serde_json::to_value(&out).map_err(|e| e.to_string())?);
    Ok(out)
}

#[tauri::command]
fn request_permission() -> Result<serde_json::Value, String> {
    dbg_log("IPC request_permission");
    Ok(permissions_json())
}

#[tauri::command]
fn open_privacy_settings() -> Result<(), String> {
    #[cfg(target_os = "windows")]
    std::process::Command::new("cmd")
        .args(["/C", "start", "", "ms-settings:privacy"])
        .spawn()
        .map_err(|e| e.to_string())?;
    Ok(())
}

#[tauri::command]
fn begin_drag(window: tauri::WebviewWindow, app: AppHandle) -> Result<(), String> {
    // C 方案（主路径）：系统级 HTCAPTION 模态拖动——事件循环线程进入 SC_MOVE 循环，
    // 窗口位置随 WM_MOUSEMOVE 输入同步更新（与拖普通原生窗口同顺滑度，DWM 垂直同步，零轮询 CPU）。
    // 猫窗口 focusable:false，HTCAPTION 理论兼容但无法离线验证，因此带验证回退：
    // 350ms 后窗口没动而光标移动明显 → 视为系统拖动未生效，发 WM_CANCELMODE 退出，
    // 回退 B 方案（SetWindowPos 轮询循环）。
    #[cfg(target_os = "windows")]
    {
        use windows::Win32::Foundation::{HWND, LPARAM, POINT, RECT, WPARAM};
        use windows::Win32::UI::Input::KeyboardAndMouse::GetAsyncKeyState;
        use windows::Win32::UI::WindowsAndMessaging::{
            GetCursorPos, GetWindowRect, SendMessageW, SetWindowPos, SWP_NOACTIVATE,
            SWP_NOSIZE, SWP_NOZORDER, WM_CANCELMODE,
        };

        let hwnd_v = window.hwnd().map_err(|e| e.to_string())?.0 as isize;
        let mut pt = POINT::default();
        if let Err(e) = unsafe { GetCursorPos(&mut pt) } { return Err(e.to_string()); }
        // 用 Win32 获取窗口真实矩形（物理坐标）
        let mut r = RECT::default();
        unsafe { GetWindowRect(HWND(hwnd_v as *mut _), &mut r) }.map_err(|e| e.to_string())?;
        let offset_x = pt.x - r.left;
        let offset_y = pt.y - r.top;
        let start_left = r.left;
        let start_top = r.top;
        let start_x = pt.x;
        let start_y = pt.y;

        input::DRAG_ACTIVE.store(true, std::sync::atomic::Ordering::Relaxed);
        dbg_log("drag: C 方案启动（HTCAPTION 系统拖动，验证失败自动回退 B）");

        // 主路径：tao 的 start_drag = ReleaseCapture + PostMessage(WM_NCLBUTTONDOWN/HTCAPTION)，
        // 模态循环在事件循环线程跑，PostMessage 立即返回。
        let win_ht = window.clone();
        std::thread::spawn(move || {
            let _ = win_ht.start_dragging();
        });

        // 拖动结束探测：系统模态循环在左键松开后自动退出。
        std::thread::spawn(move || {
            loop {
                if unsafe { GetAsyncKeyState(0x01) as u16 & 0x8000 } == 0 { break; }
                std::thread::sleep(std::time::Duration::from_millis(16));
            }
            std::thread::sleep(std::time::Duration::from_millis(80));
            input::DRAG_ACTIVE.store(false, std::sync::atomic::Ordering::Relaxed);
            dbg_log("drag: 拖动结束");
        });

        // 验证/回退线程
        let win_fb = window.clone();
        std::thread::spawn(move || {
            std::thread::sleep(std::time::Duration::from_millis(350));
            if !input::DRAG_ACTIVE.load(std::sync::atomic::Ordering::Relaxed) { return; } // 拖动已结束
            let hwnd_fb = match win_fb.hwnd() { Ok(h) => h.0 as isize, Err(_) => return };
            let mut r2 = RECT::default();
            unsafe { GetWindowRect(HWND(hwnd_fb as *mut _), &mut r2) };
            let mut p2 = POINT::default();
            unsafe { GetCursorPos(&mut p2) };
            let moved_win = (r2.left - start_left).abs() + (r2.top - start_top).abs();
            let moved_cur = (p2.x - start_x).abs() + (p2.y - start_y).abs();
            if moved_win < 8 && moved_cur > 24 {
                dbg_log(&format!("drag: HTCAPTION 未生效（窗口移动{moved_win}px 光标移动{moved_cur}px），回退 B 方案"));
                unsafe { SendMessageW(HWND(hwnd_fb as *mut _), WM_CANCELMODE, Some(WPARAM(0)), Some(LPARAM(0))); }
                b_scheme_drag_loop(hwnd_fb, offset_x, offset_y);
            } else {
                dbg_log(&format!("drag: HTCAPTION 生效确认（窗口移动{moved_win}px）"));
            }
        });
    }
    #[cfg(not(target_os = "windows"))]
    let _ = window;
    let _ = app;
    Ok(())
}

/// B 方案拖动循环（回退路径）：SetWindowPos 直接移动 HWND，完全绕开 Tauri 窗口状态系统。
#[cfg(target_os = "windows")]
fn b_scheme_drag_loop(hwnd_v: isize, offset_x: i32, offset_y: i32) {
    use windows::Win32::Foundation::POINT;
    use windows::Win32::UI::Input::KeyboardAndMouse::GetAsyncKeyState;
    use windows::Win32::UI::WindowsAndMessaging::{GetCursorPos, SetWindowPos, SWP_NOACTIVATE, SWP_NOSIZE, SWP_NOZORDER};
    use windows::Win32::Foundation::HWND;

    std::thread::spawn(move || unsafe {
        dbg_log("drag: B 方案回退拖动线程启动(SetWindowPos)");
        loop {
            if (GetAsyncKeyState(0x01) as u16 & 0x8000) == 0 { break; }
            let mut p = POINT::default();
            if GetCursorPos(&mut p).is_ok() {
                let _ = SetWindowPos(
                    HWND(hwnd_v as *mut _),
                    None,
                    p.x - offset_x, p.y - offset_y, 0, 0,
                    SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE,
                );
            }
            std::thread::sleep(std::time::Duration::from_millis(16));
        }
        input::DRAG_ACTIVE.store(false, std::sync::atomic::Ordering::Relaxed);
        dbg_log("drag: B 方案拖动结束");
    });
}

#[tauri::command]
fn reset_window_bounds(app: AppHandle, width: Option<f64>, height: Option<f64>) -> Result<(), String> {
    dbg_log(&format!("IPC reset_window_bounds w={width:?} h={height:?}"));
    // 关键：必须从 app 明确取 main 猫窗口，不能用注入的 window（设置面板调用时注入的是设置窗口）
    let window = app.get_webview_window("main").ok_or("找不到 main 窗口")?;
    if let (Some(w), Some(h)) = (width, height) {
        let logical = (w / window.scale_factor().unwrap_or(1.0), h / window.scale_factor().unwrap_or(1.0));
        window.set_size(tauri::LogicalSize::new(logical.0, logical.1)).map_err(|e| e.to_string())?;
    } else {
        window.set_size(tauri::LogicalSize::new(564.0, 480.0)).map_err(|e| e.to_string())?;
    }
    Ok(())
}

/// 计算猫窗口初始位置（右下角，逻辑像素），供动态创建窗口时直接用。
/// 用主屏工作区（排除任务栏）+ 系统 DPI 缩放换算。
#[cfg(target_os = "windows")]
fn initial_bottom_right_logical() -> (f64, f64) {
    use windows::Win32::Graphics::Gdi::{
        GetMonitorInfoW, MonitorFromPoint, MONITORINFO, MONITOR_DEFAULTTOPRIMARY,
    };
    use windows::Win32::Foundation::POINT;
    use windows::Win32::UI::HiDpi::GetDpiForSystem;

    const W: f64 = 564.0;
    const H: f64 = 480.0;
    const PAD: f64 = 8.0;

    let mut info = MONITORINFO::default();
    info.cbSize = std::mem::size_of::<MONITORINFO>() as u32;
    let ok = unsafe { GetMonitorInfoW(MonitorFromPoint(POINT { x: 0, y: 0 }, MONITOR_DEFAULTTOPRIMARY), &mut info) };
    let (rx, by, scale) = if ok.as_bool() {
        let dpi = unsafe { GetDpiForSystem() } as f64;
        let scale = (dpi / 96.0).max(0.1);
        (info.rcWork.right as f64, info.rcWork.bottom as f64, scale)
    } else {
        // 兜底：主屏尺寸减去常见任务栏高度
        use windows::Win32::UI::WindowsAndMessaging::{GetSystemMetrics, SM_CXSCREEN, SM_CYSCREEN};
        let w = unsafe { GetSystemMetrics(SM_CXSCREEN) } as f64;
        let h = unsafe { GetSystemMetrics(SM_CYSCREEN) } as f64 - 48.0;
        let dpi = unsafe { GetDpiForSystem() } as f64;
        (w, h, (dpi / 96.0).max(0.1))
    };
    let x = rx / scale - W - PAD;
    let y = by / scale - H - PAD;
    dbg_log(&format!("初始位置: work=({:.0},{:.0}) scale={:.2} -> ({:.1},{:.1})", rx, by, scale, x, y));
    (x, y)
}

#[cfg(not(target_os = "windows"))]
fn initial_bottom_right_logical() -> (f64, f64) { (100.0, 100.0) }

/// 把 main 猫窗口放到当前显示器工作区的右下角（工作区已排除任务栏）
#[cfg(target_os = "windows")]
fn move_main_to_bottom_right(app: &AppHandle) -> Result<(), String> {
    use tauri::LogicalPosition;
    use windows::Win32::Foundation::HWND;
    use windows::Win32::Graphics::Gdi::{
        GetMonitorInfoW, MonitorFromWindow, MONITORINFO, MONITOR_DEFAULTTONEAREST,
    };

    let window = app.get_webview_window("main").ok_or("找不到 main 窗口")?;
    let hwnd_tauri = window.hwnd().map_err(|e| e.to_string())?;
    let hwnd = HWND(hwnd_tauri.0 as *mut _);

    // rcWork 是物理像素，且已经扣掉任务栏；取猫窗口所在显示器（多屏时更准）
    let mut info = MONITORINFO::default();
    info.cbSize = std::mem::size_of::<MONITORINFO>() as u32;
    let ok = unsafe {
        GetMonitorInfoW(
            MonitorFromWindow(hwnd, MONITOR_DEFAULTTONEAREST),
            &mut info,
        )
    };
    if !ok.as_bool() {
        // 极端情况下拿不到工作区，退回居中，至少保证猫可见
        return window.center().map_err(|e| e.to_string());
    }

    let scale = window.scale_factor().unwrap_or(1.0).max(0.1);
    // tauri.conf 固定 564×480 且 resizable:false，按逻辑像素换算
    const W: f64 = 564.0;
    const H: f64 = 480.0;
    const PAD: f64 = 8.0;
    let x = info.rcWork.right as f64 / scale - W - PAD;
    let y = info.rcWork.bottom as f64 / scale - H - PAD;
    dbg_log(&format!(
        "reset_position: work.right={} bottom={} scale={} -> ({:.1},{:.1})",
        info.rcWork.right, info.rcWork.bottom, scale, x, y
    ));
    window
        .set_position(LogicalPosition::new(x, y))
        .map_err(|e| e.to_string())
}

#[cfg(not(target_os = "windows"))]
fn move_main_to_bottom_right(app: &AppHandle) -> Result<(), String> {
    let window = app.get_webview_window("main").ok_or("找不到 main 窗口")?;
    window.center().map_err(|e| e.to_string())
}

/// 取前台窗口对应的 exe 路径（用于全屏应用匹配）
#[cfg(target_os = "windows")]
fn foreground_exe_path() -> Option<String> {
    use windows::Win32::UI::WindowsAndMessaging::{GetForegroundWindow, GetWindowThreadProcessId};
    unsafe {
        let hwnd = GetForegroundWindow();
        if hwnd.0.is_null() { return None; }
        let mut pid = 0u32;
        GetWindowThreadProcessId(hwnd, Some(&mut pid));
        if pid == 0 { return None; }
        exe_path_from_pid(pid)
    }
}

/// 判断某窗口矩形是否覆盖整个显示器（视为全屏）。
/// 用 rcMonitor（而非 rcWork）：独占/无边框全屏会盖住任务栏，尺寸≈整个显示器。
/// 允许 4px 误差容忍窗口边框与多屏 DPI 差异。
#[cfg(target_os = "windows")]
fn is_fullscreen_rect(hwnd: windows::Win32::Foundation::HWND) -> bool {
    use windows::Win32::Foundation::RECT;
    use windows::Win32::Graphics::Gdi::{
        GetMonitorInfoW, MonitorFromWindow, MONITORINFO, MONITOR_DEFAULTTONEAREST,
    };
    use windows::Win32::UI::WindowsAndMessaging::GetWindowRect;
    unsafe {
        let mut wr = RECT::default();
        if GetWindowRect(hwnd, &mut wr).is_err() { return false; }
        let mut info = MONITORINFO::default();
        info.cbSize = std::mem::size_of::<MONITORINFO>() as u32;
        if !GetMonitorInfoW(MonitorFromWindow(hwnd, MONITOR_DEFAULTTONEAREST), &mut info).as_bool() {
            return false;
        }
        let m = info.rcMonitor;
        let tol = 4i32;
        (wr.left - m.left).abs() <= tol
            && (wr.top - m.top).abs() <= tol
            && (wr.right - m.right).abs() <= tol
            && (wr.bottom - m.bottom).abs() <= tol
    }
}

/// 判断前台 exe 是否命中目标列表。target 兼容 {id/path/name} 对象与旧字符串两种格式。
fn matches_fullscreen_target(exe: &str, targets: &[serde_json::Value]) -> bool {
    let exe_lower = exe.to_lowercase();
    let exe_name = std::path::Path::new(exe)
        .file_name().unwrap_or_default().to_string_lossy().to_lowercase();
    targets.iter().any(|t| {
        let candidates: Vec<&str> = if let Some(s) = t.as_str() {
            vec![s]
        } else if let Some(o) = t.as_object() {
            ["id", "path", "name"].iter()
                .filter_map(|k| o.get(*k).and_then(|v| v.as_str()))
                .collect()
        } else { vec![] };
        candidates.into_iter().any(|c| {
            let c = c.to_lowercase();
            // 全路径直接比；name 字段可能是纯文件名，与 exe 文件名比
            c == exe_lower || (!c.contains('\\') && !c.contains('/') && c == exe_name)
        })
    })
}

/// 「工作/视频模式」后台检测线程：前台是目标应用的全屏窗口时隐藏猫，退出全屏后恢复。
fn fullscreen_watch_loop(app: AppHandle) {
    use std::sync::atomic::Ordering;
    use windows::Win32::UI::WindowsAndMessaging::GetForegroundWindow;

    loop {
        std::thread::sleep(std::time::Duration::from_millis(900));

        // 读取开关与列表（独立于 SETTINGS_READY，直接读 state）
        let state = app.state::<AppState>();
        let (enabled, targets) = {
            match state.settings.lock() {
                Ok(s) => (s.hide_in_fullscreen, s.fullscreen_targets.clone()),
                Err(_) => continue,
            }
        };

        // 开关关闭 或 列表为空：说明文案明确「列表为空时任何应用都不会隐藏」
        if !enabled || targets.is_empty() {
            if FULLSCREEN_HIDDEN.swap(false, Ordering::Relaxed) {
                if let Some(w) = app.get_webview_window("main") {
                    if !w.is_visible().unwrap_or(false) {
                        let _ = w.show();
                        let _ = crate::update_dynamic_passthrough(&app);
                        dbg_log("fullscreen: 功能关闭/列表清空，恢复猫窗口");
                    }
                }
            }
            continue;
        }

        #[cfg(target_os = "windows")]
        let should_hide: bool = unsafe {
            let hwnd = GetForegroundWindow();
            if hwnd.0.is_null() {
                false
            } else {
                is_fullscreen_rect(hwnd)
                    && foreground_exe_path()
                        .map(|p| matches_fullscreen_target(&p, &targets))
                        .unwrap_or(false)
            }
        };
        #[cfg(not(target_os = "windows"))]
        let should_hide = false;

        if should_hide {
            if !FULLSCREEN_HIDDEN.swap(true, Ordering::Relaxed) {
                if let Some(w) = app.get_webview_window("main") {
                    if w.is_visible().unwrap_or(false) {
                        let _ = w.hide();
                        dbg_log("fullscreen: 前台目标应用全屏，隐藏猫窗口");
                    }
                }
            }
        } else if FULLSCREEN_HIDDEN.swap(false, Ordering::Relaxed) {
            // 仅恢复「由全屏检测隐藏」的窗口；若用户手动隐藏，is_visible=false 但
            // FULLSCREEN_HIDDEN 也为 false（手动隐藏不改此标记），不会走到这里。
            if let Some(w) = app.get_webview_window("main") {
                if !w.is_visible().unwrap_or(false) {
                    let _ = w.show();
                    let _ = crate::update_dynamic_passthrough(&app);
                    dbg_log("fullscreen: 目标应用退出全屏，恢复猫窗口");
                }
            }
        }
    }
}

/// 把窗口真正推到前台并拿到键盘焦点（Windows）。
///
/// 为什么必须这么做：猫窗口是 `focusable:false`（WS_EX_NOACTIVATE），系统不允许它
/// 持有键盘焦点。一旦它被推到前台（muda 弹菜单前会 SetForegroundWindow(猫窗口)），
/// 前台焦点就"悬空"了 —— 此时**键盘事件根本不进系统输入管线**，全局键盘钩子一个键
/// 都收不到（鼠标不受影响，因为鼠标按光标位置派发）。表现就是：
/// 鼠标点了猫有反应、按键盘完全没反应，点一下别的窗口又恢复正常。
///
/// 菜单弹出期间是 TrackPopupMenu 的模态循环，此时调用 set_focus() 会被系统忽略，
/// 必须在菜单关闭之后再强制一次。AttachThreadInput 是为了绕过前台锁定
/// （SetForegroundWindow / SetFocus 只允许在同一输入队列内生效）。
#[cfg(target_os = "windows")]
fn force_foreground_window(hwnd_raw: isize) -> bool {
    use windows::Win32::Foundation::HWND;
    use windows::Win32::System::Threading::GetCurrentThreadId;
    use windows::Win32::System::Threading::AttachThreadInput;
    use windows::Win32::UI::Input::KeyboardAndMouse::SetFocus;
    use windows::Win32::UI::WindowsAndMessaging::{
        GetForegroundWindow, GetWindowThreadProcessId, SetForegroundWindow,
    };
    if hwnd_raw == 0 {
        return false;
    }
    let hwnd = HWND(hwnd_raw as *mut _);
    unsafe {
        let fg = GetForegroundWindow();
        if fg == hwnd {
            let _ = SetFocus(Some(hwnd));
            return true;
        }
        let fg_tid = GetWindowThreadProcessId(fg, None);
        let my_tid = GetCurrentThreadId();
        let attached =
            fg_tid != 0 && fg_tid != my_tid && AttachThreadInput(fg_tid, my_tid, true).as_bool();
        let _ = SetForegroundWindow(hwnd);
        let _ = SetFocus(Some(hwnd));
        if attached {
            let _ = AttachThreadInput(fg_tid, my_tid, false);
        }
        GetForegroundWindow() == hwnd
    }
}

/// 打开「设置」并确保它真的拿到键盘焦点（否则全局键盘钩子会静默失效）
fn focus_settings(app: &AppHandle) {
    let Some(w) = app.get_webview_window("settings") else { return };
    // 前后对照：打开设置前记录键盘钩子累计次数与当前前台窗口。
    // 若打开后 kb_total 停滞不再增长，就坐实了「打开设置弄死键盘钩子」这条假设。
    dbg_log(&format!(
        "settings: 打开前 kb_total={} fg={}",
        input::kb_total(),
        input::foreground_desc()
    ));
    let _ = w.unminimize();
    let _ = w.show();
    let _ = w.set_focus();
    #[cfg(target_os = "windows")]
    {
        if let Ok(h) = w.hwnd() {
            let ok = force_foreground_window(h.0 as isize);
            dbg_log(&format!("focus: 设置窗口前置 ok={ok}"));
        }
    }
    // 显示后延迟复查 + 主动重装钩子：
    // Windows 会在低级钩子回调超时后静默移除钩子（不报错、无通知），
    // 而设置窗口显示/WebView2 初始化会在主线程上造成瞬时卡顿，正好可能触发。
    // 重装是幂等的，代价只有几十微秒，换来的是「打开设置后键盘失灵」彻底消失。
    let app2 = app.clone();
    std::thread::spawn(move || {
        // 两次：400ms 覆盖窗口显示瞬间，2200ms 覆盖 WebView2 初始化完成后的卡顿。
        for delay in [400u64, 2200u64] {
            std::thread::sleep(std::time::Duration::from_millis(delay));
            let before = input::kb_total();
            input::reinstall_hooks();
            std::thread::sleep(std::time::Duration::from_millis(300));
            dbg_log(&format!(
                "settings: {delay}ms 复查 kb_total {}->{} fg={}",
                before,
                input::kb_total(),
                input::foreground_desc()
            ));
        }
        let _ = app2;
    });
}

#[tauri::command]
fn reset_position(app: AppHandle) -> Result<(), String> {
    // 找回桌宠：移动的是 main 猫窗口，不是调用命令的设置窗口
    let window = app.get_webview_window("main").ok_or("找不到 main 窗口")?;
    let _ = window.show();
    // 注意：这里绝对不能 set_focus()。猫窗口 focusable:false，把它推到前台会让
    // 前台焦点悬空 → 全局键盘钩子收不到按键（"找回桌宠后键盘失灵"同源）。
    move_main_to_bottom_right(&app)
}

/// 动态穿透：根据鼠标是否在猫身命中区内，实时切换猫窗口的鼠标穿透状态。
/// 由 input.rs 的 60fps 线程每隔若干帧调用。
/// 命中区坐标是画布局部坐标（CSS 像素），鼠标是屏幕物理像素，需按窗口位置+缩放换算。
/// 返回是否实际改变了状态（用于日志节流）。
pub fn update_dynamic_passthrough(app: &AppHandle) -> Option<bool> {
    let window = app.get_webview_window("main")?;

    // 用户强制穿透 / 暂停 → 一律穿透。
    // 注意：不要把"设置窗口打开"也当强制穿透条件——那会让猫窗口完全不接收鼠标，
    // 打开设置后就拖不动猫了。设置窗口与猫重叠时，靠下面的命中区判断即可：
    // 鼠标在猫身→猫可拖；鼠标移到设置窗口上（不在猫身）→自动穿透，设置照常可点。
    let st = app.state::<AppState>();
    let (user_ct, paused, regions) = {
        let s = st.settings.lock().ok()?;
        let r = st.hit_regions.lock().ok()?.clone();
        (s.click_through, s.paused, r)
    };
    if user_ct || paused {
        let changed = !PASSTHROUGH_STATE.load(Ordering::Relaxed);
        if changed { let _ = window.set_ignore_cursor_events(true); PASSTHROUGH_STATE.store(true, Ordering::Relaxed); }
        return Some(true);
    }

    // 取鼠标屏幕坐标（物理像素）与窗口位置
    let (sx, sy) = *crate::input::INPUT.cursor_px.lock().ok()?;
    let pos = window.outer_position().ok()?;           // PhysicalPosition<i32>
    let scale = window.scale_factor().unwrap_or(1.0);  // 逻辑→物理倍数
    let lx = (sx as f64 - pos.x as f64) / scale;
    let ly = (sy as f64 - pos.y as f64) / scale;

    // 判断是否在任一命中区（与原版 bs() 数学一致：{x,y} 是左上角，width/height 完整尺寸）
    let over_cat = regions.iter().any(|r| {
        let dx = lx - r.x;
        let dy = ly - r.y;
        if r.kind == "ellipse" {
            let rx = r.width / 2.0;
            let ry = r.height / 2.0;
            rx > 0.0 && ry > 0.0
                && ((dx - rx) * (dx - rx)) / (rx * rx) + ((dy - ry) * (dy - ry)) / (ry * ry) <= 1.0
        } else {
            dx >= 0.0 && dy >= 0.0 && dx <= r.width && dy <= r.height
        }
    });

    // over_cat=false → 穿透（让点击落到下层窗口）；true → 可交互（能拖猫）
    let want = !over_cat;
    let changed = want != PASSTHROUGH_STATE.load(Ordering::Relaxed);
    if changed {
        let _ = window.set_ignore_cursor_events(want);
        PASSTHROUGH_STATE.store(want, Ordering::Relaxed);
        dbg_log(&format!("动态穿透: mouse=({sx},{sy}) local=({lx:.0},{ly:.0}) over_cat={over_cat} -> ignore={want}"));
    }
    Some(over_cat)
}

#[tauri::command]
fn diag_note(note: String) -> Result<(), String> {
    // 诊断已收尾：仅走 dbg_log（COPYCAT_DEBUG=1 才写盘），默认零磁盘 I/O。
    dbg_log(&format!("DIAG <- 前端: {}", note));
    Ok(())
}

#[tauri::command]
fn pet_hidden(app: AppHandle, _state: tauri::State<'_, AppState>) -> Result<bool, String> {
    // 关键：显示/隐藏是"窗口可见性"，不是"暂停输入"。
    // 旧代码读 s.paused，与 set_pet_hidden 一起把两件事混为一谈。
    // 注意：settings 窗口在启动时就加载（visible:false），其面板初始化会调用本命令，
    // 而 main 窗口是 setup 阶段动态创建的——存在时序竞态。
    // main 尚未创建时返回"未隐藏"，不能报错（否则设置面板会弹出误报 toast，
    // 且 WebView2 隐藏时挂起定时器，toast 会"冻结"到用户打开设置时才显示）。
    dbg_log(&format!("IPC pet_hidden <- main窗口存在={}", app.get_webview_window("main").is_some()));
    match app.get_webview_window("main") {
        None => Ok(false),
        Some(w) => Ok(!w.is_visible().map_err(|e| e.to_string())?),
    }
}

#[tauri::command]
fn set_pet_hidden(hidden: bool, app: AppHandle, _state: tauri::State<'_, AppState>) -> Result<(), String> {
    // 关闭"显示桌宠"应真正隐藏猫窗口，且绝不能动 paused——
    // paused=true 会让全局输入 block（键鼠无反应）并被持久化，重启后直接卡死。
    // 隐藏/显示只改窗口可见性，不写 settings.json、不发 pet-settings。
    // main 尚未创建（启动竞态）时静默成功，避免设置面板弹误报 toast。
    let Some(w) = app.get_webview_window("main") else {
        dbg_log(&format!("set_pet_hidden({hidden}): main 窗口尚未创建，跳过"));
        return Ok(());
    };
    if hidden {
        w.hide().map_err(|e| e.to_string())?;
        // 手动隐藏时清除全屏标记：这样即使前台正全屏，全屏检测也不会把猫又显示出来
        FULLSCREEN_HIDDEN.store(false, Ordering::Relaxed);
    } else {
        w.show().map_err(|e| e.to_string())?;
        // 手动显示时也清除标记：全屏检测会在下一轮按当前前台状态重新决定是否隐藏
        FULLSCREEN_HIDDEN.store(false, Ordering::Relaxed);
    }
    let _ = crate::update_dynamic_passthrough(&app);
    dbg_log(&format!("显示桌宠开关: hidden={hidden}（仅改窗口可见性，未动 paused）"));
    Ok(())
}

#[tauri::command]
fn set_autostart(enabled: bool, app: AppHandle) -> Result<serde_json::Value, String> {
    // 前端面板期望 {enabled, requiresApproval} 对象（S(t) 读 t.enabled/t.requiresApproval），
    // 返回裸 bool/() 会让开关 UI 永远显示"关"且点击后回退（TypeError→catch→重置），
    // 看起来像"点不了"。实际注册表写入一直是成功的。
    // requiresApproval 是 macOS 登录项审核概念，Windows 上恒为 false。
    let m = app.autolaunch();
    if enabled { m.enable().map_err(|e| e.to_string())?; }
    else { m.disable().map_err(|e| e.to_string())?; }
    let cur = m.is_enabled().map_err(|e| e.to_string())?;
    Ok(serde_json::json!({ "enabled": cur, "requiresApproval": false }))
}

#[tauri::command]
fn autostart_enabled(app: AppHandle) -> Result<serde_json::Value, String> {
    let cur = app.autolaunch().is_enabled().map_err(|e| e.to_string())?;
    Ok(serde_json::json!({ "enabled": cur, "requiresApproval": false }))
}

#[tauri::command]
fn open_link(url: String) -> Result<(), String> {
    #[cfg(target_os = "windows")]
    std::process::Command::new("cmd")
        .args(["/C", "start", "", &url])
        .spawn()
        .map_err(|e| e.to_string())?;
    Ok(())
}

#[tauri::command]
fn reveal_download(path: String) -> Result<(), String> {
    #[cfg(target_os = "windows")]
    std::process::Command::new("explorer")
        .arg(format!("/select,{}", path))
        .spawn()
        .map_err(|e| e.to_string())?;
    Ok(())
}

#[tauri::command]
fn show_pet_menu(app: AppHandle, window: tauri::Window<Wry>, menu: tauri::State<'_, tauri::menu::Menu<Wry>>) -> Result<(), String> {
    // 在鼠标当前位置弹出与托盘相同的菜单（位置相对窗口左上角，原版行为）
    #[cfg(target_os = "windows")]
    unsafe {
        use windows::Win32::Foundation::{HWND, POINT};
        use windows::Win32::UI::WindowsAndMessaging::{
            GetCursorPos, GetForegroundWindow, IsWindow, SetForegroundWindow,
        };

        let mut pt = POINT::default();
        let _ = GetCursorPos(&mut pt);
        let win = window.outer_position().map_err(|e| e.to_string())?;

        // 关键修复：菜单弹出后按键无显示的根因。
        // muda 弹出上下文菜单前会 SetForegroundWindow(猫窗口)（见 muda
        // show_context_menu 源码），而猫窗口 focusable:false（WS_EX_NOACTIVATE）
        // 无法持有键盘焦点 → TrackPopupMenu 关闭后焦点悬空 → 全局键盘钩子
        // 收不到按键（与启动时悬空焦点问题同源，启动处已用同样方式修过）。
        // 表现：点任意菜单项后按键无显示，必须点击猫以外的其他窗口才恢复。
        // 这里在弹出前记录前台窗口，popup_at 同步返回（run_item_main_thread
        // 经 channel 等待主线程闭包完成，返回即菜单已关闭）后把焦点还回去。
        let prev_fg = GetForegroundWindow();
        let prev_fg_h = prev_fg.0 as usize;

        menu.popup_at(window, tauri::Position::Physical(tauri::PhysicalPosition {
            x: pt.x - win.x,
            y: pt.y - win.y,
        })).map_err(|e| e.to_string())?;

        // 菜单已关闭。仅当焦点仍悬空（NULL）或仍落在猫窗口上时才恢复，
        // 避免抢走用户刚点选的其他窗口（点别处关闭菜单）。
        if prev_fg_h != 0 {
            let fg = GetForegroundWindow();
            let main_hwnd = HWND(crate::input::main_hwnd() as *mut _);
            let dangling = fg.0.is_null() || fg.0 == main_hwnd.0;
            // 优先级：菜单项刚打开了设置窗口 → 焦点给设置窗口。
            // 绝不能还给"用户之前的应用"：设置窗口已经挡在前面，焦点却在别的应用上，
            // 且猫窗口是 NOACTIVATE，前台会停在悬空状态，键盘钩子直接收不到按键。
            let settings_open = app
                .get_webview_window("settings")
                .map(|w| w.is_visible().unwrap_or(false))
                .unwrap_or(false);
            if dangling && settings_open {
                focus_settings(&app);
                dbg_log("menu: 菜单关闭后焦点悬空，已前置设置窗口");
            } else if dangling && IsWindow(Some(HWND(prev_fg_h as *mut _))).as_bool() {
                let _ = SetForegroundWindow(HWND(prev_fg_h as *mut _));
                dbg_log(&format!("menu: 菜单关闭后焦点悬空，已恢复前台窗口 HWND={prev_fg_h}"));
            }
        }
        Ok(())
    }
    #[cfg(not(target_os = "windows"))]
    {
        let _ = (&app, &window, &menu);
        Ok(())
    }
}

#[tauri::command]
fn quit_app(app: AppHandle) -> Result<(), String> {
    // 关键：先显式销毁托盘图标再退出。
    // 直接 app.exit()/process::exit() 会绕过 Tauri 的 TrayIcon drop，
    // Windows 通知区残留"幽灵图标"，直到鼠标悬停时才被系统清除。
    // remove_tray_by_id 取出 TrayIcon，函数结束时 drop 它 → 系统通知区图标被移除
    if let Some(tray) = app.remove_tray_by_id("copycat-main") {
        drop(tray);
    }
    for w in app.webview_windows().values() {
        let _ = w.hide();
    }
    app.exit(0);
    Ok(())
}

#[tauri::command]
fn check_update() -> Result<serde_json::Value, String> {
    Ok(serde_json::json!({
        "current": env!("CARGO_PKG_VERSION"),
        "latest": env!("CARGO_PKG_VERSION"),
        "available": false,
        "notes": "",
    }))
}

#[tauri::command]
fn download_update() -> Result<serde_json::Value, String> {
    Err("更新下载暂未实现，请从 Releases 手动下载".into())
}

#[tauri::command]
fn cancel_update() -> Result<(), String> { Ok(()) }

/// 从 exe 全路径提取 {id, name, dir}，与前端 app-pill / running-app 字段对齐。
/// id 用全路径（大小写不敏感匹配），name 用文件名，dir 用所在目录。
fn app_entry_from_path(path: &str) -> serde_json::Value {
    let p = std::path::Path::new(path);
    let name = p.file_name().unwrap_or_default().to_string_lossy().to_string();
    let dir = p.parent().map(|d| d.to_string_lossy().to_string()).unwrap_or_default();
    // 前端运行列表渲染读 appName（左侧应用名）+ title（右侧窗口标题），
    // 缺 appName 会显示成 undefined。保持 name 不变（全屏匹配用它对 exe 文件名）。
    serde_json::json!({ "id": path, "name": name, "appName": name, "dir": dir })
}

/// 通过进程 PID 查询其 exe 全路径（QueryFullProcessImageNameW）
#[cfg(target_os = "windows")]
fn exe_path_from_pid(pid: u32) -> Option<String> {
    use windows::Win32::Foundation::CloseHandle;
    use windows::Win32::System::Threading::{
        OpenProcess, QueryFullProcessImageNameW, PROCESS_NAME_FORMAT,
        PROCESS_QUERY_LIMITED_INFORMATION,
    };
    unsafe {
        let h = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid).ok()?;
        let mut buf = [0u16; 1024];
        let mut len = buf.len() as u32;
        let ok = QueryFullProcessImageNameW(h, PROCESS_NAME_FORMAT(0), windows::core::PWSTR(buf.as_mut_ptr()), &mut len);
        let _ = CloseHandle(h);
        ok.ok()?;
        let s = String::from_utf16_lossy(&buf[..len as usize]);
        if s.is_empty() { None } else { Some(s) }
    }
}

#[cfg(not(target_os = "windows"))]
fn exe_path_from_pid(_pid: u32) -> Option<String> { None }

#[tauri::command]
fn list_running_apps() -> Result<Vec<serde_json::Value>, String> {
    #[cfg(target_os = "windows")]
    {
        use windows::Win32::Foundation::{HWND, LPARAM, RECT};
        use windows::Win32::Graphics::Dwm::{DwmGetWindowAttribute, DWMWA_CLOAKED};
        use windows::Win32::UI::WindowsAndMessaging::{
            EnumWindows, GetWindowRect, GetWindowTextW, GetWindowThreadProcessId, IsIconic,
            IsWindowVisible,
        };

        type AppList = Vec<serde_json::Value>;
        // 去重键：普通应用按 exe 路径；UWP 商店应用全部挂在 ApplicationFrameHost.exe
        // 进程下，按 exe 去重会把它们折叠成 1 条——改按「exe+标题」去重，名称用窗口标题。
        unsafe extern "system" fn enum_cb(hwnd: HWND, lparam: LPARAM) -> windows::core::BOOL {
            let apps = &mut *(lparam.0 as *mut AppList);
            if !IsWindowVisible(hwnd).as_bool() { return true.into(); }
            // 跳过被 DWM 遮蔽（cloaked）的窗口：挂起的 UWP 幽灵窗口
            // （如 "Microsoft Text Input Application"）带着可见标志但实际不显示。
            let mut cloaked: u32 = 0;
            if DwmGetWindowAttribute(
                hwnd, DWMWA_CLOAKED,
                &mut cloaked as *mut u32 as *mut core::ffi::c_void,
                std::mem::size_of::<u32>() as u32,
            ).is_ok() && cloaked != 0 {
                return true.into();
            }
            let mut title_buf = [0u16; 512];
            let tlen = GetWindowTextW(hwnd, &mut title_buf) as usize;
            if tlen == 0 { return true.into(); }
            let title = String::from_utf16_lossy(&title_buf[..tlen]);
            // 最小化窗口的 rect 是 (-32000,-32000)，尺寸检查会把它们全部过滤掉；
            // 图标化的窗口跳过尺寸检查，其余仍要求有实际尺寸（排除细长工具条）。
            if !IsIconic(hwnd).as_bool() {
                let mut rect = RECT::default();
                if GetWindowRect(hwnd, &mut rect).is_err() { return true.into(); }
                if rect.right - rect.left < 80 || rect.bottom - rect.top < 60 { return true.into(); }
            }

            let mut pid = 0u32;
            GetWindowThreadProcessId(hwnd, Some(&mut pid));
            if pid == 0 { return true.into(); }
            let exe = match exe_path_from_pid(pid) { Some(p) => p, None => return true.into() };
            let lower = exe.to_lowercase();
            if lower.contains("copycat") { return true.into(); }

            let is_uwp_host = lower.ends_with("\\applicationframehost.exe");
            let (dedup_key, name) = if is_uwp_host {
                (format!("uwp\0{}", title.to_lowercase()), title.clone())
            } else {
                (lower.clone(), String::new())
            };
            if apps.iter().any(|a| {
                a.get("__key").and_then(|v| v.as_str()) == Some(dedup_key.as_str())
            }) {
                return true.into();
            }

            let mut obj = app_entry_from_path(&exe).as_object().unwrap().clone();
            if is_uwp_host {
                obj.insert("name".into(), serde_json::json!(title));
                obj.insert("appName".into(), serde_json::json!(title));
            }
            obj.insert("title".into(), serde_json::json!(title));
            // __key 仅用于本函数内部去重，返回前统一移除
            obj.insert("__key".into(), serde_json::json!(dedup_key));
            apps.push(serde_json::Value::Object(obj));
            true.into()
        }

        let mut apps: AppList = Vec::new();
        unsafe { let _ = EnumWindows(Some(enum_cb), LPARAM(&mut apps as *mut AppList as isize)); }
        for a in apps.iter_mut() {
            if let Some(o) = a.as_object_mut() { o.remove("__key"); }
        }

        // 按 name 排序，稳定输出
        apps.sort_by(|a, b| {
            a.get("name").and_then(|v| v.as_str()).unwrap_or("")
                .cmp(b.get("name").and_then(|v| v.as_str()).unwrap_or(""))
        });
        dbg_log(&format!("list_running_apps: 枚举到 {} 个应用", apps.len()));
        Ok(apps)
    }
    #[cfg(not(target_os = "windows"))]
    { Ok(vec![]) }
}

#[tauri::command]
fn pick_fullscreen_app(app: AppHandle, state: tauri::State<'_, AppState>) -> Result<serde_json::Value, String> {
    #[cfg(target_os = "windows")]
    {
        use windows::Win32::UI::Controls::Dialogs::{
            GetOpenFileNameW, OPENFILENAMEW, OFN_EXPLORER, OFN_FILEMUSTEXIST, OFN_PATHMUSTEXIST,
        };
        use windows::core::PCWSTR;

        // 文件过滤器：可执行文件 / 所有文件
        let mut filter: Vec<u16> = "可执行文件\0*.exe\0所有文件\0*.*\0\0".encode_utf16().collect();
        let mut file_buf = [0u16; 1024];
        let mut title: Vec<u16> = "选择应用\0".encode_utf16().collect();

        let mut ofn = OPENFILENAMEW::default();
        ofn.lStructSize = std::mem::size_of::<OPENFILENAMEW>() as u32;
        ofn.lpstrFilter = PCWSTR(filter.as_mut_ptr());
        ofn.lpstrFile = windows::core::PWSTR(file_buf.as_mut_ptr());
        ofn.nMaxFile = file_buf.len() as u32;
        ofn.lpstrTitle = PCWSTR(title.as_mut_ptr());
        ofn.Flags = OFN_EXPLORER | OFN_FILEMUSTEXIST | OFN_PATHMUSTEXIST;

        let ok = unsafe { GetOpenFileNameW(&mut ofn) };
        if !ok.as_bool() { return Ok(serde_json::Value::Null); } // 用户取消

        let selected = String::from_utf16_lossy(&file_buf);
        let selected = selected.trim_end_matches('\0');
        if selected.is_empty() { return Ok(serde_json::Value::Null); }
        let entry = app_entry_from_path(selected);

        // 前端只弹 toast、不写列表，所以后端必须把选中应用写入 fullscreenTargets
        // 并保存 + 发事件，前端刷新后才能看到新加的应用。
        {
            let mut s = state.settings.lock().map_err(|e| e.to_string())?;
            let exists = s.fullscreen_targets.iter().any(|v| {
                v.get("id").and_then(|x| x.as_str())
                    .map(|id| id.eq_ignore_ascii_case(selected))
                    .unwrap_or(false)
                    || v.as_str().map(|x| x.eq_ignore_ascii_case(selected)).unwrap_or(false)
            });
            if !exists { s.fullscreen_targets.push(entry.clone()); }
            let out = s.clone();
            drop(s);
            save_settings(&app, &out);
            let _ = app.emit("pet-settings", serde_json::to_value(&out).unwrap_or_default());
        }
        Ok(entry)
    }
    #[cfg(not(target_os = "windows"))]
    { let _ = (app, state); Ok(serde_json::Value::Null) }
}


/// 自检模式：COPYCAT_SELFTEST=1 启动时逐项验证所有设置命令
fn self_test(app: &AppHandle) {
    dbg_log("=== SELFTEST 开始 ===");
    let state = app.state::<AppState>();
    // 1) 读取初始状态
    match get_state(app.clone(), state.clone()) {
        Ok(v) => dbg_log(&format!("SELFTEST get_state: OK keys={}", v.as_object().map(|o| o.keys().cloned().collect::<Vec<_>>().join(",")).unwrap_or_default())),
        Err(e) => dbg_log(&format!("SELFTEST get_state: FAIL {e}")),
    }
    // 2) 逐字段更新测试（用 JSON patch 覆盖所有 22 字段）
    let patches = [
        serde_json::json!({"language":"zh"}),
        serde_json::json!({"keyboard_layout":"us"}),
        serde_json::json!({"breed":"siamese"}),
        serde_json::json!({"breed":"huangzongzi"}),
        serde_json::json!({"breed":"black"}),
        serde_json::json!({"handover_animation":false}),
        serde_json::json!({"duel_voice":false}),
        serde_json::json!({"keyboard_sound":true}),
        serde_json::json!({"mouse_sound":true}),
        serde_json::json!({"keyboard_tone":"mahjong"}),
        serde_json::json!({"mouse_tone":"g502"}),
        serde_json::json!({"keyboard_volume":75}),
        serde_json::json!({"mouse_volume":60}),
        serde_json::json!({"scale":0.9}),
        serde_json::json!({"show_key_labels":false}),
        serde_json::json!({"show_key_bubbles":false}),
        serde_json::json!({"privacy_mode":true}),
        serde_json::json!({"privacy_mode":false}),
        serde_json::json!({"paused":true}),
        serde_json::json!({"paused":false}),
        serde_json::json!({"click_through":true}),
        serde_json::json!({"click_through":false}),
        serde_json::json!({"always_on_top":false}),
        serde_json::json!({"always_on_top":true}),
        serde_json::json!({"show_on_all_spaces":false}),
        serde_json::json!({"reduced_motion":true}),
        serde_json::json!({"hide_in_fullscreen":false}),
        serde_json::json!({"fullscreen_targets":["test.exe"]}),
        serde_json::json!({"fullscreen_targets":[]}),
    ];
    let mut pass = 0usize;
    for (i, j) in patches.iter().enumerate() {
        match serde_json::from_value::<SettingsPatch>(j.clone()) {
            Ok(patch) => match update_settings(app.clone(), patch, state.clone()) {
                Ok(out) => {
                    pass += 1;
                    dbg_log(&format!("SELFTEST patch#{i} {j} -> OK (paused={} privacy={} ct={} breed={})", out.paused, out.privacy_mode, out.click_through, out.breed));
                }
                Err(e) => dbg_log(&format!("SELFTEST patch#{i} {j} -> FAIL {e}")),
            },
            Err(e) => dbg_log(&format!("SELFTEST patch#{i} 反序列化 FAIL {e}")),
        }
    }
    // 3) 其余命令
    let cmds: Vec<(&str, Result<String, String>)> = vec![
        ("get_settings_state", get_settings_state(app.clone(), state.clone()).map(|v| format!("{}字段", serde_json::to_value(v).ok().and_then(|x| x.as_object().map(|o| o.len())).unwrap_or(0)))),
        ("request_permission", request_permission().map(|v| v.to_string())),
        ("pet_hidden", pet_hidden(app.clone(), state.clone()).map(|v| v.to_string())),
        ("set_pet_hidden", set_pet_hidden(false, app.clone(), state.clone()).map(|_| "OK".into())),
        ("set_autostart", set_autostart(false, app.clone()).map(|_| "OK".into())),
        ("autostart_enabled", autostart_enabled(app.clone()).map(|v| v.to_string())),
        ("check_update", check_update().map(|v| v.to_string())),
        ("cancel_update", cancel_update().map(|_| "OK".into())),
        ("list_running_apps", list_running_apps().map(|v| format!("{}个", v.len()))),
        ("open_privacy_settings", open_privacy_settings().map(|_| "OK".into())),
    ];
    for (name, res) in cmds {
        match res { Ok(v) => dbg_log(&format!("SELFTEST {name}: OK {v}")), Err(e) => dbg_log(&format!("SELFTEST {name}: FAIL {e}")) }
    }
    dbg_log(&format!("=== SELFTEST 结束: {}/{} patches OK ===", pass, patches.len()));
}

fn main() {
    eprintln!("[dbg] main: entry");
    dbg_log("main: entry");
    #[cfg(target_os = "windows")]
    unsafe {
        let fg = windows::Win32::UI::WindowsAndMessaging::GetForegroundWindow();
        STARTUP_FOREGROUND.store(fg.0 as isize, std::sync::atomic::Ordering::Relaxed);
        dbg_log(&format!("focus: 启动前前台窗口 HWND={:?}", fg.0));
    }
    tauri::Builder::default()
        .plugin(tauri_plugin_autostart::init(MacosLauncher::LaunchAgent, Some(vec![])))
        .manage(AppState {
            settings: Mutex::new(Settings::default()),
            hit_regions: Mutex::new(vec![]),
        })
        .setup(|app| {
            eprintln!("[dbg] setup: begin (窗口已创建?)");
            dbg_log("setup: begin");
            let handle = app.handle().clone();

            // 加载持久化设置
            let loaded = load_settings(&handle);
            {
                let state = handle.state::<AppState>();
                *state.settings.lock().unwrap() = loaded.clone();
                input::INPUT.paused.store(loaded.paused, Ordering::Relaxed);
                input::INPUT.privacy.store(loaded.privacy_mode, Ordering::Relaxed);
            }
            SETTINGS_READY.store(true, Ordering::Relaxed);

            // 动态创建 main 猫窗口：初始位置直接算成右下角，不再依赖 conf 的 x/y + 事后移动。
            // conf 里已移除 main 窗口定义，避免"先左上角创建再移动"的闪现。
            {
                use tauri::{WebviewUrl, WebviewWindowBuilder};
                let (ix, iy) = initial_bottom_right_logical();
                WebviewWindowBuilder::new(&*app, "main", WebviewUrl::App("index.html".into()))
                    .title("CopyCat")
                    .inner_size(564.0, 480.0)
                    .position(ix, iy)
                    .resizable(false)
                    .decorations(false)
                    .transparent(true)
                    .shadow(false)
                    // 用持久化设置的置顶状态，不能写死 true——
                    // 否则用户关闭置顶后重启，猫仍然置顶（开关显示关闭但实际生效），
                    // 直到再手动开关一次触发 update_settings 才纠正。
                    .always_on_top(loaded.always_on_top)
                    .skip_taskbar(true)
                    .focusable(false)
                    .build()?;
                dbg_log(&format!("main 窗口已动态创建于 ({ix:.1},{iy:.1})"));
            }

            // 诊断探针已移除（scale/品种/双击启动问题均已定位并修复）。
            // 需要排查时设 COPYCAT_DEBUG=1，dbg_log 会写 D:/Cathe/ipc.log。
            dbg_log(&format!("setup: 已加载持久化设置 scale={} breed={}", loaded.scale, loaded.breed));

            // 关键：设置窗口点"关闭"必须 hide 而不是 destroy。
            // Tauri 2 对 CloseRequested 的默认行为是销毁 WebviewWindow，一旦销毁
            // get_webview_window("settings") 永远返回 None，托盘"设置..."再也打不开。
            // 拦截后只隐藏，保留窗口实例供后续 show() 复用。
            if let Some(sw) = app.get_webview_window("settings") {
                let sw_hide = sw.clone();
                let handle_hide = handle.clone();
                sw.on_window_event(move |event| {
                    if let tauri::WindowEvent::CloseRequested { api, .. } = event {
                        api.prevent_close();
                        let _ = sw_hide.hide();
                        // 隐藏后立刻重算猫窗口穿透状态（否则要等下一帧轮询）
                        let _ = crate::update_dynamic_passthrough(&handle_hide);
                        dbg_log("settings: CloseRequested -> hide（保留窗口实例）");
                    }
                });
                dbg_log("settings: 已注册 CloseRequested 拦截");
            }

            // 托盘/右键菜单（结构对齐原版）
            let mk = |id: &str, text: &str| -> Result<tauri::menu::MenuItem<Wry>, tauri::Error> {
                tauri::menu::MenuItem::with_id(app, id, text, true, None::<&str>)
            };
            let switch_menu = tauri::menu::Submenu::with_id(app, "switch", "换班", true)?;
            for (id, name) in [
                ("switch:black", "黑猫"), ("switch:siamese", "暹罗猫"),
                ("switch:huangzongzi", "黄粽子"),
            ] {
                switch_menu.append(&mk(id, name)?)?;
            }

            // 互动动作通过 pet-action 事件交给前端 Canvas 动画引擎处理。
            // 这里只发送动作 ID，不修改猫的品种/外观，也不持久化一次性动作状态。
            let action_menu = tauri::menu::Submenu::with_id(app, "actions", "猫咪互动", true)?;
            for (id, name) in [
                ("action:drink", "喝水"),
                ("action:eat", "吃东西"),
                ("action:roll", "打滚"),
                ("action:cuddle", "撒娇"),
                ("action:nap", "打瞌睡"),
                ("action:stretch", "伸懒腰"),
                ("action:play", "玩毛线球"),
                ("action:idle", "停止互动"),
            ] {
                action_menu.append(&mk(id, name)?)?;
            }

            let tray_menu = tauri::menu::Menu::with_items(app, &[
                &mk("toggle_visible", "显示 / 隐藏桌宠")?,
                &switch_menu,
                &action_menu,
                &mk("settings", "设置...")?,
                &mk("pause_resume", "切换暂停 / 恢复")?,
                &mk("toggle_privacy", "切换隐私模式")?,
                &mk("toggle_click_through", "切换完全穿透")?,
                &mk("reset_position", "重置桌宠位置")?,
                &mk("quit", "退出 CopyCat")?,
            ])?;

            let icon = tauri::image::Image::from_bytes(include_bytes!("../icons/icon.ico"))?;
            app.manage(tray_menu.clone());
            let tray_app = handle.clone();
            let _tray = TrayIconBuilder::with_id("copycat-main")
                .icon(icon)
                .menu(&tray_menu)
                .show_menu_on_left_click(false)
                .on_menu_event(move |app, event| {
                    let state = app.state::<AppState>();
                    let id = event.id.as_ref().to_string();
                    if let Some(breed) = id.strip_prefix("switch:") {
                        let mut s = state.settings.lock().unwrap();
                        s.breed = breed.to_string();
                        let out = s.clone();
                        drop(s);
                        save_settings(app, &out);
                        let _ = app.emit("pet-settings", serde_json::to_value(&out).unwrap_or_default());
                        dbg_log(&format!("menu: 换班 -> {breed}"));
                        return;
                    }
                    if let Some(action) = id.strip_prefix("action:") {
                        let _ = app.emit("pet-action", serde_json::json!({
                            "type": "cat-action",
                            "action": action,
                        }));
                        dbg_log(&format!("menu: 猫咪互动 -> {action}"));
                        return;
                    }
                    match id.as_str() {
                        "quit" => { let _ = quit_app(app.clone()); },
                        "toggle_visible" => {
                            if let Some(w) = app.get_webview_window("main") {
                                let show = w.is_visible().unwrap_or(false);
                                let _ = if show { w.hide() } else { w.show() };
                            }
                        }
                        "settings" => {
                            focus_settings(app);
                        }
                        "pause_resume" => {
                            let mut s = state.settings.lock().unwrap();
                            s.paused = !s.paused;
                            let out = s.clone();
                            drop(s);
                            input::INPUT.paused.store(out.paused, Ordering::Relaxed);
                            save_settings(app, &out);
                            let _ = app.emit("pet-settings", serde_json::to_value(&out).unwrap_or_default());
                        }
                        "toggle_privacy" => {
                            let mut s = state.settings.lock().unwrap();
                            s.privacy_mode = !s.privacy_mode;
                            let out = s.clone();
                            drop(s);
                            input::INPUT.privacy.store(out.privacy_mode, Ordering::Relaxed);
                            save_settings(app, &out);
                            let _ = app.emit("pet-settings", serde_json::to_value(&out).unwrap_or_default());
                        }
                        "toggle_click_through" => {
                            let mut s = state.settings.lock().unwrap();
                            s.click_through = !s.click_through;
                            let out = s.clone();
                            drop(s);
                            // 与设置面板一致：交给动态穿透逻辑统一重算，保持标志同步
                            let _ = crate::update_dynamic_passthrough(app);
                            save_settings(app, &out);
                            let _ = app.emit("pet-settings", serde_json::to_value(&out).unwrap_or_default());
                        }
                        "reset_position" => {
                            let _ = move_main_to_bottom_right(app);
                        }
                        _ => {}
                    }
                    let _ = &tray_app;
                })
                .on_tray_icon_event(|_tray, event| {
                    if let TrayIconEvent::Click { .. } = event { /* 左键行为 */ }
                })
                .build(app)?;

            // 主窗口就绪后：记录 hwnd，启动全局键鼠监听
            let handle2 = handle.clone();
            eprintln!("[dbg] setup: tray ok, scheduling input");
            dbg_log("setup: 启动输入监听线程");
            let hwnd_opt = app.get_webview_window("main")
                .and_then(|w| w.hwnd().ok())
                .map(|h| h.0 as usize);
            dbg_log(&format!("setup: main hwnd = {:?}", hwnd_opt));
            std::thread::spawn(move || {
                if let Some(h) = hwnd_opt { input::set_main_hwnd(h); }
                input::start(handle2.clone());
            });

            // 工作/视频模式：启动全屏检测线程（约 0.9s 轮询，开关关闭或列表空时几乎零开销）
            let fs_handle = handle.clone();
            std::thread::spawn(move || fullscreen_watch_loop(fs_handle));
            dbg_log("setup: 启动全屏检测线程");

            eprintln!("[dbg] setup: end");
            dbg_log("setup: end (含托盘+输入监听)");

            // 恢复启动前的前台窗口焦点（focusable:false 窗口不激活，需把焦点还回去，
            // 否则刚启动时焦点悬空，全局键盘钩子收不到按键）
            #[cfg(target_os = "windows")]
            unsafe {
                use windows::Win32::UI::WindowsAndMessaging::SetForegroundWindow;
                let h = STARTUP_FOREGROUND.load(std::sync::atomic::Ordering::Relaxed);
                if h != 0 {
                    let hwnd = windows::Win32::Foundation::HWND(h as *mut _);
                    let ok = SetForegroundWindow(hwnd);
                    dbg_log(&format!("focus: 恢复前台窗口结果={:?}", ok));
                }
            }
            if std::env::var("COPYCAT_SELFTEST").as_deref() == Ok("1") {
                self_test(&handle);
            }
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            get_state,
            get_settings_state,
            set_hit_regions,
            update_settings,
            request_permission,
            open_privacy_settings,
            begin_drag,
            reset_window_bounds,
            reset_position,
            diag_note,
            pet_hidden,
            set_pet_hidden,
            set_autostart,
            autostart_enabled,
            open_link,
            reveal_download,
            show_pet_menu,
            quit_app,
            check_update,
            download_update,
            cancel_update,
            list_running_apps,
            pick_fullscreen_app,
        ])
        .run(tauri::generate_context!())
        .expect("CopyCat could not start");
}
