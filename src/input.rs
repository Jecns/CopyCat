// 全局键鼠监听（Windows Low-Level Hooks）+ 60fps pet-input 事件推送
// 对应原版后端的键鼠同步核心：keys/buttons/pulses/cursor/capsLock
// 事件码与前端 KeyboardEvent.code / 原版 payload 结构 1:1 对齐

#![cfg(windows)]

use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, AtomicI64, AtomicU64, Ordering};
use std::sync::Mutex;
use std::time::{SystemTime, UNIX_EPOCH};

use once_cell::sync::Lazy;
use serde_json::json;
use tauri::{AppHandle, Emitter};
use windows::Win32::Foundation::{LPARAM, LRESULT, WPARAM};
use windows::Win32::UI::Input::KeyboardAndMouse::GetAsyncKeyState;
use windows::Win32::UI::WindowsAndMessaging::{
    CallNextHookEx, GetWindowRect, GetMessageW, SetWindowsHookExW, UnhookWindowsHookEx,
    KBDLLHOOKSTRUCT, MSLLHOOKSTRUCT, WH_KEYBOARD_LL, WH_MOUSE_LL,
};
use windows::Win32::UI::WindowsAndMessaging::{WM_KEYDOWN, WM_KEYUP, WM_SYSKEYDOWN, WM_SYSKEYUP};
use windows::Win32::UI::WindowsAndMessaging::{WM_LBUTTONDOWN, WM_LBUTTONUP};
use windows::Win32::UI::WindowsAndMessaging::{WM_RBUTTONDOWN, WM_RBUTTONUP};
use windows::Win32::UI::WindowsAndMessaging::{WM_MBUTTONDOWN, WM_MBUTTONUP};
use windows::Win32::UI::WindowsAndMessaging::{WM_XBUTTONDOWN, WM_XBUTTONUP, WM_MOUSEWHEEL, WM_MOUSEMOVE};

pub struct SharedInput {
    pub keys: Mutex<Vec<String>>,
    pub buttons: Mutex<Vec<String>>,
    pub pulses: Mutex<Vec<(i64, String, u64)>>,
    pub cursor_px: Mutex<(i32, i32)>,
    pub caps: AtomicBool,
    pub paused: AtomicBool,
    pub privacy: AtomicBool,
    /// 最近一次「键盘」按键的时间戳（毫秒），用于隐私模式下计算 typingActive。
    /// 只记录时间、不记录键码，因此不泄露按键内容。
    pub last_key_ms: AtomicU64,
    /// 最近一次「鼠标」点击的时间戳（毫秒），用于隐私模式下计算 mouseActive。
    /// 只记录时间、不含键位信息，让隐私模式下猫爪仍能抓鼠标。
    pub last_mouse_ms: AtomicU64,
    pub seq: AtomicI64,
    pub pulse_id: AtomicI64,
}

/// 拖动进行中的标志：拖动线程写，60fps 推送线程读（拖动中不切穿透、不重复抢窗口锁）
pub static DRAG_ACTIVE: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

pub static INPUT: Lazy<SharedInput> = Lazy::new(|| SharedInput {
    keys: Mutex::new(vec![]),
    buttons: Mutex::new(vec![]),
    pulses: Mutex::new(vec![]),
    cursor_px: Mutex::new((345, 135)),
    caps: AtomicBool::new(false),
    paused: AtomicBool::new(false),
    privacy: AtomicBool::new(false),
    last_key_ms: AtomicU64::new(0),
    last_mouse_ms: AtomicU64::new(0),
    seq: AtomicI64::new(0),
    pulse_id: AtomicI64::new(0),
});

static MAIN_HWND: Lazy<Mutex<usize>> = Lazy::new(|| Mutex::new(0));

/// 每个键「最后一次按下」的时间戳。低级钩子偶尔会丢 keyup（截图工具、输入法注入、
/// 全屏切换等），一旦丢失，keys 里就会永久卡住一个键——表现为猫的爪子一直按在
/// 某个键上（常见是 ESC）不动。这里做超时自愈：超过 KEY_STALE_MS 没刷新的键直接丢弃。
///
/// 为什么不会误伤长按：键盘按住时系统会持续产生重复 keydown（默认延迟 500ms、
/// 之后约 31 次/秒；即使把「重复延迟」调到最大的 1s、「重复速度」调到最慢，
/// 两次重复之间的间隔也不超过约 1s），时间戳会不断刷新。
/// 阈值取 2000ms，是上述最坏间隔的 2 倍余量；同时把「卡住不放」的最长可见时间
/// 从原来的 6s 压到 2s。
static KEY_SEEN: Lazy<Mutex<HashMap<String, u64>>> = Lazy::new(|| Mutex::new(HashMap::new()));
const KEY_STALE_MS: u64 = 2000;

