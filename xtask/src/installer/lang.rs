use anyhow::{Context, Result, bail};

// electron-builder's bundled languages in its order (out/util/langs.js), with each one's LCID and the MUI_LANGUAGE name nsisLang.js gives it.
pub const BUNDLED: [(&str, u32, &str); 26] = [
    ("en_US", 1033, "English"),
    ("de_DE", 1031, "German"),
    ("fr_FR", 1036, "French"),
    ("es_ES", 3082, "SpanishInternational"),
    ("zh_CN", 2052, "SimpChinese"),
    ("zh_TW", 1028, "TradChinese"),
    ("ja_JP", 1041, "Japanese"),
    ("ko_KR", 1042, "Korean"),
    ("it_IT", 1040, "Italian"),
    ("nl_NL", 1043, "Dutch"),
    ("da_DK", 1030, "Danish"),
    ("sv_SE", 1053, "Swedish"),
    ("nb_NO", 1044, "Norwegian"),
    ("fi_FI", 1035, "Finnish"),
    ("ru_RU", 1049, "Russian"),
    ("pt_PT", 2070, "Portuguese"),
    ("pt_BR", 1046, "PortugueseBR"),
    ("pl_PL", 1045, "Polish"),
    ("uk_UA", 1058, "Ukrainian"),
    ("cs_CZ", 1029, "Czech"),
    ("sk_SK", 1051, "Slovak"),
    ("hu_HU", 1038, "Hungarian"),
    ("ar_SA", 1025, "Arabic"),
    ("tr_TR", 1055, "Turkish"),
    ("th_TH", 1054, "Thai"),
    ("vi_VN", 1066, "Vietnamese"),
];

#[derive(Debug, PartialEq)]
pub struct Message {
    pub id: String,
    pub texts: Vec<(String, String)>,
}

pub fn add_langs() -> Vec<String> {
    BUNDLED
        .iter()
        .map(|(_, _, name)| format!("!insertmacro MUI_LANGUAGE \"{name}\""))
        .collect()
}

pub fn read(yaml: &str) -> Result<Vec<Message>> {
    let mut messages: Vec<Message> = Vec::new();
    for (index, line) in yaml.lines().enumerate() {
        let number = index + 1;
        if line.trim().is_empty() || line.starts_with('#') {
            continue;
        }
        if !line.starts_with(' ') {
            let id = line
                .strip_suffix(':')
                .filter(|id| is_name(id))
                .with_context(|| format!("line {number}: not a message id"))?;
            if messages.iter().any(|message| message.id == id) {
                bail!("line {number}: {id} is given twice");
            }
            messages.push(Message {
                id: id.to_owned(),
                texts: Vec::new(),
            });
            continue;
        }
        let entry = line
            .strip_prefix("  ")
            .filter(|rest| !rest.starts_with(' '))
            .with_context(|| format!("line {number}: not indented by two spaces"))?;
        let (lang, value) = entry
            .split_once(':')
            .with_context(|| format!("line {number}: no colon"))?;
        let lang = lang.trim_end();
        if !is_name(lang) {
            bail!("line {number}: {lang:?} is not a language");
        }
        let value = value
            .strip_prefix(' ')
            .with_context(|| format!("line {number}: no space after the colon"))?;
        let text = scalar(value.trim_start()).with_context(|| format!("line {number}"))?;
        let message = messages
            .last_mut()
            .with_context(|| format!("line {number}: a text before any message id"))?;
        if message.texts.iter().any(|(known, _)| known == lang) {
            bail!("line {number}: {lang} is given twice in {}", message.id);
        }
        message.texts.push((lang.to_owned(), text));
    }
    Ok(messages)
}

fn is_name(text: &str) -> bool {
    !text.is_empty() && text.chars().all(|c| c.is_ascii_alphanumeric() || c == '_')
}

fn scalar(value: &str) -> Result<String> {
    if let Some(rest) = value.strip_prefix('"') {
        return double_quoted(rest);
    }
    if let Some(rest) = value.strip_prefix('\'') {
        return single_quoted(rest);
    }
    if let Some(rest) = value.strip_prefix('&') {
        let (anchor, rest) = rest
            .split_once(' ')
            .context("an anchor with no value after it")?;
        if !is_name(anchor) {
            bail!("an anchor named {anchor:?}");
        }
        return plain(rest.trim_start());
    }
    plain(value)
}

