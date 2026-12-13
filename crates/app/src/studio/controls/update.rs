#[cfg(windows)]
use eframe::egui;
use eframe::egui::{RichText, Ui};

use super::{Lang, tr};
use crate::widgets::{self, MUTED};

#[cfg(windows)]
mod winhttp;

const RELEASES: &str = "https://github.com/bobberdolle1/WipeInk/releases/latest";

pub(super) type Version = [u32; 3];

fn version(tag: &str) -> Option<Version> {
    let mut parts = tag.strip_prefix('v').unwrap_or(tag).split('.');
    let mut result = [0; 3];
    for number in &mut result {
        let part = parts.next()?;
        if !part.bytes().all(|b| b.is_ascii_digit()) {
            return None;
        }
        *number = part.parse().ok()?;
    }
    parts.next().is_none().then_some(result)
}

pub(super) fn current() -> Version {
    let package = env!("CARGO_PKG_VERSION");
    let base = package.split(['-', '+']).next().unwrap();
    version(base).expect("Cargo package version has three numeric components")
}

// Do not accept release links, asset names or display text from the network.
#[cfg(any(windows, test))]
fn release_version(body: &[u8]) -> Option<Version> {
    #[derive(serde::Deserialize)]
    struct Release<'a> {
        tag_name: &'a str,
        draft: bool,
        prerelease: bool,
    }
    let release: Release<'_> = serde_json::from_slice(body).ok()?;
    if release.draft || release.prerelease {
        return None;
    }
    version(release.tag_name)
}

#[cfg(windows)]
#[derive(Debug)]
enum Error {
    Network,
    Http(u32),
    InvalidResponse,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(in crate::studio) enum FetchError {
    InvalidPath,
    Network,
    Http(u32),
    TooLarge,
}

pub(in crate::studio) fn valid_community_rel_path(path: &str) -> bool {
    if path.is_empty()
        || path.len() > 128
        || path.starts_with('/')
        || path.contains("..")
        || !path
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'.' | b'_' | b'-' | b'/'))
    {
        return false;
    }
    path == "catalog.json" || (path.starts_with("designs/") && path.len() > "designs/".len())
}

#[cfg(windows)]
pub(in crate::studio) fn fetch_community_file(
    relative_path: &str,
    max_bytes: usize,
) -> Result<Vec<u8>, FetchError> {
    winhttp::fetch_community(relative_path, max_bytes)
}

#[cfg(not(windows))]
pub(in crate::studio) fn fetch_community_file(
    relative_path: &str,
    _max_bytes: usize,
) -> Result<Vec<u8>, FetchError> {
    if !valid_community_rel_path(relative_path) {
        return Err(FetchError::InvalidPath);
    }
    Err(FetchError::Network)
}

#[derive(Default)]
pub(super) struct Updates {
    #[cfg(windows)]
    pending: Option<std::sync::mpsc::Receiver<Result<Version, Error>>>,
    #[cfg(windows)]
    result: Option<Result<Version, Error>>,
}

impl Updates {
    #[cfg(windows)]
    fn start(&mut self, ctx: &egui::Context) {
        let (sender, receiver) = std::sync::mpsc::sync_channel(1);
        let ctx = ctx.clone();
        let worker = std::thread::Builder::new()
            .name("release-check".into())
            .spawn(move || {
                let _ = sender.send(winhttp::latest());
                ctx.request_repaint();
            });
        if worker.is_ok() {
            self.pending = Some(receiver);
            self.result = None;
        } else {
            self.result = Some(Err(Error::Network));
        }
    }

