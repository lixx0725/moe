//! PowerShell 的本机会话提交通道。

use std::io::{self, Write};
use tempfile::{Builder, NamedTempFile, TempDir};

/// 同一条 PTY 流送回的本地 Shell 通知。
pub(crate) enum DraftEvent {
    /// Shell 已开始读取下一份命令。
    Ready,
    /// Shell 接受原文，即将交给原生执行循环。
    Start(u64),
    /// 对应命令的执行循环已返回，且下一提示符就绪。
    ReadyAfterRun(u64),
    /// Shell 拒绝这份文本，仍在等待编辑。
    Reject(u64, String),
    /// 已就绪的受管提示符报告当前本机文件系统目录。
    PromptDirectory(Option<u64>, std::path::PathBuf),
}

const BOOTSTRAP: &str = include_str!(concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/../../assets/shell/powershell-draft.ps1"
));

/// 每个受管 PowerShell 独占的请求目录及 PTY 事件标识。
pub(crate) struct DraftChannel {
    /// 进程关闭后移除提交文件和目录。
    directory: TempDir,
    /// 用随机目录名区分普通窗标题及不同本地会话。
    event_prefix: String,
}

impl DraftChannel {
    /// 为本次运行创建独立的本机传输通道。
    pub(crate) fn new() -> io::Result<Self> {
        let directory = Builder::new().prefix("moe-draft-").tempdir()?;
        let token = directory.path().file_name().expect("临时目录有名称");
        let event_prefix = format!("moe-draft/{}/", token.to_string_lossy());
        Ok(Self {
            directory,
            event_prefix,
        })
    }

    /// 只在启动的 Shell 中加载内置脚本，保留其原有用户 Profile。
    pub(super) fn configure(
        &self,
        args: &mut Vec<String>,
        env: &mut std::collections::HashMap<String, String>,
    ) -> io::Result<()> {
        let path =
            self.directory.path().to_str().ok_or_else(|| {
                io::Error::new(io::ErrorKind::InvalidData, "Draft path is not UTF-8")
            })?;
        env.insert("MOE_DRAFT_BOOTSTRAP".into(), BOOTSTRAP.into());
        env.insert("MOE_DRAFT_DIRECTORY".into(), path.into());
        env.insert("MOE_DRAFT_EVENTS".into(), self.event_prefix.clone());
        args.extend([
            "-NoExit".into(),
            "-Command".into(),
            ". ([ScriptBlock]::Create($env:MOE_DRAFT_BOOTSTRAP))".into(),
        ]);
        Ok(())
    }

    /// 整段写完再发布请求，Shell 只领取一次。
    pub(crate) fn submit(&self, prompt_id: u64, id: u64, text: &str) -> io::Result<()> {
        let mut file = NamedTempFile::new_in(self.directory.path())?;
        writeln!(file, "{prompt_id}/{id}")?;
        file.write_all(text.as_bytes())?;
        file.persist_noclobber(self.directory.path().join("request"))
            .map_err(|error| error.error)?;
        Ok(())
    }

    /// 将本会话的报告前缀交给 PTY 解析边界。
    pub(crate) fn event_prefix(&self) -> &str {
        &self.event_prefix
    }
}

impl DraftEvent {
    /// 只接受带当前会话标识的内部通知。
    pub(crate) fn parse(prefix: &str, title: &str) -> Option<Self> {
        let packet = title.strip_prefix(prefix)?;
        if packet == "ready" {
            return Some(DraftEvent::Ready);
        }
        let (kind, data) = packet.split_once('/')?;
        match kind {
            "start" => Some(DraftEvent::Start(data.parse().ok()?)),
            "reject" => {
                let (id, message) = data.split_once('/')?;
                Some(DraftEvent::Reject(id.parse().ok()?, message.to_owned()))
            }
            "ready" => {
                if let Some((id, directory)) = data.split_once('/') {
                    let id: u64 = id.parse().ok()?;
                    let bytes: Option<Vec<u8>> = directory
                        .as_bytes()
                        .chunks(2)
                        .map(|pair| {
                            if pair.len() != 2 {
                                return None;
                            }
                            u8::from_str_radix(std::str::from_utf8(pair).ok()?, 16).ok()
                        })
                        .collect();
                    let directory = String::from_utf8(bytes?).ok()?;
                    let path = std::path::PathBuf::from(directory);
                    if !path.is_absolute() || path.as_os_str().as_encoded_bytes().contains(&0) {
                        return None;
                    }
                    Some(DraftEvent::PromptDirectory((id != 0).then_some(id), path))
                } else {
                    Some(DraftEvent::ReadyAfterRun(data.parse().ok()?))
                }
            }
            _ => None,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn publishes_a_whole_request_and_rejects_a_second_unclaimed_request() {
        let channel = DraftChannel::new().unwrap();
        let source = "Write-Host '中文'\nGet-Location";
        channel.submit(2, 3, source).unwrap();
        assert!(channel.submit(2, 4, "Should stay in the draft").is_err());
        let path = channel.directory.path().join("request");
        assert_eq!(
            std::fs::read_to_string(path).unwrap(),
            format!("2/3\n{source}")
        );
        assert!(DraftEvent::parse(channel.event_prefix(), "moe-draft/another/ready").is_none());
        assert!(matches!(
            DraftEvent::parse(
                channel.event_prefix(),
                &format!("{}ready/3", channel.event_prefix)
            ),
            Some(DraftEvent::ReadyAfterRun(3))
        ));
    }
}