/// 按键 -> (物理 vkCode, 是否已被系统确认按下)。
///
/// 第二道兜底，比时间戳更准：直接问系统「这个键现在到底按没按」。
/// 只要 keyup 丢了，下一帧（16ms 内）就能发现硬件已松开并立刻清掉，
/// 而不是让猫爪在键上按满 2 秒。
///
/// `confirmed_down` 这个标记是关键的保险：只有先亲眼见过该键**确实是按下**的，
/// 才采信后来的「已松开」。万一 GetAsyncKeyState 在某些环境下恒返回 0，
/// 我们就永远不会误判——宁可退回 2 秒超时，也绝不能把用户的按键全清空
/// （那样打字动画会彻底失效）。
static KEY_VK: Lazy<Mutex<HashMap<String, (u32, bool)>>> = Lazy::new(|| Mutex::new(HashMap::new()));

/// 鼠标按键对应的物理 vk（GetAsyncKeyState 用这些值判断真实按下状态）
fn mouse_vk(code: &str) -> Option<u32> {
    match code {
        "MouseLeft" => Some(0x01),
        "MouseRight" => Some(0x02),
        "MouseMiddle" => Some(0x04),
        "MouseBack" => Some(0x05),
        "MouseForward" => Some(0x06),
        _ => None,
    }
}

pub fn set_main_hwnd(h: usize) {
    *MAIN_HWND.lock().unwrap() = h;
}

pub fn main_hwnd() -> usize {
    *MAIN_HWND.lock().unwrap()
}

fn now_ms() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_millis() as u64).unwrap_or(0)
}

/// 扫描码 -> KeyboardEvent.code（US 布局，IME 把 vkCode 换成 VK_PROCESSKEY 时的兜底）
fn scan_to_code(scan: u32, extended: bool) -> Option<String> {
    if extended {
        return match scan {
            0x47 => Some("Home".into()),
            0x48 => Some("ArrowUp".into()),
            0x49 => Some("PageUp".into()),
            0x4B => Some("ArrowLeft".into()),
            0x4D => Some("ArrowRight".into()),
            0x4F => Some("End".into()),
            0x50 => Some("ArrowDown".into()),
            0x51 => Some("PageDown".into()),
            0x52 => Some("Insert".into()),
            0x53 => Some("Delete".into()),
            0x1D => Some("ControlRight".into()),
            0x38 => Some("AltRight".into()),
            _ => None,
        };
    }
    Some(match scan {
        0x01 => "Escape", 0x02 => "Digit1", 0x03 => "Digit2", 0x04 => "Digit3",
        0x05 => "Digit4", 0x06 => "Digit5", 0x07 => "Digit6", 0x08 => "Digit7",
        0x09 => "Digit8", 0x0A => "Digit9", 0x0B => "Digit0", 0x0C => "Minus",
        0x0D => "Equal", 0x0E => "Backspace", 0x0F => "Tab",
        0x10 => "KeyQ", 0x11 => "KeyW", 0x12 => "KeyE", 0x13 => "KeyR",
        0x14 => "KeyT", 0x15 => "KeyY", 0x16 => "KeyU", 0x17 => "KeyI",
        0x18 => "KeyO", 0x19 => "KeyP", 0x1A => "BracketLeft", 0x1B => "BracketRight",
        0x1C => "Enter", 0x1D => "ControlLeft",
        0x1E => "KeyA", 0x1F => "KeyS", 0x20 => "KeyD", 0x21 => "KeyF",
        0x22 => "KeyG", 0x23 => "KeyH", 0x24 => "KeyJ", 0x25 => "KeyK",
        0x26 => "KeyL", 0x27 => "Semicolon", 0x28 => "Quote", 0x29 => "Backquote",
        0x2A => "ShiftLeft", 0x2B => "Backslash",
        0x2C => "KeyZ", 0x2D => "KeyX", 0x2E => "KeyC", 0x2F => "KeyV",
        0x30 => "KeyB", 0x31 => "KeyN", 0x32 => "KeyM", 0x33 => "Comma",
        0x34 => "Period", 0x35 => "Slash", 0x36 => "ShiftRight",
        0x39 => "Space", 0x3A => "CapsLock",
        _ => return None,
    }.to_string())
}