fn plain(value: &str) -> Result<String> {
    let value = value.split(" #").next().unwrap_or_default().trim_end();
    if value.is_empty() {
        bail!("an empty value");
    }
    if value.starts_with([
        '*', '!', '|', '>', '[', '{', '%', '@', '`', '-', '?', ',', '#',
    ]) {
        bail!("a value that is not a plain string: {value:?}");
    }
    if value.contains(": ") {
        bail!("a plain value holding \": \": {value:?}");
    }
    Ok(value.to_owned())
}

fn double_quoted(rest: &str) -> Result<String> {
    let mut text = String::new();
    let mut chars = rest.chars();
    while let Some(c) = chars.next() {
        match c {
            '"' => {
                let after: String = chars.collect();
                if !after.trim().is_empty() && !after.trim_start().starts_with('#') {
                    bail!("text after the closing quote: {after:?}");
                }
                return Ok(text);
            }
            '\\' => match chars.next() {
                Some('n') => text.push('\n'),
                Some('t') => text.push('\t'),
                Some('"') => text.push('"'),
                Some('\\') => text.push('\\'),
                Some('/') => text.push('/'),
                other => bail!("an escape this reader does not know: \\{other:?}"),
            },
            c => text.push(c),
        }
    }
    bail!("no closing quote")
}

fn single_quoted(rest: &str) -> Result<String> {
    let mut text = String::new();
    let mut chars = rest.chars().peekable();
    while let Some(c) = chars.next() {
        if c == '\'' {
            if chars.peek() == Some(&'\'') {
                chars.next();
                text.push('\'');
                continue;
            }
            let after: String = chars.collect();
            if !after.trim().is_empty() {
                bail!("text after the closing quote: {after:?}");
            }
            return Ok(text);
        }
        text.push(c);
    }
    bail!("no closing quote")
}

fn with_region(lang: &str) -> String {
    if lang.contains('_') {
        return lang.to_owned();
    }
    let lang = lang.to_lowercase();
    BUNDLED
        .iter()
        .rev()
        .map(|(id, _, _)| *id)
        .find(|id| id.split('_').next() == Some(lang.as_str()))
        .map_or_else(|| format!("{lang}_{}", lang.to_uppercase()), str::to_owned)
}

fn lcid(with_region: &str) -> Option<u32> {
    BUNDLED
        .iter()
        .find(|(id, _, _)| *id == with_region)
        .map(|(_, lcid, _)| *lcid)
}

fn nsis_text(text: &str) -> String {
    text.replace('\n', "$\\r$\\n")
}

