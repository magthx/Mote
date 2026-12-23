//! The few UI strings Mote has, in English, Spanish and Chinese.

use windows::Win32::Globalization::GetUserDefaultLocaleName;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Lang {
    En,
    Es,
    Zh,
}

#[derive(Clone, Copy)]
pub struct Strings {
    pub settings: &'static str,
    pub reload: &'static str,
    pub open_config: &'static str,
    pub quit: &'static str,
    pub config_error: &'static str,
    pub set_city: &'static str,
    pub no_weather: &'static str,
    pub nothing_playing: &'static str,
    pub unload: &'static str,
    pub layouts: &'static str,
    pub lock: &'static str,
}

impl Lang {
    pub fn from_tag(tag: &str) -> Option<Lang> {
        let t = tag.trim().to_ascii_lowercase();
        if t.starts_with("es") {
            Some(Lang::Es)
        } else if t.starts_with("zh") {
            Some(Lang::Zh)
        } else if t.starts_with("en") {
            Some(Lang::En)
        } else {
            None
        }
    }

    /// `auto` (or anything unknown) follows the Windows display language.
    pub fn resolve(setting: &str) -> Lang {
        Lang::from_tag(setting).unwrap_or_else(|| Lang::from_tag(&system_locale()).unwrap_or(Lang::En))
    }

    /// Locale name for date formatting, or `None` to use the Windows default.
    pub fn locale_for(setting: &str) -> Option<&'static str> {
        match Lang::from_tag(setting)? {
            Lang::En => Some("en-US"),
            Lang::Es => Some("es-ES"),
            Lang::Zh => Some("zh-CN"),
        }
    }

    pub fn strings(self) -> Strings {
        match self {
            Lang::En => Strings {
                settings: "Settings",
                reload: "Reload",
                open_config: "Open configuration",
                quit: "Quit",
                config_error: "Configuration error",
                set_city: "Weather: set your city in Settings",
                no_weather: "Weather unavailable",
                nothing_playing: "Nothing playing",
                unload: "Unload",
                layouts: "Layouts",
                lock: "Lock positions",
            },
            Lang::Es => Strings {
                settings: "Ajustes",
                reload: "Recargar",
                open_config: "Abrir configuración",
                quit: "Salir",
                config_error: "Error de configuración",
                set_city: "Clima: pon tu ciudad en Ajustes",
                no_weather: "Clima no disponible",
                nothing_playing: "Nada en reproducción",
                unload: "Quitar",
                layouts: "Distribuciones",
                lock: "Bloquear posiciones",
            },
            Lang::Zh => Strings {
                settings: "设置",
                reload: "重新加载",
                open_config: "打开配置文件",
                quit: "退出",
                config_error: "配置错误",
                set_city: "天气：请在设置中填写城市",
                no_weather: "无法获取天气",
                nothing_playing: "没有正在播放的内容",
                unload: "卸载",
                layouts: "布局",
                lock: "锁定位置",
            },
        }
    }
}

fn system_locale() -> String {
    let mut buf = [0u16; 85];
    let n = unsafe { GetUserDefaultLocaleName(&mut buf) };
    if n > 1 {
        String::from_utf16_lossy(&buf[..n as usize - 1])
    } else {
        String::new()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tags() {
        assert_eq!(Lang::from_tag("es-MX"), Some(Lang::Es));
        assert_eq!(Lang::from_tag("zh-CN"), Some(Lang::Zh));
        assert_eq!(Lang::from_tag("en-GB"), Some(Lang::En));
        assert_eq!(Lang::from_tag("auto"), None);
    }
}