fn vk_code(vk: u32) -> Option<String> {
    let s = match vk {
        0x08 => "Backspace",
        0x09 => "Tab",
        0x0D => "Enter",
        0x13 => "Pause",
        0x14 => "CapsLock",
        0x1B => "Escape",
        0x20 => "Space",
        0x21 => "PageUp",
        0x22 => "PageDown",
        0x23 => "End",
        0x24 => "Home",
        0x25 => "ArrowLeft",
        0x26 => "ArrowUp",
        0x27 => "ArrowRight",
        0x28 => "ArrowDown",
        0x2C => "PrintScreen",
        0x2D => "Insert",
        0x2E => "Delete",
        0x5B => "MetaLeft",
        0x5C => "MetaRight",
        0x6A => "NumpadMultiply",
        0x6B => "NumpadAdd",
        0x6D => "NumpadSubtract",
        0x6E => "NumpadDecimal",
        0x6F => "NumpadDivide",
        0x90 => "NumLock",
        0x91 => "ScrollLock",
        0xA0 => "ShiftLeft",
        0xA1 => "ShiftRight",
        0xA2 => "ControlLeft",
        0xA3 => "ControlRight",
        0xA4 => "AltLeft",
        0xA5 => "AltRight",
        0xBA => "Semicolon",
        0xBB => "Equal",
        0xBC => "Comma",
        0xBD => "Minus",
        0xBE => "Period",
        0xBF => "Slash",
        0xC0 => "Backquote",
        0xDB => "BracketLeft",
        0xDC => "Backslash",
        0xDD => "BracketRight",
        0xDE => "Quote",
        0x30..=0x39 => {
            return Some(format!("Digit{}", vk - 0x30));
        }
        0x41..=0x5A => {
            return Some(format!("Key{}", (b'A' as u32 + (vk - 0x41)) as u8 as char));
        }
        0x60..=0x69 => {
            return Some(format!("Numpad{}", vk - 0x60));
        }
        0x70..=0x7B => {
            return Some(format!("F{}", vk - 0x6F));
        }
        _ => return None,
    };
    Some(s.to_string())
}

fn add_pulse(code: &str) {
    let id = INPUT.pulse_id.fetch_add(1, Ordering::Relaxed) + 1;
    INPUT.pulses.lock().unwrap().push((id, code.to_string(), now_ms()));
    if INPUT.pulses.lock().unwrap().len() > 96 {
        INPUT.pulses.lock().unwrap().drain(..48);
    }
}

fn push_key(code: String, vk: Option<u32>) -> bool {
    // 只有「这个键此前不在按下集合里」才算一次新按下；系统连发重复 keydown 不算。
    let fresh = {
        let mut keys = INPUT.keys.lock().unwrap();
        if keys.contains(&code) {
            false
        } else {
            add_pulse(&code);
            keys.push(code.clone());
            true
        }
    };
    // 物理 vk 只在「新按下」时写入并重置确认标记；
    // 重复 keydown 不能重置，否则松开时会因为标记被清成 false 而漏判。
    if fresh {
        match vk {
            // 0 和 0xE5(VK_PROCESSKEY) 不是真实物理键，查不到硬件状态，只能靠超时兜底
            Some(v) if v != 0 && v != 0xE5 => {
                KEY_VK.lock().unwrap().insert(code.clone(), (v, false));
            }
            _ => {
                KEY_VK.lock().unwrap().remove(&code);
            }
        }
    }
    // 记录/刷新「这个键最后一次按下」的时间，作为最后一道兜底。
    // 锁不嵌套（keys 先释放再锁其它），与 keyup 路径顺序一致，不会死锁。
    KEY_SEEN.lock().unwrap().insert(code, now_ms());
    fresh
}

/// 鼠标按键：键码 + 对应物理 vk 一起登记
fn push_mouse(code: &str) {
    push_key(code.to_string(), mouse_vk(code));
}

/// 统一的「松开」处理：三张表（keys / KEY_SEEN / KEY_VK）一起清，避免漏清导致粘连
fn release_key(code: &str) {
    INPUT.keys.lock().unwrap().retain(|k| k != code);
    KEY_SEEN.lock().unwrap().remove(code);
    KEY_VK.lock().unwrap().remove(code);
}