pub fn lang_strings(messages: &[Message]) -> Result<String> {
    let mut lines = Vec::new();
    for message in messages {
        let mut unspecified: Vec<&str> = BUNDLED.iter().map(|(id, _, _)| *id).collect();
        for (lang, text) in &message.texts {
            let with_region = with_region(lang);
            let Some(lcid) = lcid(&with_region) else {
                continue;
            };
            lines.push(format!(
                "LangString {} {lcid} \"{}\"",
                message.id,
                nsis_text(text)
            ));
            unspecified.retain(|id| *id != with_region);
        }
        let english = message
            .texts
            .iter()
            .find(|(lang, _)| lang == "en")
            .map(|(_, text)| nsis_text(text))
            .with_context(|| format!("{} has no en text", message.id))?;
        for id in unspecified {
            let lcid = lcid(id).expect("a bundled language has an LCID");
            lines.push(format!("LangString {} {lcid} \"{english}\"", message.id));
        }
    }
    Ok(lines.join("\n"))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::workspace;

    fn real(name: &str) -> Vec<Message> {
        read(&workspace::read(&format!("installer/nsis/{name}")).unwrap()).unwrap()
    }

    fn text<'a>(messages: &'a [Message], id: &str, lang: &str) -> &'a str {
        let message = messages.iter().find(|message| message.id == id).unwrap();
        &message.texts.iter().find(|(l, _)| l == lang).unwrap().1
    }

    #[test]
    fn the_real_files_read_with_every_message_in_order() {
        let ids: Vec<String> = real("messages.yml").into_iter().map(|m| m.id).collect();
        assert_eq!(
            ids,
            [
                "win7Required",
                "x64WinRequired",
                "appRunning",
                "appCannotBeClosed",
                "installing",
                "areYouSureToUninstall",
                "decompressionFailed",
                "uninstallFailed",
                "appClosing"
            ]
        );
        assert_eq!(real("assistedMessages.yml").len(), 17);
    }

    #[test]
    fn quoted_escapes_a_spaced_key_and_an_anchor_read_as_js_yaml_reads_them() {
        let messages = real("messages.yml");
        assert_eq!(
            text(&messages, "appRunning", "en"),
            "${PRODUCT_NAME} is running.\nClick OK to close it.\nIf it doesn't close, try closing it manually."
        );
        assert_eq!(
            text(&messages, "appRunning", "az"),
            "${PRODUCT_NAME} işləyir.\nBağlamaq üçün \"Oldu\"ya klikləyin.\nƏgər bağlanmasa, əllə bağlamağa çalışın."
        );
        let assisted = real("assistedMessages.yml");
        assert_eq!(text(&assisted, "onlyForMe", "ko"), "전용");
        assert_eq!(text(&assisted, "onlyForMe", "en"), "Only for &me");
        assert!(
            assisted
                .iter()
                .find(|m| m.id == "whoShouldThisApplicationBeInstalledFor")
                .unwrap()
                .texts
                .iter()
                .any(|(lang, _)| lang == "ko")
        );
    }

    #[test]
    fn languages_get_their_region_as_electron_builder_gives_it() {
        assert_eq!(with_region("en"), "en_US");
        assert_eq!(with_region("zh"), "zh_TW");
        assert_eq!(with_region("pt"), "pt_BR");
        assert_eq!(with_region("no"), "no_NO");
        assert_eq!(with_region("sv"), "sv_SE");
        assert_eq!(with_region("pt_PT"), "pt_PT");
        assert_eq!(lcid("no_NO"), None);
    }

    #[test]
    fn lang_strings_follow_the_yaml_then_fill_in_english() {
        let messages =
            read("# c\nhello:\n  en: \"Hi\\nthere\"\n  de: Hallo\n  az: Salam\n  zh: Ni hao\n")
                .unwrap();
        let lines = lang_strings(&messages).unwrap();
        let lines: Vec<&str> = lines.lines().collect();
        assert_eq!(lines.len(), 26);
        assert_eq!(lines[0], "LangString hello 1033 \"Hi$\\r$\\nthere\"");
        assert_eq!(lines[1], "LangString hello 1031 \"Hallo\"");
        assert_eq!(lines[2], "LangString hello 1028 \"Ni hao\"");
        assert_eq!(lines[3], "LangString hello 1036 \"Hi$\\r$\\nthere\"");
        assert_eq!(lines[25], "LangString hello 1066 \"Hi$\\r$\\nthere\"");
    }

    #[test]
    fn every_real_message_covers_every_bundled_language() {
        for name in ["messages.yml", "assistedMessages.yml"] {
            let messages = real(name);
            let lines = lang_strings(&messages).unwrap();
            assert!(!lines.ends_with('\n'));
            for message in &messages {
                for (_, lcid, _) in BUNDLED {
                    let head = format!("LangString {} {lcid} \"", message.id);
                    assert!(
                        lines.lines().any(|line| line.starts_with(&head)),
                        "{name}: {head}"
                    );
                }
            }
        }
        let lines = lang_strings(&real("messages.yml")).unwrap();
        assert!(lines.contains(
            "LangString appRunning 1033 \"${PRODUCT_NAME} is running.$\\r$\\nClick OK to close it.$\\r$\\nIf it doesn't close, try closing it manually.\""
        ));
        assert!(lines.contains("LangString win7Required 1054 \"Windows 7 and above is required\""));
    }

    #[test]
    fn shapes_outside_the_files_are_refused() {
        for yaml in [
            "a:\n  en: *alias\n",
            "a:\n  en: |\n",
            "a:\n  en: \"open\n",
            "a:\n  en: \"bad \\x\"\n",
            "a:\n  en: one: two\n",
            "a:\n   en: deep\n",
            "a:\n  en: x\n  en: y\n",
            "  en: orphan\n",
            "a:\n  en:\n",
        ] {
            assert!(read(yaml).is_err(), "{yaml:?}");
        }
        assert!(lang_strings(&read("a:\n  de: nur\n").unwrap()).is_err());
    }

    #[test]
    fn add_langs_names_every_bundled_language() {
        let lines = add_langs();
        assert_eq!(lines.len(), 26);
        assert_eq!(lines[0], "!insertmacro MUI_LANGUAGE \"English\"");
        assert_eq!(
            lines[3],
            "!insertmacro MUI_LANGUAGE \"SpanishInternational\""
        );
        assert_eq!(lines[12], "!insertmacro MUI_LANGUAGE \"Norwegian\"");
    }
}
