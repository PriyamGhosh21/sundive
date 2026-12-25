//! New Windows notifications, to show in the island. Text is held only while its card is up.

use std::collections::HashSet;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::thread;
use std::time::Duration;

use windows::UI::Notifications::Management::{UserNotificationListener, UserNotificationListenerAccessStatus};
use windows::UI::Notifications::{KnownNotificationBindings, NotificationKinds, UserNotification};
use windows::Win32::System::Com::{COINIT_MULTITHREADED, CoInitializeEx};

#[derive(Debug, Clone)]
pub struct Notice {
    pub app: String,
    pub app_id: String,
    pub title: String,
    pub body: String,
}

fn clip(text: String) -> String {
    text.split_whitespace().collect::<Vec<_>>().join(" ").chars().take(120).collect()
}

fn read(n: &UserNotification) -> Option<Notice> {
    let texts: Vec<String> = n
        .Notification()
        .and_then(|n| n.Visual())
        .and_then(|v| v.GetBinding(&KnownNotificationBindings::ToastGeneric()?))
        .and_then(|b| b.GetTextElements())
        .map(|list| list.into_iter().filter_map(|t| t.Text().ok()).map(|t| t.to_string()).collect())
        .unwrap_or_default();
    let info = n.AppInfo().ok();
    let app = info.as_ref().and_then(|a| a.DisplayInfo().ok()?.DisplayName().ok()).map(|s| s.to_string());
    let app_id = info.and_then(|a| a.AppUserModelId().ok()).map(|s| s.to_string()).unwrap_or_default();
    let mut texts = texts.into_iter();
    let title = clip(texts.next().unwrap_or_default());
    let body = clip(texts.collect::<Vec<_>>().join(" "));
    (!title.is_empty() || !body.is_empty()).then(|| Notice { app: app.unwrap_or_else(|| "Notification".into()), app_id, title, body })
}

pub struct Notifications {
    enabled: Arc<AtomicBool>,
}

impl Notifications {
    pub fn spawn(on_notice: impl Fn(Notice) + Send + 'static) -> Self {
        let enabled = Arc::new(AtomicBool::new(false));
        let flag = enabled.clone();
        thread::Builder::new()
            .name("dayglass-notify".into())
            .spawn(move || {
                unsafe {
                    let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
                }
                let Ok(listener) = UserNotificationListener::Current() else { return };
                // What was already there is not news.
                let mut seen: Option<HashSet<u32>> = None;
                let mut asked = false;
                loop {
                    thread::sleep(Duration::from_millis(1500));
                    if !flag.load(Ordering::Relaxed) {
                        seen = None;
                        continue;
                    }
                    let allowed = |s| s == UserNotificationListenerAccessStatus::Allowed;
                    if !listener.GetAccessStatus().is_ok_and(allowed) {
                        // Ask once; Windows keeps the answer under Privacy settings.
                        if !std::mem::replace(&mut asked, true) {
                            let _ = listener.RequestAccessAsync().and_then(|op| op.join());
                        }
                        continue;
                    }
                    let Ok(list) = listener.GetNotificationsAsync(NotificationKinds::Toast).and_then(|op| op.join()) else {
                        continue;
                    };
                    let current: Vec<UserNotification> = list.into_iter().collect();
                    let ids: HashSet<u32> = current.iter().filter_map(|n| n.Id().ok()).collect();
                    if let Some(seen) = &seen {
                        // A burst shows only its newest.
                        let newest = current
                            .iter()
                            .filter(|n| n.Id().is_ok_and(|id| !seen.contains(&id)))
                            .max_by_key(|n| n.Id().unwrap_or(0));
                        if let Some(notice) = newest.and_then(read) {
                            on_notice(notice);
                        }
                    }
                    seen = Some(ids);
                }
            })
            .ok();
        Self { enabled }
    }

    pub fn set_enabled(&self, on: bool) {
        self.enabled.store(on, Ordering::Relaxed);
    }
}