/// 物理按键轮询：每帧用 GetAsyncKeyState 直接读系统异步键表。
///
/// 为什么必须要有第二条通道：2026-12-03 实测日志证明，系统里其它进程的键盘
/// 钩子排在我们前面时，可以**按前台窗口选择性吞键**——设置窗口当前台的那
/// 8 秒里，我们的 keyboard_proc 一次都没被调用（mouse_proc 正常，钩子线程
/// 消息循环也正常），重装钩子两次都无效；切回猫窗口前台后事件立刻恢复。
/// 低级钩子链是用户态的、按安装顺序逆序回调，我们对「谁排前面」毫无控制权。
///
/// 而 GetAsyncKeyState 读的异步键表由系统在**派发钩子链之前**更新，
/// 任何用户态钩子都改不了它——这是文档级别的旁路，钩子吞键拿它没办法。
///
/// 与既有自愈逻辑的配合（顺序敏感，必须在粘连清理**之前**调用）：
/// - 按下 → push_key：fresh 才算新键（不产生重复脉冲），同时刷新 KEY_SEEN，
///   防止钩子死了没有重复 keydown 时长按被 2s 超时误清；
/// - 松开 → 下一帧轮询不再按下，已有的 confirmed_down 硬件真相路径会把键清掉。
///
/// 跳过鼠标 vk（0x01-0x06，鼠标钩子独立存活且实测健康）与 VK_PROCESSKEY /
/// VK_PACKET（无物理状态）。
fn poll_physical_keys() -> u32 {
    let mut down = 0u32;
    for vk in 0x08u32..=0xFE {
        if vk == 0xE5 || vk == 0xE7 {
            continue;
        }
        // 先查键名表再调系统调用：全段 247 个 vk 里只有 ~102 个是认识的键，
        // 不认识的（保留值/浏览器键/未映射）直接跳过，省掉一半以上的系统调用。
        let Some(code) = vk_code(vk) else { continue };
        let is_down = unsafe { GetAsyncKeyState(vk as i32) as u16 & 0x8000 } != 0;
        if !is_down {
            continue;
        }
        down += 1;
        let fresh = push_key(code.clone(), Some(vk));
        if fresh {
            // 轮询补采到「钩子没送来」的按键：记录前台窗口，一锤定音地留下
            // 「吞键跟前台窗口相关」的证据链。
            let hook_gap = now_ms().saturating_sub(kb_last_ms());
            if kb_total() == 0 || hook_gap > 300 {
                crate::dbg_log(&format!(
                    "poll: 钩子未见 {} (vk=0x{:x})，已补采 fg={}",
                    code,
                    vk,
                    foreground_desc()
                ));
            }
            // 与 keyboard_proc 的 keydown 路径对齐：标记「最近有键盘活动」。
            // 只记时间不记键码，隐私模式语义不变。
            INPUT.last_key_ms.store(now_ms(), Ordering::Relaxed);
        }
    }
    down
}

static KB_COUNT: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);

/// 键盘钩子「累计触发次数」与「最后一次触发时间」。
///
/// 用途：钩子是系统级回调，一旦被 Windows 静默摘掉（低级钩子回调超时会被系统
/// 直接移除，且不报错），进程再也收不到任何按键，但鼠标钩子独立存活 ——
/// 表现就是「鼠标有反应、键盘没反应」。这两个计数器让这条故障可观测，
/// 并支撑 `reinstall_hooks()` 的自愈判断。
static KB_TOTAL: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
static KB_LAST_MS: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
/// 鼠标钩子累计触发次数（只计数，不写日志，避免高频刷盘）
static MS_TOTAL: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
/// 钩子线程 ID，用于 PostThreadMessage 触发重装
static HOOK_TID: Lazy<Mutex<u32>> = Lazy::new(|| Mutex::new(0));

pub fn kb_total() -> u64 { KB_TOTAL.load(Ordering::Relaxed) }
pub fn ms_total() -> u64 { MS_TOTAL.load(Ordering::Relaxed) }
pub fn kb_last_ms() -> u64 { KB_LAST_MS.load(Ordering::Relaxed) }

