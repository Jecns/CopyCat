// CopyCat —— Settings 数据结构与持久化
// 依据 exe 中提取的 "struct SettingsPatch with 22 elements" 与序列化字段字符串还原
// 字段顺序来自二进制中的序列化名称序列，类型为依据语义推断，需实机校准

use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase", default)]
pub struct Settings {
    pub language: String,              // "auto" | "zh" | "en" ...
    pub keyboard_layout: String,       // "us" | "de"
    pub breed: String,                 // "black" | "siamese" | "huangzongzi" | 新增品种
    pub handover_animation: bool,
    pub duel_voice: bool,
    pub keyboard_sound: bool,
    pub mouse_sound: bool,
    pub keyboard_tone: String,         // "mahjong" | "mx-clear" | "mx-blue"
    pub mouse_tone: String,            // "crisp" | "g502"
    pub keyboard_volume: u8,           // 0-100
    pub mouse_volume: u8,              // 0-100
    pub scale: f64,                    // 0.4 - 1.4
    pub show_key_labels: bool,
    pub show_key_bubbles: bool,
    pub privacy_mode: bool,
    pub paused: bool,
    pub click_through: bool,
    pub always_on_top: bool,
    pub show_on_all_spaces: bool,
    pub reduced_motion: bool,
    pub hide_in_fullscreen: bool,
    /// 全屏目标应用列表。前端存 {id,name,dir} 对象，旧版存字符串路径，
    /// 用 Value 兼容两种格式，避免反序列化失败。
    pub fullscreen_targets: Vec<serde_json::Value>,
    // 第 22 个字段未在字符串序列中直接出现，可能是内部版本/保留字段
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            language: "auto".into(),
            keyboard_layout: "us".into(),
            breed: "black".into(),
            handover_animation: true,
            duel_voice: true,
            keyboard_sound: false,
            mouse_sound: false,
            keyboard_tone: "mx-blue".into(),
            mouse_tone: "crisp".into(),
            keyboard_volume: 100,
            mouse_volume: 100,
            scale: 1.0,
            show_key_labels: true,
            show_key_bubbles: true,
            privacy_mode: false,
            paused: false,
            click_through: false,
            always_on_top: true,
            show_on_all_spaces: true,
            reduced_motion: false,
            hide_in_fullscreen: true,
            fullscreen_targets: vec![],
        }
    }
}

// 对应 SettingsPatch with 22 elements —— 除 fullscreenTargets 外均为 Option
#[derive(Debug, Clone, Default, Deserialize)]
#[serde(rename_all = "camelCase")]
#[derive(serde::Serialize)]
pub struct SettingsPatch {
    pub language: Option<String>,
    pub keyboard_layout: Option<String>,
    pub breed: Option<String>,
    pub handover_animation: Option<bool>,
    pub duel_voice: Option<bool>,
    pub keyboard_sound: Option<bool>,
    pub mouse_sound: Option<bool>,
    pub keyboard_tone: Option<String>,
    pub mouse_tone: Option<String>,
    pub keyboard_volume: Option<u8>,
    pub mouse_volume: Option<u8>,
    pub scale: Option<f64>,
    pub show_key_labels: Option<bool>,
    pub show_key_bubbles: Option<bool>,
    pub privacy_mode: Option<bool>,
    pub paused: Option<bool>,
    pub click_through: Option<bool>,
    pub always_on_top: Option<bool>,
    pub show_on_all_spaces: Option<bool>,
    pub reduced_motion: Option<bool>,
    pub hide_in_fullscreen: Option<bool>,
    pub fullscreen_targets: Option<Vec<serde_json::Value>>,
}

// 对应 StoredSettings / SavedPosition / FullscreenTarget / HitRegion
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct StoredSettings {
    pub settings: Settings,
    pub position: Option<SavedPosition>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SavedPosition {
    pub x: i32,
    pub y: i32,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct FullscreenTarget {
    pub path: String,
    pub name: String,
    pub enabled: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct HitRegion {
    pub x: f64,
    pub y: f64,
    pub width: f64,
    pub height: f64,
    pub kind: String,
}
