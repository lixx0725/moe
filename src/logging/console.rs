//! 将结构化事件呈现为 stderr 中的一行英文日志。

use std::{fmt::Write as _, io::Write as _};

use super::{Record, Subject, Value};

/// 持有 stderr 锁写完整的一行。没有可用的输出句柄时继续运行。
pub(super) fn write(record: &Record) {
    let _ = writeln!(std::io::stderr().lock(), "{}", line(record));
}

/// 对齐时间和等级，事件紧跟对象，字段按需在行尾展示。
fn line(record: &Record) -> String {
    let mut line = format!(
        "{}  {:<5}  [",
        record.time.format("%H:%M:%S%.3f"),
        record.level
    );
    match record.subject {
        Subject::App => line.push_str("App"),
        Subject::Window => line.push_str("Window"),
        Subject::Tab(id) => {
            let _ = write!(line, "Tab {id}");
        }
        Subject::Session(id) => {
            let _ = write!(line, "Session {id}");
        }
    }
    let event = record.kind.identity();
    let _ = write!(line, "] {}.{} · ", event.source, event.name);
    clean_text(&mut line, &record.summary, false);
    let mut fields = record
        .fields
        .iter()
        .filter(|field| field.show_in_console)
        .peekable();
    if fields.peek().is_some() {
        line.push_str(" (");
        for (index, field) in fields.enumerate() {
            if index > 0 {
                line.push(' ');
            }
            let _ = write!(line, "{}=", field.name);
            match &field.value {
                Value::Number(value) => {
                    let _ = write!(line, "{value}");
                }
                Value::Signed(value) => {
                    let _ = write!(line, "{value}");
                }
                Value::Path(path) => clean_text(&mut line, &path.to_string_lossy(), true),
                Value::Text(value) => {
                    let quote = value.is_empty()
                        || value.chars().any(|ch| {
                            ch.is_whitespace()
                                || ch.is_control()
                                || matches!(ch, '"' | '(' | ')' | '=')
                        });
                    clean_text(&mut line, value, quote);
                }
                Value::Causes(causes) => clean_text(&mut line, &causes.join(" -> "), true),
            }
        }
        line.push(')');
    }
    line
}

/// 将换行和控制字符转成可见文本，保持每条事件只有一行。
fn clean_text(output: &mut String, text: &str, quote: bool) {
    if quote {
        output.push('"');
    }
    for ch in text.chars() {
        match ch {
            '"' if quote => output.push_str("\\\""),
            '\r' => output.push_str("\\r"),
            '\n' => output.push_str("\\n"),
            '\t' => output.push_str("\\t"),
            '\u{2028}' | '\u{2029}' => output.extend(ch.escape_default()),
            ch if ch.is_control() => output.extend(ch.escape_default()),
            ch => output.push(ch),
        }
    }
    if quote {
        output.push('"');
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::logging::{Field, Kind, Level};

    #[test]
    fn console_keeps_the_event_visible_and_escapes_multiline_fields() {
        let record = Record {
            time: chrono::Local::now(),
            level: Level::Error,
            kind: Kind::ShellLaunchFailed,
            subject: Subject::Session(4),
            summary: "Could not start Shell".to_owned(),
            fields: vec![
                Field::path("program", r"C:\Tools Dir\pwsh.exe"),
                Field::signed("os_error", 2),
                Field::text("shell", "pwsh").in_summary(),
                Field::cause(&std::io::Error::other("first\nsecond\u{1b}")),
            ],
        };
        let line = line(&record);
        assert_eq!(line.lines().count(), 1);
        assert_eq!(
            &line[12..],
            r#"  ERROR  [Session 4] shell.launch.failed · Could not start Shell (program="C:\Tools Dir\pwsh.exe" os_error=2 cause="first\nsecond\u{1b}")"#
        );
    }
}