/// 当前前台窗口的可读描述（类名 + 标题片段），用于判断「焦点是否悬空/落在谁身上」。
pub fn foreground_desc() -> String {
    unsafe {
        use windows::Win32::UI::WindowsAndMessaging::{
            GetClassNameW, GetForegroundWindow, GetWindowTextW,
        };
        let h = GetForegroundWindow();
        if h.0.is_null() {
            return "<NULL 焦点悬空>".to_string();
        }
        let mut cls = [0u16; 128];
        let n = GetClassNameW(h, &mut cls);
        let mut txt = [0u16; 128];
        let m = GetWindowTextW(h, &mut txt);
        let c = String::from_utf16_lossy(&cls[..n.max(0) as usize]);
        let t = String::from_utf16_lossy(&txt[..m.max(0) as usize]);
        let t: String = t.chars().take(24).collect();
        format!("{c}|{t}")
    }
}

/// 请求钩子线程重装两个低级钩子。
///
/// 可以从任意线程调用：实际重装动作通过 `PostThreadMessageW` 投递到钩子线程，
/// 因为 `SetWindowsHookEx` 装上的低级钩子，回调只会派发到**安装线程的消息队列**；
/// 在别的线程（比如 60fps 线程）里重装，钩子会装成功但永远收不到事件。
pub fn reinstall_hooks() {
    let tid = *HOOK_TID.lock().unwrap();
    if tid == 0 {
        crate::dbg_log("hook: 重装请求被忽略（钩子线程尚未就绪）");
        return;
    }
    unsafe {
        use windows::Win32::UI::WindowsAndMessaging::PostThreadMessageW;
        if PostThreadMessageW(tid, WM_REHOOK, WPARAM(0), LPARAM(0)).is_ok() {
            crate::dbg_log(&format!(
                "hook: 已请求重装（线程 {tid}，此前 kb_total={}）",
                kb_total()
            ));
        } else {
            crate::dbg_log(&format!("hook: 重装请求投递失败（线程 {tid} 可能已退出）"));
        }
    }
}

/// 钩子线程自定义消息：重装钩子
const WM_REHOOK: u32 = 0x8000 + 0x0C1; // WM_APP + 193

unsafe extern "system" fn keyboard_proc(code: i32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    let cnt = KB_COUNT.fetch_add(1, Ordering::Relaxed);
    let n = KB_TOTAL.fetch_add(1, Ordering::Relaxed) + 1;
    KB_LAST_MS.store(now_ms(), Ordering::Relaxed);
    if cnt == 0 {
        let st0 = &*(lparam.0 as *const KBDLLHOOKSTRUCT);
        crate::dbg_log(&format!("keyboard_proc 首次触发: code={} msg={} vkCode=0x{:x} scan=0x{:x} flags=0x{:x}",
            code, wparam.0, st0.vkCode, st0.scanCode, st0.flags.0));
    } else if n % 60 == 0 {
        // 探针：每 60 个键记一行，证明「钩子仍活着、按键确实进来了」
        let st1 = &*(lparam.0 as *const KBDLLHOOKSTRUCT);
        crate::dbg_log(&format!(
            "kb_probe: total={n} vk=0x{:x} msg={} keys={:?}",
            st1.vkCode, wparam.0, INPUT.keys.lock().unwrap()
        ));
    }
    if code == 0 {
        let st = &*(lparam.0 as *const KBDLLHOOKSTRUCT);
        let msg = wparam.0 as u32;
        // 低级键盘钩子的 wParam 只可能是这四种。显式判断 up，
        // 而不是「非 down 即 up」——否则任何未知消息都会被当成抬起，误删按键状态。
        let down = msg == WM_KEYDOWN || msg == WM_SYSKEYDOWN;
        let up = msg == WM_KEYUP || msg == WM_SYSKEYUP;
        let c = vk_code(st.vkCode)
            .or_else(|| scan_to_code(st.scanCode, st.flags.0 & 0x01 != 0));
        if let Some(c) = c {
            if down {
                // 只记录「有键盘活动」这一事实的时间戳，不记录键码。
                // 隐私模式下 build_frame 会据此计算 typingActive，让前端显示双爪轻拍动画。
                INPUT.last_key_ms.store(now_ms(), Ordering::Relaxed);
                if st.vkCode == 0x14 {
                    let cur = INPUT.caps.load(Ordering::Relaxed);
                    INPUT.caps.store(!cur, Ordering::Relaxed);
                }
                push_key(c, Some(st.vkCode));
            } else if up {
                release_key(&c);
            }
        }
    }
    CallNextHookEx(None, code, wparam, lparam)
}