    #[cfg(windows)]
    fn status(&mut self, ui: &mut Ui, lang: Lang) {
        use std::sync::mpsc::TryRecvError;
        use widgets::{ACCENT, SUCCESS, WARN};

        if let Some(receiver) = &self.pending {
            self.result = Some(match receiver.try_recv() {
                Ok(result) => result,
                Err(TryRecvError::Disconnected) => Err(Error::Network),
                Err(TryRecvError::Empty) => {
                    ui.horizontal(|ui| {
                        ui.spinner();
                        ui.label(tr(lang, "Проверяем GitHub…", "Checking GitHub…"));
                    });
                    return;
                }
            });
            self.pending = None;
        }
        match &self.result {
            Some(Ok(latest)) => {
                let [major, minor, patch] = latest;
                let (color, message) = if *latest > current() {
                    (ACCENT, tr(lang, "Доступно обновление", "Update available"))
                } else {
                    (
                        SUCCESS,
                        tr(
                            lang,
                            "Обновлений нет. Последний релиз",
                            "Up to date. Latest release",
                        ),
                    )
                };
                ui.colored_label(color, format!("{message}: v{major}.{minor}.{patch}"));
            }
            Some(Err(Error::Network)) => {
                ui.colored_label(
                    WARN,
                    tr(
                        lang,
                        "Не удалось связаться с GitHub. Проверьте подключение.",
                        "Could not reach GitHub. Check your connection.",
                    ),
                );
            }
            Some(Err(Error::Http(code))) => {
                let message = if matches!(*code, 403 | 429) {
                    tr(
                        lang,
                        "GitHub ограничил запросы. Повторите позже.",
                        "GitHub restricted requests. Try again later.",
                    )
                } else {
                    tr(
                        lang,
                        "GitHub не вернул релиз.",
                        "GitHub did not return a release.",
                    )
                };
                ui.colored_label(WARN, format!("{message} (HTTP {code})"));
            }
            Some(Err(Error::InvalidResponse)) => {
                ui.colored_label(
                    WARN,
                    tr(
                        lang,
                        "Не удалось прочитать версию релиза.",
                        "Could not read the release version.",
                    ),
                );
            }
            None => {}
        }
    }

    pub(super) fn ui(&mut self, ui: &mut Ui, lang: Lang) {
        widgets::card(ui, |ui| {
            widgets::eyebrow(ui, tr(lang, "ОБНОВЛЕНИЯ", "UPDATES"));
            ui.strong(concat!("WipeInk v", env!("CARGO_PKG_VERSION")));
            #[cfg(windows)]
            {
                ui.label(RichText::new(tr(
                    lang,
                    "Проверка только по кнопке. Без телеметрии, автоматической загрузки и запуска файлов.",
                    "Checks only when requested. No telemetry, automatic downloads or file execution.",
                )).color(MUTED));
                self.status(ui, lang);
            }
            #[cfg(not(windows))]
            ui.label(
                RichText::new(tr(
                    lang,
                    "Сравните версию с последним релизом на GitHub.",
                    "Compare your version with the latest release on GitHub.",
                ))
                .color(MUTED),
            );
            ui.horizontal_wrapped(|ui| {
                #[cfg(windows)]
                if self.pending.is_none() {
                    let label = if matches!(self.result, Some(Err(_))) {
                        tr(lang, "Повторить", "Retry")
                    } else {
                        tr(lang, "Проверить обновления", "Check for updates")
                    };
                    if widgets::action(ui, label)
                        .on_hover_text(tr(
                            lang,
                            "Запросить последний стабильный релиз через API GitHub",
                            "Request the latest stable release from GitHub’s API",
                        ))
                        .clicked()
                    {
                        self.start(ui.ctx());
                    }
                }
                ui.hyperlink_to(tr(lang, "Релиз на GitHub", "Release on GitHub"), RELEASES);
            });
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn release_tags_are_numeric_and_must_be_stable() {
        let newer = br#"{"tag_name":"v0.10.0","draft":false,"prerelease":false,"html_url":"file://untrusted"}"#;
        assert!(release_version(newer).unwrap() > version("0.9.14").unwrap());
        for tag in [
            "v0.4.3-rc.2",
            "1.+2.3",
            "v1.2",
            "1.2.3.4",
            "v1.2.4294967296",
            "0.4.3\n",
        ] {
            assert_eq!(version(tag), None);
        }
        for body in [
            r#"{"tag_name":"v2.0.0","draft":true,"prerelease":false}"#,
            r#"{"tag_name":"v2.0.0","draft":false,"prerelease":true}"#,
            r#"{"message":"rate limited"}"#,
        ] {
            assert_eq!(release_version(body.as_bytes()), None);
        }
    }

    #[test]
    fn community_relative_path_rejects_traversal_and_external_urls() {
        assert!(valid_community_rel_path("catalog.json"));
        assert!(valid_community_rel_path("designs/sign-loot-room.svg"));
        assert!(valid_community_rel_path("designs/sub/my_pack.wipeinkpack"));
        for bad in [
            "",
            "/catalog.json",
            "designs/../secret.txt",
            "https://evil.example/foo.svg",
            "designs/",
            "other/file.svg",
            "designs/bad\\slash.svg",
            "designs/bad?query=1",
        ] {
            assert!(!valid_community_rel_path(bad), "should reject {bad:?}");
        }
    }
}