unsafe extern "system" fn mouse_proc(code: i32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    MS_TOTAL.fetch_add(1, Ordering::Relaxed);
    if code == 0 {
        let st = &*(lparam.0 as *const MSLLHOOKSTRUCT);
        let msg = wparam.0 as u32;
        match msg {
            WM_MOUSEMOVE => {
                *INPUT.cursor_px.lock().unwrap() = (st.pt.x, st.pt.y);
            }
            WM_LBUTTONDOWN => { INPUT.last_mouse_ms.store(now_ms(), Ordering::Relaxed); push_mouse("MouseLeft") },
            WM_LBUTTONUP => release_key("MouseLeft"),
            WM_RBUTTONDOWN => { INPUT.last_mouse_ms.store(now_ms(), Ordering::Relaxed); push_mouse("MouseRight") },
            WM_RBUTTONUP => release_key("MouseRight"),
            WM_MBUTTONDOWN => { INPUT.last_mouse_ms.store(now_ms(), Ordering::Relaxed); push_mouse("MouseMiddle") },
            WM_MBUTTONUP => release_key("MouseMiddle"),
            WM_XBUTTONDOWN => {
                INPUT.last_mouse_ms.store(now_ms(), Ordering::Relaxed);
                let b = (st.mouseData >> 16) as u16;
                let c = if b == 2 { "MouseForward" } else { "MouseBack" };
                push_mouse(c);
            }
            WM_XBUTTONUP => {
                let b = (st.mouseData >> 16) as u16;
                let c = if b == 2 { "MouseForward" } else { "MouseBack" };
                release_key(c);
            }
            WM_MOUSEWHEEL => {
                INPUT.last_mouse_ms.store(now_ms(), Ordering::Relaxed);
                let d = (st.mouseData >> 16) as i16;
                add_pulse(if d > 0 { "WheelUp" } else { "WheelDown" });
            }
            _ => {}
        }
        // 同步 buttons 视图（前端期望 buttons 数组）。
        // 性能：仅在按键类事件（按下/抬起）后重建——WM_MOUSEMOVE 是最高频事件，
        // 之前的实现每次移动都做两次锁 + Vec 重建 + 排序，纯浪费。
        if matches!(msg,
            WM_LBUTTONDOWN | WM_LBUTTONUP | WM_RBUTTONDOWN | WM_RBUTTONUP
            | WM_MBUTTONDOWN | WM_MBUTTONUP | WM_XBUTTONDOWN | WM_XBUTTONUP)
        {
            let keys = INPUT.keys.lock().unwrap();
            let mut btns: Vec<String> = keys.iter().filter(|k| k.starts_with("Mouse")).cloned().collect();
            drop(keys);
            btns.sort();
            *INPUT.buttons.lock().unwrap() = btns;
        }
    }
    CallNextHookEx(None, code, wparam, lparam)
}

unsafe fn window_rect_px(hwnd: usize) -> Option<(i32, i32, i32, i32)> {
    if hwnd == 0 { return None; }
    let mut r = Default::default();
    if GetWindowRect(windows::Win32::Foundation::HWND(hwnd as *mut _), &mut r).is_ok() {
        Some((r.left, r.top, r.right - r.left, r.bottom - r.top))
    } else { None }
}

pub fn build_frame() -> serde_json::Value {
    let now = now_ms();
    let blocked = INPUT.paused.load(Ordering::Relaxed) || INPUT.privacy.load(Ordering::Relaxed);

    let mut pulses = INPUT.pulses.lock().unwrap().clone();
    pulses.retain(|(_, _, at)| now.saturating_sub(*at) < 1500);
    *INPUT.pulses.lock().unwrap() = pulses.clone();
    let pulses: Vec<_> = pulses.into_iter().take(48).collect();

    // 物理按键轮询（钩子被吞时的独立通道）。必须放在粘连清理之前：
    // 轮询每帧刷新 KEY_SEEN 时间戳，钩子失效（没有重复 keydown）时
    // 长按的键才不会被 2s 超时误清。
    let phys_down = poll_physical_keys();

    // 粘连键自愈（两级）：
    //   1) 硬件真相：问系统这个键现在到底按没按。keyup 一旦丢失，
    //      下一帧（≈16ms）就能发现并清掉，用户几乎看不到手停在键上。
    //      必须先见过「按下」才采信「松开」（confirmed_down），防止该 API
    //      异常时把正常按键全清空。
    //   2) 时间兜底：给拿不到物理 vk 的键（IME 的 VK_PROCESSKEY）保底。
    //      鼠标按键不参与时间兜底——按住鼠标拖拽几秒是常态。
    {
        let now2 = now_ms();
        let snapshot = INPUT.keys.lock().unwrap().clone();
        let mut stale: Vec<String> = Vec::new();
        for k in snapshot.iter() {
            let is_mouse = k.starts_with("Mouse");
            // 1) 硬件状态
            let mut released = false;
            if let Some((vk, confirmed)) = KEY_VK.lock().unwrap().get_mut(k) {
                let down_now = unsafe { GetAsyncKeyState(*vk as i32) as u16 & 0x8000 } != 0;
                if down_now {
                    *confirmed = true;
                } else if *confirmed {
                    released = true;
                }
            }
            // 2) 时间兜底（仅键盘）
            let too_old = !is_mouse && {
                let ts = KEY_SEEN.lock().unwrap().get(k).copied();
                ts.map(|t| now2.saturating_sub(t) > KEY_STALE_MS).unwrap_or(true)
            };
            if released || too_old {
                stale.push(k.clone());
            }
        }
        if !stale.is_empty() {
            {
                let mut keys = INPUT.keys.lock().unwrap();
                keys.retain(|k| !stale.contains(k));
            }
            {
                let mut seen = KEY_SEEN.lock().unwrap();
                let mut vk_map = KEY_VK.lock().unwrap();
                for k in &stale {
                    seen.remove(k);
                    vk_map.remove(k);
                }
            }
            crate::dbg_log(&format!("input: 清理粘连键 {:?}", stale));
        }
    }

    let keys = INPUT.keys.lock().unwrap().clone();
    let buttons = INPUT.buttons.lock().unwrap().clone();

    // 心跳（约每 2 秒一行）：这条日志是排查「键盘失灵」的分水岭。
    //   kb_total 在增长 → 钩子活着、按键进了 Rust，问题在前端渲染/门控；
    //   kb_total 不动而 ms_total 在涨 → 键盘钩子被系统摘掉了（鼠标钩子独立存活），
    //   正是「鼠标有反应、键盘没反应」的特征，需要 reinstall_hooks() 自愈。
    {
        static HB: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);
        if HB.fetch_add(1, Ordering::Relaxed) % 120 == 0 {
            crate::dbg_log(&format!(
                "hb: kb_total={} ms_total={} phys={} keys={:?} paused={} privacy={} fg={}",
                kb_total(),
                ms_total(),
                phys_down,
                keys,
                INPUT.paused.load(Ordering::Relaxed),
                INPUT.privacy.load(Ordering::Relaxed),
                foreground_desc()
            ));
        }
    }

    // 屏幕坐标 -> 猫画布坐标（564x480）
    let (mx, my) = *INPUT.cursor_px.lock().unwrap();
    let (cx, cy) = unsafe { window_rect_px(*MAIN_HWND.lock().unwrap()) }
        .map(|(wx, wy, ww, wh)| {
            if ww > 0 && wh > 0 {
                ((mx - wx) as f64 * 564.0 / ww as f64, (my - wy) as f64 * 480.0 / wh as f64)
            } else { (345.0, 135.0) }
        })
        .unwrap_or((345.0, 135.0));

    json!({
        "capsLock": !blocked && INPUT.caps.load(Ordering::Relaxed),
        "seq": INPUT.seq.fetch_add(1, Ordering::Relaxed) + 1,
        "keys": if blocked { vec![] } else { keys },
        "buttons": if blocked { vec![] } else { buttons },
        "cursor": { "x": cx, "y": cy },
        "pulses": if blocked { vec![] } else {
            pulses.iter().map(|(id, code, at)| json!({"id": id, "code": code, "atMs": at})).collect::<Vec<_>>()
        },
        "privacy": INPUT.privacy.load(Ordering::Relaxed),
        // 仅表示「最近有键盘活动」，不含任何键码，隐私模式下前端据此显示匿名双爪轻拍。
        // paused 时不报活跃（休息状态）；隐私模式本身不影响该值。
        "typingActive": !INPUT.paused.load(Ordering::Relaxed)
            && now.saturating_sub(INPUT.last_key_ms.load(Ordering::Relaxed)) < 700,
        // 匿名鼠标活动信号：只含时间戳、不含按键名/位置，不受 privacy 影响。
        // 前端据此在隐私模式下仍能让猫爪去抓鼠标（打字爪与鼠标爪分工）。
        "mouseActive": !INPUT.paused.load(Ordering::Relaxed)
            && now.saturating_sub(INPUT.last_mouse_ms.load(Ordering::Relaxed)) < 700,
        "systemPrivacy": false,
        "paused": INPUT.paused.load(Ordering::Relaxed),
        "permissions": {
            "inputMonitoring": true,
            "accessibility": true,
            "supported": true,
            "listenerRunning": true,
            "message": serde_json::Value::Null,
        },
    })
}

/// 安装钩子 + 60fps 推送循环（在线程里调用）
pub fn start(app: AppHandle) {
    std::thread::spawn(move || unsafe {
        crate::dbg_log("input: 线程启动");

        // 60fps 推送线程（独立于钩子，钩子失败也能推 cursor）
        {
            let app2 = app.clone();
            std::thread::spawn(move || loop {
                std::thread::sleep(std::time::Duration::from_millis(16));
                let frame = build_frame();
                static FIRST: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(true);
                if FIRST.swap(false, std::sync::atomic::Ordering::Relaxed) {
                    crate::dbg_log("emit: pet-input 60fps 推送已启动");
                }
                static CNT: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);
                if DRAG_ACTIVE.load(std::sync::atomic::Ordering::Relaxed) {
                    let n = CNT.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
                    if n % 30 == 0 { crate::dbg_log(&format!("emit: 拖动中仍推送 pet-input #{n}")); }
                }
                // 动态穿透：每 3 帧判断一次鼠标是否在猫身，不在则让点击落到下层窗口。
                // 拖动中不切换（避免拖动线程与穿透状态打架）。
                static PT: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);
                if !DRAG_ACTIVE.load(std::sync::atomic::Ordering::Relaxed)
                    && PT.fetch_add(1, std::sync::atomic::Ordering::Relaxed) % 3 == 0 {
                    let _ = crate::update_dynamic_passthrough(&app2);
                }
                let _ = app2.emit("pet-input", frame);
            });
        }

        let mut hook_kb = SetWindowsHookExW(WH_KEYBOARD_LL, Some(keyboard_proc), None, 0)
            .map_err(|e| crate::dbg_log(&format!("input: 键盘钩子安装失败: {e}")))
            .ok();
        let mut hook_ms = SetWindowsHookExW(WH_MOUSE_LL, Some(mouse_proc), None, 0)
            .map_err(|e| crate::dbg_log(&format!("input: 鼠标钩子安装失败: {e}")))
            .ok();
        {
            use windows::Win32::System::Threading::GetCurrentThreadId;
            *HOOK_TID.lock().unwrap() = GetCurrentThreadId();
        }
        crate::dbg_log(&format!(
            "input: 键盘钩子={} 鼠标钩子={} tid={}",
            hook_kb.is_some(),
            hook_ms.is_some(),
            *HOOK_TID.lock().unwrap()
        ));

        // 消息循环（钩子必需）。
        // 低级钩子的回调只会派发到「安装它的线程」的消息队列，所以重装也必须
        // 在这个线程里做——因此循环里处理 WM_REHOOK（由 reinstall_hooks() 投递）。
        let mut msg = Default::default();
        while GetMessageW(&mut msg, None, 0, 0).as_bool() {
            if msg.message == WM_REHOOK {
                if let Some(h) = hook_kb.take() { let _ = UnhookWindowsHookEx(h); }
                if let Some(h) = hook_ms.take() { let _ = UnhookWindowsHookEx(h); }
                hook_kb = SetWindowsHookExW(WH_KEYBOARD_LL, Some(keyboard_proc), None, 0).ok();
                hook_ms = SetWindowsHookExW(WH_MOUSE_LL, Some(mouse_proc), None, 0).ok();
                crate::dbg_log(&format!(
                    "hook: 已重装 键盘={} 鼠标={} kb_total={}",
                    hook_kb.is_some(),
                    hook_ms.is_some(),
                    kb_total()
                ));
            }
        }
        if let Some(h) = hook_kb { let _ = UnhookWindowsHookEx(h); }
        if let Some(h) = hook_ms { let _ = UnhookWindowsHookEx(h); }
    });
}
